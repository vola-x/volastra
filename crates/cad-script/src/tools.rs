//! What each feature tool is for, as an agent is told it:
//! a contract says what a tool takes and never why it would be used, so an
//! agent chose by a title alone. A line of what it makes and when another
//! tool is the one to use, an example, and other words for it. A tool put in
//! [`cad_tools::ALL`] does not compile until it has its row here.
//!
//! Also what there is no tool for, with what to do instead ([`NOT_HERE`]),
//! and the names a tool is asked by with something already chosen
//! ([`ALIASES`]: a chamfer is the fillet tool's).
//!
//! Every example in here was run as it is written.

use cad_tools::ALL;

/// What a tool is for.
#[derive(Clone, Copy, Debug)]
pub struct About {
    /// Its contract's id.
    pub id: &'static str,
    /// The heading it is listed under ([`KINDS`]).
    pub kind: Kind,
    /// What it makes, and when another tool is the one to use.
    pub what: &'static str,
    /// What an agent got wrong with it, or could not know; empty where
    /// nothing.
    pub mind: &'static str,
    /// `feature.make` of it, whole, after `tool=`.
    pub example: &'static str,
    /// Other words it is asked for by, besides its command's.
    pub words: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Solid,
    Change,
    Copy,
    Bodies,
    Surface,
    Reference,
    Sheet,
    /// Made no longer, or no part's.
    Not,
}

/// The headings, in the order they are listed.
pub const KINDS: &[(Kind, &str)] = &[
    (Kind::Solid, "Make a shape from a sketch, or cut one away"),
    (Kind::Change, "Change a solid's edges and faces"),
    (Kind::Copy, "Copies"),
    (Kind::Bodies, "Whole bodies"),
    (Kind::Surface, "Surfaces and curves"),
    (Kind::Reference, "Planes, axes and points"),
    (Kind::Sheet, "Sheet metal"),
];

const fn about(
    id: &'static str,
    kind: Kind,
    what: &'static str,
    mind: &'static str,
    example: &'static str,
    words: &'static str,
) -> About {
    About {
        id,
        kind,
        what,
        mind,
        example,
        words,
    }
}

/// Every tool of [`ALL`], in its order.
pub const ABOUT: &[About] = &[
    about(
        "feature.revolve",
        Kind::Solid,
        "Turn a sketch about an axis: shafts, knobs, bottles, domes, rings. operation=cut turns a groove.",
        "Draw the profile on one side of the axis, touching it for a shape with no hole through it. The axis can be a line of the sketch, \"Base:Geo0\", or \"Z Axis\".",
        "revolve profile=Half axis=\"Z Axis\" angle=360 name=Knob",
        "lathe turned sphere ball dome cone torus ring vase bottle wheel shaft round",
    ),
    about(
        "feature.fillet",
        Kind::Change,
        "Round edges with radius, or bevel them with type=chamfer size=.",
        "Do it after the shape is made and before a shell. A face picked stands for all its edges. If a big radius is refused, try a smaller one, or fewer edges at a time.",
        "fillet edges='{\"find\": {\"along\": \"z\", \"body\": \"Block\"}}' radius=5",
        "bevel round smooth soften rounded corner edge",
    ),
    about(
        "feature.cut_bodies",
        Kind::Bodies,
        "Cut bodies into pieces with a plane, a sketch, a face or a surface. To cut a sketch's shape out of a solid, use extrude operation=cut.",
        "Every piece is kept as a body of its own; `pieces` takes a point [x, y, z] on each piece to delete. Its cutter is given as inputs.tool, as tool= names the feature tool.",
        "cut_bodies inputs.tool=\"Right Plane\" bodies=Block",
        "split slice halve divide trim section in two",
    ),
    about(
        "feature.loft",
        Kind::Solid,
        "Join two or more profiles on different planes with one smooth shape: transitions, wings, handles, funnels.",
        "Give the profiles in order from one end to the other. Between open curves or edges it makes a surface: result=surface.",
        "loft profiles='[\"Low\", \"Mid\", \"High\"]' name=Funnel",
        "transition morph between profiles wing hull duct funnel",
    ),
    about(
        "feature.extrude",
        Kind::Solid,
        "Push a sketch, one region of it or a flat face straight out. Most parts start with it. operation=cut takes the shape away: pockets, slots, holes of any size.",
        "It goes the way the sketch's plane faces, and a negative distance goes the other way: a cut from a sketch on a face needs a negative distance. With no operation it cuts where it starts inside a body and adds elsewhere, so say which.",
        "extrude profile=Base distance=12 operation=add name=Block",
        "pad boss pocket slot push pull box cube block cylinder plate rod bar prism raise emboss engrave",
    ),
    about(
        "feature.boundary",
        Kind::Surface,
        "A surface through curves in one direction (first), or in two that cross (first and second). For a hole with edges all round it, use velar.",
        "It takes curves, not whole sketches: \"RailA:Geo0\" is a sketch's first (sketch.get lists them). Curves in two directions must meet at their crossings.",
        "boundary first='[\"RailA:Geo0\", \"RailB:Geo0\"]' second='[\"SideA:Geo0\", \"SideB:Geo0\"]'",
        "patch coons network curves skin",
    ),
    about(
        "feature.bridge_curve",
        Kind::Not,
        "Makes no new curves: draw a spline with sketch.make on=space.",
        "",
        "",
        "",
    ),
    about(
        "feature.base_flange",
        Kind::Sheet,
        "Start a sheet metal body: a closed sketch is a flat plate, an open one a strip bent at each of its corners.",
        "k, the K-factor, must be given: it sets every length in the flat pattern. 0.44 is usual for steel with a radius near its thickness.",
        "base_flange profile=Plate sheet_thickness=1.5 radius=1.5 k=0.44 name=Panel",
        "sheet metal bracket enclosure bent folded",
    ),
    about(
        "feature.edge_flange",
        Kind::Sheet,
        "Bend a wall up from an edge of a sheet metal body.",
        "Pick a straight edge of the sheet's face. A radius of 0 takes the sheet's own.",
        "edge_flange edges='{\"find\": {\"along\": \"y\", \"z\": 1.5, \"largest\": 1}}' length=20 angle=90",
        "wall tab lip side bend",
    ),
    about(
        "feature.hem",
        Kind::Sheet,
        "Fold an edge of a sheet metal body back on itself.",
        "",
        "hem edges='{\"find\": {\"along\": \"x\", \"z\": 1.5, \"largest\": 1}}' length=8",
        "fold safe edge",
    ),
    about(
        "feature.normal_cut",
        Kind::Sheet,
        "Cut a sketch's outline square through a sheet metal body, on round its bends.",
        "",
        "normal_cut profile=Window",
        "hole opening in sheet",
    ),
    about(
        "feature.break_corner",
        Kind::Sheet,
        "Take off a sheet metal body's outside corners: bevelled, rounded or notched.",
        "Pick the short edges through the sheet's thickness.",
        "break_corner edges='{\"find\": {\"along\": \"z\", \"length\": 1.5, \"first\": 1}}' size=3 corner_kind=round",
        "round corner of sheet",
    ),
    about(
        "feature.corner_relief",
        Kind::Sheet,
        "Cut the relief where two bends of a sheet metal body meet.",
        "Pick the short edge through the sheet's thickness at the flat panel's corner, between the two bends: not the bends.",
        "corner_relief corners='{\"find\": {\"along\": \"z\", \"near\": [35, -20, 0], \"first\": 1}}' relief_shape=circular relief_size=4",
        "",
    ),
    about(
        "feature.bend_notch",
        Kind::Sheet,
        "Notch a sheet metal body's flat pattern at the ends of its bend lines, to line the bend up by.",
        "",
        "bend_notch bends='{\"find\": {\"form\": \"cylinder\", \"first\": 1}}' all_bends=true",
        "marks",
    ),
    about(
        "feature.sketched_bend",
        Kind::Sheet,
        "Bend a flat panel of a sheet metal body along a line drawn on it.",
        "The sketch holds one straight line. A radius of 0 takes the sheet's own.",
        "sketched_bend profile=Line angle=45",
        "fold crease",
    ),
    about(
        "feature.jog",
        Kind::Sheet,
        "Step a flat panel of a sheet metal body with two opposite bends at a line drawn on it.",
        "The sketch holds one straight line. A radius of 0 takes the sheet's own.",
        "jog profile=Line jog_offset=10",
        "offset step joggle",
    ),
    about(
        "feature.tab",
        Kind::Sheet,
        "Add a sketch's outline to a flat panel of a sheet metal body, at its thickness.",
        "The outline must touch the panel it is drawn on.",
        "tab profile=Lug",
        "lug tongue ear",
    ),
    about(
        "feature.closed_corner",
        Kind::Sheet,
        "Make two flanges of a sheet metal body meet at a corner.",
        "Pick a flange's flat face for every corner it has, or the narrow face at one end.",
        "closed_corner faces='{\"find\": {\"normal\": \"x\", \"near\": [100, 60, 20], \"first\": 1}}' corner_meet=overlap gap=0.5",
        "box corner seal",
    ),
    about(
        "feature.velar",
        Kind::Surface,
        "Fill an opening with a smooth surface: the edges all round a hole, or two chains of edges to join across a gap.",
        "contact=tangent or curvature makes it run on from the faces beside its edges. guides are curves and points inside for it to pass through. Knit it to the rest to close a solid.",
        "velar edges='[\"Edge1\", \"Edge2\", \"Edge3\", \"Edge4\"]' contact=tangent",
        "fill patch cap close hole blend fairing smooth",
    ),
    about(
        "feature.knit",
        Kind::Surface,
        "Join surfaces that meet into one, and into a solid where they close a volume.",
        "Surfaces that close no volume are refused unless knit_result=surface. If it says edges are left open where you meant it closed, there is a gap there: extend or remake them.",
        "knit surfaces='[\"Skin\", \"Lid\"]' knit_result=surface",
        "sew stitch make solid watertight close volume",
    ),
    about(
        "feature.sweep",
        Kind::Solid,
        "Carry a profile along a path: pipes, wires, handles, mouldings, gutters. operation=cut runs a groove along it.",
        "The path starts on the profile's plane and is another sketch or model edges end to end. It is refused where the path turns tighter than the profile is wide.",
        "sweep profile=Section path=Route name=Pipe",
        "pipe tube hose wire cable rail moulding coil spring helix",
    ),
    about(
        "feature.draft",
        Kind::Change,
        "Lean faces by an angle from a plane, so a moulded part comes out of its mould.",
        "neutral is where the faces keep their size.",
        "draft neutral=\"Top Plane\" faces='{\"find\": {\"kind\": \"face\", \"normal\": \"x\", \"body\": \"Block\"}}' angle=2",
        "taper slope tilt lean mould",
    ),
    about(
        "feature.shell",
        Kind::Change,
        "Hollow a solid out to walls of one thickness, open at the faces picked.",
        "Round the outside first: the inside then follows. Walls thicker than a round's radius may not fit.",
        "shell faces='{\"find\": {\"normal\": \"z\", \"largest\": 1, \"body\": \"Block\"}}' thickness=2",
        "hollow empty wall box case enclosure cup container",
    ),
    about(
        "feature.projected_curve",
        Kind::Surface,
        "A curve in space where two sketches on crossing planes meet: one gives its shape from above, the other from the side.",
        "Its edges are named on it, \"Wire:Edge1\". For a curve through points in space, sketch.make on=space.",
        "projected_curve sketches='[\"Plan\", \"Side\"]' name=Wire",
        "3d curve space rail",
    ),
    about(
        "feature.thicken",
        Kind::Surface,
        "Make a surface a solid of one thickness.",
        "",
        "thicken bodies=Skin thickness=2",
        "give thickness offset solid",
    ),
    about(
        "feature.offset_surface",
        Kind::Surface,
        "A surface a distance from faces picked of any body; distance=0 copies them.",
        "A positive distance goes the way the face looks, out of a solid.",
        "offset_surface faces='{\"find\": {\"normal\": \"z\", \"largest\": 1, \"body\": \"Block\"}}' distance=5",
        "parallel copy face",
    ),
    about(
        "feature.extend_surface",
        Kind::Surface,
        "Carry a surface on past its open edges.",
        "",
        "extend_surface edges=\"Skin:Edge1\" distance=10",
        "longer grow",
    ),
    about(
        "feature.delete_face",
        Kind::Change,
        "Take faces out of a body: delete_option=patch heals over a fillet or a hole, fill closes the gap with a surface, delete leaves it open.",
        "To make a feature go, feature.delete is better: this adds a step on top.",
        "delete_face faces='{\"find\": {\"form\": \"cylinder\", \"first\": 1}}' delete_option=patch",
        "remove heal simplify defeature",
    ),
    about(
        "feature.repair_surface",
        Kind::Surface,
        "Put a face back as it was before a hole, a notch or a corner was cut from it: an edge of each cut.",
        "",
        "repair_surface edges=\"Skin:Edge5\"",
        "untrim restore",
    ),
    about(
        "feature.split_surface",
        Kind::Surface,
        "Split faces along a sketch's curves, the body staying one: to give part of a face its own edge to use.",
        "The curves must cross the face from edge to edge, or extend=true carries them on.",
        "split_surface sketch=Line faces='{\"find\": {\"normal\": \"z\", \"largest\": 1, \"body\": \"Block\"}}'",
        "imprint divide",
    ),
    about(
        "feature.axis",
        Kind::Reference,
        "An axis along an edge, through a round face, where two planes meet or through two points. X Axis, Y Axis and Z Axis are there already.",
        "",
        "axis axis_method=cylinder round='{\"find\": {\"form\": \"cylinder\", \"first\": 1}}' name=Bore",
        "centreline",
    ),
    about(
        "feature.point",
        Kind::Reference,
        "A point on a corner, or at the centre of a circle, an arc or a face.",
        "",
        "point point_method=face_centre face='{\"find\": {\"normal\": \"z\", \"largest\": 1, \"body\": \"Block\"}}'",
        "centre",
    ),
    about(
        "feature.plane",
        Kind::Reference,
        "A plane to sketch on where none is: offset from another, at an angle to it, or square to a curve. Front Plane, Top Plane and Right Plane are there already.",
        "A flat face can be sketched on as it is: a sketch's `on` takes it.",
        "plane refs=\"Top Plane\" plane_method=offset offset=30 name=Upper",
        "datum work offset height level",
    ),
    about(
        "feature.mirror",
        Kind::Copy,
        "Copy features, or whole bodies with of=bodies, to the other side of a plane.",
        "Mirrored features must land on a body, as what they copy did. Draw half, then mirror the body, for a symmetric part.",
        "mirror of=bodies bodies=Block plane=\"Right Plane\"",
        "symmetric other side reflect half",
    ),
    about(
        "feature.combine",
        Kind::Bodies,
        "Join bodies into one, take some from another, or keep what they share.",
        "An extrude joins the bodies it touches by itself: this is for bodies kept apart (merge=false).",
        "combine main=Block bodies=Post combine=subtract",
        "boolean union fuse merge difference intersection",
    ),
    about(
        "feature.delete_body",
        Kind::Bodies,
        "Take whole bodies out of the part, as a step that can be suppressed.",
        "",
        "delete_body bodies=Post",
        "remove",
    ),
    about(
        "feature.hole",
        Kind::Change,
        "Drill a hole for a metric screw, M2 to M24: clearance, counterbored, countersunk or tapped. For any other diameter, sketch a circle and use extrude operation=cut.",
        "size is the screw's, not the hole's: an M6 clearance hole is 6.6 mm. A tapped hole is drilled at the tap's size, with no thread modelled. Place it by a face and a point on it, or by a sketch of points for several.",
        "hole positions='[{\"find\": {\"normal\": \"z\", \"largest\": 1, \"body\": \"Block\"}, \"at\": [20, 0, 12]}]' hole=counterbore size=M5",
        "bolt screw drill bore tap thread clearance fastener",
    ),
    about(
        "feature.linear_pattern",
        Kind::Copy,
        "Copy features, or whole bodies with of=bodies, in a row; second=true makes a grid.",
        "count includes the original. A negative spacing goes the other way along direction.",
        "linear_pattern features=Bolt direction=\"X Axis\" spacing=20 count=3",
        "row grid repeat several rectangular",
    ),
    about(
        "feature.circular_pattern",
        Kind::Copy,
        "Copy features, or whole bodies with of=bodies, round an axis.",
        "count includes the original, and is spread over angle.",
        "circular_pattern features=Bolt axis=\"Z Axis\" count=6",
        "ring radial polar around bolt circle teeth gear spokes",
    ),
    about(
        "feature.move_bodies",
        Kind::Bodies,
        "Move or turn bodies, or copy them with copy=true.",
        "how=translate takes dx, dy and dz; how=rotate takes about=x, y or z and angle. To move what a sketch made, change the sketch instead.",
        "move_bodies bodies=Post how=translate dx=30",
        "translate shift rotate position duplicate place",
    ),
    about(
        "feature.scale",
        Kind::Bodies,
        "Make bodies larger or smaller by a factor. To change one size, change its dimension instead.",
        "",
        "scale bodies=Post factor=1.5 scale_about=origin",
        "resize bigger smaller",
    ),
    about(
        "feature.import",
        Kind::Bodies,
        "Bring a STEP file's bodies, or another part's, into this part. To open a file as a part of its own, doc.open.",
        "",
        "import file=/path/to/bracket.step",
        "load file external",
    ),
    about(
        "assembly.mate",
        Kind::Not,
        "An assembly's: mate.make.",
        "",
        "",
        "",
    ),
];

const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

// Every tool of ALL has its row in ABOUT, in ALL's order: a tool added does
// not compile until it says what it is for (as `script::SCRIPTED` has it).
const _: () = {
    assert!(
        ABOUT.len() == ALL.len(),
        "cad_script::tools::ABOUT must have a row for each tool of cad_tools::ALL, in its order: say what the tool is for"
    );
    let mut i = 0;
    while i < ALL.len() {
        assert!(
            same(ABOUT[i].id, ALL[i].id),
            "cad_script::tools::ABOUT must have a row for each tool of cad_tools::ALL, in its order: say what the tool is for"
        );
        i += 1;
    }
};

/// What the tool `id` is for, by its contract's id or without its area.
pub fn about_tool(id: &str) -> Option<&'static About> {
    ABOUT
        .iter()
        .find(|a| a.id == id || a.id.strip_prefix("feature.") == Some(id))
}

/// A name a tool is asked by with something of it chosen: the name, the tool
/// and the option it sets. The app starts a tool under these names too
/// (`cad_tools::STARTED_AS`), so an agent that has seen the app asks by
/// them.
pub const ALIASES: &[(&str, &str, &str, &str)] = &[
    ("chamfer", "fillet", "type", "chamfer"),
    ("extruded_cut", "extrude", "operation", "cut"),
    ("cut_extrude", "extrude", "operation", "cut"),
    ("surface_extrude", "extrude", "result", "surface"),
    ("cut_revolve", "revolve", "operation", "cut"),
    ("surface_revolve", "revolve", "result", "surface"),
    ("cut_sweep", "sweep", "operation", "cut"),
    ("surface_sweep", "sweep", "result", "surface"),
    ("cut_loft", "loft", "operation", "cut"),
    ("surface_loft", "loft", "result", "surface"),
];

/// The tool an alias stands for, and the option it sets.
pub fn alias(name: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let name = name.trim().to_lowercase().replace([' ', '-'], "_");
    ALIASES
        .iter()
        .find(|(a, ..)| *a == name)
        .map(|(_, tool, option, choice)| (*tool, *option, *choice))
}

/// Something an agent asks for that has no tool of its name: the words it is
/// asked by, and what to do.
#[derive(Clone, Copy, Debug)]
pub struct NotHere {
    pub name: &'static str,
    pub words: &'static str,
    pub instead: &'static str,
}

/// What there is no tool for, and what makes it.
pub const NOT_HERE: &[NotHere] = &[
    NotHere {
        name: "box or cube",
        words: "box cube block cuboid primitive brick",
        instead: "a rectangle in sketch.make, then feature.make tool=extrude",
    },
    NotHere {
        name: "cylinder",
        words: "cylinder rod disc disk primitive",
        instead: "a circle in sketch.make, then feature.make tool=extrude",
    },
    NotHere {
        name: "sphere",
        words: "sphere ball primitive",
        instead: "a closed half circle in sketch.make on the Front Plane, an arc and the line between its ends on the Z axis, then feature.make tool=revolve axis=\"Z Axis\"",
    },
    NotHere {
        name: "cone",
        words: "cone primitive",
        instead: "a triangle beside the axis, then tool=revolve; or tool=extrude with draft=<degrees>",
    },
    NotHere {
        name: "torus",
        words: "torus donut doughnut ring primitive o-ring",
        instead: "a circle beside the axis in sketch.make on the Front Plane, then tool=revolve axis=\"Z Axis\"",
    },
    NotHere {
        name: "helix",
        words: "helix helical spiral coil spring screw auger thread",
        instead: "work out points along it, 16 or more a turn, draw them with sketch.make on=space shapes='[{\"spline\": {\"through\": [[x, y, z], ...]}}]', and sweep a profile along that",
    },
    NotHere {
        name: "modelled screw thread",
        words: "thread threaded screw cosmetic",
        instead: "tool=hole hole=tapped drills at the tap's size and models no thread, which is enough for a drawing or a machinist; a thread that must be printed is a sweep along a helix",
    },
    NotHere {
        name: "hole of any diameter",
        words: "hole diameter custom size bore imperial",
        instead: "tool=hole has metric screw sizes only: draw a circle with sketch.make on the face, then tool=extrude operation=cut end=through_all distance=-1",
    },
    NotHere {
        name: "text on a part",
        words: "text letter lettering engrave emboss logo font label write number",
        instead: "{\"text\": \"ABC\", \"at\": [x, y], \"height\": 8} is a shape of sketch.make: draw it on the face, then tool=extrude, operation=add to raise it or operation=cut and a negative distance to engrave it",
    },
    NotHere {
        name: "wrap onto a round face",
        words: "wrap emboss curved cylinder scribe",
        instead: "there is no wrap: sketch on a plane beside the face, and extrude with end=up_to_surface end_face=<the round face>, which suits a narrow piece of the face",
    },
    NotHere {
        name: "rib or web",
        words: "rib web gusset stiffener",
        instead: "draw its outline closed on a plane through its middle, then tool=extrude end=mid_plane operation=add",
    },
    NotHere {
        name: "sketch offset",
        words: "offset outline inset parallel curve sketch",
        instead: "sketch.make has no offset: draw the second outline at its own size, and hold it with distances. For a wall all round, tool=shell, or tool=extrude result=thin",
    },
    NotHere {
        name: "pattern along a curve",
        words: "pattern curve path along follow chain",
        instead: "there is none: make each copy with tool=move_bodies copy=true, at places worked out along the curve",
    },
    NotHere {
        name: "bend, flex or twist of a solid",
        words: "flex bend deform twist",
        instead: "there is none for a solid: loft through profiles that are each turned a little, or sweep along the bent path",
    },
    NotHere {
        name: "guide curves for a sweep",
        words: "guide sweep rail",
        instead: "a sweep takes none yet: use tool=loft with guides, its profiles along the path",
    },
    NotHere {
        name: "gear",
        words: "gear tooth teeth sprocket cog spline",
        instead: "draw one tooth's gap as a closed sketch, cut it with tool=extrude operation=cut, then tool=circular_pattern features=<the cut> axis=\"Z Axis\" count=<teeth>",
    },
];

/// The tools a part can be made with, under their headings: each by its id
/// and what it is for. What the skill and `tool.list` say.
pub fn listed() -> String {
    let mut out = String::new();
    for (kind, heading) in KINDS {
        out.push_str(heading);
        out.push('\n');
        for a in ABOUT.iter().filter(|a| a.kind == *kind) {
            let id = a.id.strip_prefix("feature.").unwrap_or(a.id);
            out.push_str(&format!("  {id:<17} {}\n", a.what));
        }
    }
    out
}
