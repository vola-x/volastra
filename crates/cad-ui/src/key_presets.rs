//! The keys to start from (Get Started's and Settings › Keymap's
//! "Shortcuts as in"): the app's own three profiles (`key_layouts`), each a
//! whole layout, and another program's keys, the
//! same programs as the camera's presets (`navigation::Preset`). GPUI-free.
//!
//! Another program's preset is a layer between the app's defaults and the user's own
//! changes (`AppState::apply_keys`): a few commands given that program's
//! keys, the rest keeping the app's. Each entry is a command and all its
//! keys in its own context (`When::key_context`), as Settings sets them, so
//! a key taken from another command there leaves it; an empty list takes a
//! command's keys away where they would hide the preset's in a context
//! nested over it (New Sketch's S in a part hides a global S). A key that
//! is a command's in one context alone, not its own, is in
//! [`KeyPreset::keys_in`] (Plasticity's S: Scale in Freeform, New Sketch
//! staying on S in Features mode).
//!
//! The keys are each program's defaults as it ships them, from its own
//! documentation where it says them and from published shortcut lists
//! otherwise; a key no source gave is left as the app has it. Where a
//! program's key takes the app's from Zoom to Fit, the program's own
//! fit key is given (Fusion's F6), else Home, the key the Blender-like
//! programs view everything with.

use cad_words::ui::key_presets as words;

/// The keys a user can start from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KeyPreset {
    /// The app's own, for solid parts: what a new user has.
    Solids,
    /// The app's own, for surfaces and curves.
    Surfacing,
    /// The app's own, for sheet metal.
    SheetMetal,
    SolidWorks,
    Fusion,
    Onshape,
    Plasticity,
    Blender,
}

/// A command and every key it has in its context with the preset.
pub type Entry = (&'static str, &'static [&'static str]);

/// A keymap context, a command and every key it has there with the
/// preset, beside what it has in its own.
pub type EntryIn = (&'static str, &'static str, &'static [&'static str]);

/// The palette's keys: the app's two, which every preset keeps, and the
/// program's own.
const PALETTE_S: &[&str] = &["cmd-shift-p", "cmd-k", "s"];
const PALETTE_F: &[&str] = &["cmd-shift-p", "cmd-k", "f"];
const PALETTE_F3: &[&str] = &["cmd-shift-p", "cmd-k", "f3"];

impl KeyPreset {
    pub const ALL: [KeyPreset; 8] = [
        KeyPreset::Solids,
        KeyPreset::Surfacing,
        KeyPreset::SheetMetal,
        KeyPreset::SolidWorks,
        KeyPreset::Fusion,
        KeyPreset::Onshape,
        KeyPreset::Plasticity,
        KeyPreset::Blender,
    ];

    /// As Settings saves it (`Settings::keys`), the camera preset's id.
    pub fn id(self) -> &'static str {
        match self {
            // the app's one set of keys was saved as this before it had
            // profiles
            KeyPreset::Solids => "cad",
            KeyPreset::Surfacing => "surfacing",
            KeyPreset::SheetMetal => "sheet_metal",
            KeyPreset::SolidWorks => "solidworks",
            KeyPreset::Fusion => "fusion",
            KeyPreset::Onshape => "onshape",
            KeyPreset::Plasticity => "plasticity",
            KeyPreset::Blender => "blender",
        }
    }

    /// As the user reads it: the app's own by its product name and what
    /// the profile is for.
    pub fn name(self) -> &'static str {
        match self {
            KeyPreset::Solids => words::SOLIDS.text(),
            KeyPreset::Surfacing => words::SURFACING.text(),
            KeyPreset::SheetMetal => words::SHEET_METAL.text(),
            KeyPreset::SolidWorks => "SolidWorks",
            KeyPreset::Fusion => "Fusion",
            KeyPreset::Onshape => "Onshape",
            KeyPreset::Plasticity => "Plasticity",
            KeyPreset::Blender => "Blender",
        }
    }

    pub fn parse(id: &str) -> Option<KeyPreset> {
        KeyPreset::ALL.into_iter().find(|p| p.id() == id)
    }

    /// The app's own layout, whole; `None` for another program's keys, a
    /// layer over `builtin.rs`'s.
    pub fn layout(self) -> Option<crate::key_layouts::Part> {
        use crate::key_layouts::Part;
        match self {
            KeyPreset::Solids => Some(Part::Solids),
            KeyPreset::Surfacing => Some(Part::Surfacing),
            KeyPreset::SheetMetal => Some(Part::SheetMetal),
            _ => None,
        }
    }

    /// The commands this preset gives keys, each with all its keys there.
    pub fn keys(self) -> &'static [Entry] {
        match self {
            KeyPreset::Solids | KeyPreset::Surfacing | KeyPreset::SheetMetal => &[],
            // the app's views are SolidWorks' already (Ctrl+1 to 6, Ctrl+8,
            // the arrows); S is its Shortcut Bar, the commands at hand
            KeyPreset::SolidWorks => &[
                ("view.isometric", &["ctrl-7", "home"]),
                ("window.palette", PALETTE_S),
                ("sketch.new", &[]),
            ],
            // The published list: E, F fillet, H hole, M move, L, R, C, D, T, O,
            // P project, X construction, J joint, V visibility, S the
            // shortcuts box, F6 fit
            KeyPreset::Fusion => &[
                ("feature.fillet", &["f"]),
                ("view.fit", &["f6"]),
                ("selection.hide", &["v"]),
                ("feature.hole", &["h"]),
                ("feature.move_bodies", &["m"]),
                ("sketch.project", &["p"]),
                ("sketch.point", &[]),
                ("sketch.construction", &["x"]),
                ("window.palette", PALETTE_S),
                ("sketch.new", &[]),
                ("assembly.mate", &["j"]),
            ],
            // Onshape's help: Shift with S, E, W and F for Sketch, Extrude,
            // Revolve and Fillet; in a sketch L, G corner rectangle, C, D,
            // I coincident, T tangent, Q construction; N normal to
            KeyPreset::Onshape => &[
                ("sketch.new", &["shift-s"]),
                ("feature.extrude", &["shift-e"]),
                ("feature.revolve", &["shift-w"]),
                ("feature.fillet", &["shift-f"]),
                ("sketch.rectangle", &["g"]),
                ("view.normal_to", &["n"]),
                ("constraint.coincident", &["i"]),
                ("constraint.tangent", &["t"]),
                ("sketch.construction", &["q"]),
            ],
            // Plasticity's own keys, as its manual gives them for 2026.1, on the
            // app's command for each. As the app has them already: G Move, E
            // Extrude, B Fillet, L Loft, O Offset, J Join (Knit), Shift+P
            // Sweep, X Delete, Shift+X Delete Face, H Hide, Alt+H Unhide All,
            // 1 to 5 and Shift+1 to 4, and the keys inside Move, Rotate and
            // Scale. Among the drawing tools Plasticity gives Line alone a
            // key. A key the app made up that sits on one of Plasticity's
            // goes (Spline's C, Point's., Thicken's T, Cut's K, Mirror's M);
            // one that sits on nothing stays (Circle, Control Point Curve,
            // Bridge, Velar, Boundary, Extend Surface)
            KeyPreset::Plasticity => &[
                // R Rotate, Shift+D Duplicate (Ctrl+D is its Place, a copy
                // too: the app's own stays beside it), Alt+X Mirror
                ("transform.rotate", &["r"]),
                ("transform.duplicate", &["shift-d", "cmd-d"]),
                ("feature.mirror", &["alt-x"]),
                // Q Boolean, C Cut, Shift+I Imprint (Split Surface); T is
                // Trim's, so Thicken has none
                ("feature.combine", &["q"]),
                ("feature.cut_bodies", &["c"]),
                ("feature.split_surface", &["shift-i"]),
                ("feature.thicken", &[]),
                // Shift+A Line, the arcs losing A and Shift+A to it and to
                // Select All; = Dimension, Equal losing it; Ctrl+= Measure
                ("sketch.line", &["shift-a"]),
                ("sketch.spline", &[]),
                ("sketch.point", &[]),
                ("constraint.dimension", &["="]),
                ("evaluate.measure", &["cmd-="]),
                // A Select All, / Focus (Zoom to Selection), Space looks at
                // the selection square on (Normal To), Shift+R Repeat Last
                // Command, Revolve losing it
                ("selection.all", &["cmd-a", "a"]),
                ("view.fit_selection", &["/"]),
                ("view.normal_to", &["ctrl-8", "space"]),
                ("tool.repeat", &["shift-r"]),
                ("selection.show_all", &["alt-h"]),
                // F its command search; Fit keeps a key, Home (not
                // Plasticity's, which has none for it)
                ("window.palette", PALETTE_F),
                ("view.fit", &["home"]),
                ("view.isometric", &[]),
            ],
            // Blender's default keymap: G grab (Move's already, as
            // Plasticity's), S scale, Ctrl+B bevel, Shift+D duplicate, Alt+H
            // reveal, F3 search, Home view all
            KeyPreset::Blender => &[
                ("feature.scale", &["s"]),
                ("sketch.new", &[]),
                ("feature.fillet", &["ctrl-b"]),
                ("edit.duplicate", &["shift-d"]),
                ("selection.show_all", &["alt-h"]),
                ("window.palette", PALETTE_F3),
                ("view.fit", &["home"]),
                ("view.isometric", &[]),
            ],
        }
    }
}

impl KeyPreset {
    /// The keys this preset gives a command in a context that is not its
    /// own, where one key means two things by the mode: Plasticity's S is
    /// Scale, and the app's S New Sketch, which Freeform has none of. So S
    /// is Scale in a Freeform part and stays New Sketch in Features mode.
    pub fn keys_in(self) -> &'static [EntryIn] {
        match self {
            KeyPreset::Plasticity => &[(cad_commands::FREE_MODEL, "feature.scale", &["s"])],
            _ => &[],
        }
    }
}

/// What Get Started's Keys shows of a preset: the commands a new user
/// reaches for first, each with where its key applies and a short name;
/// the ones with a key there are shown, in this order.
pub const SHOWN: &[(&str, &str, cad_words::Msg)] = &[
    ("sketch.new", "model", words::SKETCH),
    ("feature.extrude", "model", words::EXTRUDE),
    ("feature.fillet", "model", words::FILLET),
    ("sketch.line", "sketch", words::LINE),
    ("sketch.rectangle", "sketch", words::RECTANGLE),
    ("sketch.circle", "sketch", words::CIRCLE),
    ("constraint.dimension", "sketch", words::DIMENSION),
    ("view.fit", "model", words::FIT),
    ("transform.move", "model", words::MOVE),
    ("window.palette", "model", words::SEARCH),
];
