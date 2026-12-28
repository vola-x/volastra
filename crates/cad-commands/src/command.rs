use cad_brand::pdm;
use cad_words::commands_crate::command as words;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fmt;

/// Dotted, lowercase, stable: `area.verb`. Used in keymaps and scripts, so
/// renaming one is a breaking change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CommandId(pub &'static str);

impl fmt::Display for CommandId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    File,
    Edit,
    View,
    Selection,
    Sketch,
    Constraint,
    Feature,
    Window,
    Debug,
    /// Drawing views, sheets and their tools.
    Drawing,
    /// Dimensions, notes and marks on a drawing.
    Annotate,
    /// Components and mates.
    Assembly,
    /// What an extension adds: opening its modes, its actions.
    Extension,
    /// The PDM: shown only while it is on.
    Pdm,
    /// What panels, dialogs and scripts run (`drawing.set`): commands so
    /// there is one path, but not things to search for.
    Internal,
}

impl Category {
    /// The name the palette shows beside a command: the UI's word for
    /// the group (a constraint is a relation), never
    /// the enum's.
    pub fn label(self) -> &'static str {
        match self {
            Category::File => words::FILE.text(),
            Category::Edit => words::EDIT.text(),
            Category::View => words::VIEW.text(),
            Category::Selection => words::SELECTION.text(),
            Category::Sketch => words::SKETCH.text(),
            Category::Constraint => words::RELATION.text(),
            Category::Feature => words::FEATURE.text(),
            Category::Window => words::WINDOW.text(),
            Category::Debug => words::DEBUG.text(),
            Category::Drawing => words::DRAWING.text(),
            Category::Annotate => words::ANNOTATION.text(),
            Category::Assembly => words::ASSEMBLY.text(),
            Category::Extension => words::EXTENSION.text(),
            Category::Pdm => pdm!(),
            Category::Internal => "",
        }
    }
}

/// Predicate over the UI state deciding whether a command is available.
/// Kept as data so palettes and keymaps can evaluate it without closures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Always,
    DocumentOpen,
    /// The model shows in 3D: a part, an assembly or an extension's tab,
    /// whose camera the view commands turn (Isometric, Front, Normal To,
    /// Perspective, ...). Never a drawing, whose sheet has no camera to
    /// turn: there they would do nothing. Its keys are
    /// global, so in a drawing the key does nothing.
    View3d,
    /// A sketch is being edited.
    SketchActive,
    /// A sketch is being edited, or a drawing is open, whose sketches a
    /// relation picks in.
    SketchOrDrawing,
    /// What Copy, Paste and Duplicate work on: a sketch's
    /// curves, a part's or a drawing's, a drawing's items, or an assembly's
    /// components. Its keys are global, so a part's
    /// sketch (keymap context `sketch`), a drawing (`drawing`) and an
    /// assembly (`assembly`) all reach them; in the model the key does
    /// nothing.
    Clipboard,
    /// What Cut works on: [`When::Clipboard`]'s but an assembly's
    /// components, which are copied and deleted, never cut (a cut
    /// component would lose its mates on the way).
    Cuttable,
    /// No sketch is being edited (modelling mode).
    ModelMode,
    /// [`When::ModelMode`] with its keys in the global block, so they
    /// reach an assembly too, whose keymap context does not nest the
    /// model's: Rebuild, greyed with why while a sketch is open.
    Modelling,
    /// A sketch's drawing tools (Line, Circle, ...): in a part, sketching
    /// or modelling (where one starts a sketch and is active once it
    /// opens), and in a drawing, whose sketches take them.
    /// Never in an assembly or an extension's tab, which have no
    /// sketches. Its keys are global: the
    /// assembly's and extension's contexts do not hold it, so there the
    /// key does nothing.
    SketchTool,
    /// A drawing tool a 3D sketch has (Line, Spline, Control Point Curve,
    /// Bridge, the arcs, Point): [`When::SketchTool`]'s, and in Freeform too,
    /// where it draws on the Curves in the model.
    /// [`When::SketchTool`]'s others are not offered there.
    CurveTool,
    /// A relation the Curves take in Freeform as a 3D sketch does
    /// (Coincident, Tangent, Equal Curvature, Perpendicular, Horizontal,
    /// Vertical): [`When::SketchOrDrawing`]'s, and in Freeform. Its keys are
    /// the sketch's.
    CurveRelation,
    /// [`When::SketchActive`]'s, and in Freeform, on the Curves: Automode
    /// Dimension, Point on Entity, Flow and the snap switches. Its keys are
    /// the sketch's.
    SketchOrCurves,
    /// A part is the active document, modelling or sketching in it: the
    /// tree's Show and Hide of other sketches while one is open. Its keys are the model's: in a sketch it runs from
    /// menus only.
    PartOpen,
    /// Modelling mode, or the start page with a part open (Make Drawing
    /// names its part there).
    ModelOrStart,
    /// Sketch mode with at least one sketch entity selected.
    SketchSelection,
    /// Model mode with a non-empty selection.
    ModelSelection,
    /// Model mode with something selected that Zoom to Selection takes: a
    /// face or something whole, not edges and vertices alone.
    ZoomableSelection,
    /// A drawing is the active document.
    DrawingActive,
    /// A drawing with something selected.
    DrawingSelection,
    /// A sheet template's own tab: its Field, Picture…,
    /// Projection Symbol and Template Properties….
    TemplateActive,
    /// A drawing's tab but a sheet template's: what needs a model or
    /// names a template to use (Model View, Sheet Template…, Reload).
    DrawingNotTemplate,
    /// Modelling a part (not an assembly): sketches and features.
    PartModel,
    /// A part's model, an algorithmic part's too: what
    /// reads the part as built and changes none of it (Time Rebuild).
    AnyPart,
    /// [`When::PartModel`] in a part in Features mode: what has
    /// a timeline to work on (New Sketch, the rollback bar, Suppress, sheet
    /// metal), never offered in Freeform, whose engine refuses it.
    FeaturesPart,
    /// [`When::PartModel`] in a part in Freeform: Convert to Features.
    FreePart,
    /// Where the selection filter applies (everywhere a click selects now):
    /// a part's model in Features mode or Freeform, a running tool's boxes,
    /// a sketch, an algorithmic part and an assembly; not while a sketch's
    /// plane is chosen, nor in a drawing or an extension's tab. Its keys,
    /// its pane and the filter itself go by the one rule
    /// (`OpenDocument::select_filter_applies`); its keys are the global
    /// block's, so a sketch's and an assembly's contexts reach them.
    SelectFilter,
    /// [`When::PartModel`] with a material or finish selected, its panel
    /// open (keymap context [`LOOK_SELECTED`]): Duplicate Material's ⌘D,
    /// which is Duplicate's elsewhere in the model.
    LookSelected,
    /// An algorithmic part is the active document (keymap
    /// context [`ALGO_MODEL`]): Run Script. A part's sketches and features
    /// do not apply there, its script making them; the view, Measure and
    /// the rest of what looks at a part do.
    AlgoActive,
    /// [`When::AlgoActive`] while its script runs (keymap context
    /// [`ALGO_RUNNING`]): Stop Script's Esc, which is the model's elsewhere.
    AlgoRunning,
    /// An assembly is the active document (keymap context `assembly`).
    AssemblyActive,
    /// An assembly with something selected.
    AssemblySelection,
    /// [`When::AssemblySelection`], or a virtual part's or sub-assembly's
    /// own tab, which is what it is about there (Save to Its Own File…).
    AssemblySelectionOrVirtual,
    /// The Mate tool runs (keymap context `assembly.mate`).
    MateTool,
    /// A part's feature tool runs (Extrude, Fillet, Revolve, ...): its
    /// options, OK and Cancel (keymap context `model.tool`, nested in the
    /// model's as the Mate's is in the assembly's, so the view's and the
    /// part's other keys still reach it).
    FeatureTool,
    /// Move, Rotate, Scale or Duplicate runs: its
    /// Orientation and Pivot, W, V and Alt+V (keymap context
    /// `model.tool.transform`, nested in the feature tool's, where W is a
    /// tool's Cut).
    Transform,
    /// A tool whose way can be picked runs in Freeform (Extrude's Direction): X, Y and Z set it
    /// along the part's axis (keymap context `model.tool.free`, nested in the feature tool's, so a
    /// tool's keys and the model's still apply where its own do not). Not in Features mode, where a
    /// profile goes square to its sketch.
    FreeDirection,
    /// An extension's tab is the active one (keymap context `extension`):
    /// its actions; part tools do not apply.
    ExtensionActive,
    /// A motion shows in the extension's tab (a flight played, its bar at
    /// the foot of the view): Space plays or pauses it, and with none
    /// does nothing, silently (a key whose command does not apply where
    /// it is pressed).
    MotionShowing,
    /// The PDM is on (Settings › the PDM): its commands show
    /// and run only then.
    PdmOn,
    /// A drawing tool runs; its modifier keys (keymap context
    /// `drawing.<tool>`: `dimension`, `section`, `projected`,
    /// `model_view`, `note`, `reattach`).
    DrawingTool(DrawingTool),
}

/// The drawing tools with keys of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DrawingTool {
    Dimension,
    Section,
    Projected,
    ModelView,
    Note,
    Reattach,
}

impl DrawingTool {
    pub const ALL: [DrawingTool; 6] = [
        DrawingTool::Dimension,
        DrawingTool::Section,
        DrawingTool::Projected,
        DrawingTool::ModelView,
        DrawingTool::Note,
        DrawingTool::Reattach,
    ];

    /// The keymap context while the tool runs.
    pub fn context(self) -> &'static str {
        match self {
            DrawingTool::Dimension => "drawing.dimension",
            DrawingTool::Section => "drawing.section",
            DrawingTool::Projected => "drawing.projected",
            DrawingTool::ModelView => "drawing.model_view",
            DrawingTool::Note => "drawing.note",
            DrawingTool::Reattach => "drawing.reattach",
        }
    }
}

/// Snapshot of the state predicates are evaluated against.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommandContext {
    pub document_open: bool,
    pub sketch_active: bool,
    pub selection_count: usize,
    /// The selection holds a face or something whole, not edges and
    /// vertices alone (`When::ZoomableSelection`).
    pub zoomable_selection: bool,
    /// A drawing is the active document (part commands do not apply).
    pub drawing_active: bool,
    /// That drawing is a sheet template's own.
    pub template_active: bool,
    pub drawing_tool: Option<DrawingTool>,
    /// The start page shows and some part is open.
    pub start_with_part: bool,
    /// An assembly is the active document: part tools do not
    /// apply.
    pub assembly_active: bool,
    /// The Mate tool runs in it.
    pub mate_tool: bool,
    /// A feature tool runs in the part showing (`When::FeatureTool`).
    pub feature_tool: bool,
    /// Move, Rotate, Scale or Duplicate runs in it (`When::Transform`).
    pub transform_tool: bool,
    /// A tool whose way can be picked (Extrude's Direction) runs in it in
    /// Freeform (`When::FreeDirection`).
    pub free_direction: bool,
    /// An extension's tab is the active one: part commands do
    /// not apply, view commands move its view.
    pub extension_active: bool,
    /// A motion shows in that tab (`When::MotionShowing`).
    pub motion_showing: bool,
    /// The PDM is on.
    pub pdm_on: bool,
    /// The part showing is in Freeform: [`When::FeaturesPart`]
    /// does not hold, [`When::FreePart`] does.
    pub free_part: bool,
    /// The selection filter applies in the part showing
    /// ([`When::SelectFilter`]).
    pub select_filter: bool,
    /// A material or finish is selected in the part showing, its panel
    /// open (`When::LookSelected`).
    pub look_selected: bool,
    /// An algorithmic part is the active document: its
    /// script makes its sketches and features, so a part's tools for them
    /// do not apply.
    pub algo_active: bool,
    /// Its script runs (`When::AlgoRunning`).
    pub algo_running: bool,
    /// The part or the assembly showing is virtual, kept in the file of the
    /// assembly it is in (`When::AssemblySelectionOrVirtual`).
    pub virtual_active: bool,
}

impl CommandContext {
    /// The Curves of a part in Freeform are where the sketch's tools and
    /// relations go: the part showing, in Freeform, its model.
    pub fn curves(&self) -> bool {
        self.document_open
            && self.free_part
            && !self.drawing_active
            && !self.assembly_active
            && !self.extension_active
    }
}

impl When {
    pub fn holds(self, ctx: &CommandContext) -> bool {
        match self {
            When::Always => true,
            When::DocumentOpen => ctx.document_open,
            When::View3d => ctx.document_open && !ctx.drawing_active,
            When::SketchActive => ctx.document_open && ctx.sketch_active,
            When::SketchOrDrawing | When::Cuttable => {
                ctx.document_open && (ctx.sketch_active || ctx.drawing_active)
            }
            When::Clipboard => {
                ctx.document_open
                    && (ctx.sketch_active || ctx.drawing_active || ctx.assembly_active)
            }
            When::ModelMode => {
                ctx.document_open
                    && !ctx.sketch_active
                    && !ctx.drawing_active
                    && !ctx.extension_active
            }
            When::Modelling => When::ModelMode.holds(ctx),
            When::CurveTool => {
                ctx.document_open
                    && !ctx.assembly_active
                    && !ctx.extension_active
                    && !ctx.algo_active
            }
            // a sketch's tools a 3D sketch lacks: Freeform has no sketch
            When::SketchTool => When::CurveTool.holds(ctx) && !ctx.free_part,
            When::CurveRelation => When::SketchOrDrawing.holds(ctx) || ctx.curves(),
            When::SketchOrCurves => When::SketchActive.holds(ctx) || ctx.curves(),
            When::PartOpen => ctx.document_open && !ctx.drawing_active && !ctx.extension_active,
            When::ExtensionActive => ctx.extension_active,
            When::MotionShowing => ctx.extension_active && ctx.motion_showing,
            When::PdmOn => ctx.pdm_on,
            When::PartModel => {
                When::ModelMode.holds(ctx) && !ctx.assembly_active && !ctx.algo_active
            }
            When::AnyPart => When::ModelMode.holds(ctx) && !ctx.assembly_active,
            When::AlgoActive => ctx.document_open && ctx.algo_active,
            When::AlgoRunning => When::AlgoActive.holds(ctx) && ctx.algo_running,
            When::FeaturesPart => When::PartModel.holds(ctx) && !ctx.free_part,
            When::FreePart => When::PartModel.holds(ctx) && ctx.free_part,
            When::SelectFilter => {
                ctx.document_open
                    && !ctx.drawing_active
                    && !ctx.extension_active
                    && ctx.select_filter
            }
            When::LookSelected => When::PartModel.holds(ctx) && ctx.look_selected,
            When::AssemblyActive => ctx.document_open && ctx.assembly_active,
            When::AssemblySelection => {
                ctx.document_open && ctx.assembly_active && ctx.selection_count > 0
            }
            When::AssemblySelectionOrVirtual => {
                When::AssemblySelection.holds(ctx) || (ctx.document_open && ctx.virtual_active)
            }
            When::MateTool => ctx.document_open && ctx.assembly_active && ctx.mate_tool,
            When::FeatureTool => When::PartModel.holds(ctx) && ctx.feature_tool,
            When::Transform => When::PartModel.holds(ctx) && ctx.transform_tool,
            When::FreeDirection => {
                When::FeatureTool.holds(ctx) && ctx.free_part && ctx.free_direction
            }
            When::ModelOrStart => When::ModelMode.holds(ctx) || ctx.start_with_part,
            When::SketchSelection => {
                ctx.document_open && ctx.sketch_active && ctx.selection_count > 0
            }
            When::ModelSelection => {
                ctx.document_open
                    && !ctx.sketch_active
                    && !ctx.drawing_active
                    && !ctx.extension_active
                    && ctx.selection_count > 0
            }
            // (what a running Mate tool holds counts, the selection empty)
            When::ZoomableSelection => {
                ctx.document_open
                    && !ctx.sketch_active
                    && !ctx.drawing_active
                    && !ctx.extension_active
                    && ctx.zoomable_selection
            }
            When::DrawingActive => ctx.drawing_active,
            When::DrawingSelection => ctx.drawing_active && ctx.selection_count > 0,
            When::TemplateActive => ctx.drawing_active && ctx.template_active,
            When::DrawingNotTemplate => ctx.drawing_active && !ctx.template_active,
            When::DrawingTool(t) => ctx.drawing_active && ctx.drawing_tool == Some(t),
        }
    }

    /// The keymap context a command's keys live in, by when it applies:
    /// one answer for the default keymap and for Settings, which binds a
    /// new key where the old one was. `None` is the
    /// global block.
    pub fn key_context(self) -> Option<&'static str> {
        match self {
            // a relation's keys are the sketch's: in a drawing with no
            // sketch at work they would be the drawing's own (Shift+H)
            When::SketchActive
            | When::SketchSelection
            | When::SketchOrDrawing
            | When::CurveRelation
            | When::SketchOrCurves => Some("sketch"),
            When::ModelMode
            | When::ModelSelection
            | When::PartOpen
            | When::PartModel
            | When::AnyPart
            | When::FeaturesPart => Some("model"),
            // every place a click selects: the model's, a sketch's, an
            // assembly's and a tool's contexts alike
            When::SelectFilter => None,
            // an assembly's too, with its Mate tool open
            When::ZoomableSelection => None,
            When::FreePart => Some(FREE_MODEL),
            When::LookSelected => Some(LOOK_SELECTED),
            When::AlgoActive => Some(ALGO_MODEL),
            When::AlgoRunning => Some(ALGO_RUNNING),
            When::AssemblyActive | When::AssemblySelection => Some("assembly"),
            When::MateTool => Some("assembly.mate"),
            When::FeatureTool => Some(FEATURE_TOOL),
            When::Transform => Some(TRANSFORM_TOOL),
            When::FreeDirection => Some(FREE_TOOL),
            When::ExtensionActive | When::MotionShowing => Some("extension"),
            When::DrawingActive
            | When::DrawingSelection
            | When::TemplateActive
            | When::DrawingNotTemplate => Some("drawing"),
            When::DrawingTool(t) => Some(t.context()),
            When::Always
            | When::DocumentOpen
            | When::View3d
            | When::Clipboard
            | When::Cuttable
            | When::Modelling
            | When::SketchTool
            | When::CurveTool
            | When::ModelOrStart
            | When::AssemblySelectionOrVirtual
            | When::PdmOn => None,
        }
    }
}

/// The keymap context of a Freeform part's model with no tool running
/// ([`When::FreePart`]): in the model's, so the model's
/// keys apply where it has none of its own. A key that means one thing in
/// Freeform and another in Features mode is bound here (a key preset's S:
/// Scale in Freeform, New Sketch in Features mode).
pub const FREE_MODEL: &str = "model.free";

/// The keymap context while a part's feature tool runs
/// ([`When::FeatureTool`]): in the model's, so the model's keys apply
/// where the tool's own do not.
pub const FEATURE_TOOL: &str = "model.tool";

/// The keymap context while Move, Rotate, Scale or Duplicate runs
/// ([`When::Transform`]): in a feature tool's, so a tool's keys and the
/// model's still apply where its own do not.
pub const TRANSFORM_TOOL: &str = "model.tool.transform";

/// The keymap context while a tool whose way can be picked runs in Freeform
/// ([`When::FreeDirection`]): in a feature tool's, so a tool's keys and the
/// model's still apply where its own do not.
pub const FREE_TOOL: &str = "model.tool.free";

/// The keymap context while a material or finish is selected in the
/// model, its panel open ([`When::LookSelected`]): in the model's, so its
/// keys apply where the panel's own do not.
pub const LOOK_SELECTED: &str = "model.look";

/// The keymap context of an algorithmic part's tab ([`When::AlgoActive`]):
/// in the model's, so the view's and Measure's keys apply, its own (Run
/// Script's ⌘R) over the global block's (Rebuild's).
pub const ALGO_MODEL: &str = "model.algo";

/// The keymap context while an algorithmic part's script runs
/// ([`When::AlgoRunning`]): in its tab's, so Run Script and the model's keys
/// still apply, Esc stopping it.
pub const ALGO_RUNNING: &str = "model.algo.running";

/// Every keymap context the app has, the global block's (`None`) first:
/// where a new key could meet another (Settings' clash check).
pub fn key_contexts() -> Vec<Option<&'static str>> {
    let mut out = vec![
        None,
        Some("model"),
        Some(FREE_MODEL),
        Some(FEATURE_TOOL),
        Some(TRANSFORM_TOOL),
        Some(FREE_TOOL),
        Some(LOOK_SELECTED),
        Some(ALGO_MODEL),
        Some(ALGO_RUNNING),
        Some("sketch"),
        Some("drawing"),
        Some("assembly"),
        Some("assembly.mate"),
        Some("extension"),
    ];
    out.extend(DrawingTool::ALL.iter().map(|t| Some(t.context())));
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandSpec {
    pub id: CommandId,
    /// The title an extension gave its command, shown as it is. `None` for
    /// Volastra's own, whose titles are the catalogue's (`title`).
    pub extension_title: Option<&'static str>,
    pub category: Category,
    /// The search terms an extension gave its command, as it gave them.
    /// Empty for Volastra's own, whose keywords are the catalogue's
    /// (`keywords`).
    pub extension_keywords: &'static [&'static str],
    /// Default key bindings in keymap syntax (`ctrl-z`, `cmd-shift-s`, `l`).
    /// The platform keymap may override them.
    pub default_keys: &'static [&'static str],
    pub when: When,
}

impl CommandSpec {
    /// Its title in the language showing, for the palette, a menu or a
    /// tooltip, e.g. `Line`: the catalogue's by the command's id, an extension's as it gave it. Ask for it as it is
    /// drawn, never store it: a language change redraws with the new one.
    /// Its id where the catalogue has none, so a missing one shows.
    pub fn title(&self) -> &'static str {
        self.extension_title
            .or_else(|| cad_words::command_title(self.id.0))
            .unwrap_or(self.id.0)
    }

    /// Its title to keep (a failure naming the command): drawn in the
    /// language showing whenever it is drawn.
    pub fn title_text(&self) -> cad_words::Text {
        match self.extension_title {
            Some(t) => cad_words::Text::verbatim(t),
            None => cad_words::command_text(self.id.0),
        }
    }

    /// Its title in English whatever language shows: for a log line, the
    /// Terminal's answers or a file.
    pub fn english_title(&self) -> &'static str {
        self.extension_title
            .or_else(|| cad_words::command_title_english(self.id.0))
            .unwrap_or(self.id.0)
    }

    /// The other words the palette finds it by, in the language showing
    /// (`["pad", "boss"]` for Extrude): the catalogue's by the command's id,
    /// an extension's as it gave them.
    pub fn keywords(&self) -> &'static [&'static str] {
        match self.extension_title {
            Some(_) => self.extension_keywords,
            None => cad_words::command_keywords(self.id.0),
        }
    }

    /// Whether a list's search finds it by `query`, in lower case: its title
    /// or a keyword has it, in the language showing or in English (Settings ›
    /// Keyboard, the command bar's Customise; the palette ranks with
    /// `palette::search`).
    pub fn has(&self, query: &str) -> bool {
        [self.title(), self.english_title()]
            .into_iter()
            .chain(self.keywords().iter().copied())
            .chain(self.english_keywords().iter().copied())
            .any(|t| t.to_lowercase().contains(query))
    }

    /// Its keywords in English whatever language shows: the palette finds a
    /// command by them in every language, and the Terminal reads them.
    pub fn english_keywords(&self) -> &'static [&'static str] {
        match self.extension_title {
            Some(_) => self.extension_keywords,
            None => cad_words::command_keywords_english(self.id.0),
        }
    }
}

/// Implemented by the application; receives commands from every entry point.
pub trait CommandHandler {
    /// `args` is command-specific JSON (`null` for most). Errors surface in the
    /// status bar; they are never silently dropped.
    fn execute(&mut self, id: CommandId, args: Value) -> Result<(), cad_words::Text>;
}
