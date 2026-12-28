//! The contracts, one `const` per tool,
//! listed in [`crate::ALL`]. A new tool is covered by the conformance
//! suite once its contract is here.
//!
//! These three are the hard examples others are written from, each for a
//! tool (`cad-ui`'s `feature_*.rs` and its panel): the prompts are its
//! waiting texts, the params its fields, the options its panel's choices
//! and switches, their ids the words `feature.option` sends. Each shows
//! something the rest will need:
//! - [`REVOLVE`]: two inputs taking clicks together (a region is the
//!   profile's, a line the axis's, whichever box is ringed); params and
//!   options that exist under another option; an operation the build
//!   decides until one is chosen.
//! - [`FILLET`]: one input whose prompt follows an option (two
//!   declarations of one input, its picks kept across the change);
//!   choices and a switch not built yet.
//! - [`CUT`]: an input that exists for one choice only (the tool, in
//!   Standard), one whose count changes with the choice (the bodies, two
//!   or more in Mutual), and three inputs taking clicks together, each
//!   trying the others in its own order.

use crate::contract::{
    Action, Choice, Count, Each, Handle, Input, Item, Mark, Opt, Param, Place, Rule, Section,
    Shows, Tool, When,
};
use crate::picks::Picks;
use cad_words::tools::tools as words;

/// The Result row's choices (Solid, Thin, Surface) that make a solid.
const SOLID: &[&str] = &["solid", "thin"];
const SURFACE: &[&str] = &["surface"];

/// Revolved Boss/Base:
/// a profile turned about an axis, the profile's box as an extrude's (a
/// sketch whole, its regions or a flat face), the axis any line the
/// engine's `axis_of` reads (a sketch's line, a straight edge, a round
/// face, a reference axis).
pub const REVOLVE: Tool = Tool {
    id: "feature.revolve",
    // 2: its profile takes curves end to end; 3: the bodies
    // it reaches
    version: 3,
    title: words::REVOLVED_BOSS_BASE,
    inputs: &[
        // a sketch whole, its regions, a flat face, or curves read as chains; regions of one sketch only ("Pick regions of
        // one sketch to revolve together")
        Input::new(
            "profile",
            words::PROFILE,
            Picks::PROFILE_CURVES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::SameSketch])
        .chains()
        .prompt(words::CLICK_A_SKETCH_A_REGION_OF)
        .click(words::ADD_OR_REMOVE_A_REGION)
        .together(&["axis"])
        .moves_on(),
        Input::new("axis", words::AXIS, Picks::AXIS, Count::One)
            .prompt(words::CLICK_THE_AXIS_TO_TURN_ABOUT)
            .click(words::PICK_THE_AXIS_TO_TURN_ABOUT)
            .together(&["profile"]),
        CUTS_ONLY,
        MERGES_ONLY,
    ],
    params: &[
        // its sign the way it turns (Reverse, or a minus typed); its dot
        // the profile's centre turned round the axis
        Param::angle("angle", words::ANGLE, 360.0)
            .range(0.0, 360.0)
            .main()
            .handle(Handle::Angle)
            .at(Place::Pick("profile")),
        // set to 30° when Two Directions is first chosen
        Param::angle("second", words::DIRECTION_2, 30.0)
            .range(0.0, 360.0)
            .only(&[When::Is("end", &["two_directions"])]),
        // a thin revolve's wall
        Param::length("thickness", words::THICKNESS, 2.0).only(&[When::Is("result", &["thin"])]),
    ],
    options: &[
        RESULT,
        // Side 1 and Side 2 where the profile is open curves, which the
        // panel knows
        THIN_SIDE,
        OPERATION.undecided_quietly(),
        // shown while it adds a solid (`FeatureTool::adds_solid`)
        MERGE,
        // The end conditions
        Opt::one_of(
            "end",
            words::END,
            &[
                Choice::new("one_way", words::BLIND).tip(words::TURNS_THE_ANGLE_ONE_WAY),
                Choice::new("mid_plane", words::MID_PLANE)
                    .key("feature.option_mid_plane")
                    .tip(words::HALF_THE_ANGLE_EACH_SIDE_OF),
                Choice::new("two_directions", words::TWO_DIRECTIONS)
                    .key("feature.option_two_directions")
                    .tip(words::THE_ANGLE_ONE_WAY_AND_DIRECTION),
            ],
        ),
    ],
    sections: &[
        // what it makes and does: two menus under the title
        Section::new(
            "revolve.make",
            cad_words::app::EMPTY,
            &[Item::Opt("result"), Item::Opt("operation")],
        )
        .chips(),
        Section::new(
            "revolve.profile",
            cad_words::app::EMPTY,
            &[Item::Input("profile")],
        )
        .icon("sketch"),
        Section::new(
            "revolve.axis",
            cad_words::app::EMPTY,
            &[Item::Input("axis")],
        )
        .icon("axis"),
        Section::new(
            "revolve.thin",
            words::THIN_FEATURE,
            &[Item::Param("thickness"), Item::Opt("thin_side")],
        )
        .only(&[When::Is("result", &["thin"])]),
        Section::new(
            "revolve.only",
            cad_words::app::EMPTY,
            &[Item::Input("only")],
        )
        .icon("solid"),
        Section::new(
            "revolve.end",
            words::END,
            &[
                Item::Opt("end"),
                Item::Param("second"),
                Item::Action(Action {
                    command: "feature.option_reverse",
                    label: words::REVERSE,
                    tip: words::TURN_THE_OTHER_WAY_OR_A,
                }),
                Item::Opt("merge"),
            ],
        ),
    ],
};

/// Swept Boss/Base: a
/// profile (as a revolve's) carried along a path (a whole sketch, or
/// model edges and sketch curves end to end), twisting with it or not;
/// solid, thin (its value the wall's thickness) or a surface.
pub const SWEEP: Tool = Tool {
    id: "feature.sweep",
    // 2: its profile takes curves end to end; 3: the bodies
    // it reaches
    version: 3,
    title: words::SWEPT_BOSS_BASE,
    inputs: &[
        Input::new(
            "profile",
            words::PROFILE,
            Picks::PROFILE_CURVES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::SameSketch])
        .chains()
        .prompt(words::CLICK_A_SKETCH_A_REGION_OF_2)
        .click(words::ADD_OR_REMOVE_A_REGION)
        .together(&["path"])
        .moves_on(),
        // picked once it runs: its profile takes curves and edges too, so a
        // selection made first is the profile
        Input::new("path", words::PATH, Picks::PATH, Count::AtLeast(1))
            .rules(&[Rule::EndToEnd])
            .after()
            .prompt(words::CLICK_THE_PATH_A_SKETCH_OR)
            .click(words::ADD_OR_REMOVE_A_PIECE_OF)
            .together(&["profile"]),
        // Guide curves, to come
        Input::new(
            "guides",
            words::GUIDE_CURVES,
            Picks::CURVES,
            Count::AtLeast(1),
        )
        .optional()
        .prompt(words::GUIDE_CURVES_CURVES_THE_PROFILE_FOLLOWS)
        .not_built(),
        CUTS_ONLY,
        MERGES_ONLY,
    ],
    params: &[THICKNESS],
    options: &[
        RESULT,
        THIN_SIDE,
        OPERATION,
        MERGE,
        Opt::one_of(
            "twist",
            words::PROFILE_TWIST,
            &[
                Choice::new("none", words::NONE).tip(words::SQUARE_TO_THE_PATH_TURNING_AS),
                Choice::new("natural", words::NATURAL).tip(words::TURNS_WITH_THE_PATHS_TWIST_ROUND),
            ],
        ),
    ],
    sections: &[
        // what it makes and does: two menus under the title
        Section::new(
            "sweep.make",
            cad_words::app::EMPTY,
            &[Item::Opt("result"), Item::Opt("operation")],
        )
        .chips(),
        Section::new(
            "sweep.profile",
            cad_words::app::EMPTY,
            &[Item::Input("profile")],
        )
        .icon("sketch"),
        Section::new("sweep.path", cad_words::app::EMPTY, &[Item::Input("path")]).icon("spline"),
        Section::new(
            "sweep.guides",
            cad_words::app::EMPTY,
            &[Item::Input("guides")],
        )
        .icon("spline"),
        Section::new(
            "sweep.thin",
            words::THIN_FEATURE,
            &[Item::Param("thickness"), Item::Opt("thin_side")],
        )
        .only(&[When::Is("result", &["thin"])]),
        Section::new("sweep.only", cad_words::app::EMPTY, &[Item::Input("only")]).icon("solid"),
        Section::new("sweep.twist", words::PROFILE_TWIST, &[Item::Opt("twist")]),
        Section::new("sweep.options", words::OPTIONS, &[Item::Opt("merge")]),
    ],
};

/// Draft: a
/// Neutral Plane draft, faces leaning from where they meet a plane or a
/// flat face, the angle dragged by the shared Angle gizmo turning the
/// first face about that line.
pub const DRAFT: Tool = Tool {
    id: "feature.draft",
    version: 1,
    title: words::DRAFT,
    inputs: &[
        Input::new("neutral", words::NEUTRAL_PLANE, Picks::PLANE, Count::One)
            .prompt(words::CLICK_THE_NEUTRAL_PLANE_A_PLANE)
            .click(words::PICK_THE_NEUTRAL_PLANE)
            .together(&["faces"])
            .moves_on(),
        Input::new(
            "faces",
            words::FACES_TO_DRAFT,
            Picks::FACES,
            Count::AtLeast(1),
        )
        .prompt(words::CLICK_THE_FACES_TO_DRAFT)
        .click(words::ADD_OR_REMOVE_A_FACE)
        .together(&["neutral"]),
    ],
    params: &[
        // its way a flag (Reverse, or a minus typed): the faces lean out;
        // a call carries Reverse as a negative angle
        Param::angle("angle", words::DRAFT_ANGLE, 1.0)
            .range(0.0, 89.0)
            .main()
            .handle(Handle::Angle)
            .at(Place::Pick("faces")),
    ],
    options: &[
        // Type of Draft, a parting line's to come
        Opt::one_of(
            "type",
            words::TYPE,
            &[
                Choice::new("neutral_plane", words::NEUTRAL_PLANE_2)
                    .tip(words::THE_FACES_LEAN_FROM_WHERE_THEY),
                Choice::new("parting_line", words::PARTING_LINE)
                    .tip(words::PARTING_LINE_THE_FACES_LEAN_EITHER)
                    .not_built(),
            ],
        ),
    ],
    sections: &[
        Section::new("draft.type", words::TYPE, &[Item::Opt("type")]),
        Section::new(
            "draft.neutral",
            cad_words::app::EMPTY,
            &[Item::Input("neutral")],
        )
        .icon("plane"),
        Section::new(
            "draft.faces",
            cad_words::app::EMPTY,
            &[
                Item::Input("faces"),
                Item::Action(Action {
                    command: "feature.option_reverse",
                    label: words::REVERSE,
                    tip: words::PULL_THE_OTHER_WAY_THE_FACES,
                }),
            ],
        )
        .icon("draft"),
    ],
};

/// Shell: the faces
/// clicked opened, the walls a thickness inside the body or outside it,
/// the arrow on the first face dragged in or out (its sign the walls'
/// side); a hollow with no face open to come.
pub const SHELL: Tool = Tool {
    id: "feature.shell",
    // 2: the faces kept solid and the faces the walls follow
    version: 2,
    title: words::SHELL,
    inputs: &[
        Input::new(
            "faces",
            words::FACES_TO_OPEN,
            Picks::FACES,
            Count::AtLeast(1),
        )
        .prompt(words::CLICK_THE_FACES_TO_OPEN)
        .click(words::OPEN_A_FACE),
        // what stays solid inside the walls (a fin, a wing's root): the walls
        // run under it; inward walls only
        Input::new(
            "solid",
            words::FACES_TO_KEEP_SOLID,
            Picks::FACES,
            Count::AtLeast(1),
        )
        .optional()
        .prompt(words::CLICK_THE_FACES_TO_KEEP_SOLID)
        .click(words::KEEP_A_FACE_SOLID)
        .only(&[When::Is("walls", &["inward"])]),
        // the faces the walls follow, every other one kept solid: set aside, every face not kept solid
        // being skin; without `.shelved()` its box is back
        Input::new(
            "follow",
            words::FACES_THE_WALLS_FOLLOW,
            Picks::FACES,
            Count::AtLeast(1),
        )
        .optional()
        .prompt(words::CLICK_THE_FACES_THE_WALLS_FOLLOW)
        .click(words::HAVE_THE_WALLS_FOLLOW_A_FACE)
        .only(&[When::Is("walls", &["inward"])])
        .shelved(),
    ],
    params: &[
        // inward into the material, outward the other way (a minus typed)
        Param::length("thickness", words::THICKNESS, 2.0)
            .main()
            .handle(Handle::Arrow)
            .at(Place::Pick("faces")),
    ],
    options: &[
        Opt::switch("hollow", words::HOLLOW_NO_FACE_OPEN, false)
            .tip(words::A_CLOSED_HOLLOW_THE_WALLS_ALL)
            .not_built(),
        Opt::one_of(
            "walls",
            words::WALLS,
            &[
                Choice::new("inward", words::INWARD).tip(words::WALLS_INSIDE_THE_BODY_DRAG_THE),
                Choice::new("outward", words::OUTWARD).tip(words::WALLS_OUTSIDE_THE_BODY_ITS_SIZE),
            ],
        ),
    ],
    sections: &[
        Section::new(
            "shell.faces",
            cad_words::app::EMPTY,
            &[Item::Input("faces"), Item::Opt("hollow")],
        )
        .icon("shell"),
        Section::new(
            "shell.solid",
            cad_words::app::EMPTY,
            &[Item::Input("solid")],
        )
        .icon("solid"),
        Section::new(
            "shell.follow",
            cad_words::app::EMPTY,
            &[Item::Input("follow")],
        )
        .icon("shell"),
        Section::new("shell.walls", words::WALLS, &[Item::Opt("walls")]),
    ],
};

/// What a mirror or a pattern copies (Features and Bodies):
/// features, by a face each made or their rows in the tree, each copy in
/// its body; or whole bodies, by a face of each or their rows in the
/// Outliner, each copy a body of its own.
const COPIES_OF: Opt = Opt::one_of(
    "of",
    words::COPIES,
    &[
        Choice::new("features", words::FEATURES).tip(words::WHAT_FEATURES_ADD_OR_CUT_EACH),
        Choice::new("bodies", words::BODIES).tip(words::WHOLE_BODIES_EACH_COPY_A_NEW),
    ],
);
const OF_FEATURES: &[When] = &[When::Is("of", &["features"])];
const OF_BODIES: &[When] = &[When::Is("of", &["bodies"])];

/// What it copies while `COPIES_OF` is Features: its features' box,
/// taking clicks with `with` (the plane, a direction, an axis).
const fn features(prompt: cad_words::Msg, with: &'static [&'static str]) -> Input {
    Input::new(
        "features",
        words::FEATURES,
        Picks::FEATURES,
        Count::AtLeast(1),
    )
    .rules(&[Rule::Distinct])
    .prompt(prompt)
    .click(words::ADD_OR_REMOVE_A_FEATURE)
    .only(OF_FEATURES)
    .together(with)
}

/// What it copies while `COPIES_OF` is Bodies: its bodies' box.
const fn bodies(prompt: cad_words::Msg, with: &'static [&'static str]) -> Input {
    Input::new("bodies", words::BODIES, Picks::BODIES, Count::AtLeast(1))
        .rules(&[Rule::Distinct])
        .prompt(prompt)
        .click(words::ADD_OR_REMOVE_A_BODY)
        .only(OF_BODIES)
        .together(with)
}

/// Mirror: features or bodies copied
/// across a plane or a flat face; a mirror of bodies merges into the
/// bodies it touches unless told.
pub const MIRROR: Tool = Tool {
    id: "feature.mirror",
    version: 1,
    title: words::MIRROR,
    inputs: &[
        features(words::CLICK_THE_FEATURES_TO_MIRROR_A, &["plane"]),
        bodies(words::CLICK_THE_BODIES_TO_MIRROR, &["plane"]),
        Input::new("plane", words::MIRROR_PLANE, Picks::PLANE, Count::One)
            .prompt(words::CLICK_THE_PLANE_TO_MIRROR_ABOUT)
            .click(words::PICK_THE_PLANE_TO_MIRROR_ABOUT)
            .together(&["features", "bodies"]),
        COPIES_ONLY,
    ],
    params: &[],
    options: &[
        COPIES_OF,
        Opt::switch("merge", words::MERGE_RESULT, true)
            .tip(words::MERGES_INTO_THE_SOLIDS_IT_TOUCHES)
            .only(OF_BODIES),
    ],
    sections: &[
        Section::new(
            "pattern.of",
            cad_words::app::EMPTY,
            &[
                Item::Opt("of"),
                Item::Input("features"),
                Item::Input("bodies"),
                Item::Opt("merge"),
            ],
        )
        .icon("boss")
        .reiconed(When::Is("of", &["bodies"]), "solid"),
        Section::new(
            "pattern.plane",
            cad_words::app::EMPTY,
            &[Item::Input("plane")],
        )
        .icon("plane"),
        Section::new(
            "pattern.only",
            cad_words::app::EMPTY,
            &[Item::Input("only")],
        )
        .icon("solid"),
    ],
};

/// Combine's bodies, those it takes from the main body or makes one with
/// it, as its operation says.
const COMBINED: Input = Input::new(
    "bodies",
    words::BODIES_TO_COMBINE,
    Picks::BODIES,
    Count::AtLeast(1),
)
.rules(&[Rule::Distinct])
.click(words::ADD_OR_REMOVE_A_BODY);

/// Combine: bodies made
/// one, the main body less the others, or what they have in common. The
/// main body first, then the bodies it combines with (Main Body and
/// Bodies to Combine).
pub const COMBINE: Tool = Tool {
    id: "feature.combine",
    version: 1,
    title: words::COMBINE,
    inputs: &[
        Input::new("main", words::MAIN_BODY, Picks::BODIES, Count::One)
            .prompt(words::CLICK_THE_MAIN_BODY_A_FACE)
            .click(words::PICK_THE_MAIN_BODY)
            .moves_on(),
        COMBINED
            .prompt(words::CLICK_THE_BODIES_TO_COMBINE_WITH)
            .only(&[When::IsNot("combine", &["subtract"])]),
        Input {
            label: words::BODIES_TO_SUBTRACT,
            ..COMBINED
        }
        .prompt(words::CLICK_THE_BODIES_TO_SUBTRACT_FROM)
        .only(&[When::Is("combine", &["subtract"])]),
    ],
    params: &[],
    options: &[Opt::one_of(
        "combine",
        words::OPERATION,
        &[
            Choice::new("add", words::ADD).tip(words::THE_BODIES_MADE_ONE),
            Choice::new("subtract", words::SUBTRACT).tip(words::THE_MAIN_BODY_LESS_THE_OTHERS),
            Choice::new("common", words::COMMON).tip(words::WHAT_THE_BODIES_HAVE_IN_COMMON),
        ],
    )],
    sections: &[
        Section::new("combine.op", words::OPERATION, &[Item::Opt("combine")]),
        Section::new(
            "combine.main",
            cad_words::app::EMPTY,
            &[Item::Input("main")],
        )
        .icon("solid"),
        Section::new(
            "combine.bodies",
            cad_words::app::EMPTY,
            &[Item::Input("bodies")],
        )
        .icon("solid"),
    ],
};

/// Delete Body (Delete/Keep Body): the bodies it takes out, faint over the part without them, a
/// click on one keeping it. Made at once from bodies selected in the
/// Outliner (X); a tool when nothing is, and when it is edited.
pub const DELETE_BODY: Tool = Tool {
    id: "feature.delete_body",
    version: 1,
    title: words::DELETE_BODY,
    inputs: &[Input::new(
        "bodies",
        words::BODIES_TO_DELETE,
        Picks::BODIES,
        Count::AtLeast(1),
    )
    .rules(&[Rule::Distinct])
    .shows(Shows::Faint)
    .prompt(words::CLICK_THE_BODIES_TO_DELETE_A)
    .click(words::DELETE_OR_KEEP_A_BODY)],
    params: &[],
    options: &[],
    sections: &[Section::new(
        "delete.bodies",
        cad_words::app::EMPTY,
        &[Item::Input("bodies")],
    )
    .icon("delete-body")],
};

/// Mate (the standard mates): two
/// entities of components, or one component whole to lock. What the mate
/// is the tool infers from the two picked (`cad_core::assembly`), as
/// it always has; its panel is the assembly's own (`assembly_panels`): no
/// section of the one panel. Its picks are its box's, by its set; its call
/// (`assembly.mate_create`, `assembly.mate_update`; version 2) says the kind, which way they point (left out: as
/// they point now, or as the mate edited had them), its distance or angle
/// and whether the distance is taken the other way; version 3, whether two origins Coincident line up their axes too;
/// version 4, the limits of a distance or an angle, whose value is then where to put it.
pub const MATE: Tool = Tool {
    id: "assembly.mate",
    version: 4,
    title: words::MATE,
    inputs: &[Input::new(
        "entities",
        words::ENTITIES,
        Picks::ASSEMBLY,
        Count::Range(1..=2),
    )
    .rules(&[Rule::Distinct])
    .prompt(words::CLICK_TWO_FACES_EDGES_VERTICES_PLANES)
    .click(words::ADD_OR_REMOVE_AN_ENTITY)],
    params: &[
        Param::length("distance", words::DISTANCE, 10.0).only(&[When::Is("kind", &["distance"])]),
        Param::angle("angle", words::ANGLE, 90.0).only(&[When::Is("kind", &["angle"])]),
        // the ends of its limits, each left out where that end is open; the
        // value is then where to put it, left out to leave it where it is
        Param::length("distance_least", words::MINIMUM, 0.0)
            .only(&[When::Is("kind", &["distance"]), When::On("limits")]),
        Param::length("distance_most", words::MAXIMUM, 10.0)
            .only(&[When::Is("kind", &["distance"]), When::On("limits")]),
        Param::angle("angle_least", words::MINIMUM, 0.0)
            .only(&[When::Is("kind", &["angle"]), When::On("limits")]),
        Param::angle("angle_most", words::MAXIMUM, 90.0)
            .only(&[When::Is("kind", &["angle"]), When::On("limits")]),
    ],
    options: &[
        Opt::one_of(
            "kind",
            words::MATE,
            &[
                Choice::new("coincident", words::COINCIDENT),
                Choice::new("parallel", words::PARALLEL),
                Choice::new("perpendicular", words::PERPENDICULAR),
                Choice::new("tangent", words::TANGENT),
                Choice::new("concentric", words::CONCENTRIC),
                Choice::new("lock", words::LOCK),
                Choice::new("distance", words::DISTANCE),
                Choice::new("angle", words::ANGLE),
            ],
        ),
        Opt::one_of(
            "align",
            words::ALIGNMENT,
            &[
                Choice::new("aligned", words::ALIGNED).tip(words::BOTH_POINTING_THE_SAME_WAY),
                Choice::new("anti_aligned", words::ANTI_ALIGNED).tip(words::POINTING_OPPOSITE_WAYS),
            ],
        )
        .undecided(words::AS_THEY_POINT_NOW)
        .only(&[When::IsNot("kind", &["lock", "perpendicular"])]),
        Opt::switch("flip", words::FLIP_DIMENSION, false)
            .tip(words::THE_DISTANCE_TAKEN_THE_OTHER_WAY)
            .only(&[When::Is("kind", &["distance", "angle"])]),
        Opt::switch("limits", words::LIMITS, false)
            .tip(words::MOVES_BETWEEN_A_MINIMUM_AND_A)
            .only(&[When::Is("kind", &["distance", "angle"])]),
        // an origin on an origin only: the Mate panel shows it then
        Opt::switch("align_axes", words::ALIGN_AXES, false)
            .tip(words::EACH_PARTS_X_Y_AND_Z)
            .only(&[When::Is("kind", &["coincident"])]),
    ],
    sections: &[],
};

/// Linear Component Pattern: components copied along a direction. Its panel is the
/// assembly's own (`assembly_panels::pattern_panel`), its boxes and their
/// words read from here; its call is `assembly.pattern`. Not in [`ALL`](crate::ALL)
/// until the conformance suite drives an assembly tool.
pub const LINEAR_COMPONENT_PATTERN: Tool = Tool {
    id: "assembly.linear_pattern",
    version: 1,
    title: words::LINEAR_COMPONENT_PATTERN,
    inputs: &[
        Input::new(
            "along",
            words::DIRECTION_1,
            Picks::ASSEMBLY_DIRECTION,
            Count::One,
        )
        .prompt(words::PICK_A_STRAIGHT_EDGE_A_FLAT)
        .click(words::PICK_THE_DIRECTION),
        COMPONENT_SEEDS,
        COMPONENT_SKIP,
        // last, the others' places in the panel being theirs in both
        // patterns
        Input::new(
            "across",
            words::DIRECTION_2,
            Picks::ASSEMBLY_DIRECTION,
            Count::One,
        )
        .prompt(words::PICK_A_STRAIGHT_EDGE_A_FLAT)
        .click(words::PICK_DIRECTION_2)
        .only(&[When::On("second")]),
    ],
    params: &[
        Param::length("spacing", words::SPACING, 50.0),
        Param::count("count", words::INSTANCES, 3.0).range(2.0, 1000.0),
        Param::length("spacing2", words::SPACING, 50.0).only(&[When::On("second")]),
        Param::count("count2", words::INSTANCES, 2.0)
            .range(2.0, 1000.0)
            .only(&[When::On("second")]),
    ],
    options: &[
        COMPONENT_FLIP,
        Opt::switch("second", words::DIRECTION_2, false)
            .tip(words::COPIES_ACROSS_THE_FIRST_DIRECTION_TOO),
        COMPONENT_FLIP_ACROSS,
    ],
    sections: &[],
};

/// Circular Component Pattern: components copied round an axis, the angle between
/// them or, with Equal spacing, over all of them.
pub const CIRCULAR_COMPONENT_PATTERN: Tool = Tool {
    id: "assembly.circular_pattern",
    version: 1,
    title: words::CIRCULAR_COMPONENT_PATTERN,
    inputs: &[
        Input::new("along", words::AXIS, Picks::ASSEMBLY_DIRECTION, Count::One)
            .prompt(words::PICK_AN_AXIS_A_STRAIGHT_EDGE)
            .click(words::PICK_THE_AXIS),
        COMPONENT_SEEDS,
        COMPONENT_SKIP,
    ],
    params: &[
        Param::angle("angle", words::ANGLE, 360.0).range(0.0, 360.0),
        Param::count("count", words::INSTANCES, 4.0).range(2.0, 1000.0),
    ],
    options: &[
        COMPONENT_FLIP,
        Opt::switch("equal", words::EQUAL_SPACING, true)
            .tip(words::THE_INSTANCES_SPREAD_OVER_THE_TOTAL),
    ],
    sections: &[],
};

/// Reference Image: a picture laid on a plane to model over,
/// no feature (the Outliner keeps it, the engine never sees it). Its panel is
/// the app's own (`ref_image_view::panel`), its words read from here; Show Me
/// How leads a user through it by these ids (`cad_tools::OWN_PANEL`).
/// The picture is the user's own file, so its box takes no click in the
/// view: Choose Image… fills it.
pub const REFERENCE_IMAGE: Tool = Tool {
    id: "ref_image.new",
    version: 1,
    title: words::REFERENCE_IMAGE,
    inputs: &[
        Input::new("plane", words::PLANE, Picks::PLANES, Count::One)
            .prompt(words::CLICK_A_PLANE)
            .click(words::PICK_THE_PLANE_THE_IMAGE_LIES),
        Input::new("image", words::IMAGE, Picks::NONE, Count::One)
            .prompt(words::CHOOSE_AN_IMAGE_FILE_PNG_OR)
            .click(words::CHOOSE_IMAGE),
    ],
    params: &[
        Param::length("x1", words::X1, -50.0),
        Param::length("y1", words::Y1, -50.0),
        Param::length("x2", words::X2, 50.0),
        Param::length("y2", words::Y2, 50.0),
        Param::count("opacity", words::OPACITY, 100.0).range(0.0, 100.0),
    ],
    options: &[
        Opt::switch("keep_aspect", words::MAINTAIN_ASPECT_RATIO, true)
            .tip(words::A_CHANGE_TO_X1_OR_X2),
    ],
    sections: &[],
};

/// What a component pattern copies: components whole, never one of its
/// copies.
const COMPONENT_SEEDS: Input = Input::new(
    "seeds",
    words::COMPONENTS_TO_COPY,
    Picks::COMPONENTS,
    Count::AtLeast(1),
)
.rules(&[Rule::Distinct])
.prompt(words::PICK_THE_COMPONENTS_TO_COPY)
.click(words::ADD_OR_REMOVE_A_COMPONENT);

/// The copies a component pattern leaves out, by place.
const COMPONENT_SKIP: Input = Input::new(
    "skip",
    words::INSTANCES_TO_SKIP,
    Picks::COMPONENTS,
    Count::AtLeast(1),
)
.optional()
.prompt(words::CLICK_A_COPY_TO_LEAVE_IT)
.click(words::LEAVE_A_COPY_OUT);

const COMPONENT_FLIP: Opt = Opt::switch("flip", words::REVERSE_DIRECTION, false);
/// Its second direction's.
const COMPONENT_FLIP_ACROSS: Opt =
    Opt::switch("flip2", words::REVERSE_DIRECTION, false).only(&[When::On("second")]);

/// Import: the bodies a file's read makes, each kept or left out. Its own
/// panel shows the read and every body the file holds, ticked or not
/// (`import_panel`): no section of the one panel. A body's face in the view,
/// kept or drawn faint, keeps it or leaves it out, as its tick does; what it
/// keeps shows as it is built.
pub const IMPORT: Tool = Tool {
    id: "feature.import",
    version: 1,
    title: words::IMPORT,
    inputs: &[
        Input::new("bodies", words::BODIES, Picks::BODIES, Count::AtLeast(1))
            .rules(&[Rule::Distinct])
            .optional()
            .shows(Shows::AsBuilt)
            .prompt(words::CLICK_A_BODY_TO_LEAVE_IT)
            .click(words::KEEP_OR_LEAVE_OUT_A_BODY),
    ],
    params: &[],
    // the file and how it is read, its own panel's; Update
    // from File reads it anew, never kept
    options: &[
        Opt::text("file", words::FILE),
        Opt::one_of(
            "make",
            words::MAKE_A_BODY_OF,
            &[
                Choice::new("solid", words::EACH_SOLID).tip(words::A_BODY_OF_EACH_SOLID_AND),
                Choice::new("part", words::EACH_PART).tip(words::A_BODY_OF_EACH_PART_OF),
            ],
        ),
        Opt::switch("hidden", words::HIDDEN_PARTS, true).tip(words::THE_PARTS_THE_FILE_HIDES_ARE),
        Opt::switch("sew", words::SEW_LOOSE_FACES_INTO_SOLIDS, false)
            .tip(words::LOOSE_FACES_WHOSE_EDGES_MEET_ARE),
        Opt::switch("update_from_file", words::UPDATE_FROM_FILE, false)
            .tip(words::READS_THE_FILE_ANEW_IN_PLACE),
        // an algorithmic part's set of arguments, as JSON
        Opt::text("arguments", words::ARGUMENTS),
    ],
    sections: &[],
};

/// What a move's values are under: one way of moving.
const TRANSLATE: &[When] = &[When::Is("how", &["translate"])];

/// Which way a move's or a scale's X, Y and Z go (Orientation): a plane picked's, or the part's. A face moved on its
/// body takes its own flat face as the plane (Normal).
const ORIENTATIONS: &[Choice] = &[
    Choice::new("plane", words::PLANE).tip(words::THE_PLANE_PICKED_ITS_X_Y),
    Choice::new("world", words::WORLD).tip(words::THE_PARTS_X_Y_AND_Z),
];

/// Where a turn stands among the bodies (Pivot), or the origin; a point picked stands in for it.
const PIVOTS: &[Choice] = &[
    Choice::new("bbox", words::BBOX).tip(words::THE_MIDDLE_OF_THE_BOX_ROUND),
    Choice::new("median", words::MEDIAN).tip(words::THE_AVERAGE_OF_EACH_BODYS_MIDDLE),
    Choice::new("active", words::ACTIVE).tip(words::THE_MIDDLE_OF_THE_BODY_PICKED),
    Choice::new("origin", words::ORIGIN).tip(words::THE_PARTS_ORIGIN),
];

/// Whole bodies, or faces and edges of one body moved on it, the faces round
/// them following (face modelling).
const BODIES_WHOLE: &[When] = &[When::Off("move_faces")];
const ON_FACES: &[When] = &[When::On("move_faces")];

/// The switch between them, Move/Copy's and Scale's.
const MOVE_FACES: Opt =
    Opt::switch("move_faces", words::FACES, false).tip(words::FACES_AND_EDGES_OF_ONE_BODY);

/// Rotate about a line given by two points, as Freestyle Rotate's clicks
/// set it.
const ON_LINE: &[When] = &[When::Is("how", &["rotate"]), When::Is("about", &["line"])];

/// Move/Copy Bodies (Move/Copy Body): the bodies, how they move, one way at a time,
/// a box for each reference that way goes by (Along's direction, Point
/// to point's two points, Rotate's axis or the point it turns through), and its copies. Its values are moved and turned by
/// the shared transform gizmo. It builds nothing while it runs: the app
/// draws the bodies moved, the engine builds on OK. An
/// older part's move turned after it translated: that turn is kept, its
/// axis and angle, until it is dropped.
pub const MOVE_BODIES: Tool = Tool {
    id: "feature.move_bodies",
    version: 1,
    title: words::MOVE_COPY_BODIES,
    inputs: &[
        Input::new(
            "bodies",
            words::BODIES_TO_MOVE,
            Picks::BODIES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::Distinct])
        .prompt(words::CLICK_THE_BODIES_TO_MOVE_A)
        .click(words::ADD_OR_REMOVE_A_BODY)
        .moves_on()
        .together(&["along", "axis", "centre", "from", "to", "frame"])
        .only(BODIES_WHOLE),
        Input::new(
            "faces",
            words::FACES_TO_MOVE,
            Picks::FACES_EDGES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::Distinct])
        .prompt(words::CLICK_THE_FACES_AND_EDGES_TO)
        .click(words::ADD_OR_REMOVE_A_FACE_OR)
        .moves_on()
        .together(&["along", "axis", "centre", "from", "to", "frame"])
        .only(ON_FACES),
        Input::new("along", words::ALONG, Picks::DIRECTION, Count::One)
            .prompt(words::CLICK_WHAT_IT_MOVES_ALONG_AN)
            .click(words::PICK_THE_DIRECTION)
            .together(&["bodies", "faces"])
            .only(&[When::Is("how", &["along"])]),
        Input::new("from", words::FROM, Picks::POINT, Count::One)
            .prompt(words::CLICK_THE_POINT_IT_MOVES_FROM)
            .click(words::PICK_THE_POINT_IT_MOVES_FROM)
            .moves_on()
            .together(&["bodies", "faces"])
            .only(&[When::Is("how", &["point_to_point"])]),
        Input::new("to", words::TO, Picks::POINT, Count::One)
            .prompt(words::CLICK_THE_POINT_IT_MOVES_TO)
            .click(words::PICK_THE_POINT_IT_MOVES_TO)
            .together(&["bodies", "faces"])
            .only(&[When::Is("how", &["point_to_point"])]),
        Input::new("axis", words::AXIS, Picks::AXIS, Count::One)
            .prompt(words::CLICK_THE_AXIS_TO_TURN_ABOUT_2)
            .click(words::PICK_THE_AXIS)
            .together(&["bodies", "faces"])
            .only(&[When::Is("how", &["rotate"]), When::Is("about", &["axis"])]),
        Input::new("frame", words::PLANE, Picks::PLANE, Count::One)
            .optional()
            .none(words::THE_TOP_PLANE)
            .prompt(words::CLICK_THE_PLANE_WHOSE_X_Y)
            .click(words::PICK_THE_PLANE)
            .together(&["bodies", "faces"])
            .only(&[
                When::Is("how", &["translate", "rotate"]),
                When::Is("orientation", &["plane"]),
            ]),
        Input::new("centre", words::THROUGH, Picks::POINT, Count::One)
            .optional()
            .none(words::THE_PIVOT)
            .prompt(words::CLICK_THE_POINT_IT_TURNS_THROUGH)
            .click(words::PICK_THE_POINT_IT_TURNS_THROUGH)
            .together(&["bodies", "faces"])
            .only(&[
                When::Is("how", &["rotate"]),
                When::IsNot("about", &["axis", "line"]),
            ]),
        Input::new("turn_axis", words::ABOUT, Picks::AXIS, Count::One)
            .prompt(words::CLICK_THE_AXIS_IT_TURNS_ABOUT)
            .click(words::PICK_THE_AXIS_IT_TURNS_ABOUT)
            .only(&[When::Is("how", &["translate"]), When::On("turn_after")]),
    ],
    params: &[
        // typed straight away into the way's first, drawn with the others
        // (no value at the panel's top): ΔX, the distance, the angle
        Param::length("dx", words::X, 0.0)
            .handle(Handle::Transform)
            .only(TRANSLATE),
        Param::length("dy", words::Y, 0.0)
            .handle(Handle::Transform)
            .only(TRANSLATE),
        Param::length("dz", words::Z, 0.0)
            .handle(Handle::Transform)
            .only(TRANSLATE),
        Param::length("distance", words::DISTANCE, 0.0)
            .handle(Handle::Transform)
            .only(&[When::Is("how", &["along"])]),
        Param::angle("angle", words::ANGLE, 0.0)
            .handle(Handle::Transform)
            .only(&[When::Is("how", &["rotate"])]),
        Param::angle("turn", words::THEN_TURNS, 0.0)
            .only(&[When::Is("how", &["translate"]), When::On("turn_after")]),
        // the line it turns about, from its first point to its second
        Param::length("from_x", words::FROM_X, 0.0).only(ON_LINE),
        Param::length("from_y", words::FROM_Y, 0.0).only(ON_LINE),
        Param::length("from_z", words::FROM_Z, 0.0).only(ON_LINE),
        Param::length("to_x", words::TO_X, 0.0).only(ON_LINE),
        Param::length("to_y", words::TO_Y, 0.0).only(ON_LINE),
        Param::length("to_z", words::TO_Z, 1.0).only(ON_LINE),
        Param::count("count", words::COPIES, 1.0)
            .range(1.0, 1000.0)
            .only(&[When::On("copy")]),
    ],
    options: &[
        Opt::one_of(
            "how",
            words::MOVE,
            &[
                Choice::new("translate", words::TRANSLATE).tip(words::BY_X_Y_AND_Z),
                Choice::new("along", words::ALONG).tip(words::A_DISTANCE_ALONG_AN_EDGE_AN),
                Choice::new("point_to_point", words::POINTS)
                    .tip(words::POINT_TO_POINT_FROM_ONE_POINT),
                Choice::new("rotate", words::ROTATE).tip(words::AN_ANGLE_ABOUT_X_Y_OR),
            ],
        ),
        Opt::one_of(
            "about",
            words::ABOUT,
            &[
                Choice::new("x", words::X_2).tip(words::ABOUT_THE_X_DIRECTION),
                Choice::new("y", words::Y_2).tip(words::ABOUT_THE_Y_DIRECTION),
                Choice::new("z", words::Z_2).tip(words::ABOUT_THE_Z_DIRECTION),
                Choice::new("axis", words::AXIS).tip(words::ABOUT_AN_EDGE_A_LINE_OR),
                Choice::new("line", words::LINE).tip(words::ABOUT_THE_LINE_THROUGH_TWO_POINTS),
            ],
        )
        .starts("z")
        .only(&[When::Is("how", &["rotate"])]),
        // Orientation and Pivot: which way
        // ΔX, ΔY, ΔZ and X, Y, Z go, and where it turns
        Opt::one_of("orientation", words::ORIENTATION, ORIENTATIONS)
            .starts("world")
            .only(&[When::Is("how", &["translate", "rotate"])]),
        Opt::one_of("pivot", words::PIVOT, PIVOTS)
            .starts("bbox")
            .only(&[
                When::Is("how", &["rotate"]),
                When::IsNot("about", &["axis", "line"]),
            ]),
        // shown only while on (its section's), as no condition holds on
        // an option that exists under itself
        Opt::switch("turn_after", words::THEN_TURNS, false)
            .tip(words::AN_OLDER_PARTS_MOVE_TURNED_AFTER)
            .only(TRANSLATE),
        Opt::switch("copy", words::COPY, false)
            .tip(words::COPIES_EACH_MOVED_AGAIN_FROM_THE)
            .only(BODIES_WHOLE),
        MOVE_FACES,
    ],
    sections: &[
        // whole bodies, or faces and edges of one: the one box, as the
        // switch says (an item is in one section, `conformance::sections`)
        Section::new(
            "move.bodies",
            cad_words::app::EMPTY,
            &[
                Item::Opt("move_faces"),
                Item::Input("bodies"),
                Item::Input("faces"),
            ],
        )
        .icon("solid")
        .reiconed(When::On("move_faces"), "face"),
        Section::new(
            "move.how",
            words::MOVE,
            &[
                Item::Opt("how"),
                Item::Param("dx"),
                Item::Param("dy"),
                Item::Param("dz"),
                Item::Opt("about"),
            ],
        ),
        // which way ΔX, ΔY, ΔZ and X, Y, Z go
        Section::new(
            "move.orientation",
            words::ORIENTATION,
            &[Item::Opt("orientation"), Item::Input("frame")],
        )
        .only(&[When::Is("how", &["translate", "rotate"])]),
        // Along's direction, then how far along it
        Section::new(
            "move.along",
            cad_words::app::EMPTY,
            &[Item::Input("along"), Item::Param("distance")],
        )
        .icon("line"),
        // Point to point's two points
        Section::new("move.from", cad_words::app::EMPTY, &[Item::Input("from")])
            .icon("select-points"),
        Section::new("move.to", cad_words::app::EMPTY, &[Item::Input("to")]).icon("select-points"),
        // Rotate's axis, or the point it turns through, then its angle
        Section::new(
            "move.rotate",
            cad_words::app::EMPTY,
            &[
                Item::Input("axis"),
                Item::Opt("pivot"),
                Item::Input("centre"),
                Item::Param("angle"),
            ],
        )
        .icon("axis")
        .reiconed(When::IsNot("about", &["axis"]), "select-points"),
        // the line's two points (Freestyle Rotate's)
        Section::new(
            "move.line",
            words::LINE,
            &[
                Item::Param("from_x"),
                Item::Param("from_y"),
                Item::Param("from_z"),
                Item::Param("to_x"),
                Item::Param("to_y"),
                Item::Param("to_z"),
            ],
        )
        .only(ON_LINE),
        Section::new(
            "move.then",
            words::THEN_TURNS,
            &[
                Item::Opt("turn_after"),
                Item::Input("turn_axis"),
                Item::Param("turn"),
            ],
        )
        .only(&[When::On("turn_after")]),
        Section::new(
            "move.copy",
            words::COPY,
            &[Item::Opt("copy"), Item::Param("count")],
        )
        .only(BODIES_WHOLE),
    ],
};

/// Scale's factors alike every way, or X, Y and Z apart.
const UNIFORM: &[When] = &[When::On("uniform")];
/// About a line's first point, X along it (Freestyle Scale's).
const SCALE_LINE: &[When] = &[When::Is("scale_about", &["line"])];
const BY_AXIS: &[When] = &[When::Off("uniform")];

/// Scale:
/// bodies, solid or surface, scaled about their centres of volume, the
/// origin or a point picked, by one factor every way or X, Y and Z apart.
pub const SCALE: Tool = Tool {
    id: "feature.scale",
    version: 1,
    title: words::SCALE,
    inputs: &[
        Input::new(
            "bodies",
            words::BODIES_TO_SCALE,
            Picks::BODIES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::Distinct])
        .prompt(words::CLICK_THE_BODIES_TO_SCALE_A)
        .click(words::ADD_OR_REMOVE_A_BODY)
        .moves_on()
        .together(&["point", "frame"])
        .only(BODIES_WHOLE),
        Input::new(
            "faces",
            words::FACES_TO_SCALE,
            Picks::FACES_EDGES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::Distinct])
        .prompt(words::CLICK_THE_FACES_AND_EDGES_TO_2)
        .click(words::ADD_OR_REMOVE_A_FACE_OR)
        .moves_on()
        .together(&["point", "frame"])
        .only(ON_FACES),
        Input::new("point", words::ABOUT, Picks::POINT, Count::One)
            .prompt(words::CLICK_THE_POINT_IT_SCALES_ABOUT)
            .click(words::PICK_THE_POINT_IT_SCALES_ABOUT)
            .together(&["bodies", "faces"])
            .only(&[When::Is("scale_about", &["point"])]),
        Input::new("frame", words::PLANE, Picks::PLANE, Count::One)
            .optional()
            .none(words::THE_TOP_PLANE)
            .prompt(words::CLICK_THE_PLANE_WHOSE_X_Y_2)
            .click(words::PICK_THE_PLANE)
            .together(&["bodies", "faces"])
            .only(&[When::Off("uniform"), When::Is("orientation", &["plane"])]),
    ],
    // the scale circle at the pivot drags them, and X, Y, Z, Shift and
    // one, and S drive them with the pointer
    params: &[
        Param::factor("factor", words::SCALE, 2.0)
            .main()
            .range(0.001, 1000.0)
            .handle(Handle::Transform)
            .only(UNIFORM),
        Param::factor("x", words::X_2, 1.0)
            .main()
            .range(0.001, 1000.0)
            .handle(Handle::Transform)
            .only(BY_AXIS),
        Param::factor("y", words::Y_2, 1.0)
            .range(0.001, 1000.0)
            .handle(Handle::Transform)
            .only(BY_AXIS),
        Param::factor("z", words::Z_2, 1.0)
            .range(0.001, 1000.0)
            .handle(Handle::Transform)
            .only(BY_AXIS),
        Param::length("from_x", words::FROM_X, 0.0).only(SCALE_LINE),
        Param::length("from_y", words::FROM_Y, 0.0).only(SCALE_LINE),
        Param::length("from_z", words::FROM_Z, 0.0).only(SCALE_LINE),
        Param::length("to_x", words::TO_X, 1.0).only(SCALE_LINE),
        Param::length("to_y", words::TO_Y, 0.0).only(SCALE_LINE),
        Param::length("to_z", words::TO_Z, 0.0).only(SCALE_LINE),
    ],
    options: &[
        Opt::one_of(
            "scale_about",
            words::SCALE_ABOUT,
            &[
                // The pivots first
                Choice::new("bbox", words::BBOX).tip(words::THE_MIDDLE_OF_THE_BOX_ROUND),
                Choice::new("median", words::MEDIAN).tip(words::THE_AVERAGE_OF_EACH_BODYS_MIDDLE),
                Choice::new("active", words::ACTIVE).tip(words::THE_MIDDLE_OF_THE_BODY_PICKED),
                Choice::new("centroid", words::CENTROID).tip(words::EACH_BODY_ABOUT_ITS_CENTRE_OF),
                Choice::new("origin", words::ORIGIN).tip(words::EVERY_BODY_ABOUT_THE_PARTS_ORIGIN),
                Choice::new("point", words::POINT).tip(words::EVERY_BODY_ABOUT_A_VERTEX_OR),
                Choice::new("line", words::LINE).tip(words::ABOUT_THE_FIRST_OF_TWO_POINTS),
            ],
        )
        .starts("bbox"),
        Opt::switch("uniform", words::UNIFORM, true).tip(words::ONE_FACTOR_EVERY_WAY_OFF_A),
        Opt::one_of("orientation", words::ORIENTATION, ORIENTATIONS)
            .starts("world")
            .only(BY_AXIS),
        MOVE_FACES,
    ],
    sections: &[
        Section::new(
            "scale.bodies",
            cad_words::app::EMPTY,
            &[
                Item::Opt("move_faces"),
                Item::Input("bodies"),
                Item::Input("faces"),
            ],
        )
        .icon("solid")
        .reiconed(When::On("move_faces"), "face"),
        Section::new(
            "scale.about",
            words::SCALE_ABOUT,
            &[Item::Opt("scale_about"), Item::Input("point")],
        ),
        Section::new(
            "scale.factors",
            words::SCALE,
            &[
                Item::Opt("uniform"),
                Item::Param("factor"),
                Item::Param("x"),
                Item::Param("y"),
                Item::Param("z"),
            ],
        ),
        // the line it scales along (Freestyle Scale's)
        Section::new(
            "scale.line",
            words::LINE,
            &[
                Item::Param("from_x"),
                Item::Param("from_y"),
                Item::Param("from_z"),
                Item::Param("to_x"),
                Item::Param("to_y"),
                Item::Param("to_z"),
            ],
        )
        .only(SCALE_LINE),
        // which way X, Y and Z go
        Section::new(
            "scale.orientation",
            words::ORIENTATION,
            &[Item::Opt("orientation"), Item::Input("frame")],
        )
        .only(BY_AXIS),
    ],
};

/// The copies a pattern leaves out (Instances to Skip): each by its dot in the view while this box takes the
/// clicks, the original never one.
const SKIPPED: Input = Input::new(
    "skip",
    words::INSTANCES_TO_SKIP,
    Picks::INSTANCES,
    Count::AtLeast(1),
)
.optional()
.prompt(words::CLICK_THE_DOTS_ON_THE_COPIES)
.click(words::LEAVE_A_COPY_OUT_OR_TAKE);

/// The bodies a pattern's or a mirror's copies change (its feature scope): none, every body they meet. A copy of a cut cuts them
/// and one of a boss merges into them, which the features picked decide, so
/// it names neither.
const COPIES_ONLY: Input = Input::new(
    "only",
    words::BODIES_TO_CHANGE,
    Picks::BODIES,
    Count::AtLeast(1),
)
.rules(&[Rule::Distinct])
.optional()
.after()
.shared()
.none(words::EVERY_BODY_THE_COPIES_MEET)
.prompt(words::CLICK_THE_BODIES_THE_COPIES_CHANGE)
.click(words::ADD_OR_REMOVE_A_BODY_THE)
.shows(Shows::AsBuilt)
.only(OF_FEATURES);

/// Reverse, for a pattern's way along or round.
const REVERSE: Action = Action {
    command: "feature.option_reverse",
    label: words::REVERSE,
    tip: words::THE_OTHER_WAY_ALONG_IT_OR,
};

/// Linear Pattern: features or bodies
/// copied along a direction, and across a second one, the spacing
/// dragged by the shared arrows, copies left out by their dots.
pub const LINEAR_PATTERN: Tool = Tool {
    id: "feature.linear_pattern",
    version: 1,
    title: words::LINEAR_PATTERN,
    inputs: &[
        features(
            words::CLICK_THE_FEATURES_TO_COPY_A,
            &["direction", "direction2"],
        ),
        bodies(
            words::CLICK_THE_BODIES_TO_COPY,
            &["direction", "direction2"],
        ),
        Input::new(
            "direction",
            words::DIRECTION_1,
            Picks::DIRECTION,
            Count::One,
        )
        .prompt(words::CLICK_AN_EDGE_OR_A_LINE)
        .click(words::PICK_THE_DIRECTION)
        .together(&["features", "bodies"]),
        Input::new(
            "direction2",
            words::DIRECTION_2,
            Picks::DIRECTION,
            Count::One,
        )
        .prompt(words::CLICK_AN_EDGE_OR_A_LINE_2)
        .click(words::PICK_DIRECTION_2)
        .together(&["features", "bodies"])
        .only(&[When::On("second")]),
        COPIES_ONLY,
        SKIPPED,
    ],
    params: &[
        // its sign the way it goes (Reverse, or a minus typed)
        Param::length("spacing", words::SPACING, 10.0)
            .main()
            .handle(Handle::Arrow)
            .at(Place::Preview),
        Param::count("count", words::INSTANCES, 3.0).range(1.0, 1000.0),
        Param::length("spacing2", words::SPACING, 10.0)
            .handle(Handle::Arrow)
            .at(Place::Preview)
            .only(&[When::On("second")]),
        Param::count("count2", words::INSTANCES, 2.0)
            .range(1.0, 1000.0)
            .only(&[When::On("second")]),
    ],
    options: &[
        COPIES_OF,
        Opt::switch("second", words::DIRECTION_2, false)
            .tip(words::COPIES_ACROSS_THE_FIRST_DIRECTION_TOO)
            .key("feature.option_two_directions"),
    ],
    sections: &[
        Section::new(
            "pattern.of",
            cad_words::app::EMPTY,
            &[
                Item::Opt("of"),
                Item::Input("features"),
                Item::Input("bodies"),
            ],
        )
        .icon("boss")
        .reiconed(When::Is("of", &["bodies"]), "solid"),
        Section::new(
            "pattern.first",
            words::DIRECTION_1,
            &[
                Item::Input("direction"),
                Item::Param("count"),
                Item::Action(REVERSE),
            ],
        )
        .icon("line"),
        Section::new(
            "pattern.second",
            words::DIRECTION_2,
            &[
                Item::Opt("second"),
                Item::Input("direction2"),
                Item::Param("spacing2"),
                Item::Param("count2"),
            ],
        )
        .icon("line"),
        Section::new(
            "pattern.only",
            cad_words::app::EMPTY,
            &[Item::Input("only")],
        )
        .icon("solid"),
        Section::new(
            "pattern.skip",
            cad_words::app::EMPTY,
            &[Item::Input("skip")],
        )
        .icon("hide"),
    ],
};

/// Circular Pattern: features or
/// bodies copied round an axis (any line `axis_of` reads), the angle
/// shared out or between neighbours, its count dragged by the dot on
/// the copy it moves and its angle by the shared arc, copies left out by
/// their dots.
pub const CIRCULAR_PATTERN: Tool = Tool {
    id: "feature.circular_pattern",
    version: 1,
    title: words::CIRCULAR_PATTERN,
    inputs: &[
        features(words::CLICK_THE_FEATURES_TO_COPY_A, &["axis"]),
        bodies(words::CLICK_THE_BODIES_TO_COPY, &["axis"]),
        Input::new("axis", words::AXIS, Picks::AXIS, Count::One)
            .prompt(words::CLICK_THE_AXIS_AN_EDGE_A)
            .click(words::PICK_THE_AXIS)
            .together(&["features", "bodies"]),
        COPIES_ONLY,
        SKIPPED,
    ],
    params: &[
        Param::count("count", words::INSTANCES, 4.0)
            .range(2.0, 1000.0)
            .main()
            .handle(Handle::Count)
            .at(Place::Preview),
        Param::angle("angle", words::ANGLE, 360.0)
            .range(0.0, 360.0)
            .handle(Handle::Angle)
            .at(Place::Preview),
    ],
    options: &[
        COPIES_OF,
        Opt::switch("equal", words::EQUAL_SPACING, true)
            .tip(words::THE_ANGLE_SHARED_OUT_AMONG_THEM),
    ],
    sections: &[
        Section::new(
            "pattern.of",
            cad_words::app::EMPTY,
            &[
                Item::Opt("of"),
                Item::Input("features"),
                Item::Input("bodies"),
            ],
        )
        .icon("boss")
        .reiconed(When::Is("of", &["bodies"]), "solid"),
        Section::new(
            "pattern.axis",
            cad_words::app::EMPTY,
            &[
                Item::Input("axis"),
                Item::Param("angle"),
                Item::Opt("equal"),
                Item::Action(REVERSE),
            ],
        )
        .icon("axis"),
        Section::new(
            "pattern.only",
            cad_words::app::EMPTY,
            &[Item::Input("only")],
        )
        .icon("solid"),
        Section::new(
            "pattern.skip",
            cad_words::app::EMPTY,
            &[Item::Input("skip")],
        )
        .icon("hide"),
    ],
};

/// The ISO metric sizes a hole is made for, smallest first.
const HOLE_SIZES: &[Choice] = &[
    Choice::new("M2", words::M2),
    Choice::new("M2.5", words::M2_5),
    Choice::new("M3", words::M3),
    Choice::new("M4", words::M4),
    Choice::new("M5", words::M5),
    Choice::new("M6", words::M6),
    Choice::new("M8", words::M8),
    Choice::new("M10", words::M10),
    Choice::new("M12", words::M12),
    Choice::new("M16", words::M16),
    Choice::new("M20", words::M20),
    Choice::new("M24", words::M24),
];

/// Hole Wizard: ISO holes for metric
/// screws at places clicked on one flat face, or at a sketch's points;
/// through all, or as deep as its depth, dragged by the shared arrow.
pub const HOLE: Tool = Tool {
    id: "feature.hole",
    version: 1,
    title: words::HOLE_WIZARD,
    inputs: &[
        Input::new(
            "positions",
            words::POSITIONS,
            Picks::PLACES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::Coplanar])
        .prompt(words::CLICK_A_FLAT_FACE_WHERE_A)
        .more(words::CLICK_THE_FACE_AGAIN_FOR_ANOTHER)
        .click(words::ADD_OR_REMOVE_A_HOLE),
        // every body its bores take from, or those it names
        cuts_only(&[]),
    ],
    params: &[
        // into the material from the first place, until the engine
        // places it; typed, it is blind (through all, its arrow is gone
        // and its field says so)
        Param::length("depth", words::DEPTH, 10.0)
            .main()
            .handle(Handle::Arrow)
            .at(Place::Pick("positions")),
    ],
    options: &[
        Opt::one_of(
            "hole",
            words::TYPE,
            &[
                Choice::new("simple", words::HOLE).tip(words::A_CLEARANCE_HOLE_FOR_THE_SCREW),
                Choice::new("counterbore", words::CBORE)
                    .tip(words::COUNTERBORE_FOR_A_SOCKET_HEAD_CAP),
                Choice::new("countersink", words::CSINK)
                    .tip(words::COUNTERSINK_FOR_A_FLAT_HEAD_SCREW),
                Choice::new("tapped", words::TAPPED).tip(words::DRILLED_AT_THE_TAP_SIZE_AND),
            ],
        ),
        Opt::one_of("size", words::SIZE, HOLE_SIZES)
            .starts("M6")
            .steps("feature.option_smaller", "feature.option_larger"),
        Opt::switch("custom", words::CUSTOM_SIZE, false)
            .tip(words::ANY_DIAMETER_NOT_AN_ISO_SIZE)
            .not_built(),
        Opt::one_of(
            "fit",
            words::FIT,
            &[
                Choice::new("close", words::CLOSE).tip(words::A_CLOSE_FIT_ISO_273_FINE),
                Choice::new("normal", words::NORMAL).tip(words::A_NORMAL_FIT_ISO_273_MEDIUM),
                Choice::new("loose", words::LOOSE).tip(words::A_LOOSE_FIT_ISO_273_COARSE),
            ],
        )
        .starts("normal")
        .only(&[When::IsNot("hole", &["tapped"])]),
        Opt::one_of(
            "end",
            words::END,
            &[
                Choice::new("blind", words::BLIND).tip(words::AS_DEEP_AS_ITS_DEPTH),
                Choice::new("through_all", words::THROUGH_ALL)
                    .key("feature.option_through_all")
                    .tip(words::THROUGH_THE_WHOLE_BODY),
            ],
        )
        .starts("through_all"),
    ],
    sections: &[
        Section::new(
            "hole.positions",
            cad_words::app::EMPTY,
            &[Item::Input("positions")],
        )
        .icon("select-points"),
        Section::new(
            "hole.spec",
            words::HOLE_ISO,
            &[
                Item::Opt("hole"),
                Item::Opt("size"),
                Item::Opt("custom"),
                Item::Opt("fit"),
            ],
        ),
        Section::new("hole.end", words::END, &[Item::Opt("end")]),
        Section::new("hole.only", cad_words::app::EMPTY, &[Item::Input("only")]).icon("solid"),
    ],
};

/// The fillet's and the chamfer's edges: one input, its prompt the
/// type's, its picks kept when the type changes (a drag the other way, or
/// a minus typed). Picked on the part as built through the feature it
/// builds on, shown over its preview.
const EDGES: Input = Input::new("edges", words::EDGES, Picks::FACE_EDGES, Count::AtLeast(1))
    .click(words::ADD_OR_REMOVE_AN_EDGE_OR);

/// Fillet, or chamfer: the size's sign is which (`tool_bind`).
const FILLETS: &[When] = &[When::Is("type", &["fillet"])];
const CHAMFERS: &[When] = &[When::Is("type", &["chamfer"])];

/// Fillet: edges rounded,
/// or bevelled as a chamfer, the type flipping with the way its dot is
/// dragged (out rounds, in through the edge bevels) or a minus typed.
pub const FILLET: Tool = Tool {
    id: "feature.fillet",
    version: 1,
    title: words::FILLET,
    inputs: &[
        EDGES
            .prompt(words::CLICK_THE_EDGES_TO_ROUND_OR)
            .only(FILLETS),
        EDGES
            .prompt(words::CLICK_THE_EDGES_TO_CHAMFER_OR)
            .only(CHAMFERS),
    ],
    params: &[
        // a radius out from the first edge; dragged in through it, a
        // chamfer's size
        Param::length("radius", words::RADIUS, 2.0)
            .main()
            .handle(Handle::Radius)
            .at(Place::Pick("edges"))
            .only(FILLETS),
        Param::length("size", words::SIZE, 2.0)
            .main()
            .handle(Handle::Radius)
            .at(Place::Pick("edges"))
            .only(CHAMFERS),
        // a chamfer's other types, which the engine builds
        // and its call carries
        Param::length("second", words::DISTANCE_2, 2.0).only(&[
            When::Is("type", &["chamfer"]),
            When::Is("chamfer_type", &["two_distances"]),
        ]),
        Param::angle("angle", words::ANGLE, 45.0)
            .range(0.0, 90.0)
            .only(&[
                When::Is("type", &["chamfer"]),
                When::Is("chamfer_type", &["angle"]),
            ]),
    ],
    options: &[
        // Fillet Type, what is to come greyed
        Opt::one_of(
            "type",
            words::TYPE,
            &[
                Choice::new("fillet", words::FILLET).tip(words::ROUNDS_THE_EDGES_DRAG_OUT_OR),
                Choice::new("chamfer", words::CHAMFER).tip(words::BEVELS_THE_EDGES_DRAG_IN_OR),
                Choice::new("face_fillet", words::FACE_FILLET)
                    .tip(words::FACE_FILLET_ROUNDS_BETWEEN_TWO_SETS)
                    .not_built(),
            ],
        ),
        Opt::one_of(
            "chamfer_type",
            words::CHAMFER_TYPE,
            &[
                Choice::new("equal", words::EQUAL).tip(words::THE_SAME_DISTANCE_ALONG_BOTH_FACES),
                Choice::new("two_distances", words::TWO_DISTANCES)
                    .tip(words::DISTANCE_DISTANCE_A_DISTANCE_ALONG_EACH)
                    .not_built(),
                Choice::new("angle", words::ANGLE)
                    .tip(words::ANGLE_DISTANCE_A_DISTANCE_ALONG_ONE)
                    .not_built(),
            ],
        )
        .only(CHAMFERS),
        Opt::switch("multiple_radii", words::MULTIPLE_RADII, false)
            .tip(words::A_RADIUS_FOR_EACH_EDGE)
            .not_built()
            .only(FILLETS),
    ],
    sections: &[
        Section::new(
            "fillet.type",
            words::TYPE,
            &[
                Item::Opt("type"),
                Item::Opt("chamfer_type"),
                Item::Param("second"),
                Item::Param("angle"),
            ],
        ),
        Section::new(
            "fillet.edges",
            cad_words::app::EMPTY,
            &[Item::Input("edges"), Item::Opt("multiple_radii")],
        )
        .icon("edges"),
    ],
};

/// The bodies a Cut cuts, or that cut each other: one input, its count
/// and words the mode's.
const BODIES: Input = Input::new(
    "bodies",
    words::BODIES_TO_CUT,
    Picks::BODIES,
    Count::AtLeast(1),
)
.rules(&[Rule::Distinct])
.click(words::ADD_OR_REMOVE_A_BODY)
.shows(Shows::AsBuilt);

/// Cut (`feature_cut`): bodies cut into pieces, by one tool or by each
/// other, the pieces clicked deleted. A sketch or a plane always goes to
/// the tool, a body's row to the bodies but where the tool's box is
/// ringed, a face to the box ringed. What it took is said by what it is
/// to the Cut (`tool_bind::taken`): a body by its lasting id, a piece
/// clicked among the bodies as the body it was cut from, a piece by the
/// point clicked on it.
pub const CUT: Tool = Tool {
    id: "feature.cut_bodies",
    // 2: its tool takes one curve, swept along the view
    version: 2,
    title: words::CUT,
    inputs: &[
        Input::new("tool", words::TOOL, Picks::CUTTER, Count::One)
            .prompt(words::CLICK_WHAT_CUTS_A_SKETCH_A)
            .click(words::PICK_WHAT_CUTS)
            .only(&[When::Is("mode", &["standard"])])
            .together(&["bodies", "pieces"]),
        BODIES
            .prompt(words::CLICK_THE_BODIES_TO_CUT_A)
            .only(&[When::Is("mode", &["standard"])])
            .together(&["tool", "pieces"]),
        Input {
            label: words::BODIES_THAT_CUT_EACH_OTHER,
            count: Count::AtLeast(2),
            ..BODIES
        }
        .prompt(words::CLICK_THE_BODIES_THAT_CUT_EACH)
        .only(&[When::Is("mode", &["mutual"])])
        .together(&["pieces"]),
        // a piece, by where it was clicked: the point deletes it, found
        // again on every rebuild; a faint one clicked comes back
        Input::new(
            "pieces",
            words::PIECES_TO_DELETE,
            Picks::FACES,
            Count::AtLeast(1),
        )
        .optional()
        .prompt(words::CLICK_THE_PIECES_TO_DELETE_THE)
        .none(words::EVERY_PIECE_IS_KEPT_EACH_A)
        .click(words::DELETE_A_PIECE_OR_BRING_IT)
        .together(&["bodies", "tool"]),
    ],
    params: &[],
    options: &[Opt::one_of(
        "mode",
        words::MODE,
        &[
            Choice::new("standard", words::STANDARD).tip(words::ONE_TOOL_CUTS_THE_BODIES),
            Choice::new("mutual", words::MUTUAL).tip(words::THE_BODIES_CUT_EACH_OTHER),
        ],
    )],
    sections: &[
        Section::new("cut.mode", words::MODE, &[Item::Opt("mode")]),
        Section::new("cut.tool", cad_words::app::EMPTY, &[Item::Input("tool")]).icon("surface"),
        Section::new(
            "cut.bodies",
            cad_words::app::EMPTY,
            &[Item::Input("bodies")],
        )
        .icon("solid"),
        Section::new(
            "cut.pieces",
            cad_words::app::EMPTY,
            &[Item::Input("pieces")],
        )
        .icon("delete-body"),
    ],
};

/// Solid, Thin or Surface: what every tool that makes either makes
/// (Extrude, Revolve, Sweep, Loft), U its key; a menu under the panel's
/// title.
const RESULT: Opt = Opt::one_of(
    "result",
    words::RESULT,
    &[
        Choice::new("solid", words::SOLID).tip(words::A_SOLID_ITS_REGIONS_FILLED),
        Choice::new("thin", words::THIN).tip(words::A_THIN_WALL_ALONG_THE_PROFILES),
        Choice::new("surface", words::SURFACE)
            .key("feature.option_surface")
            .tip(words::A_SURFACE_BODY_THE_PROFILES_CURVES),
    ],
);

/// A thin wall's side, while Thin is chosen.
const THIN_SIDE: Opt = Opt::one_of(
    "thin_side",
    words::WALL,
    &[
        Choice::new("outside", words::OUTSIDE).tip(words::THE_WALL_OUTSIDE_THE_PROFILE),
        Choice::new("inside", words::INSIDE).tip(words::THE_WALL_INSIDE_THE_PROFILE),
        Choice::new("mid_plane", words::MID_PLANE).tip(words::HALF_THE_WALL_EACH_SIDE),
    ],
)
.only(&[When::Is("result", &["thin"])]);

/// A thin wall's thickness.
const THICKNESS: Param =
    Param::length("thickness", words::THICKNESS, 1.0).only(&[When::Is("result", &["thin"])]);

/// Add or Cut (Q / W); a solid's only. An extrude's the build decides by
/// the way it is dragged until one is chosen; a loft adds unless told.
const ADD_CUT: &[Choice] = &[
    Choice::new("add", words::ADD)
        .key("feature.option_add")
        .tip(words::ADD),
    Choice::new("cut", words::CUT)
        .key("feature.option_cut")
        .tip(words::CUT),
];
const OPERATION: Opt =
    Opt::one_of("operation", words::OPERATION, ADD_CUT).only(&[When::Is("result", SOLID)]);

/// Merge result, while it adds a solid.
const MERGE: Opt = Opt::switch("merge", words::MERGE_RESULT, true)
    .tip(words::MERGES_INTO_THE_SOLIDS_IT_TOUCHES)
    .only(&[
        When::Is("result", SOLID),
        When::IsNot("operation", &["cut"]),
    ]);

/// The bodies a tool that cuts or merges reaches (a feature scope): none, every one it meets. Picked once it runs: a
/// selection made first is what it makes its shape from. Declared under each
/// thing it does to them, one input, its picks kept across the change; none
/// where it makes a body of its own (a surface, Merge result off).
const fn cuts_only(when: &'static [When]) -> Input {
    Input::new(
        "only",
        words::BODIES_TO_CUT,
        Picks::BODIES,
        Count::AtLeast(1),
    )
    .rules(&[Rule::Distinct])
    .optional()
    .after()
    .shared()
    .none(words::EVERY_BODY_IT_CUTS_INTO)
    .prompt(words::CLICK_THE_BODIES_TO_CUT_OR)
    .click(words::ADD_OR_REMOVE_A_BODY_IT)
    .shows(Shows::AsBuilt)
    .only(when)
}

/// [`cuts_only`], while it adds and merges.
const fn merges_only(when: &'static [When]) -> Input {
    Input::new(
        "only",
        words::BODIES_TO_MERGE_INTO,
        Picks::BODIES,
        Count::AtLeast(1),
    )
    .rules(&[Rule::Distinct])
    .optional()
    .after()
    .shared()
    .none(words::EVERY_BODY_IT_TOUCHES)
    .prompt(words::CLICK_THE_BODIES_TO_MERGE_INTO)
    .click(words::ADD_OR_REMOVE_A_BODY_IT_2)
    .only(when)
}

/// An extrude's, a revolve's, a sweep's and a loft's.
const CUTS_ONLY: Input = cuts_only(&[When::Is("result", SOLID), When::Is("operation", &["cut"])]);
const MERGES_ONLY: Input = merges_only(&[
    When::Is("result", SOLID),
    When::IsNot("operation", &["cut"]),
    When::On("merge"),
]);

/// Loft:
/// sections, in order, joined smoothly or ruled, guided by curves that
/// cross them all.
pub const LOFT: Tool = Tool {
    id: "feature.loft",
    // 2: the bodies it reaches; 3: a 2D sketch's curves
    // alone, each a row; 4: guides that run on from one another
    // one guide, as its profiles' rows are; 5: its tensions
    // any value, not one of five
    version: 5,
    title: words::LOFT,
    inputs: &[
        Input::new(
            "profiles",
            words::PROFILES,
            Picks::SECTIONS,
            Count::AtLeast(2),
        )
        .ordered()
        .chains()
        .each(EDGE_CONTACT)
        .prompt(words::CLICK_TWO_OR_MORE_CURVES_REGIONS)
        .more(words::CLICK_ANOTHER_CURVE_REGION_FACE_OR)
        .click(words::ADD_OR_REMOVE_A_PROFILE),
        Input::new(
            "guides",
            words::GUIDE_CURVES,
            Picks::CURVES,
            Count::AtLeast(1),
        )
        .optional()
        .ordered()
        .chains()
        .marked(Mark::Guide)
        .prompt(words::CLICK_CURVES_THAT_CROSS_EVERY_PROFILE)
        .click(words::ADD_OR_REMOVE_A_GUIDE),
        CUTS_ONLY,
        MERGES_ONLY,
    ],
    params: &[
        THICKNESS,
        START_TENSION.only(&[When::Is("result", SURFACE)]),
        END_TENSION.only(&[When::Is("result", SURFACE)]),
    ],
    options: &[
        RESULT,
        THIN_SIDE,
        OPERATION,
        MERGE,
        Opt::switch("ruled", words::RULED, false).tip(words::STRAIGHT_BETWEEN_PROFILES),
        Opt::switch("closed", words::CLOSED, false).tip(words::BACK_TO_THE_FIRST_PROFILE_A),
    ],
    sections: &[
        // what it makes and does: two menus under the title
        Section::new(
            "loft.make",
            cad_words::app::EMPTY,
            &[Item::Opt("result"), Item::Opt("operation")],
        )
        .chips(),
        Section::new(
            "loft.profiles",
            cad_words::app::EMPTY,
            &[Item::Input("profiles")],
        )
        .icon("sketch"),
        Section::new(
            "loft.guides",
            cad_words::app::EMPTY,
            &[Item::Input("guides")],
        )
        .icon("spline"),
        Section::new(
            "loft.thin",
            words::THIN_FEATURE,
            &[Item::Param("thickness"), Item::Opt("thin_side")],
        )
        .only(&[When::Is("result", &["thin"])]),
        Section::new("loft.only", cad_words::app::EMPTY, &[Item::Input("only")]).icon("solid"),
        Section::new(
            "loft.options",
            words::OPTIONS,
            &[Item::Opt("ruled"), Item::Opt("closed"), Item::Opt("merge")],
        ),
        Section::new(
            "loft.start",
            words::TENSION_AT_ITS_START,
            &[Item::Param("start_tension")],
        )
        .only(&[When::Is("result", SURFACE)]),
        Section::new(
            "loft.end",
            words::TENSION_AT_ITS_END,
            &[Item::Param("end_tension")],
        )
        .only(&[When::Is("result", SURFACE)]),
    ],
};

/// The ends an extrude stops at that take a pick, each the set it takes:
/// a vertex or a point; a face, a plane or a surface (short of one too);
/// a body.
const AT_POINT: &[&str] = &["up_to_vertex"];
const AT_FACE: &[&str] = &["up_to_surface", "offset_from_surface"];
const AT_BODY: &[&str] = &["up_to_body"];

/// An extrude's end (its end conditions): `id`
/// Direction 1's or 2's, Mid Plane Direction 1's only.
const fn ends(id: &'static str, label: cad_words::Msg, mid_plane: bool) -> Opt {
    const ALL: &[Choice] = &[
        Choice::new("blind", words::BLIND).tip(words::ENDS_AT_THE_DISTANCE),
        Choice::new("through_all", words::THROUGH_ALL)
            .key("feature.option_through_all")
            .tip(words::THROUGH_THE_WHOLE_PART_DRAG_FOR),
        Choice::new("up_to_next", words::UP_TO_NEXT)
            .key("feature.option_up_to_next")
            .tip(words::TO_THE_FIRST_FACE_IT_MEETS),
        Choice::new("up_to_vertex", words::UP_TO_VERTEX).tip(words::LEVEL_WITH_A_VERTEX_OR_A),
        Choice::new("up_to_surface", words::UP_TO_SURFACE).tip(words::TO_A_FACE_A_PLANE_OR),
        Choice::new("offset_from_surface", words::OFFSET_FROM_SURFACE)
            .tip(words::A_DISTANCE_SHORT_OF_A_FACE),
        Choice::new("up_to_body", words::UP_TO_BODY).tip(words::TO_WHERE_IT_MEETS_A_BODY),
        Choice::new("mid_plane", words::MID_PLANE)
            .key("feature.option_mid_plane")
            .tip(words::HALF_THE_DISTANCE_EACH_SIDE),
    ];
    Opt::one_of(id, label, if mid_plane { ALL } else { ALL.split_at(7).0 }).listed()
}

/// What an end stops at, picked once the tool runs: one input per end
/// that takes a pick, each its set: a vertex or a point; a face, a plane
/// or a surface (short of one too); a body.
const fn end_at(
    id: &'static str,
    set: Picks,
    prompt: cad_words::Msg,
    click: cad_words::Msg,
    when: &'static [When],
) -> Input {
    Input::new(id, words::ENDS_AT, set, Count::One)
        .prompt(prompt)
        .click(click)
        .after()
        .only(when)
}

/// Direction 2 is on (never with Mid Plane).
const SECOND: When = When::On("second");

/// Extruded Boss/Base: a profile pulled along its normal to an end, adding or
/// cutting by the way it is dragged (Q / W force it), a second direction,
/// drafts, a thin wall or a surface.
pub const EXTRUDE: Tool = Tool {
    id: "feature.extrude",
    // 2: its profile takes curves end to end, and a direction for curves in no
    // plane; 3: the bodies it reaches; 4: Flip side to cut; 5: a surface's
    // profile takes a 2D sketch's curves alone; 6: where it starts, a direction
    // for any profile, its panel's order
    version: 6,
    title: words::EXTRUDED_BOSS_BASE,
    inputs: &[
        // a sketch whole, its regions, a flat face, or curves read as chains; regions of one sketch only. A solid's: a 2D
        // sketch's curve stands for its sketch (a rectangle's side clicked
        // extrudes the rectangle)
        Input::new(
            "profile",
            words::PROFILE,
            Picks::PROFILE_CURVES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::SameSketch])
        .chains()
        .only(&[When::Is("result", SOLID)])
        .prompt(words::CLICK_A_SKETCH_A_REGION_OF_3)
        .click(words::ADD_OR_REMOVE_A_REGION),
        // a surface's: a 2D sketch's curve alone too, the same input, its picks kept
        Input::new(
            "profile",
            words::PROFILE,
            Picks::SURFACE_PROFILE,
            Count::AtLeast(1),
        )
        .rules(&[Rule::SameSketch])
        .chains()
        .only(&[When::Is("result", SURFACE)])
        .prompt(words::CLICK_CURVES_A_REGION_OR_A)
        .click(words::ADD_OR_REMOVE_A_CURVE_OR),
        // the plane it starts on, parallel to its profile
        Input::new("start_plane", words::START_PLANE, Picks::PLANE, Count::One)
            .only(&[When::Is("start", &["plane"])])
            .prompt(words::CLICK_A_PLANE_OR_A_FLAT)
            .click(words::PICK_THE_PLANE_IT_STARTS_ON),
        end_at(
            "end_point",
            Picks::POINT,
            words::CLICK_A_VERTEX_OR_A_SKETCH,
            words::PICK_THE_VERTEX_IT_ENDS_AT,
            &[When::Is("end", AT_POINT)],
        ),
        end_at(
            "end_face",
            Picks::END_AT,
            words::CLICK_A_FACE_A_PLANE_OR,
            words::PICK_THE_FACE_IT_ENDS_AT,
            &[When::Is("end", AT_FACE)],
        ),
        end_at(
            "end_body",
            Picks::BODIES,
            words::CLICK_THE_BODY_IT_ENDS_AT,
            words::PICK_THE_BODY_IT_ENDS_AT,
            &[When::Is("end", AT_BODY)],
        ),
        // the way it goes, for any profile; curves in no
        // plane, or one straight line, have no normal of their own. Last in Direction 1, as its panel has it, so
        // Tab goes as the panel reads
        Input::new("direction", words::DIRECTION, Picks::DIRECTION, Count::One)
            .optional()
            .none(words::SQUARE_TO_PROFILE)
            .prompt(words::CLICK_A_LINE_AN_EDGE_OR)
            .click(words::PICK_THE_WAY_IT_GOES),
        end_at(
            "end2_point",
            Picks::POINT,
            words::CLICK_A_VERTEX_OR_A_SKETCH,
            words::PICK_THE_VERTEX_IT_ENDS_AT,
            &[SECOND, When::Is("end2", AT_POINT)],
        ),
        end_at(
            "end2_face",
            Picks::END_AT,
            words::CLICK_A_FACE_A_PLANE_OR,
            words::PICK_THE_FACE_IT_ENDS_AT,
            &[SECOND, When::Is("end2", AT_FACE)],
        ),
        end_at(
            "end2_body",
            Picks::BODIES,
            words::CLICK_THE_BODY_IT_ENDS_AT,
            words::PICK_THE_BODY_IT_ENDS_AT,
            &[SECOND, When::Is("end2", AT_BODY)],
        ),
        // the bodies it reaches, at the panel's foot under Operation
        CUTS_ONLY,
        MERGES_ONLY,
    ],
    params: &[
        // its sign the way it goes, into the material a cut while the
        // build decides; on the profile, along its normal
        Param::length("distance", words::DISTANCE, 10.0)
            .main()
            .handle(Handle::Arrow)
            .at(Place::Pick("profile"))
            .only(&[When::IsNot("end", &["offset_from_surface"])]),
        Param::length("offset", words::OFFSET, 5.0)
            .main()
            .handle(Handle::Arrow)
            .at(Place::Pick("profile"))
            .only(&[When::Is("end", &["offset_from_surface"])]),
        THICKNESS,
        // how far from its profile's plane it starts, either side
        Param::length("start_offset", words::OFFSET, 5.0).only(&[When::Is("start", &["offset"])]),
        Param::angle("draft", words::ANGLE, 5.0)
            .range(0.0, 89.0)
            .only(&[When::On("draft")]),
        Param::length("second", words::DISTANCE, 10.0)
            .handle(Handle::Arrow)
            .at(Place::Pick("profile"))
            .against("distance")
            .only(&[SECOND, When::Is("end2", &["blind"])]),
        Param::length("second_offset", words::OFFSET, 5.0)
            .handle(Handle::Arrow)
            .at(Place::Pick("profile"))
            .against("distance")
            .only(&[SECOND, When::Is("end2", &["offset_from_surface"])]),
        Param::angle("draft2", words::ANGLE, 5.0)
            .range(0.0, 89.0)
            .only(&[SECOND, When::On("draft2")]),
    ],
    options: &[
        OPERATION.undecided_quietly(),
        MERGE,
        // A solid cut, not a thin one's band
        Opt::switch("flip", words::FLIP_SIDE_TO_CUT, false)
            .tip(words::CUTS_AWAY_WHAT_IS_OUTSIDE_THE)
            .only(&[
                When::Is("result", &["solid"]),
                When::Is("operation", &["cut"]),
            ]),
        RESULT,
        THIN_SIDE,
        // where it starts (From)
        Opt::one_of(
            "start",
            words::START,
            &[
                Choice::new("sketch", words::SKETCH).tip(words::FROM_THE_PROFILE_WHERE_IT_LIES),
                Choice::new("offset", words::OFFSET).tip(words::FROM_A_PLANE_A_DISTANCE_FROM),
                Choice::new("plane", words::PLANE).tip(words::FROM_A_PLANE_OR_A_FLAT),
            ],
        ),
        ends("end", words::END_CONDITION, true),
        Opt::switch("offset_past", words::PAST_IT, false)
            .tip(words::ENDS_THE_OFFSET_BEYOND_THE_FACE)
            .only(&[When::Is("end", &["offset_from_surface"])]),
        Opt::switch("draft", words::DRAFT, false).tip(words::ITS_SIDES_LEAN_IN_AS_IT),
        Opt::switch("draft_outward", words::DRAFT_OUTWARD, false)
            .tip(words::ITS_SIDES_LEAN_OUT_AS_IT)
            .only(&[When::On("draft")]),
        Opt::switch("second", words::DIRECTION_2, false)
            .tip(words::A_SECOND_END_THE_OTHER_WAY)
            .key("feature.option_two_directions")
            .only(&[When::IsNot("end", &["mid_plane"])]),
        ends("end2", words::END_CONDITION, false).only(&[SECOND]),
        Opt::switch("offset_past2", words::PAST_IT, false)
            .tip(words::ENDS_THE_OFFSET_BEYOND_THE_FACE)
            .only(&[SECOND, When::Is("end2", &["offset_from_surface"])]),
        Opt::switch("draft2", words::DRAFT, false)
            .tip(words::DIRECTION_2S_SIDES_LEAN_IN_AS)
            .only(&[SECOND]),
        Opt::switch("draft2_outward", words::DRAFT_OUTWARD, false)
            .tip(words::DIRECTION_2S_SIDES_LEAN_OUT_AS)
            .only(&[SECOND, When::On("draft2")]),
    ],
    sections: &[
        // what it makes and does: two menus under the title
        Section::new(
            "extrude.make",
            cad_words::app::EMPTY,
            &[Item::Opt("result"), Item::Opt("operation")],
        )
        .chips(),
        Section::new(
            "extrude.regions",
            cad_words::app::EMPTY,
            &[Item::Input("profile")],
        )
        .icon("sketch"),
        // Where it starts, folded; Direction 1, its end, how far, its
        // draft, Merge result or Flip side to cut, its way last; Direction
        // 2 by the switch in its header; a thin wall's thickness while Thin
        Section::new(
            "extrude.start",
            words::START,
            &[
                Item::Opt("start"),
                Item::Param("start_offset"),
                Item::Input("start_plane"),
            ],
        )
        .folded()
        .summary("start"),
        Section::new(
            "extrude.end",
            words::DIRECTION_1,
            &[
                Item::Opt("end"),
                Item::Input("end_point"),
                Item::Input("end_face"),
                Item::Input("end_body"),
                Item::Param("distance"),
                Item::Param("offset"),
                Item::Opt("offset_past"),
                Item::Action(Action {
                    command: "feature.option_reverse",
                    label: words::REVERSE,
                    tip: words::THE_OTHER_WAY_OR_A_MINUS,
                }),
                Item::Opt("draft"),
                Item::Param("draft"),
                Item::Opt("draft_outward"),
                Item::Opt("merge"),
                Item::Opt("flip"),
                Item::Input("direction"),
            ],
        ),
        Section::new(
            "extrude.end2",
            words::DIRECTION_2,
            &[
                Item::Opt("end2"),
                Item::Input("end2_point"),
                Item::Input("end2_face"),
                Item::Input("end2_body"),
                Item::Param("second"),
                Item::Param("second_offset"),
                Item::Opt("offset_past2"),
                Item::Opt("draft2"),
                Item::Param("draft2"),
                Item::Opt("draft2_outward"),
            ],
        )
        .only(&[When::IsNot("end", &["mid_plane"])])
        .switch("second"),
        Section::new(
            "extrude.thin",
            words::THIN_FEATURE,
            &[Item::Param("thickness"), Item::Opt("thin_side")],
        )
        .only(&[When::Is("result", &["thin"])]),
        Section::new(
            "extrude.only",
            cad_words::app::EMPTY,
            &[Item::Input("only")],
        )
        .icon("solid"),
    ],
};

/// How a surface meets the face beside a model edge it is built on:
/// each edge its own (a boundary's curves, a fill's edges).
const CONTACTS: &[Choice] = &[
    Choice::new("contact", words::CONTACT).tip(words::TOUCHES_THE_FACE_BESIDE_IT),
    Choice::new("tangent", words::TANGENT).tip(words::MEETS_THE_FACE_BESIDE_IT_SMOOTHLY),
    Choice::new("curvature", words::CURVATURE).tip(words::MEETS_IT_WITH_THE_SAME_CURVATURE),
];

/// Each model edge's own contact; a sketch's curve has no face beside it.
/// How far a surface runs on from its ends before it turns:
/// a circular arc at 1, as Loft's tension.
const TENSIONS: &[Choice] = &[
    Choice::new("0.5", words::TENSION_0_5).tip(words::TURNS_SOON_AFTER_IT_LEAVES),
    Choice::new("0.75", words::TENSION_0_75),
    Choice::new("1", words::TENSION_1).tip(words::A_CIRCULAR_ARC_ACROSS),
    Choice::new("1.25", words::TENSION_1_25),
    Choice::new("1.5", words::TENSION_1_5).tip(words::RUNS_ON_FURTHER_BEFORE_IT_TURNS),
];
/// Dragged in the view for any value between and past the buttons, up to 3:
/// past that a surface folds over itself.
const START_TENSION: Param = tension("start_tension", words::TENSION_AT_ITS_START);
const END_TENSION: Param = tension("end_tension", words::TENSION_AT_ITS_END);

const fn tension(id: &'static str, label: cad_words::Msg) -> Param {
    Param::factor(id, label, 1.0)
        .range(0.1, 3.0)
        .presets(TENSIONS)
        .handle(Handle::Tension)
}

const EDGE_CONTACT: Each = Each {
    id: "contact",
    choices: CONTACTS,
    on: Picks::EDGES,
};

/// Boundary Surface: curves
/// in two directions, each in order; one direction alone runs through
/// its curves.
pub const BOUNDARY: Tool = Tool {
    id: "feature.boundary",
    // 2: its tensions any value, not one of five
    version: 2,
    title: words::BOUNDARY_SURFACE,
    inputs: &[
        Input::new(
            "first",
            words::DIRECTION_1,
            Picks::CURVES,
            Count::AtLeast(1),
        )
        .ordered()
        .chains()
        .marked(Mark::First)
        .each(EDGE_CONTACT)
        .prompt(words::CLICK_CURVES_FOR_DIRECTION_1_THE)
        .more(words::CLICK_ANOTHER_CURVE_OR_TAB_FOR)
        .click(words::ADD_OR_REMOVE_A_CURVE),
        Input::new(
            "second",
            words::DIRECTION_2,
            Picks::CURVES,
            Count::AtLeast(1),
        )
        .optional()
        .ordered()
        .chains()
        .marked(Mark::Second)
        .each(EDGE_CONTACT)
        .prompt(words::CLICK_CURVES_FOR_DIRECTION_2_ACROSS)
        .click(words::ADD_OR_REMOVE_A_CURVE),
    ],
    params: &[START_TENSION, END_TENSION],
    options: &[],
    sections: &[
        Section::new(
            "boundary.first",
            cad_words::app::EMPTY,
            &[Item::Input("first")],
        )
        .icon("spline"),
        Section::new(
            "boundary.second",
            cad_words::app::EMPTY,
            &[Item::Input("second")],
        )
        .icon("spline"),
        Section::new(
            "boundary.start",
            words::TENSION_AT_ITS_START,
            &[Item::Param("start_tension")],
        ),
        Section::new(
            "boundary.end",
            words::TENSION_AT_ITS_END,
            &[Item::Param("end_tension")],
        ),
    ],
};

/// A fill's edges: round the hole, numbered in order, each model edge
/// with its own contact; `prompt` the tool's.
const fn fill_edges(prompt: cad_words::Msg) -> Input {
    Input::new("edges", words::EDGES, Picks::CURVES, Count::AtLeast(1))
        .ordered()
        .chains()
        .marked(Mark::Numbered)
        .each(EDGE_CONTACT)
        .prompt(prompt)
        .click(words::ADD_OR_REMOVE_AN_EDGE)
}

/// What a fill passes through: curves and points,
/// numbered in the guides' colour; curves that run on from one another one
/// guide, as its edges' rows are.
const FILL_GUIDES: Input = Input::new("guides", words::GUIDES, Picks::GUIDES, Count::AtLeast(1))
    .optional()
    .ordered()
    .chains()
    .marked(Mark::Guide)
    .prompt(words::CLICK_CURVES_AND_POINTS_FOR_IT)
    .click(words::ADD_OR_REMOVE_A_GUIDE);

/// How every edge meets the face beside it at once; none chosen while
/// they differ.
const MEETS: Opt = Opt::one_of("contact", words::MEETS_THE_SURFACES, CONTACTS)
    .undecided(words::EVERY_EDGE_AT_ONCE_WHERE_IT);

/// The guides pull the fill near them rather than through them, its edges
/// still met exactly: nothing pinches where a
/// guide cannot be followed smoothly, and guides that only pass near each
/// other or an edge build.
const RELAX: Opt =
    Opt::switch("relax", words::RELAX, false).tip(words::THE_SURFACE_PASSES_NEAR_ITS_GUIDES);

/// How near Relax keeps the fill to its guides, where they allow: the most it
/// may pass from any of them.
const RELAX_WITHIN: Param = Param::length("relax_within", words::PASSES_WITHIN, 0.5)
    .main()
    .range(0.001, 1e6)
    .only(&[When::On("relax")]);

const FILL_SECTIONS: &[Section] = &[
    Section::new(
        "surface.edges",
        cad_words::app::EMPTY,
        &[Item::Input("edges")],
    )
    .icon("edges"),
    Section::new(
        "surface.guides",
        cad_words::app::EMPTY,
        &[
            Item::Input("guides"),
            Item::Opt("relax"),
            Item::Param("relax_within"),
        ],
    )
    .icon("spline"),
    Section::new(
        "surface.contact",
        words::MEETS_THE_SURFACES,
        &[Item::Opt("contact")],
    ),
    Section::new(
        "surface.start",
        words::TENSION_ON_ITS_FIRST_SIDE,
        &[Item::Param("start_tension")],
    ),
    Section::new(
        "surface.end",
        words::TENSION_ON_ITS_LAST_SIDE,
        &[Item::Param("end_tension")],
    ),
];

/// Velar Fill: Fill's inputs, solved by Velarium, which
/// fills between edges that do not meet.
pub const VELAR: Tool = Tool {
    id: "feature.velar",
    // 2: guides that run on from one another one guide; 3:
    // its tensions any value, not one of five
    version: 3,
    title: words::VELAR_FILL,
    inputs: &[
        fill_edges(words::CLICK_THE_EDGES_TO_FILL_ROUND),
        FILL_GUIDES,
    ],
    params: &[
        RELAX_WITHIN,
        tension("start_tension", words::TENSION_ON_ITS_FIRST_SIDE),
        tension("end_tension", words::TENSION_ON_ITS_LAST_SIDE),
    ],
    options: &[MEETS, RELAX],
    sections: FILL_SECTIONS,
};

/// Knit Surface: surface bodies joined, a
/// solid when they close a volume.
pub const KNIT: Tool = Tool {
    id: "feature.knit",
    version: 1,
    title: words::KNIT_SURFACE,
    inputs: &[Input::new(
        "surfaces",
        words::SURFACES,
        Picks::BODIES,
        Count::AtLeast(1),
    )
    .rules(&[Rule::Distinct])
    .prompt(words::CLICK_THE_SURFACES_TO_KNIT)
    .click(words::ADD_OR_REMOVE_A_SURFACE)],
    params: &[],
    options: &[Opt::one_of(
        "knit_result",
        words::RESULT,
        &[
            Choice::new("solid", words::SOLID).tip(words::A_SOLID_WHEN_THE_SURFACES_CLOSE),
            Choice::new("surface", words::SURFACE)
                .key("feature.option_surface")
                .tip(words::ONE_SURFACE_BODY),
        ],
    )],
    sections: &[
        Section::new(
            "knit.bodies",
            cad_words::app::EMPTY,
            &[Item::Input("surfaces")],
        )
        .icon("surface"),
        Section::new("knit.result", words::RESULT, &[Item::Opt("knit_result")]),
    ],
};

/// Projected Curve (Sketch on Sketch): a
/// 3D curve where two sketches cross, each swept square to its plane; no
/// body. A click on a sketch's curve takes the sketch.
/// How a Bridge Curve's end meets what it is on: a model's edge, or a point
/// with a face picked to be tangent to.
const END_CONTACT: Each = Each {
    id: "contact",
    choices: CONTACTS,
    on: Picks::GUIDES,
};

/// Bridge Curve: one curve between two places
/// on the model, each end met as asked.
pub const BRIDGE_CURVE: Tool = Tool {
    id: "feature.bridge_curve",
    // 2: its tensions any value, not one of five
    version: 2,
    title: words::BRIDGE_CURVE,
    inputs: &[
        Input::new("start", words::START, Picks::GUIDES, Count::Range(1..=1))
            .moves_on()
            .marked(Mark::First)
            .each(END_CONTACT)
            .prompt(words::CLICK_THE_EDGE_OR_POINT_IT)
            .click(words::PICK_WHERE_IT_STARTS),
        Input::new(
            "start_face",
            words::START_TANGENT_TO,
            Picks::FACES,
            Count::Range(1..=1),
        )
        .optional()
        .prompt(words::CLICK_A_FACE_FOR_IT_TO)
        .click(words::PICK_THE_FACE_BESIDE_ITS_START),
        Input::new("end", words::END, Picks::GUIDES, Count::Range(1..=1))
            .moves_on()
            .marked(Mark::Second)
            .each(END_CONTACT)
            .prompt(words::CLICK_THE_EDGE_OR_POINT_IT_2)
            .click(words::PICK_WHERE_IT_ENDS),
        Input::new(
            "end_face",
            words::END_TANGENT_TO,
            Picks::FACES,
            Count::Range(1..=1),
        )
        .optional()
        .prompt(words::CLICK_A_FACE_FOR_IT_TO_2)
        .click(words::PICK_THE_FACE_BESIDE_ITS_END),
    ],
    params: &[START_TENSION, END_TENSION],
    options: &[],
    sections: &[
        Section::new(
            "bridge.start",
            cad_words::app::EMPTY,
            &[Item::Input("start")],
        )
        .icon("spline"),
        Section::new(
            "bridge.start_face",
            cad_words::app::EMPTY,
            &[Item::Input("start_face")],
        )
        .icon("edges"),
        Section::new(
            "bridge.start_tension",
            words::TENSION_AT_ITS_START,
            &[Item::Param("start_tension")],
        ),
        Section::new("bridge.end", cad_words::app::EMPTY, &[Item::Input("end")]).icon("spline"),
        Section::new(
            "bridge.end_face",
            cad_words::app::EMPTY,
            &[Item::Input("end_face")],
        )
        .icon("edges"),
        Section::new(
            "bridge.end_tension",
            words::TENSION_AT_ITS_END,
            &[Item::Param("end_tension")],
        ),
    ],
};

pub const PROJECTED_CURVE: Tool = Tool {
    id: "feature.projected_curve",
    version: 1,
    title: words::PROJECTED_CURVE,
    inputs: &[Input::new(
        "sketches",
        words::SKETCHES,
        Picks::SKETCHES,
        Count::Range(2..=2),
    )
    .prompt(words::CLICK_TWO_SKETCHES_ON_PLANES_THAT)
    .more(words::THEN_THE_OTHER_SKETCH_ON_A)
    .click(words::ADD_OR_REMOVE_A_SKETCH)],
    params: &[],
    options: &[],
    sections: &[
        Section::new(
            "projected.sketches",
            cad_words::app::EMPTY,
            &[Item::Input("sketches")],
        )
        .icon("sketch"),
        Section::new(
            "projected.how",
            words::SKETCH_ON_SKETCH,
            &[Item::Note(words::EACH_SKETCH_IS_SWEPT_SQUARE_TO)],
        ),
    ],
};

/// Where a surface tool's arrow sits: where the preview put it, on its
/// first pick, along the normal there.
const fn arrow(id: &'static str, label: cad_words::Msg, default: f64) -> Param {
    Param::length(id, label, default)
        .main()
        .handle(Handle::Arrow)
        .at(Place::Preview)
}

/// Base Flange: what starts a sheet
/// metal body. An open sketch bends at its corners; a closed one is a plate.
/// Its K-factor starts unset and the tool waits for it: it sets every length in
/// the flat and shows nowhere on the folded model.
pub const BASE_FLANGE: Tool = Tool {
    id: "feature.base_flange",
    version: 1,
    title: words::BASE_FLANGE,
    inputs: &[
        Input::new("profile", words::PROFILE, Picks::PROFILE, Count::AtLeast(1))
            .rules(&[Rule::SameSketch])
            .prompt(words::CLICK_A_SKETCH_AN_OPEN_ONE)
            .click(words::ADD_OR_REMOVE_A_REGION),
    ],
    params: &[
        Param::length("sheet_thickness", words::THICKNESS, 2.0),
        Param::length("radius", words::BEND_RADIUS, 2.0),
        Param::factor("k", words::K_FACTOR, 0.0).range(0.0, 1.0),
        Param::length("depth", words::DEPTH, 50.0),
    ],
    options: &[
        Opt::one_of(
            "sheet_side",
            words::THICKNESS_GOES,
            &[
                Choice::new("one", words::SIDE_1).tip(words::A_CLOSED_PROFILE_ALONG_ITS_NORMAL),
                Choice::new("two", words::SIDE_2).tip(words::THE_OTHER_WAY),
                Choice::new("mid", words::MID_PLANE).tip(words::HALF_THE_THICKNESS_EACH_WAY),
            ],
        )
        .labelled(),
        Opt::switch("mid_depth", words::DEPTH_BOTH_WAYS, false)
            .tip(words::HALF_THE_DEPTH_EACH_SIDE_OF),
    ],
    sections: &[
        Section::new(
            "base_flange.profile",
            cad_words::app::EMPTY,
            &[Item::Input("profile")],
        ),
        Section::new(
            "base_flange.sheet",
            words::SHEET,
            &[
                Item::Param("sheet_thickness"),
                Item::Opt("sheet_side"),
                Item::Param("radius"),
                Item::Param("k"),
            ],
        ),
        Section::new(
            "base_flange.depth",
            words::DEPTH,
            &[Item::Param("depth"), Item::Opt("mid_depth")],
        ),
    ],
};

/// Edge Flange: a bend and a wall on each edge
/// picked. Flanges at a corner keep clear of each other by themselves
/// (`cad-features/src/sheet/flange.rs`). Radius and relief sizes at 0 follow
/// the sheet: said in their fields, so nothing is taken silently.
pub const EDGE_FLANGE: Tool = Tool {
    id: "feature.edge_flange",
    version: 1,
    title: words::EDGE_FLANGE,
    inputs: &[
        Input::new("edges", words::EDGES, Picks::SHEET_EDGES, Count::AtLeast(1))
            .rules(&[Rule::Distinct])
            .prompt(words::CLICK_THE_EDGES_TO_FLANGE_A)
            .click(words::ADD_OR_REMOVE_AN_EDGE),
    ],
    params: &[
        arrow("length", words::LENGTH, 25.0),
        Param::angle("angle", words::ANGLE, 90.0),
        Param::length("radius", words::BEND_RADIUS, 0.0),
        Param::length("start_offset", words::START_OFFSET, 0.0),
        Param::length("end_offset", words::END_OFFSET, 0.0),
        Param::length("relief_width", words::RELIEF_WIDTH, 0.0),
        Param::length("relief_depth", words::RELIEF_DEPTH, 0.0),
        Param::length("gap", words::CORNER_GAP, 1.0),
    ],
    options: &[
        Opt::one_of(
            "flange_from",
            words::LENGTH_FROM,
            &[
                Choice::new("outer", words::OUTER).tip(words::WHERE_THE_OUTER_FACES_WOULD_MEET),
                Choice::new("inner", words::INNER).tip(words::WHERE_THE_INNER_FACES_WOULD_MEET),
                Choice::new("tangent", words::TANGENT).tip(words::WHERE_THE_BEND_ENDS_THE_WALLS),
            ],
        )
        .labelled(),
        Opt::one_of(
            "flange_position",
            words::POSITION,
            &[
                Choice::new("inside", words::INSIDE).tip(words::MATERIAL_INSIDE_AT_90_THE_WALLS),
                Choice::new("outside", words::OUTSIDE).tip(words::MATERIAL_OUTSIDE_AT_90_THE_WALL),
                Choice::new("bend", words::BEND_OUT).tip(words::THE_BEND_STARTS_AT_THE_EDGE),
            ],
        )
        .labelled(),
        Opt::switch("flip", words::FLIP, false).tip(words::TOWARDS_THE_OTHER_SIDE_OF_THE),
        Opt::one_of(
            "relief",
            words::RELIEF,
            &[
                Choice::new("rectangular", words::SQUARE).tip(words::WHERE_A_BEND_STOPS_SHORT_OF),
                Choice::new("obround", words::ROUND).tip(words::WHERE_A_BEND_STOPS_SHORT_OF_2),
                Choice::new("tear", words::TEAR).tip(words::WHERE_A_BEND_STOPS_SHORT_OF_3),
            ],
        ),
    ],
    sections: &[
        Section::new(
            "edge_flange.edges",
            cad_words::app::EMPTY,
            &[Item::Input("edges")],
        )
        .icon("edge-flange"),
        Section::new(
            "edge_flange.flange",
            words::FLANGE,
            &[
                Item::Opt("flange_from"),
                Item::Param("angle"),
                Item::Opt("flange_position"),
                Item::Param("radius"),
                Item::Opt("flip"),
            ],
        ),
        Section::new(
            "edge_flange.range",
            words::PART_OF_THE_EDGE,
            &[Item::Param("start_offset"), Item::Param("end_offset")],
        ),
        Section::new(
            "edge_flange.relief",
            words::RELIEF,
            &[
                Item::Opt("relief"),
                Item::Param("relief_width"),
                Item::Param("relief_depth"),
            ],
        ),
        Section::new("edge_flange.corner", words::CORNERS, &[Item::Param("gap")]),
    ],
};

/// Hem: an edge folded back on itself. Which sizes it
/// shows go by its kind (`tool_bind::hides`).
pub const HEM: Tool = Tool {
    id: "feature.hem",
    version: 1,
    title: words::HEM,
    inputs: &[
        Input::new("edges", words::EDGES, Picks::SHEET_EDGES, Count::AtLeast(1))
            .rules(&[Rule::Distinct])
            .prompt(words::CLICK_THE_EDGES_TO_HEM_A)
            .click(words::ADD_OR_REMOVE_AN_EDGE),
    ],
    params: &[
        Param::length("length", words::LENGTH, 10.0).main(),
        Param::length("hem_gap", words::GAP, 0.0),
        Param::length("hem_radius", words::RADIUS, 0.0),
        Param::angle("hem_angle", words::ANGLE, 0.0),
        Param::length("start_offset", words::START_OFFSET, 0.0),
        Param::length("end_offset", words::END_OFFSET, 0.0),
    ],
    options: &[
        Opt::one_of(
            "hem_kind",
            words::KIND,
            &[
                Choice::new("closed", words::CLOSED).tip(words::FOLDED_FLAT_BACK_ON_THE_PANEL),
                Choice::new("open", words::OPEN).tip(words::FOLDED_BACK_WITH_A_GAP),
                Choice::new("teardrop", words::TEARDROP)
                    .tip(words::ROUND_PAST_180_ITS_STRAIGHT_LEANING),
                Choice::new("rolled", words::ROLLED).tip(words::ROUND_PAST_180_AND_NO_STRAIGHT),
            ],
        ),
        Opt::one_of(
            "hem_position",
            words::POSITION,
            &[
                Choice::new("inside", words::INSIDE).tip(words::THE_FOLDS_OUTER_FACE_STAYS_WHERE),
                Choice::new("outside", words::OUTSIDE).tip(words::THE_BEND_STARTS_AT_THE_EDGE_2),
            ],
        )
        .labelled(),
        Opt::switch("flip", words::FLIP, false).tip(words::TOWARDS_THE_OTHER_SIDE_OF_THE),
        Opt::one_of(
            "relief",
            words::RELIEF,
            &[
                Choice::new("rectangular", words::SQUARE).tip(words::WHERE_IT_STOPS_SHORT_OF_THE),
                Choice::new("obround", words::ROUND).tip(words::WHERE_IT_STOPS_SHORT_OF_THE_2),
                Choice::new("tear", words::TEAR).tip(words::WHERE_IT_STOPS_SHORT_OF_THE_3),
            ],
        ),
    ],
    sections: &[
        Section::new("hem.edges", cad_words::app::EMPTY, &[Item::Input("edges")]).icon("hem"),
        Section::new(
            "hem.fold",
            words::HEM,
            &[
                Item::Opt("hem_kind"),
                Item::Param("hem_gap"),
                Item::Param("hem_radius"),
                Item::Param("hem_angle"),
                Item::Opt("hem_position"),
                Item::Opt("flip"),
            ],
        ),
        Section::new(
            "hem.range",
            words::PART_OF_THE_EDGE,
            &[Item::Param("start_offset"), Item::Param("end_offset")],
        ),
        Section::new("hem.relief", words::RELIEF, &[Item::Opt("relief")]),
    ],
};

/// Normal Cut: the outline drawn is what lies flat,
/// cut square to the sheet, round bends and on along the next panel.
pub const NORMAL_CUT: Tool = Tool {
    id: "feature.normal_cut",
    version: 1,
    title: words::NORMAL_CUT,
    inputs: &[
        Input::new("profile", words::OUTLINE, Picks::PROFILE, Count::AtLeast(1))
            .rules(&[Rule::SameSketch])
            .prompt(words::CLICK_A_SKETCH_DRAWN_ON_A)
            .click(words::ADD_OR_REMOVE_A_REGION),
    ],
    params: &[],
    options: &[],
    sections: &[Section::new(
        "normal_cut.profile",
        cad_words::app::EMPTY,
        &[Item::Input("profile")],
    )
    .icon("normal-cut")],
};

/// Break Corner: a sheet's corner taken off through
/// its thickness, a face standing for its corners. Fillet and Chamfer take the same
/// corners on a sheet, one edge at a time.
pub const BREAK_CORNER: Tool = Tool {
    id: "feature.break_corner",
    version: 1,
    title: words::BREAK_CORNER,
    inputs: &[Input::new(
        "edges",
        words::CORNERS,
        Picks::SHEET_CORNERS,
        Count::AtLeast(1),
    )
    .rules(&[Rule::Distinct])
    .prompt(words::CLICK_A_FACE_TO_BREAK_ALL)
    .click(words::ADD_OR_REMOVE_A_FACE_OR_2)],
    params: &[Param::length("size", words::SIZE, 5.0).main()],
    options: &[Opt::one_of(
        "corner_kind",
        words::CORNER,
        &[
            Choice::new("chamfer", words::CHAMFER).tip(words::A_STRAIGHT_CUT_THE_SIZE_BACK),
            Choice::new("round", words::ROUND).tip(words::A_ROUND_OF_THAT_RADIUS_TANGENT),
            Choice::new("notch", words::NOTCH).tip(words::A_SQUARE_TAKEN_OUT_THE_SIZE),
        ],
    )],
    sections: &[
        Section::new(
            "break_corner.edges",
            cad_words::app::EMPTY,
            &[Item::Input("edges")],
        )
        .icon("break-corner"),
        Section::new(
            "break_corner.kind",
            words::CORNER,
            &[Item::Opt("corner_kind")],
        ),
    ],
};

/// Corner Relief: a shape cut where two bends meet,
/// placed in the flat and wrapped round both. Its size at 0 takes the sharp corner
/// there off, and says so.
pub const CORNER_RELIEF: Tool = Tool {
    id: "feature.corner_relief",
    version: 1,
    title: words::CORNER_RELIEF,
    inputs: &[Input::new(
        "corners",
        words::CORNERS,
        Picks::SHEET_CORNERS,
        Count::AtLeast(1),
    )
    .rules(&[Rule::Distinct])
    .prompt(words::CLICK_THE_SHORT_EDGE_ACROSS_THE)
    .click(words::ADD_OR_REMOVE_A_CORNER)],
    params: &[Param::length("relief_size", words::SIZE, 0.0)],
    options: &[Opt::one_of(
        "relief_shape",
        words::SHAPE,
        &[
            Choice::new("circular", words::CIRCLE).tip(words::A_CIRCLE_WHERE_THE_BENDS_LINES),
            Choice::new("square", words::SQUARE).tip(words::A_SQUARE_THERE_ITS_SIDES_ALONG),
            Choice::new("obround", words::SLOT).tip(words::A_SLOT_FROM_THERE_IN_TOWARDS),
        ],
    )],
    sections: &[
        Section::new(
            "corner_relief.corners",
            cad_words::app::EMPTY,
            &[Item::Input("corners")],
        )
        .icon("corner-relief"),
        Section::new(
            "corner_relief.shape",
            words::RELIEF,
            &[Item::Opt("relief_shape"), Item::Param("relief_size")],
        ),
    ],
};

/// Bend Notch: a V square at its point where each
/// picked bend's line meets the flat's edge, centred on the line, for the brake's
/// operator to line the bend up by. All Bends takes every bend of the body a face is
/// picked on.
pub const BEND_NOTCH: Tool = Tool {
    id: "feature.bend_notch",
    version: 1,
    title: words::BEND_NOTCH,
    inputs: &[
        Input::new("bends", words::BENDS, Picks::FACES, Count::AtLeast(1))
            .rules(&[Rule::Distinct])
            .prompt(words::CLICK_A_BENDS_ROUND_FACE_OR)
            .click(words::ADD_OR_REMOVE_A_BEND),
    ],
    params: &[Param::length("notch_depth", words::SIZE, 1.0)],
    options: &[
        Opt::switch("all_bends", words::ALL_BENDS, false).tip(words::EVERY_BEND_OF_THE_SHEET_ITS),
        Opt::one_of(
            "notch_shape",
            words::SHAPE,
            &[
                Choice::new("v", words::V).tip(words::SQUARE_AT_ITS_POINT_THE_SIZE),
                Choice::new("square", words::SQUARE).tip(words::A_SQUARE_THE_SIZE_A_SIDE),
                Choice::new("round", words::ROUND).tip(words::A_HALF_CIRCLE_THE_SIZE_ITS),
            ],
        ),
    ],
    sections: &[
        Section::new(
            "bend_notch.bends",
            cad_words::app::EMPTY,
            &[Item::Input("bends")],
        )
        .icon("bend-notch"),
        Section::new(
            "bend_notch.notch",
            words::NOTCH,
            &[
                Item::Opt("all_bends"),
                Item::Opt("notch_shape"),
                Item::Param("notch_depth"),
            ],
        ),
    ],
};

/// How a Sketched Bend and a Jog sit to their line, and which way and which side fold.
const LINE_POSITION: Opt = Opt::one_of(
    "line_position",
    words::POSITION,
    &[
        Choice::new("centred", words::CENTRED).tip(words::THE_LINE_IS_THE_MIDDLE_OF),
        Choice::new("inside", words::INSIDE).tip(words::MATERIAL_INSIDE_THE_WALLS_OUTER),
        Choice::new("outside", words::OUTSIDE).tip(words::MATERIAL_OUTSIDE_THE_WALLS_INNER),
    ],
)
.labelled();
const LINE_FLIP: Opt =
    Opt::switch("flip", words::FLIP, false).tip(words::AWAY_FROM_THE_SIDE_ITS_LINE);
const LINE_OTHER_SIDE: Opt = Opt::switch("other_side", words::FOLD_THE_OTHER_SIDE, false)
    .tip(words::THE_SIDE_OF_THE_LINE_THAT);

/// Sketched Bend: a flat panel bent along a line drawn on it.
/// Its radius at 0 follows the sheet.
pub const SKETCHED_BEND: Tool = Tool {
    id: "feature.sketched_bend",
    version: 1,
    title: words::SKETCHED_BEND,
    inputs: &[
        Input::new("profile", words::BEND_LINE, Picks::SKETCHES, Count::One)
            .prompt(words::SELECT_A_SKETCH_OF_ONE_STRAIGHT)
            .click(words::USE_ANOTHER_SKETCH),
    ],
    params: &[
        Param::angle("angle", words::ANGLE, 90.0).main(),
        Param::length("radius", words::BEND_RADIUS, 0.0),
    ],
    options: &[LINE_POSITION, LINE_FLIP, LINE_OTHER_SIDE],
    sections: &[
        Section::new(
            "sketched_bend.profile",
            cad_words::app::EMPTY,
            &[Item::Input("profile")],
        )
        .icon("sketched-bend"),
        Section::new(
            "sketched_bend.bend",
            words::BEND,
            &[
                Item::Param("radius"),
                Item::Opt("line_position"),
                Item::Opt("flip"),
                Item::Opt("other_side"),
            ],
        ),
    ],
};

/// Jog: a panel stepped by two opposite bends at a line drawn on it.
pub const JOG: Tool = Tool {
    id: "feature.jog",
    version: 1,
    title: words::JOG,
    inputs: &[
        Input::new("profile", words::BEND_LINE, Picks::SKETCHES, Count::One)
            .prompt(words::SELECT_A_SKETCH_OF_ONE_STRAIGHT)
            .click(words::USE_ANOTHER_SKETCH),
    ],
    params: &[
        Param::length("jog_offset", words::OFFSET, 10.0).main(),
        Param::angle("angle", words::ANGLE, 90.0),
        Param::length("radius", words::BEND_RADIUS, 0.0),
    ],
    options: &[LINE_POSITION, LINE_FLIP, LINE_OTHER_SIDE],
    sections: &[
        Section::new(
            "jog.profile",
            cad_words::app::EMPTY,
            &[Item::Input("profile")],
        )
        .icon("jog"),
        Section::new(
            "jog.bends",
            words::BENDS,
            &[
                Item::Param("angle"),
                Item::Param("radius"),
                Item::Opt("line_position"),
                Item::Opt("flip"),
                Item::Opt("other_side"),
            ],
        ),
    ],
};

/// Tab: an outline drawn on a panel, added to it at the sheet's
/// thickness.
pub const TAB: Tool = Tool {
    id: "feature.tab",
    version: 1,
    title: words::TAB,
    inputs: &[
        Input::new("profile", words::OUTLINE, Picks::PROFILE, Count::AtLeast(1))
            .rules(&[Rule::SameSketch])
            .prompt(words::SELECT_A_SKETCH_THAT_TOUCHES_ITS)
            .click(words::ADD_OR_REMOVE_A_REGION),
    ],
    params: &[],
    options: &[],
    sections: &[Section::new(
        "tab.profile",
        cad_words::app::EMPTY,
        &[Item::Input("profile")],
    )
    .icon("sheet-tab")],
};

/// Closed Corner: two flanges at a corner made to meet, one past the
/// other or both to the corner, the gap between them kept. A flange's flat side stands for
/// every corner it has.
pub const CLOSED_CORNER: Tool = Tool {
    id: "feature.closed_corner",
    version: 1,
    title: words::CLOSED_CORNER,
    inputs: &[
        Input::new("faces", words::FLANGE_ENDS, Picks::FACES, Count::AtLeast(1))
            .rules(&[Rule::Distinct])
            .prompt(words::SELECT_THE_NARROW_FACE_AT_THE)
            .click(words::ADD_OR_REMOVE_A_FLANGES_END),
    ],
    params: &[Param::length("gap", words::GAP, 1.0).main()],
    options: &[Opt::one_of(
        "corner_meet",
        words::MEET,
        &[
            Choice::new("overlap", words::OVERLAP).tip(words::THE_FLANGE_SELECTED_COVERS_THE),
            Choice::new("underlap", words::UNDERLAP).tip(words::THE_OTHER_FLANGE_COVERS_THE_END),
            Choice::new("butt", words::BUTT).tip(words::BOTH_REACH_THE_CORNER_AND_NEITHER),
        ],
    )],
    sections: &[
        Section::new(
            "closed_corner.faces",
            cad_words::app::EMPTY,
            &[Item::Input("faces")],
        )
        .icon("closed-corner"),
        Section::new(
            "closed_corner.corner",
            words::CORNER,
            &[Item::Opt("corner_meet")],
        ),
    ],
};

/// Thicken: surface bodies made solids, on
/// Side 1 (the arrow's way, the surface's normal), Side 2 or both, a new
/// body or added or cut. Its side is its thickness's sign, or Mid Plane;
/// a solid clicked is refused (`tool_bind::taken`).
pub const THICKEN: Tool = Tool {
    id: "feature.thicken",
    // 2: the bodies it reaches
    version: 2,
    title: words::THICKEN,
    inputs: &[
        Input::new(
            "bodies",
            words::SURFACES_TO_THICKEN,
            Picks::BODIES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::Distinct])
        .prompt(words::CLICK_THE_SURFACES_TO_THICKEN_A)
        .click(words::ADD_OR_REMOVE_A_SURFACE),
        cuts_only(&[When::Is("thicken_op", &["cut"])]),
        merges_only(&[When::Is("thicken_op", &["add"]), When::On("thicken_merge")]),
    ],
    params: &[arrow("thickness", words::THICKNESS, 2.0)],
    options: &[
        Opt::one_of(
            "side",
            words::SIDE,
            &[
                Choice::new("side1", words::SIDE_1).tip(words::ALONG_THE_SURFACES_NORMAL_AS_THE),
                Choice::new("side2", words::SIDE_2).tip(words::AGAINST_IT),
                Choice::new("both", words::MID_PLANE).tip(words::HALF_THE_THICKNESS_EACH_SIDE_OF),
            ],
        ),
        Opt::one_of(
            "thicken_op",
            words::OPERATION,
            &[
                Choice::new("add", words::ADD)
                    .key("feature.option_add")
                    .tip(words::ADD),
                Choice::new("cut", words::CUT)
                    .key("feature.option_cut")
                    .tip(words::TAKEN_FROM_THE_SOLIDS_IT_CUTS),
            ],
        ),
        // a new body unless merged
        Opt::switch("thicken_merge", words::MERGE_RESULT, false)
            .tip(words::MERGES_INTO_THE_SOLIDS_IT_TOUCHES_2)
            .only(&[When::Is("thicken_op", &["add"])]),
    ],
    sections: &[
        Section::new(
            "surface.input",
            cad_words::app::EMPTY,
            &[Item::Input("bodies")],
        )
        .icon("surface"),
        Section::new("thicken.side", words::SIDE, &[Item::Opt("side")]),
        Section::new(
            "thicken.operation",
            words::OPERATION,
            &[Item::Opt("thicken_op"), Item::Opt("thicken_merge")],
        ),
        Section::new(
            "thicken.only",
            cad_words::app::EMPTY,
            &[Item::Input("only")],
        )
        .icon("solid"),
    ],
};

/// Offset Surface: faces of any body at a distance, with
/// or against their normals (Reverse), 0 a copy; a surface body per
/// connected set.
pub const OFFSET_SURFACE: Tool = Tool {
    id: "feature.offset_surface",
    version: 1,
    title: words::OFFSET_SURFACE,
    inputs: &[Input::new(
        "faces",
        words::FACES_TO_OFFSET,
        Picks::FACES,
        Count::AtLeast(1),
    )
    .prompt(words::CLICK_THE_FACES_TO_OFFSET)
    .click(words::ADD_OR_REMOVE_A_FACE)],
    params: &[arrow("distance", words::DISTANCE, 5.0)],
    options: &[],
    sections: &[
        Section::new(
            "surface.input",
            cad_words::app::EMPTY,
            &[Item::Input("faces")],
        )
        .icon("offset-surface"),
        Section::new(
            "offset.direction",
            words::DIRECTION,
            &[Item::Action(Action {
                command: "feature.option_reverse",
                label: words::REVERSE,
                tip: words::OFFSET_THE_OTHER_WAY_AGAINST_THE,
            })],
        ),
    ],
};

/// Extend Surface: open edges carried on past where the
/// surface ends, as the same surface or straight on; a face picked stands
/// for all its open edges, said on its row.
pub const EXTEND_SURFACE: Tool = Tool {
    id: "feature.extend_surface",
    version: 1,
    title: words::EXTEND_SURFACE,
    inputs: &[Input::new(
        "edges",
        words::EDGES_TO_EXTEND,
        Picks::FACE_EDGES,
        Count::AtLeast(1),
    )
    .prompt(words::CLICK_THE_EDGES_TO_EXTEND_WHERE)
    .click(words::ADD_OR_REMOVE_AN_EDGE)],
    params: &[arrow("distance", words::DISTANCE, 10.0)],
    options: &[Opt::one_of(
        "extension",
        words::EXTENSION_TYPE,
        &[
            Choice::new("same_surface", words::SAME_SURFACE)
                .tip(words::CARRIES_THE_FACES_SURFACE_ON_PAST),
            Choice::new("linear", words::LINEAR).tip(words::STRAIGHT_ON_ALONG_THE_SURFACE_PAST),
        ],
    )],
    sections: &[
        Section::new(
            "surface.input",
            cad_words::app::EMPTY,
            &[Item::Input("edges")],
        )
        .icon("extend-surface"),
        Section::new(
            "extend.type",
            words::EXTENSION_TYPE,
            &[Item::Opt("extension")],
        ),
    ],
};

/// Delete Face: faces taken out, the gap left open,
/// patched by the faces round it or filled. Its faces are outlined where
/// they were, not lit: lit, they would hide the opening.
pub const DELETE_FACE: Tool = Tool {
    id: "feature.delete_face",
    version: 1,
    title: words::DELETE_FACE,
    inputs: &[Input::new(
        "faces",
        words::FACES_TO_DELETE,
        Picks::FACES,
        Count::AtLeast(1),
    )
    .prompt(words::CLICK_THE_FACES_TO_DELETE)
    .click(words::ADD_A_FACE)
    .shows(Shows::Removed)],
    params: &[],
    options: &[
        Opt::one_of(
            "delete_option",
            words::OPTION,
            &[
                Choice::new("delete", words::DELETE).tip(words::THE_FACES_TAKEN_OUT_A_SOLID),
                Choice::new("patch", words::PATCH).tip(words::THE_FACES_ROUND_THEM_GROW_TO),
                Choice::new("fill", words::FILL).tip(words::A_NEW_SURFACE_FILLS_THE_GAP),
            ],
        ),
        // no tooltip: Tangent says it
        Opt::switch("tangent", words::TANGENT_FILL, false)
            .only(&[When::Is("delete_option", &["fill"])]),
    ],
    sections: &[
        Section::new(
            "surface.input",
            cad_words::app::EMPTY,
            &[Item::Input("faces")],
        )
        .icon("delete-face"),
        Section::new(
            "delete_face.option",
            words::OPTION,
            &[Item::Opt("delete_option"), Item::Opt("tangent")],
        ),
    ],
};

/// Repair Surface (a delete of a cut's edges): an edge of each cut (a hole, a notch or a corner cut
/// off a surface's edge), the cuts put back, each face as its surface was before; cuts in several
/// surfaces each repaired on its own. Freeform's X on a cut's edges runs it at once; in Features
/// mode it is a tool of its own on the Surfaces tab.
pub const REPAIR_SURFACE: Tool = Tool {
    id: "feature.repair_surface",
    version: 1,
    title: words::REPAIR_SURFACE,
    inputs: &[Input::new(
        "edges",
        words::CUTS_TO_FILL_BACK,
        Picks::EDGES,
        Count::AtLeast(1),
    )
    .prompt(words::CLICK_AN_EDGE_OF_EACH_CUT)
    .click(words::ADD_A_CUT)
    .shows(Shows::Removed)],
    params: &[],
    options: &[],
    sections: &[Section::new(
        "surface.input",
        cad_words::app::EMPTY,
        &[Item::Input("edges")],
    )
    .icon("repair-surface")],
};

/// Split Surface (Split Line by projection): a sketch's curves, swept square
/// to its plane, split the faces of one body they cross, the body staying
/// one. A click on a sketch (its curve in the view, its row in the tree) is
/// the sketch's, a face the faces', whichever box is ringed.
pub const SPLIT_SURFACE: Tool = Tool {
    id: "feature.split_surface",
    version: 1,
    title: words::SPLIT_SURFACE,
    inputs: &[
        Input::new("sketch", words::SKETCH, Picks::SKETCHES, Count::One)
            .prompt(words::CLICK_THE_SKETCH_WHOSE_CURVES_SPLIT)
            .click(words::PICK_THE_SKETCH)
            .moves_on()
            .together(&["faces"]),
        Input::new(
            "faces",
            words::FACES_TO_SPLIT,
            Picks::FACES,
            Count::AtLeast(1),
        )
        .rules(&[Rule::Distinct])
        .prompt(words::CLICK_THE_FACES_TO_SPLIT_THE)
        .click(words::ADD_OR_REMOVE_A_FACE)
        .together(&["sketch"]),
    ],
    params: &[],
    options: &[
        Opt::switch("extend", words::EXTEND_CURVES, false).tip(words::A_CURVE_THAT_STOPS_INSIDE_A)
    ],
    sections: &[
        Section::new(
            "split.sketch",
            cad_words::app::EMPTY,
            &[Item::Input("sketch")],
        )
        .icon("sketch"),
        Section::new(
            "split.faces",
            cad_words::app::EMPTY,
            &[Item::Input("faces")],
        )
        .icon("split-surface"),
        Section::new("split.options", words::OPTIONS, &[Item::Opt("extend")]),
    ],
};

/// What places an Axis, by its method: an input per method, each its set
/// and count, as an extrude's ends are; the first pick chooses the method
/// until the panel does (`Opt::inferred`).
const fn axis_refs(id: &'static str, set: Picks, count: Count, method: &'static [When]) -> Input {
    Input::new(id, words::REFERENCES, set, count)
        .prompt(words::CLICK_AN_EDGE_OR_LINE_TWO)
        .click(words::ADD_OR_REMOVE_A_REFERENCE)
        .only(method)
}

/// Reference Axis: along a line,
/// where two planes meet, a round face's or circle's axis, or through
/// two points.
pub const REF_AXIS: Tool = Tool {
    id: "feature.axis",
    version: 1,
    title: words::AXIS,
    inputs: &[
        axis_refs(
            "line",
            Picks::LINE,
            Count::One,
            &[When::Is("axis_method", &["line"])],
        ),
        axis_refs(
            "planes",
            Picks::PLANE,
            Count::Range(2..=2),
            &[When::Is("axis_method", &["two_planes"])],
        )
        .more(words::THEN_THE_OTHER_PLANE_OR_FLAT),
        axis_refs(
            "round",
            Picks::ROUND,
            Count::One,
            &[When::Is("axis_method", &["cylinder"])],
        ),
        axis_refs(
            "points",
            Picks::POINT,
            Count::Range(2..=2),
            &[When::Is("axis_method", &["two_points"])],
        )
        .more(words::THEN_THE_OTHER_VERTEX_OR_POINT),
    ],
    params: &[],
    options: &[Opt::one_of(
        "axis_method",
        words::PLACED_BY,
        &[
            Choice::new("line", words::LINE).tip(words::ALONG_A_STRAIGHT_EDGE_OR_A),
            Choice::new("two_planes", words::PLANES).tip(words::WHERE_TWO_PLANES_OR_FLAT_FACES),
            Choice::new("cylinder", words::ROUND).tip(words::A_ROUND_FACES_OR_A_CIRCULAR),
            Choice::new("two_points", words::POINTS).tip(words::THROUGH_TWO_VERTICES_OR_POINTS),
        ],
    )
    .inferred()],
    sections: &[
        Section::new(
            "refgeom.method",
            words::PLACED_BY,
            &[Item::Opt("axis_method")],
        ),
        Section::new(
            "refgeom.refs",
            cad_words::app::EMPTY,
            &[
                Item::Input("line"),
                Item::Input("planes"),
                Item::Input("round"),
                Item::Input("points"),
            ],
        )
        .icon("axis"),
    ],
};

/// What places a Point, by its method, as an Axis's.
const fn point_refs(id: &'static str, set: Picks, method: &'static [When]) -> Input {
    Input::new(id, words::REFERENCES, set, Count::One)
        .prompt(words::CLICK_A_VERTEX_A_CIRCLE_OR)
        .click(words::ADD_OR_REMOVE_A_REFERENCE)
        .only(method)
}

/// Reference Point: on a vertex, at a
/// circle's or arc's centre, or at a face's centre.
pub const REF_POINT: Tool = Tool {
    id: "feature.point",
    version: 1,
    title: words::POINT,
    inputs: &[
        point_refs(
            "vertex",
            Picks::POINT,
            &[When::Is("point_method", &["vertex"])],
        ),
        point_refs(
            "arc",
            Picks::ARCS,
            &[When::Is("point_method", &["arc_centre"])],
        ),
        point_refs(
            "face",
            Picks::END_AT,
            &[When::Is("point_method", &["face_centre"])],
        ),
    ],
    params: &[],
    options: &[Opt::one_of(
        "point_method",
        words::PLACED_BY,
        &[
            Choice::new("vertex", words::VERTEX).tip(words::ON_A_VERTEX_OR_A_POINT),
            Choice::new("arc_centre", words::ARC_CENTRE).tip(words::A_CIRCLES_OR_AN_ARCS_CENTRE),
            Choice::new("face_centre", words::FACE_CENTRE).tip(words::A_FACES_CENTRE),
        ],
    )
    .inferred()],
    sections: &[
        Section::new(
            "refgeom.method",
            words::PLACED_BY,
            &[Item::Opt("point_method")],
        ),
        Section::new(
            "refgeom.refs",
            cad_words::app::EMPTY,
            &[
                Item::Input("vertex"),
                Item::Input("arc"),
                Item::Input("face"),
            ],
        )
        .icon("select-points"),
    ],
};

/// Reference Plane (Plane):
/// up to three references in one box, how they place it a choice the
/// picks make until the panel does (`Opt::inferred`; which methods fit
/// them is the app's, `plane_could_fit`): offset from a plane or flat
/// face by the arrow, at an angle about an edge in it by the Angle
/// gizmo, through points, midway, normal to a curve, tangent to a face.
pub const REF_PLANE: Tool = Tool {
    id: "feature.plane",
    version: 1,
    title: words::PLANE,
    inputs: &[Input::new(
        "refs",
        words::REFERENCES,
        Picks::PLANE_REFS,
        Count::Range(1..=3),
    )
    .prompt(words::CLICK_PLANES_FACES_EDGES_OR_VERTICES)
    .click(words::ADD_OR_REMOVE_A_REFERENCE)],
    params: &[
        // its sign the side it goes (a minus typed, the arrow dragged
        // through)
        Param::length("offset", words::OFFSET, 20.0)
            .main()
            .handle(Handle::Arrow)
            .at(Place::Pick("refs"))
            .only(&[When::Is("plane_method", &["offset"])]),
        // its dot the plane's far side turned about the edge picked
        Param::angle("angle", words::ANGLE, 30.0)
            .main()
            .handle(Handle::Angle)
            .at(Place::Pick("refs"))
            .only(&[When::Is("plane_method", &["angle"])]),
    ],
    options: &[Opt::one_of(
        "plane_method",
        words::PLACED_BY,
        &[
            Choice::new("offset", words::OFFSET).tip(words::A_PLANE_OR_FLAT_FACE),
            Choice::new("angle", words::AT_AN_ANGLE).tip(words::A_PLANE_OR_FLAT_FACE_AND),
            Choice::new("three_points", words::THROUGH_THREE_POINTS).tip(words::THREE_VERTICES),
            Choice::new("parallel_through", words::PARALLEL_THROUGH_A_POINT)
                .tip(words::A_PLANE_OR_FLAT_FACE_AND_2),
            Choice::new("mid_plane", words::MID_PLANE)
                .tip(words::TWO_PARALLEL_PLANES_OR_FLAT_FACES),
            Choice::new("normal_to_curve", words::NORMAL_TO_A_CURVE)
                .tip(words::A_CURVE_AND_A_VERTEX_ON),
            Choice::new("line_and_point", words::THROUGH_A_LINE_AND_A_POINT)
                .tip(words::A_STRAIGHT_EDGE_AND_A_VERTEX),
            Choice::new("tangent", words::TANGENT_TO_A_FACE).tip(words::A_CURVED_FACE_AND_A_VERTEX),
        ],
    )
    .listed()
    .inferred()],
    sections: &[
        Section::new("plane.refs", cad_words::app::EMPTY, &[Item::Input("refs")]).icon("plane"),
        Section::new(
            "plane.method",
            words::PLACED_BY,
            &[Item::Opt("plane_method")],
        ),
    ],
};

#[cfg(test)]
mod component_pattern_tests {
    use super::*;
    use crate::Element;

    /// The component patterns' contracts: their boxes in
    /// the tool's order (the direction or axis, the components, Instances
    /// to Skip), what each takes, their values, and kept out of `ALL` until
    /// the conformance suite drives an assembly tool.
    #[test]
    fn the_component_patterns_contracts_are_their_boxes_in_order() {
        for t in [&LINEAR_COMPONENT_PATTERN, &CIRCULAR_COMPONENT_PATTERN] {
            let ids: Vec<&str> = t.inputs.iter().map(|i| i.id).collect();
            assert_eq!(ids[..3], ["along", "seeds", "skip"], "{}", t.title);
            let along = t.inputs[0].set;
            for takes in [Element::Plane, Element::Axis, Element::Component] {
                let want = takes != Element::Component;
                assert_eq!(along.check(&takes).is_ok(), want, "{} {takes:?}", t.title);
            }
            assert!(along.check(&Element::Point).is_err());
            assert!(t.inputs[1].set.check(&Element::Component).is_ok());
            assert!(t.inputs[2].optional);
            assert!(!crate::ALL.iter().any(|a| a.id == t.id), "{} in ALL", t.id);
        }
        let ids = |t: &Tool| t.params.iter().map(|p| p.id).collect::<Vec<_>>();
        assert_eq!(
            ids(&LINEAR_COMPONENT_PATTERN),
            ["spacing", "count", "spacing2", "count2"]
        );
        assert_eq!(LINEAR_COMPONENT_PATTERN.inputs[3].id, "across");
        assert_eq!(ids(&CIRCULAR_COMPONENT_PATTERN), ["angle", "count"]);
        assert_eq!(LINEAR_COMPONENT_PATTERN.inputs[0].label, "Direction 1");
        assert_eq!(CIRCULAR_COMPONENT_PATTERN.inputs[0].label, "Axis");
    }
}
