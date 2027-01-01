//! An open drawing being edited: the drawing's data, the engine's
//! projections and references, the canvas camera, selection, undo, and
//! the drawing tools. No GPUI here (views are thin): the canvas
//! (`drawing_canvas`) turns pointer events into calls on [`DrawingEditor`]
//! and draws what [`DrawingEditor::layout`] and [`DrawingEditor::preview`]
//! say; tests drive it directly.
//!
//! Tools follow the app's rules: they take their input picked before or
//! after they start; Esc cancels the gesture, then the tool; a right-click
//! is "done"; a tool owns its keys while it runs (they are commands in its
//! keymap context, `drawing.<tool>`); the click goes to the tool, never to
//! what is under it.

use cad_core::ids::{DocId, ElementName, ObjectName};
use cad_drawing::dims::{self, Pen};
use cad_drawing::display::{Ink, Item, Owner, Stroke};
use cad_drawing::geom::{self, Bounds, P2, ViewXform};
use cad_drawing::layout::{self, Input, Layout, Projections, RefInfo, System};
use cad_drawing::model::{
    Anchor, AnchorAt, AnnId, AnnKind, Beyond, DimKind, Dimension, Drawing, HiddenLines, Measure,
    ModelExploded, ModelId, Note, Orient, Placement, SheetId, TextAlign, TextPlace, Tip, Tolerance,
    View, ViewId, ViewKind, projected_frame, section_frame, v3,
};
use cad_drawing::pick::{self, ModelPick, PickKind};
use cad_drawing::snap::{self, Guide};
use cad_drawing::standard::Scale;
use cad_drawing::style::role;
use cad_protocol::methods::drawing::{
    Curve2, HoleCallout, ProjectResult, RefState, Resolved, SectionCut, StateHides, ViewFrame,
};
use cad_render::SheetCamera;
use cad_words::ui::drawing_assembly as assembly_words;
use cad_words::ui::drawing_edit as words;
use std::collections::{BTreeMap, HashMap};

/// What the paper's own sizes are typed and shown in (a line's width, a
/// note's height, a style's gaps and arrows): millimetres, as ISO 128 and
/// the drafting standards give them, whatever the drawing's units, which
/// its dimensions read in.
pub const PAPER: cad_core::units::Units = cad_core::units::Units::MM;
use cad_core::units::{NoScope, Quantity};

/// No view's ghosts: what a layout for a preview takes.
static NO_GHOSTS: BTreeMap<ViewId, ProjectResult> = BTreeMap::new();

/// A drawing tab's id (drawings are not kernel documents until saving
/// lands).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DrawingId(pub u32);

/// What is selected or hovered on the canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Sel {
    View(ViewId),
    /// One line of a view (the curve's index in its projection): selected
    /// alone.
    Edge(ViewId, u32),
    Ann(AnnId),
    Sheet(SheetId),
    /// A title block's cell of a sheet's template, its index among the
    /// sheet's fields: clicked to fill in.
    Field(SheetId, u8),
    /// A mark of a sheet template's own sheet, by its id: a field, a
    /// picture, the projection symbol.
    Mark(SheetId, u32),
    /// A line of a component hidden in a view, shown as a ghost
    /// (Shift+H): its index among the view's ghosts. H on it shows the
    /// component again.
    Ghost(ViewId, u32),
    /// A model vertex in a view (its index among the view's points), to
    /// pick first for a dimension: lit as a dot.
    Vertex(ViewId, u32),
}

impl Sel {
    pub fn of(owner: Owner) -> Option<Sel> {
        match owner {
            // a view's body, label and callouts take the view
            Owner::View(v) | Owner::Label(v) | Owner::Callout(v) => Some(Sel::View(v)),
            Owner::Curve { view, curve } => Some(Sel::Edge(view, curve)),
            Owner::Ghost { view, curve } => Some(Sel::Ghost(view, curve)),
            Owner::Annotation(a) => Some(Sel::Ann(a)),
            // sketch geometry and dimensions are the hosted sketch
            // editor's to select
            Owner::SketchGeo(..) | Owner::SketchDim(..) => None,
            Owner::Format(_) | Owner::None => None,
        }
    }
}

/// The left pane's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LeftTab {
    #[default]
    Outliner,
    Models,
    Styles,
    /// The drawing's own variables, as a part's and an assembly's
    /// Variables tab.
    Variables,
}

/// Which family a style belongs to.
pub use cad_drawing::style::StyleKind;

/// Where a dragged row (a style, an outliner row) lands on another:
/// above it, into it (a folder, a sheet, a view), below it.
pub use cad_drawing::outline::{DropAt, Item as Node};

/// The outliner filter's sorts of row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RowSort {
    Sheet,
    View,
    Linear,
    Angular,
    Radial,
    Note,
    Centre,
    Sketch,
    /// Bills of materials and balloons (assemblies).
    Bom,
}

impl RowSort {
    pub const ALL: [RowSort; 9] = [
        RowSort::Sheet,
        RowSort::View,
        RowSort::Linear,
        RowSort::Angular,
        RowSort::Radial,
        RowSort::Note,
        RowSort::Centre,
        RowSort::Sketch,
        RowSort::Bom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RowSort::Sheet => words::SHEETS.text(),
            RowSort::View => words::VIEWS.text(),
            RowSort::Linear => words::LINEAR_DIMENSIONS.text(),
            RowSort::Angular => words::ANGULAR_DIMENSIONS.text(),
            RowSort::Radial => words::RADIUS_AND_DIAMETER.text(),
            RowSort::Note => words::NOTES.text(),
            RowSort::Centre => words::CENTRE_MARKS_AND_LINES.text(),
            RowSort::Sketch => words::SKETCH_GEOMETRY.text(),
            RowSort::Bom => words::BOMS_AND_BALLOONS.text(),
        }
    }

    pub fn arg(self) -> &'static str {
        match self {
            RowSort::Sheet => "sheet",
            RowSort::View => "view",
            RowSort::Linear => "linear",
            RowSort::Angular => "angular",
            RowSort::Radial => "radial",
            RowSort::Note => "note",
            RowSort::Centre => "centre",
            RowSort::Sketch => "sketch",
            RowSort::Bom => "bom",
        }
    }

    pub fn parse(s: &str) -> Option<RowSort> {
        RowSort::ALL.into_iter().find(|k| k.arg() == s)
    }

    pub fn of(d: &Drawing, it: Node) -> Option<RowSort> {
        Some(match it {
            Node::Sheet(_) => RowSort::Sheet,
            Node::View(_) => RowSort::View,
            Node::Ann(a) => match &d.annotation(a)?.kind {
                AnnKind::Dimension(x) => match x.kind {
                    DimKind::Linear { .. } => RowSort::Linear,
                    DimKind::Angle { .. } => RowSort::Angular,
                    DimKind::Radius | DimKind::Diameter => RowSort::Radial,
                },
                AnnKind::Note(_) => RowSort::Note,
                AnnKind::CentreMark { .. } | AnnKind::Centreline { .. } => RowSort::Centre,
                AnnKind::Intersection { .. } => RowSort::Sketch,
                AnnKind::Bom(_)
                | AnnKind::Balloon(_)
                | AnnKind::BendTable(_)
                | AnnKind::RevisionTable(_) => RowSort::Bom,
                AnnKind::RevisionCloud(_) | AnnKind::RevisionMark(_) | AnnKind::Symbol(_) => {
                    RowSort::Note
                }
            },
        })
    }
}

/// The explicit dimension tools, and Automode Dimension (decision 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DimMode {
    Smart,
    Horizontal,
    Vertical,
    Aligned,
    Radius,
    Diameter,
    Angle,
}

impl DimMode {
    pub fn title(self) -> &'static str {
        match self {
            DimMode::Smart => words::AUTOMODE_DIMENSION.text(),
            DimMode::Horizontal => words::HORIZONTAL_DIMENSION.text(),
            DimMode::Vertical => words::VERTICAL_DIMENSION.text(),
            DimMode::Aligned => words::ALIGNED_DIMENSION.text(),
            DimMode::Radius => words::RADIUS_DIMENSION.text(),
            DimMode::Diameter => words::DIAMETER_DIMENSION.text(),
            DimMode::Angle => words::ANGLE_DIMENSION.text(),
        }
    }
}

/// The hole Hole Callout is on.
#[derive(Clone, Debug, PartialEq)]
pub struct HolePicked {
    pub sheet: SheetId,
    pub pick: ModelPick,
    /// What its callout says; none until the engine has answered.
    pub callout: Option<HoleCallout>,
}

/// A running drawing tool.
#[derive(Clone, Debug, PartialEq)]
pub enum Tool {
    /// Placing a view of the model; Tab or a tile picks the orientation.
    ModelView {
        orient: Orient,
    },
    /// Placing a sheet metal body's flat (`body` its
    /// lasting `Body::id`): it follows the pointer, a click puts it down.
    FlatView {
        body: ObjectName,
    },
    /// Projecting from a view: the cursor's sector around it picks the
    /// direction (waiting: no view picked yet).
    Projected {
        parent: Option<ViewId>,
        aligned: bool,
    },
    /// Section: the view, two points of the cut line (its frame), then
    /// placing.
    Section {
        parent: Option<ViewId>,
        a: Option<P2>,
        b: Option<P2>,
        flip: bool,
        aligned: bool,
    },
    /// Detail: centre and radius on a view (its frame), then placing.
    Detail {
        parent: Option<ViewId>,
        center: Option<P2>,
        radius: Option<f64>,
    },
    Dimension {
        mode: DimMode,
        picks: Vec<ModelPick>,
        align: TextAlign,
        place: TextPlace,
        arrows_out: bool,
        far: bool,
        reflex: bool,
        /// Diameter rather than radius for circles (M toggles, sticky).
        diameter: bool,
    },
    /// A note: the leader's tip, then where the text goes.
    Note {
        tip: Option<(SheetId, P2, Option<ModelPick>)>,
        /// Tab: on the sheet even over a view (a leader on the model
        /// keeps it in its view).
        on_sheet: bool,
    },
    /// Another leader for a note: where it points; started with no note
    /// selected, the note is clicked first (the tool first).
    Leader {
        ann: Option<AnnId>,
    },
    /// What the Hole feature that made a hole says of it, on a leader: the
    /// hole's edge, then where the text goes.
    HoleCallout {
        at: Option<Box<HolePicked>>,
        /// The last circle selected was no Hole feature's: its box says so.
        refused: bool,
    },
    CentreMark,
    Centreline {
        first: Option<ModelPick>,
    },
    /// Where two straight edges meet.
    Intersection {
        first: Option<ModelPick>,
    },
    /// New Revision, Revision Cloud and Revision Mark.
    Revision(Box<crate::drawing_revisions::RevisionTool>),
    /// Geometric Tolerance, Datum Feature, Weld Symbol and Surface Finish.
    Symbol(Box<crate::drawing_symbols::SymbolTool>),
    /// Pointing a lost reference at new geometry: a click takes what is
    /// under it; OK the candidate lit (`choice` of
    /// [`DrawingEditor::reattach_options`]), Tab the next.
    Reattach {
        ann: AnnId,
        index: usize,
        choice: usize,
    },
    /// A balloon (assemblies): the component's line it
    /// points at (its view, component, element and the tip in the view
    /// frame), then where its circle goes. Waiting: no component yet.
    Balloon {
        pick: Option<(ViewId, ObjectName, Option<ElementName>, P2)>,
    },
    /// Auto Balloon with no view to go by yet: a click on one puts its
    /// balloons round it, and that is all of it.
    AutoBalloon,
    /// A view following the mouse (G) until a click puts it down.
    /// G: what is selected follows the pointer until a click (Esc or a
    /// right-click puts it back).
    Grab(Carry),
    /// A sheet template's own field, picture or projection symbol: its box's first corner, then its second.
    TemplateMark {
        kind: crate::template_docs::MarkTool,
        first: Option<(SheetId, P2)>,
    },
}

impl Tool {
    /// Hole Callout as it starts.
    pub const HOLE_CALLOUT: Tool = Tool::HoleCallout {
        at: None,
        refused: false,
    };

    pub fn title(&self) -> String {
        match self {
            Tool::ModelView { .. } => words::MODEL_VIEW.text().into(),
            Tool::FlatView { .. } => words::FLAT_PATTERN_VIEW.text().into(),
            Tool::Projected { .. } => words::PROJECTED_VIEW.text().into(),
            Tool::Section { .. } => words::SECTION_VIEW.text().into(),
            Tool::Detail { .. } => words::DETAIL_VIEW.text().into(),
            Tool::Dimension { mode, .. } => mode.title().into(),
            Tool::Note { .. } => words::NOTE.text().into(),
            Tool::Leader { .. } => words::ADD_LEADER.text().into(),
            Tool::HoleCallout { .. } => words::HOLE_CALLOUT.text().into(),
            Tool::CentreMark => words::CENTRE_MARK.text().into(),
            Tool::Centreline { .. } => words::CENTRELINE.text().into(),
            Tool::Intersection { .. } => words::INTERSECTION_POINT.text().into(),
            Tool::Reattach { .. } => words::RE_ATTACH.text().into(),
            Tool::Balloon { .. } => words::BALLOON.text().into(),
            Tool::AutoBalloon => assembly_words::AUTO_BALLOON.text().into(),
            Tool::Revision(t) => t.title().into(),
            Tool::Symbol(t) => t.title().into(),
            Tool::Grab(..) => words::MOVE.text().into(),
            Tool::TemplateMark { kind, .. } => kind.title().into(),
        }
    }

    /// Its keymap context (tool modifiers).
    pub fn context(&self) -> Option<cad_commands::DrawingTool> {
        use cad_commands::DrawingTool as T;
        match self {
            Tool::Dimension { .. } => Some(T::Dimension),
            Tool::Section { .. } => Some(T::Section),
            Tool::Projected { .. } => Some(T::Projected),
            Tool::ModelView { .. } => Some(T::ModelView),
            Tool::Note { .. } => Some(T::Note),
            Tool::Reattach { .. } => Some(T::Reattach),
            _ => None,
        }
    }

    /// The command that starts it (its button lights while it runs).
    pub fn command(&self) -> &'static str {
        match self {
            Tool::ModelView { .. } => "drawing.model_view",
            Tool::FlatView { .. } => "drawing.flat_view",
            Tool::Projected { .. } => "drawing.projected_view",
            Tool::Section { .. } => "drawing.section_view",
            Tool::Detail { .. } => "drawing.detail_view",
            Tool::Dimension { mode, .. } => match mode {
                // H and V measure within Automode Dimension
                DimMode::Smart | DimMode::Horizontal | DimMode::Vertical => {
                    "annotate.smart_dimension"
                }
                DimMode::Aligned => "annotate.aligned",
                DimMode::Radius => "annotate.radius",
                DimMode::Diameter => "annotate.diameter",
                DimMode::Angle => "annotate.angle",
            },
            Tool::Note { .. } => "annotate.note",
            Tool::Leader { .. } => "note.add_leader",
            Tool::HoleCallout { .. } => "annotate.hole_callout",
            Tool::CentreMark => "annotate.centre_mark",
            Tool::Centreline { .. } => "annotate.centreline",
            Tool::Intersection { .. } => "annotate.intersection",
            Tool::Reattach { .. } => "annotate.reattach",
            Tool::Balloon { .. } => "annotate.balloon",
            Tool::AutoBalloon => "annotate.auto_balloon",
            Tool::Revision(t) => t.command(),
            Tool::Symbol(t) => t.command(),
            Tool::Grab(..) => "drawing.grab",
            Tool::TemplateMark { kind, .. } => kind.command(),
        }
    }
}

/// What a command starts, for one tool at a time ([`DrawingEditor::second_tool`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Starts {
    /// One of the drawing's tools (`Tool`).
    Drawing,
    /// A dimension tool: another mode of a running one keeps its picks.
    Dimension,
    /// The part sketcher's: a sketch tool, a relation, the sketch's Automode
    /// Dimension. They change among themselves as in a part sketch.
    Sketch,
}

fn starts(command: &str) -> Option<Starts> {
    match command {
        "annotate.smart_dimension"
        | "annotate.aligned"
        | "annotate.radius"
        | "annotate.diameter"
        | "annotate.angle" => Some(Starts::Dimension),
        "drawing.model_view"
        | "drawing.projected_view"
        | "drawing.section_view"
        | "drawing.detail_view"
        | "annotate.note"
        | "note.add_leader"
        | "annotate.hole_callout"
        | "annotate.centre_mark"
        | "annotate.centreline"
        | "annotate.intersection"
        | "annotate.reattach"
        | "annotate.balloon"
        | "annotate.auto_balloon"
        | "annotate.new_revision"
        | "annotate.revision_cloud"
        | "annotate.revision_mark"
        | "annotate.geometric_tolerance"
        | "annotate.datum_feature"
        | "annotate.weld_symbol"
        | "annotate.surface_finish"
        | "drawing.grab" => Some(Starts::Drawing),
        "drawing.line"
        | "drawing.rectangle"
        | "drawing.circle"
        | "drawing.arc"
        | "drawing.spline"
        | "drawing.point"
        | "constraint.dimension" => Some(Starts::Sketch),
        _ if crate::app_state::SketchTool::from_command(command).is_some()
            || crate::app_state::SketchTool::from_construction(command).is_some()
            || cad_sketch::relations::Relation::from_command(command).is_some() =>
        {
            Some(Starts::Sketch)
        }
        _ => None,
    }
}

/// A text being typed somewhere in the drawing UI: the field's text
/// (caret, selection, its own undo: [`TextField`]), what it changes, and
/// the drawing as it was, so edits preview as they are typed and land as
/// one undo step.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldEdit {
    pub target: Field,
    pub buf: TextField,
    /// The `{{` autocomplete's highlighted row.
    pub suggestion: usize,
    /// Esc closed the `{{` list; typing opens it again.
    pub suggest_closed: bool,
    /// The drawing before the first previewed keystroke.
    base: Option<Box<Drawing>>,
    /// The text it began with: a dimension's measured value offered to
    /// type over, kept as it was, is no override.
    start: String,
}

impl std::ops::Deref for FieldEdit {
    type Target = TextField;
    fn deref(&self) -> &TextField {
        &self.buf
    }
}

impl std::ops::DerefMut for FieldEdit {
    fn deref_mut(&mut self) -> &mut TextField {
        &mut self.buf
    }
}

pub use crate::text_field::{KeyMods, TextField};

/// ISO 128 line widths, for stepping a width with the arrow keys.
pub const ISO_WIDTHS: [f64; 9] = [0.13, 0.18, 0.25, 0.35, 0.5, 0.7, 1.0, 1.4, 2.0];

impl Field {
    /// Values replaced more often than edited start selected (numbers,
    /// scales, names); other text starts with the caret where clicked.
    pub fn selects_on_entry(&self) -> bool {
        matches!(
            self,
            Field::StyleName(..)
                | Field::VariableName(_)
                | Field::StyleFolder(..)
                | Field::StyleColor(..)
                | Field::ItemName(_)
                | Field::StyleNumber(..)
                | Field::SheetScale(_)
                | Field::ViewScale(_)
                | Field::ViewTurn(_)
                | Field::TemplateField(_, _, TemplateProp::Height | TemplateProp::LabelHeight)
                | Field::TemplateBorder(..)
                | Field::NoteHeight(_)
                | Field::DimOverride(_)
                | Field::DimTolerance(_)
                | Field::SketchDimTolerance(..)
                | Field::CustomSize(_)
                | Field::Symbol(..)
        )
    }

    /// Whether typing shows on the sheet as it is typed. Renames wait for
    /// Enter (they ripple through everything that names the thing), and a
    /// note is drawn by its editor in place.
    pub fn previews(&self) -> bool {
        !matches!(
            self,
            Field::Note(_)
                | Field::StyleName(..)
                | Field::StyleFolder(..)
                | Field::ItemName(_)
                | Field::VariableName(_)
                | Field::RevisionForm(_)
                | Field::Symbol(None, _)
        )
    }

    /// A number field's arrow-key step and how it reads: an angle or a
    /// length (millimetres, and anything `entry::parse` takes).
    pub fn number(&self) -> Option<(f64, cad_sketch::tools::FieldKind)> {
        use cad_sketch::tools::FieldKind::{Angle, Length};
        Some(match self {
            Field::StyleNumber(_, _, which) => match *which {
                "width" => (0.05, Length),
                "dash_scale" | "width_factor" => (0.1, Length),
                "angle" | "alternate_angle" => (15.0, Angle),
                "spacing" | "height" | "text_height" | "arrow_length" => (0.5, Length),
                "precision" => (1.0, Length),
                _ => (0.25, Length),
            },
            Field::TemplateField(_, _, TemplateProp::Height | TemplateProp::LabelHeight)
            | Field::NoteHeight(_) => (0.5, Length),
            Field::TemplateBorder(..) => (1.0, Length),
            Field::DimTolerance(_) | Field::SketchDimTolerance(..) => (0.01, Length),
            Field::ViewTurn(_) => (90.0, Angle),
            _ => return None,
        })
    }

    /// Whether it takes a number, typed and shown with the language's decimal
    /// mark; what it prints on the sheet has a point in every
    /// language, so a drawing is the same drawing for everyone.
    pub(crate) fn takes_number(&self) -> bool {
        self.number().is_some()
            || self.is_scale()
            || matches!(
                self,
                Field::DimOverride(_) | Field::CustomSize(_) | Field::BomRows(_)
            )
    }

    pub fn is_scale(&self) -> bool {
        matches!(self, Field::SheetScale(_) | Field::ViewScale(_))
    }
}

/// A stepped number as typed: no trailing zeros.
pub(crate) fn number_text(v: f64) -> String {
    let s = format!("{:.4}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_owned() }
}

/// Which of a template field's settings an input changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TemplateProp {
    /// Its name, which values are kept by: renamed on every sheet.
    Name,
    /// The words in its cell's corner, on every sheet.
    Label,
    /// What it shows until a drawing types over it, on every sheet.
    Default,
    /// Its value's capital height on this sheet, mm.
    Height,
    /// Its label's capital height on this sheet, mm.
    LabelHeight,
}

/// Which value a [`FieldEdit`] changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Field {
    /// A note's text, edited in place on the canvas.
    Note(AnnId),
    /// A note's text height (cap height, mm) over its font style's.
    NoteHeight(AnnId),
    /// A dimension's text template.
    DimText(AnnId),
    /// A dimension's text before and after its value, the value itself
    /// no text to type over.
    DimBefore(AnnId),
    DimAfter(AnnId),
    /// A dimension's Override value: blank shows what the
    /// model measures.
    DimOverride(AnnId),
    DimTolerance(AnnId),
    /// A drawing sketch's dimension's text template and tolerance, by its
    /// sketch and constraint id (its look).
    SketchDimText(cad_drawing::sketches::SketchOf, u32),
    SketchDimTolerance(cad_drawing::sketches::SketchOf, u32),
    SheetField(SheetId, String),
    SheetScale(SheetId),
    SheetName(SheetId),
    CustomSize(SheetId),
    ViewScale(ViewId),
    /// How far a view is turned on the sheet, degrees.
    ViewTurn(ViewId),
    /// A field of a sheet template's sheet, by its sheet
    /// and name: which of its settings.
    TemplateField(SheetId, String, TemplateProp),
    /// A sheet template's sheet's border margin (`left`, `top`, `right`,
    /// `bottom`) or zone size (`zones`), millimetres.
    TemplateBorder(SheetId, &'static str),
    /// A sheet template's title or description (`title`, `description`).
    TemplateText(&'static str),
    VariableName(usize),
    VariableValue(usize),
    ModelProperty(ModelId, String),
    DrawingText(&'static str),
    StyleNumber(StyleKind, String, &'static str),
    /// A style's name, renamed in place in the Styles tab or in its panel.
    StyleName(StyleKind, String),
    /// A style folder's name.
    StyleFolder(StyleKind, String),
    /// A line style's colour, `#rrggbb` (blank: the theme's).
    StyleColor(StyleKind, String),
    /// An outliner row's name, renamed in place.
    ItemName(Node),
    /// A BOM row's part number (1) or description (2), by the BOM and the
    /// row's part.
    BomCell(AnnId, String, u8),
    /// How many rows of a BOM are under each other before it goes on beside
    /// itself; blank, all.
    BomRows(AnnId),
    /// One of New Revision's fields (`drawing_revisions::FORM`): the tool's,
    /// on the drawing at its OK.
    RevisionForm(&'static str),
    /// The next revision's text, in Imbrex.
    RevisionNext,
    /// A symbol's text by its name (`What::text_mut`): a placed one's, or
    /// the running tool's.
    Symbol(Option<AnnId>, String),
}

/// Requests for the engine, drained by the app.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// A view's lines from the part's mesh in the app
    /// (`cad_drawing::quick`): no engine, at once.
    Quick {
        key: ProjKey,
        generation: u64,
        doc: DocId,
        /// Which of the part's configurations; none: its
        /// default.
        configuration: Option<cad_core::ids::ConfigurationId>,
        object: ObjectName,
        frame: ViewFrame,
        pixels: u32,
    },
    Project {
        key: ProjKey,
        generation: u64,
        doc: DocId,
        /// Which of the part's configurations; none: its
        /// default.
        configuration: Option<cad_core::ids::ConfigurationId>,
        object: ObjectName,
        frame: ViewFrame,
        section: Option<SectionCut>,
        /// An assembly's components left out (hidden in the view), or
        /// only these (its ghosts).
        hide: Vec<ObjectName>,
        only: Vec<ObjectName>,
        /// A sheet metal body laid flat in place of the model (a flat
        /// pattern view).
        flat: Option<ObjectName>,
        /// Only check whether the projection saved with the drawing, of
        /// this revision, is still the model's: nothing
        /// is projected, [`DrawingEditor::on_checked`] takes the answer.
        check: Option<String>,
        /// What the display state it shows hides.
        state: Option<StateHides>,
        /// The exploded view it shows.
        exploded: Option<ModelExploded>,
        /// A view draws its hidden lines: all of them, however many
        /// (`ProjectParams::hidden_at_most`).
        hidden: bool,
    },
    AddRefs {
        doc: DocId,
        /// Which of the part's configurations; none: its
        /// default.
        configuration: Option<cad_core::ids::ConfigurationId>,
        object: ObjectName,
        holder: String,
        ann: AnnId,
        /// Anchor index and element.
        elements: Vec<(usize, ElementName)>,
        /// The elements are of this body laid flat: the annotation is on a
        /// flat pattern view.
        flat: Option<ObjectName>,
        /// The elements are of this component's part: the annotation is on a
        /// view of an assembly.
        component: Option<ObjectName>,
    },
    /// What the Hole feature that made a hole says of it, by an edge of it:
    /// for Hole Callout, before there is an annotation.
    Hole {
        doc: DocId,
        /// Which of the part's configurations; none: its
        /// default.
        configuration: Option<cad_core::ids::ConfigurationId>,
        object: ObjectName,
        holder: String,
        element: ElementName,
        flat: Option<ObjectName>,
        component: Option<ObjectName>,
    },
    Resolve {
        doc: DocId,
        /// Which of the part's configurations; none: its
        /// default.
        configuration: Option<cad_core::ids::ConfigurationId>,
        refs: Vec<String>,
    },
    Rebind {
        doc: DocId,
        /// Which of the part's configurations; none: its
        /// default.
        configuration: Option<cad_core::ids::ConfigurationId>,
        reference: String,
        element: ElementName,
    },
    /// References the drawing held in the part and no longer uses: the
    /// part forgets them (`drawing.reference.remove`).
    RemoveRefs {
        doc: DocId,
        /// Which of the part's configurations; none: its
        /// default.
        configuration: Option<cad_core::ids::ConfigurationId>,
        refs: Vec<String>,
    },
    /// A hosted sketch's request, solved detached (`sketch.solve_state`):
    /// its state, the ops, or a drag; what to tell the editor after.
    SketchSolve {
        of: cad_drawing::sketches::SketchOf,
        name: cad_words::StepName,
        state: cad_protocol::sketch::SketchState,
        ops: Vec<cad_protocol::sketch::SketchOp>,
        drag: Option<cad_protocol::methods::sketch::SolveDrag>,
        then: crate::sketch_edit::AfterApply,
        /// Externals the ops linked, to keep once solved.
        new_externals: Vec<cad_drawing::model::Anchor>,
    },
    /// Drawing references for a sketch's externals (index, element).
    AddSketchRefs {
        doc: DocId,
        /// Which of the part's configurations; none: its
        /// default.
        configuration: Option<cad_core::ids::ConfigurationId>,
        object: ObjectName,
        holder: String,
        of: cad_drawing::sketches::SketchOf,
        elements: Vec<(usize, ElementName)>,
    },
}

/// The ways a projected view can go from its parent, as the Projected
/// tool previews them.
const PROJECTED_DIRS: [[i8; 2]; 8] = [
    [1, 0],
    [1, 1],
    [0, 1],
    [-1, 1],
    [-1, 0],
    [-1, -1],
    [0, -1],
    [1, -1],
];

/// What a projection is of: identifies cached results, and the
/// projections a drawing's file keeps.
#[derive(
    Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct ProjKey {
    pub model: ModelId,
    frame: [i64; 6],
    /// The plane and its parents' (a section of a section).
    section: Option<Vec<i64>>,
    /// The components the section leaves whole, sorted.
    uncut: Vec<String>,
    /// A sheet metal body laid flat in place of the model.
    flat: Option<String>,
    /// An assembly's components left out, sorted; with `ghosts`, the
    /// components it is of instead.
    hide: Vec<String>,
    ghosts: bool,
    /// What the display state it shows hides, sorted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    state: Vec<(String, String)>,
    /// What the exploded view it shows moves, each a component, a body of it
    /// or none, and how far; and its explode lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    moves: Vec<(String, String, [i64; 3])>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    trails: Vec<(String, Vec<[i64; 3]>)>,
}

fn q(v: f64) -> i64 {
    (v * 1e6).round() as i64
}

impl ProjKey {
    /// A section's planes are named by their point nearest the model's
    /// origin: the same plane is the same lines wherever on it the cut
    /// line ends.
    pub fn new(model: ModelId, frame: &ViewFrame, section: Option<&SectionCut>) -> Self {
        Self::of(model, frame, section, |o, n| v3::mul(n, v3::dot(o, n)))
    }

    /// The key a file saved before that changed has: a section's
    /// planes named by the end of the cut line.
    fn by_line_end(model: ModelId, frame: &ViewFrame, section: Option<&SectionCut>) -> Self {
        Self::of(model, frame, section, |o, _| o)
    }

    fn of(
        model: ModelId,
        frame: &ViewFrame,
        section: Option<&SectionCut>,
        point: impl Fn([f64; 3], [f64; 3]) -> [f64; 3],
    ) -> Self {
        let f = frame;
        ProjKey {
            model,
            frame: [
                q(f.toward_viewer[0]),
                q(f.toward_viewer[1]),
                q(f.toward_viewer[2]),
                q(f.right[0]),
                q(f.right[1]),
                q(f.right[2]),
            ],
            section: section.map(|s| {
                s.parents
                    .iter()
                    .map(|p| (p.origin, p.normal))
                    .chain([(s.origin, s.normal)])
                    .flat_map(|(o, n)| point(o, n).into_iter().chain(n))
                    .map(q)
                    .collect()
            }),
            uncut: section
                .map(|s| {
                    let mut u: Vec<String> = s.uncut.iter().map(|o| o.0.clone()).collect();
                    u.sort();
                    u.dedup();
                    u
                })
                .unwrap_or_default(),
            flat: None,
            hide: Vec::new(),
            ghosts: false,
            state: Vec::new(),
            moves: Vec::new(),
            trails: Vec::new(),
        }
    }

    /// Of an assembly drawn as `exploded` has it.
    pub fn as_exploded(mut self, exploded: Option<&ModelExploded>) -> Self {
        let at = |p: [f64; 3]| p.map(q);
        if let Some(x) = exploded {
            self.moves = x
                .moves
                .iter()
                .map(|m| {
                    let body = m.moved.body.as_ref().map(|b| b.0.clone());
                    let of = m.moved.component.0.clone();
                    (of, body.unwrap_or_default(), at(m.moved.by))
                })
                .collect();
            self.trails = x
                .trails
                .iter()
                .map(|t| {
                    let points = t.points.iter().map(|p| at(*p)).collect();
                    (t.component.0.clone(), points)
                })
                .collect();
        }
        self
    }

    /// Of the model as a display state hides these: each a component and a
    /// body of it, one of them empty where it is a whole component or a
    /// part's own body.
    pub fn as_state(mut self, hides: Option<&StateHides>) -> Self {
        let mut all: Vec<(String, String)> = hides
            .iter()
            .flat_map(|h| {
                let whole = h.components.iter().map(|c| (c.0.clone(), String::new()));
                let bodies = h.bodies.iter().map(|b| {
                    let of = b.component.as_ref().map(|c| c.0.clone());
                    (of.unwrap_or_default(), b.body.0.clone())
                });
                whole.chain(bodies)
            })
            .collect();
        all.sort();
        all.dedup();
        self.state = all;
        self
    }

    /// The projection of a sheet metal body laid flat (a flat pattern
    /// view's), or of the model as it is.
    pub fn flat(mut self, body: Option<&ObjectName>) -> Self {
        self.flat = body.map(|b| b.0.clone());
        self
    }

    /// A view of an assembly with components hidden in it (`ghosts`: the
    /// projection of just those).
    pub fn hiding(mut self, hide: &[ObjectName], ghosts: bool) -> Self {
        let mut h: Vec<String> = hide.iter().map(|o| o.0.clone()).collect();
        h.sort();
        h.dedup();
        self.hide = h;
        self.ghosts = ghosts;
        self
    }
}

/// A projection in the cache: the result and which model generation it
/// shows (older than the model's: shown dimmed until the new one comes).
#[derive(Clone, Debug)]
struct Cached {
    result: ProjectResult,
    generation: u64,
    /// When a view or tool last wanted it ([`DrawingEditor::pump`]'s
    /// count): what nothing wants goes, the least lately wanted first.
    wanted: u64,
    /// Read from the drawing's file and not projected
    /// since: shown at once, and for each newer generation of the model
    /// only checked (the model still has its revision?) before anything is
    /// projected, so a part changing twice as it opens, its document and
    /// then its meshes, is not projected for nothing. Taken as the model's
    /// at the generation a check says so; dropped (a projection asked) once
    /// one says the model changed.
    saved: bool,
}

/// `v` draws hidden lines and what is kept of it came without them
/// (`ProjectResult::hidden_left_out`).
fn lacks_hidden(v: &View, c: &Cached) -> bool {
    c.result.hidden_left_out && v.hidden_lines != HiddenLines::Removed
}

/// A view's projection as a drawing's file keeps it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SavedView {
    pub key: ProjKey,
    pub result: ProjectResult,
}

/// Projections kept that no view or tool wants now: a view deleted and
/// brought back by Undo, or the way just tried in Projected View, is not
/// asked of the engine again; every frame a tool ever previewed was kept
/// while the drawing stayed open.
const SPARE_PROJECTIONS: usize = 16;

/// How many steps back a drawing's Undo goes: each is the whole drawing
/// as it was.
pub const UNDO_DEPTH: usize = 100;

/// Lines from the part's mesh (`cad_drawing::quick`): of which model
/// generation, on a raster how many pixels across.
#[derive(Clone, Debug)]
struct Quick {
    result: ProjectResult,
    generation: u64,
    pixels: u32,
    /// As [`Cached::wanted`].
    wanted: u64,
}

/// How a view's lines stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    /// The engine's, of the model as it is.
    Exact,
    /// The engine's, of the model before it changed: dimmed, "Updating…".
    Stale,
    /// The mesh's, while the engine's are coming: dimmed too.
    Quick,
    /// The engine's as the drawing's file kept them, while the engine
    /// checks the model is as it was: drawn as the
    /// engine's, nothing measured or picked on them until it says so.
    Saved,
    /// The engine's, but for its hidden lines, too many to come before the
    /// view showed them: "Updating…", and an export waits
    /// for them, but what shows is the model's to pick and measure.
    HiddenComing,
}

/// A link from a drawing's model to the open part document.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelDoc {
    pub doc: DocId,
    pub object: ObjectName,
    /// Bumped each time the part changes.
    pub generation: u64,
    /// The part is not open: the drawing shows what it had.
    pub missing: bool,
}

impl ModelDoc {
    /// The model `l` with its part not open.
    fn away(l: &cad_drawing::model::ModelLink) -> ModelDoc {
        ModelDoc {
            doc: DocId(0),
            object: l.object.clone(),
            generation: 0,
            missing: true,
        }
    }
}

/// A dialog over the drawing.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Properties,
    Export(crate::drawing_edit::ExportChoice),
    /// Sheet Template…: another template for a sheet, or
    /// for every sheet.
    SheetTemplate(Box<SheetTemplateChoice>),
    /// A sheet template's title and description, in its own tab.
    TemplateProperties,
    /// Save of the organisation's template: a revision for everyone, so
    /// asked first; what waits on the save goes on after it.
    ShareTemplate {
        then: crate::files::Then,
    },
}

/// What Sheet Template… is choosing.
#[derive(Clone, Debug, PartialEq)]
pub struct SheetTemplateChoice {
    /// The sheet it opened for: its paper is the picker's first.
    pub sheet: SheetId,
    /// Every sheet, each its own sheet of the template.
    pub every: bool,
    pub picker: crate::sheet_templates::Picker,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportChoice {
    pub format: ExportFormat,
    pub all_sheets: bool,
    pub monochrome: bool,
    pub outlines: bool,
    pub weights: bool,
    /// The last file written, for the confirmation.
    pub written: Option<cad_words::Text>,
    /// Being written off the UI thread.
    pub exporting: bool,
}

impl Default for ExportChoice {
    fn default() -> Self {
        ExportChoice {
            format: ExportFormat::Pdf,
            all_sheets: true,
            monochrome: true,
            outlines: false,
            weights: true,
            written: None,
            exporting: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormat {
    #[default]
    Pdf,
    Svg,
    Dxf,
}

impl ExportFormat {
    pub fn ext(self) -> &'static str {
        match self {
            ExportFormat::Pdf => "pdf",
            ExportFormat::Svg => "svg",
            ExportFormat::Dxf => "dxf",
        }
    }

    /// The format a file's ending names, in capitals or not.
    pub fn of_ext(ext: &str) -> Option<ExportFormat> {
        [ExportFormat::Pdf, ExportFormat::Svg, ExportFormat::Dxf]
            .into_iter()
            .find(|f| f.ext().eq_ignore_ascii_case(ext))
    }
}

/// A drag in progress on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    /// What is selected moving together by one offset (views with what is in
    /// them, annotations on their own).
    Move(Carry),
    /// A detail's circle on its parent: moving it changes what it shows.
    DetailCircle { view: ViewId, start: P2, center: P2 },
    /// A handle being dragged (a sketch point, a leader's tip or
    /// bend, a section's cut end, a detail's size); `from` is where it was
    /// pressed, `now` the pointer.
    Handle { grip: Grip, from: P2, now: P2 },
    /// A view's label moving on its own: where it started from.
    Label { view: ViewId, start: P2, from: P2 },
    /// A sheet moving on the canvas by its grip: where
    /// the pointer was pressed and where the sheet's corner was then.
    Sheet { sheet: SheetId, start: P2, from: P2 },
    /// A selection box from `start` (canvas mm); `base` is what stays
    /// selected (Shift or ⌘ held), the box adding to it as it grows.
    Box { start: P2, now: P2, base: Vec<Sel> },
}

/// A row of the outliner as shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutlineRow {
    pub node: Node,
    pub depth: usize,
    pub has_children: bool,
}

/// What ⌘C or ⌘X took: the items with everything under them (a view its
/// dimensions and notes, a sheet all on it), and the middle of what was picked,
/// on the canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub sheets: Vec<cad_drawing::model::Sheet>,
    pub views: Vec<cad_drawing::model::View>,
    pub anns: Vec<cad_drawing::model::Annotation>,
    /// Where each view's and annotation's sheet sat on the canvas.
    pub origins: BTreeMap<SheetId, P2>,
    pub centre: P2,
}

/// A point that drags on its own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    /// A note leader's tip: dropped on the model it points there again.
    LeaderTip {
        ann: AnnId,
        k: usize,
    },
    LeaderBend {
        ann: AnnId,
        k: usize,
    },
    /// An end of a section's cut line on its parent: dragged along the
    /// line it changes the line's length; else the section is cut again
    /// where it is let go ([`DrawingEditor::cut_dragged`]).
    Cut {
        view: ViewId,
        end: usize,
    },
    /// A detail's circle's size (its east point).
    DetailRadius {
        view: ViewId,
    },
    /// A corner of a sheet template's field, picture or projection symbol: 0 top left, 1 top right, 2 bottom right, 3
    /// bottom left; the opposite corner stays, the one dragged snapping
    /// to the sheet's lines.
    MarkCorner {
        sheet: SheetId,
        mark: u32,
        corner: u8,
    },
}

/// A template mark's box on its sheet (sheet mm, y down), if it has one.
fn mark_box(kind: &cad_drawing::format::MarkKind) -> Option<(P2, P2)> {
    use cad_drawing::format::MarkKind;
    match kind {
        MarkKind::Field(f) => Some((f.min, f.max)),
        MarkKind::Picture { min, max, .. } | MarkKind::Symbol { min, max } => Some((*min, *max)),
        _ => None,
    }
}

/// The corners of a box, in [`Grip::MarkCorner`]'s order.
fn box_corners(min: P2, max: P2) -> [P2; 4] {
    let (a, b) = (
        [min[0].min(max[0]), min[1].min(max[1])],
        [min[0].max(max[0]), min[1].max(max[1])],
    );
    [a, [b[0], a[1]], b, [a[0], b[1]]]
}

/// How near a handle a press takes it, logical pixels.
pub const GRIP_HIT_PX: f64 = 8.0;

/// The shortest a drag makes a section's cut line, sheet mm: the thick
/// strokes at its ends just meet, and its ends never cross (which would
/// turn the section round).
const CUT_LEAST_MM: f64 = 4.0;

/// What a section's cut line comes to as one of its ends is dragged.
struct CutDrag {
    parent: ViewId,
    /// Its ends, in the parent's view frame.
    a: P2,
    b: P2,
    /// Only its length changes: it cuts where it did.
    length: bool,
}

/// What a move carries, by one offset from where it began: views (with
/// what is in them and their aligned projections) and annotations that
/// are not already inside a carried view. Mouse drags and G share it.
#[derive(Clone, Debug, PartialEq)]
pub struct Carry {
    /// The pointer where the move began (canvas mm).
    pub start: P2,
    /// Views and where each started, parents before the views projected
    /// from them.
    pub views: Vec<(ViewId, P2)>,
    pub anns: Vec<AnnId>,
    /// Where each carried dimension's text was centred as the move began
    /// (sheet mm), for a lone one to snap to its centre.
    pub texts: Vec<(AnnId, P2)>,
    /// A template's own marks, by sheet and id.
    pub marks: Vec<(SheetId, u32)>,
}

impl Carry {
    pub fn label(&self) -> &'static str {
        match (self.views.len(), self.anns.len(), self.marks.len()) {
            (1, 0, 0) => words::MOVE_VIEW.text(),
            (0, 1, 0) => words::MOVE_ANNOTATION.text(),
            (0, 0, _) => words::MOVE_IN_SHEET_TEMPLATE.text(),
            _ => words::MOVE_ITEMS.text(),
        }
    }
}

/// [`DrawingEditor::projections`]: each view's projection, looked up
/// where the editor keeps it.
pub(crate) struct ShownProjections<'a>(&'a DrawingEditor);

impl<'a> ShownProjections<'a> {
    pub(crate) fn get(&self, view: ViewId) -> Option<&'a ProjectResult> {
        self.0.shown(view).map(|(r, _)| r)
    }
}

impl Projections for ShownProjections<'_> {
    fn projection(&self, view: ViewId) -> Option<&ProjectResult> {
        self.get(view)
    }
}

/// One open drawing.
pub struct DrawingEditor {
    pub id: DrawingId,
    pub drawing: Drawing,
    /// The drawing's file once saved or opened (`drawing_files`).
    pub path: Option<std::path::PathBuf>,
    /// Its lasting identity, its file's: made with it,
    /// read with its file, written by every save but Save As. Its document
    /// in the engine is made for each save, so the save says it.
    pub uid: String,
    /// A sheet template's own tab: where it is saved.
    pub template: Option<crate::template_docs::TemplateDoc>,
    /// New Sheet in a template's tab, asking.
    pub new_sheet: Option<crate::template_docs::NewSheetChoice>,
    /// That file as the app last read or wrote it: a save notices another
    /// program wrote it since.
    pub on_disk: Option<crate::files::OnDisk>,
    /// The parts it shows, by model.
    pub models: BTreeMap<ModelId, ModelDoc>,
    cache: HashMap<ProjKey, Cached>,
    /// Asked for and not back yet: key and generation.
    asked: HashMap<ProjKey, u64>,
    /// What the views and the tool want, as [`Self::pump`] last had it, and
    /// what was asked since: what is asked for and not among it is dropped
    /// ([`Self::take_dropped`]).
    wanted: std::collections::HashSet<ProjKey>,
    /// The projections a view draws the hidden lines of, as last pumped.
    with_hidden: std::collections::HashSet<ProjKey>,
    /// Projections the engine could not make: the model's generation they
    /// were asked at, and why. Not asked again until the model changes; the views they are of show it.
    failed: HashMap<ProjKey, (u64, cad_words::Text)>,
    /// Views' lines from the part's mesh, shown while the engine's are
    /// coming, and the Model View tool's tiles.
    quick: HashMap<ProjKey, Quick>,
    /// Asked for and not back yet: key, generation and pixels.
    quick_asked: HashMap<ProjKey, (u64, u32)>,
    /// Models with no mesh to draw from at a generation (a part not
    /// shown): not asked again.
    no_mesh: std::collections::HashSet<(ModelId, u64)>,
    /// How many times [`Self::pump`] ran: when a projection was last
    /// wanted.
    pumps: u64,
    pub refs: BTreeMap<String, RefInfo>,
    layout: Layout,
    /// Bumped whenever the layout changes (the canvas re-uploads).
    pub version: u64,
    pub camera: SheetCamera,
    /// Fit the camera once the canvas knows its size.
    pub fit_pending: bool,
    /// The camera as the last fit left it, none before the first. Views
    /// coming in fit the drawing again only while the camera is still there:
    /// a pan or a zoom is never undone by lines arriving (an opened drawing
    /// went back to the whole sheet each time a view finished projecting
    /// again).
    fitted: Option<SheetCamera>,
    /// The views have been fitted once they were all in: once, not again
    /// each time lines arrive.
    fitted_views: bool,
    pub selection: Vec<Sel>,
    pub hover: Option<Sel>,
    /// The sheet under the pointer: it shows its grip (and an outline).
    pub hover_sheet: Option<SheetId>,
    /// The view near the pointer: it shows its padded box and grip.
    pub hover_view: Option<ViewId>,
    /// The sketch line or circle a Section or Detail started from: it
    /// becomes the cut line or the detail's circle, so it goes when the
    /// view is placed.
    from_sketch: Option<(cad_drawing::sketches::SketchOf, cad_protocol::sketch::GeoId)>,
    /// Model geometry under the cursor while a tool wants some.
    pub hover_pick: Option<ModelPick>,
    pub tool: Option<Tool>,
    /// The cursor on the canvas, millimetres.
    pub cursor: Option<P2>,
    pub shift: bool,
    pub alt: bool,
    /// ⌘ held (the part sketcher's: snapping and relations off).
    pub cmd: bool,
    pub drag: Option<Drag>,
    pub guides: Vec<Guide>,
    pub undo: Vec<(String, Drawing)>,
    pub redo: Vec<(String, Drawing)>,
    /// Unsaved changes: the history moved off where it was saved, or a
    /// change outside it (`mark_unsaved`). Undo back to the saved step
    /// clears it, as a part's `part_unsaved` does.
    pub modified: bool,
    /// How deep the undo history was when last saved (or opened); `None`
    /// once that state can no longer be reached by undo or redo.
    saved_at: Option<usize>,
    pub left_tab: LeftTab,
    pub style_selected: Option<(StyleKind, String)>,
    /// Style folders shown closed in the Styles tab.
    pub style_collapsed: std::collections::BTreeSet<(StyleKind, String)>,
    /// A style row being dragged over another: (kind, target row, where;
    /// a target folder row is `folder:<name>`).
    pub style_drop: Option<(StyleKind, String, DropAt)>,
    /// Outliner rows shown closed.
    pub outline_collapsed: std::collections::BTreeSet<Node>,
    /// An outliner row being dragged over another, and where it would go.
    pub outline_drop: Option<(Node, DropAt)>,
    /// Sorts of row the outliner's filter hides, whether what is under
    /// them goes too ("Hide Children", on), and whether its popup is open.
    pub outline_filter: std::collections::BTreeSet<RowSort>,
    pub filter_children: bool,
    pub filter_open: bool,
    /// The row being dragged (it fades while carried).
    pub outline_dragging: Option<Node>,
    /// Where a Shift-click's range starts in the outliner:
    /// the row last clicked alone or with ⌘; a range leaves it there.
    pub outline_anchor: Option<Node>,
    /// Tab or Shift-Tab committed this field: the panel opens the next or
    /// previous one (it knows their order).
    pub tab_to: Option<(Field, bool)>,
    /// Fields as the panels last drew them, in order, by group ("panel",
    /// "dialog"): what Tab moves through. Filled while drawing.
    pub tab_order: std::cell::RefCell<Vec<(&'static str, serde_json::Value)>>,
    /// The group fields being drawn belong to.
    pub tab_group: std::cell::Cell<&'static str>,
    /// Where the field being typed in and its `{{` list are on screen
    /// (window pixels, x y w h), as last drawn: a press there edits the
    /// field instead of confirming it.
    pub edit_boxes: std::rc::Rc<std::cell::RefCell<Vec<[f32; 4]>>>,
    /// The model chosen in the Models tab (its properties show), and the
    /// models shown closed there.
    pub model_selected: Option<ModelId>,
    /// The model the next view shows: the one whose Add View was used, or
    /// the one just added (several models a drawing).
    pub view_model: Option<ModelId>,
    /// The command started before the drawing showed any model (Standard 3 View,
    /// Flat Pattern): Model View's panel asks for the part under its name, and it
    /// goes on once there is one (`AppState::go_on_with_model`).
    pub wants_model: Option<&'static str>,
    /// Add Model is choosing among the open parts (the Models tab lists
    /// them).
    pub choosing_model: bool,
    pub models_collapsed: std::collections::BTreeSet<ModelId>,
    pub editing: Option<FieldEdit>,
    pub dialog: Option<Dialog>,
    /// Lost references shown in the banner's "Show them".
    pub show_lost: bool,
    /// Messages for the status bar (text, error).
    pub messages: Vec<(cad_words::Text, bool)>,
    /// What the engine itself said of a hosted sketch's failure, beside
    /// its message: the status bar's Details, as the part sketcher's.
    pub(crate) detail: Option<(cad_words::Text, String)>,
    pub(crate) requests: Vec<Request>,
    /// The sketch the part sketcher's editor is working on.
    pub sketch: Option<crate::drawing_sketch::HostedSketch>,
    /// A sketch tool waiting for the view or sheet it draws into.
    pub sketch_tool: Option<crate::app_state::SketchTool>,
    /// A relation chosen with nothing selected: modeless as
    /// a sketch tool, its picks go to the sketch under the pointer.
    pub sketch_relation: Option<cad_sketch::relations::Relation>,
    pub sketch_snaps: crate::sketch_edit::Snaps,
    /// How near a point of its sketch open picks, and how it is drawn
    /// (Settings' `sketch_look`, set as the drawing opens and changes).
    pub sketch_look: crate::sketch_edit::SketchLook,
    pub sketch_construction: bool,
    /// A press on sketch geometry with no tool: what, where (sketch
    /// coordinates), and whether its drag has begun.
    pub sketch_press: Option<(cad_sketch::items::SketchItem, P2, bool)>,
    pub system: System,
    /// Standard 3 View waiting for its projections (sheet).
    pending_std3: Option<SheetId>,
    /// The drawing as a drag started, so the drag is one undo step.
    drag_snapshot: Option<Drawing>,
    /// A panel's open drop-down (UI state, by name).
    pub dropdown: Option<String>,
    /// The cell of a tolerance frame the panel is open at.
    pub symbol_cell: crate::drawing_symbols::Cell,
    /// Settings › Snap views into alignment (Alt suppresses it anyway).
    pub snap_views: bool,
    /// Not editable here (the PDM: a committed version, someone else's
    /// lock, a release): a press selects, a drag only box-selects and a
    /// double-click types nothing (`AppState::follow_access`).
    pub read_only: bool,
    /// It is an item of Imbrex's: its revisions are its releases.
    pub imbrex: bool,
    /// The file the engine is still reading for this tab:
    /// shown from the click, its drawing empty, with the Loading card, until
    /// the drawing read takes its place (`drawing_files::apply_drawing_file`),
    /// or, before that, what Imbrex is sending.
    /// What would change it waits (`AppState::drawing_opening`).
    pub opening: Option<crate::files::Opening>,
    /// Settings › Quick views: a view shows lines worked out from the
    /// part's mesh until the engine's exact ones come.
    pub quick_views: bool,
    /// When each view got its first projection: it fades in over
    /// `FADE_IN`, rather than popping up.
    pub appeared: BTreeMap<ViewId, std::time::Instant>,
    /// What ⌘C last took in this drawing.
    pub clip: Option<Clip>,
    /// What the arrows last nudged: the next nudge of it joins that undo
    /// step, so a held arrow is one step.
    nudged: Option<Vec<Sel>>,
    /// Its row lit by ↑ ↓ (shown once a key moved it), and its choices as
    /// last drawn, for Enter.
    pub dropdown_hi: usize,
    pub dropdown_keyed: bool,
    pub dropdown_items: std::cell::RefCell<Vec<(&'static str, serde_json::Value, bool)>>,
    /// The open list and the row it was last scrolled to, none while none is
    /// open.
    pub dropdown_at: std::cell::RefCell<Option<(String, usize)>>,
    /// Each assembly model as last seen (its components, placements and
    /// parts' meshes, hashed): a change re-projects its views.
    pub assembly_marks: BTreeMap<ModelId, u64>,
    /// The references this drawing holds in its parts' holders that its
    /// file has (as opened or last saved): never pruned, as a copy of the
    /// file (its Save As, a PDM version) may use them too.
    saved_refs: std::collections::BTreeSet<String>,
    /// References the engine held for it since then, by model: those its
    /// next save does not use, and all of them when it closes unsaved,
    /// are removed from the part.
    made_refs: BTreeMap<String, ModelId>,
    /// References removed from the part that undo can bring back with
    /// their annotation: made again when it does.
    pruned_refs: std::collections::BTreeSet<String>,
    /// References just made, whose geometry the engine has not said yet
    /// (`settle_ends`).
    unresolved_refs: std::collections::BTreeSet<String>,
    /// What each reference was last asked of: its part's generation, and the
    /// configuration of it (`DrawingEditor::resolve_stale`).
    resolved_on: BTreeMap<String, (u64, Option<u64>)>,
    /// Another branch being merged into it, and the merge finished in it and
    /// not committed yet (`pdm_merge_drawing`).
    pub merging: Option<Box<crate::pdm_merge::Merging>>,
    pub merged: Option<Box<crate::pdm_merge::Finished>>,
    /// Models a merge brought, or shows at another version of their part: the
    /// parts to open (`drawing_files::open_merged_models`).
    pub(crate) to_link: Vec<ModelId>,
}

/// What Automode Dimension says on a view still projecting: its lines from
/// the mesh name no model element to measure.
pub const PROJECTING_WAITS: cad_words::Msg = words::THE_VIEW_IS_STILL_PROJECTING_DIMENSIONS;

/// Pick tolerance for selecting, logical pixels.
pub const PICK_PX: f64 = 7.0;
/// How far a tool reaches for model geometry, logical pixels (vertices win
/// within 60% of it).
pub const TOOL_PICK_PX: f64 = 14.0;
/// The arrows' step, paper millimetres, and Shift's.
pub const NUDGE_MM: f64 = 1.0;
pub const NUDGE_FAR_MM: f64 = 10.0;
/// A nudge's undo step.
const NUDGE: cad_words::Msg = words::NUDGE;
/// How long a view takes to fade in when its projection arrives.
pub const FADE_IN: std::time::Duration = std::time::Duration::from_millis(300);

/// A sheet's grip: screen pixels, inset from the sheet's
/// bottom-right corner. Only the grip selects a sheet, so a click on blank
/// paper never takes the sheet (and Delete with it).
pub const GRIP_PX: (f64, f64) = (24.0, 16.0);
pub const GRIP_INSET_PX: f64 = 5.0;
/// A view's hover box stands this far off its lines, logical pixels; its
/// grip sits in the box's corner.
pub const VIEW_PAD_PX: f64 = 20.0;
/// Snap tolerance for views lining up, logical pixels.
pub const ALIGN_PX: f64 = 8.0;

impl DrawingEditor {
    pub fn new(
        id: DrawingId,
        drawing: Drawing,
        models: BTreeMap<ModelId, ModelDoc>,
        system: System,
    ) -> Self {
        let mut e = DrawingEditor {
            id,
            drawing,
            path: None,
            uid: uuid::Uuid::now_v7().to_string(),
            template: None,
            new_sheet: None,
            on_disk: None,
            models,
            cache: HashMap::new(),
            asked: HashMap::new(),
            wanted: Default::default(),
            with_hidden: Default::default(),
            failed: HashMap::new(),
            quick: HashMap::new(),
            quick_asked: HashMap::new(),
            pumps: 0,
            no_mesh: Default::default(),
            refs: BTreeMap::new(),
            layout: Layout::default(),
            version: 1,
            camera: SheetCamera::new([210.0, 148.5], 2.0),
            fit_pending: true,
            fitted: None,
            fitted_views: false,
            selection: Vec::new(),
            hover: None,
            hover_sheet: None,
            hover_view: None,
            from_sketch: None,
            hover_pick: None,
            tool: None,
            cursor: None,
            cmd: false,
            shift: false,
            alt: false,
            drag: None,
            guides: Vec::new(),
            merging: None,
            merged: None,
            to_link: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            modified: false,
            saved_at: Some(0),
            left_tab: LeftTab::default(),
            style_selected: None,
            style_collapsed: Default::default(),
            style_drop: None,
            outline_collapsed: Default::default(),
            outline_drop: None,
            outline_filter: Default::default(),
            filter_children: true,
            filter_open: false,
            outline_dragging: None,
            outline_anchor: None,
            tab_to: None,
            tab_order: Default::default(),
            tab_group: std::cell::Cell::new("panel"),
            edit_boxes: Default::default(),
            model_selected: None,
            view_model: None,
            wants_model: None,
            choosing_model: false,
            models_collapsed: Default::default(),
            editing: None,
            dialog: None,
            show_lost: false,
            messages: Vec::new(),
            detail: None,
            requests: Vec::new(),
            sketch: None,
            sketch_tool: None,
            sketch_relation: None,
            sketch_snaps: Default::default(),
            sketch_look: Default::default(),
            sketch_construction: false,
            sketch_press: None,
            system,
            pending_std3: None,
            drag_snapshot: None,
            dropdown: None,
            symbol_cell: Default::default(),
            snap_views: true,
            read_only: false,
            imbrex: false,
            opening: None,
            nudged: None,
            quick_views: true,
            appeared: BTreeMap::new(),
            clip: None,
            dropdown_hi: 0,
            dropdown_keyed: false,
            dropdown_items: Default::default(),
            dropdown_at: Default::default(),
            assembly_marks: BTreeMap::new(),
            saved_refs: Default::default(),
            made_refs: BTreeMap::new(),
            pruned_refs: Default::default(),
            unresolved_refs: Default::default(),
            resolved_on: Default::default(),
        };
        e.saved_refs = e.held_refs().into_keys().collect();
        e.relayout();
        e.pump();
        // what was placed while its part was closed, or saved before the
        // engine answered, is referenced now its part is here
        e.ask_waiting_refs(None);
        e
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn label(&self) -> &str {
        &self.drawing.name
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }

    /// Whether it has something the app would send now (see
    /// [`Self::take_requests_showing`]).
    pub fn sends(&self, showing: bool) -> bool {
        self.requests
            .iter()
            .any(|r| showing || !matches!(r, Request::Project { .. }))
    }

    /// What the app sends the engine now. A drawing
    /// in the background keeps its projections (hidden-line removal,
    /// seconds a view on a big part, in the engine's one queue the
    /// modelling waits on) until its tab shows, as an extension's tab
    /// does with the part; everything else goes.
    pub fn take_requests_showing(&mut self, showing: bool) -> Vec<Request> {
        if showing {
            return self.take_requests();
        }
        let (kept, out) = std::mem::take(&mut self.requests)
            .into_iter()
            .partition(|r| matches!(r, Request::Project { .. }));
        self.requests = kept;
        out
    }

    pub fn take_messages(&mut self) -> Vec<(cad_words::Text, bool)> {
        std::mem::take(&mut self.messages)
    }

    /// The engine's words for a failure just said, with its message.
    pub fn take_detail(&mut self) -> Option<(cad_words::Text, String)> {
        self.detail.take()
    }

    pub(crate) fn say(&mut self, text: impl Into<cad_words::Text>, error: bool) {
        self.messages.push((text.into(), error));
    }

    /// For the assembly drawing tools (`drawing_assembly`).
    pub(crate) fn say_pub(&mut self, text: impl Into<cad_words::Text>, error: bool) {
        self.say(text, error);
    }

    /// Each view's projection, looked up where it is kept: what picks and
    /// layouts read, copying none (the canvas asks every frame, a hover
    /// every pointer move).
    pub(crate) fn projections(&self) -> ShownProjections<'_> {
        ShownProjections(self)
    }

    pub(crate) fn model_under_pub(&self, p: P2) -> Option<(SheetId, ModelPick)> {
        self.any_model_under(p)
    }

    // ------------------------------------------------------------ changes

    /// Keeps `before` as the step `label` undoes, at most
    /// [`UNDO_DEPTH`] of them: the oldest goes.
    fn keep_undo(&mut self, entry: (String, Drawing)) {
        self.undo.push(entry);
        if self.undo.len() > UNDO_DEPTH {
            let over = self.undo.len() - UNDO_DEPTH;
            self.undo.drain(..over);
            // the saved state counts steps from the oldest kept: dropped
            // with them, no undo reaches it again
            self.saved_at = self.saved_at.and_then(|at| at.checked_sub(over));
        }
    }

    /// Applies a change as one undo step.
    pub fn change(&mut self, label: &str, f: impl FnOnce(&mut Drawing)) {
        let before = self.drawing.clone();
        f(&mut self.drawing);
        self.keep_centres(&before);
        if self.drawing != before {
            self.push_undo(label, before);
        }
        self.prune_selection();
        self.relayout();
        self.pump();
    }

    /// Records `before` as an undo step named `label` (a gesture whose
    /// changes were made as it went).
    pub fn push_undo(&mut self, label: &str, before: Drawing) {
        self.nudged = None;
        // the saved state was undone past and is dropped with the redo
        // steps: no undo or redo reaches it again
        if self.saved_at.is_some_and(|at| at > self.undo.len()) {
            self.saved_at = None;
        }
        self.keep_undo((label.to_owned(), before));
        self.redo.clear();
        self.modified = true;
    }

    /// `drawing` laid out with the lines `views` alone, nothing asked of an
    /// engine: a version of a drawing, to show beside a merge.
    pub(crate) fn laid(
        drawing: Drawing,
        views: Vec<SavedView>,
        refs: BTreeMap<String, RefInfo>,
        system: System,
    ) -> Layout {
        let models = drawing.models.iter().map(|l| (l.id, ModelDoc::away(l)));
        let models = models.collect();
        let mut e = DrawingEditor::new(DrawingId(0), drawing, models, system);
        e.refs = refs;
        e.seed_saved(views);
        e.relayout();
        std::mem::take(&mut e.layout)
    }

    /// `drawing`, a branch merged into this one, taken as one undo step named
    /// `label`, its views with the lines `views` until the engine has them.
    pub(crate) fn take_merge(&mut self, label: &str, drawing: Drawing, views: Vec<SavedView>) {
        let before = std::mem::replace(&mut self.drawing, drawing);
        self.link_as(&before);
        self.push_undo(label, before);
        self.seed_saved(views);
        self.after_history();
        self.modified = true;
    }

    /// The models new since `before`, or at another version of their part, to
    /// be linked to theirs.
    fn link_as(&mut self, before: &Drawing) {
        for l in &self.drawing.models {
            let known = self.models.contains_key(&l.id);
            let same = before.model(l.id).is_some_and(|b| b.path == l.path);
            if !known || !same {
                self.models.insert(l.id, ModelDoc::away(l));
                self.to_link.push(l.id);
            }
        }
    }

    /// Runs `f` as one undo step named `label`, however many it makes of
    /// what it changes; refused, nothing of it is kept (a script's change).
    pub(crate) fn one_step<R>(
        &mut self,
        label: &str,
        f: impl FnOnce(&mut Self) -> Result<R, String>,
    ) -> Result<R, String> {
        let before = self.drawing.clone();
        let (undo, redo) = (
            std::mem::take(&mut self.undo),
            std::mem::take(&mut self.redo),
        );
        let (saved_at, modified) = (self.saved_at, self.modified);
        let done = f(self);
        self.undo = undo;
        self.redo = redo;
        self.saved_at = saved_at;
        self.modified = modified;
        if done.is_ok() {
            if self.drawing != before {
                self.push_undo(label, before);
            }
            return done;
        }
        self.drawing = before;
        self.take_back();
        done
    }

    /// The drawing put back as it was: what was asked for what went with it
    /// is not asked, and it is laid out again.
    fn take_back(&mut self) {
        let d = &self.drawing;
        self.requests.retain(|r| match r {
            Request::AddRefs { ann, .. } => d.annotation(*ann).is_some(),
            _ => true,
        });
        self.prune_selection();
        self.sketch_after_history();
        self.relayout();
        self.pump();
    }

    /// Takes back the last undo step for good, where it is still `label`
    /// (a script's change that came to nothing).
    pub(crate) fn drop_step(&mut self, label: &str) -> bool {
        if self.undo.last().is_none_or(|u| u.0 != label) || !self.redo.is_empty() {
            return false;
        }
        if let Some((_, before)) = self.undo.pop() {
            self.drawing = before;
            self.modified = self.saved_at != Some(self.undo.len());
            self.take_back();
        }
        true
    }

    /// Nothing it asked of the engine is out: its views have their lines
    /// (or cannot), and its sketches are solved. What is asked of a drawing
    /// in the background is not out, and is not on its way either.
    pub(crate) fn settled(&self) -> bool {
        let waits = |r: &Request| !matches!(r, Request::Quick { .. });
        self.pending_std3.is_none()
            && !self.sketch_unsettled()
            && !self.requests.iter().any(waits)
            && !self.drawing.views.iter().any(|v| {
                let out = |key: &ProjKey| {
                    self.asked.contains_key(key)
                        && self.models.get(&v.model).is_some_and(|m| {
                            !m.missing
                                && self.cache.get(key).is_none_or(|c| {
                                    c.generation < m.generation || lacks_hidden(v, c)
                                })
                                && self.failed.get(key).is_none_or(|f| f.0 < m.generation)
                        })
                };
                out(&self.view_key(v.id)) || self.ghost_key(v.id).is_some_and(|k| out(&k))
            })
    }

    /// The lines of a view as the engine has them now, not those kept from
    /// before its model changed or worked out from its mesh.
    pub(crate) fn lines(&self, view: ViewId) -> Option<&ProjectResult> {
        match self.shown(view) {
            Some((r, Shown::Exact | Shown::HiddenComing)) => Some(r),
            _ => None,
        }
    }

    /// Saved (or opened) as it is now: unsaved again once the history
    /// moves off this step.
    pub fn mark_saved(&mut self) {
        self.modified = false;
        self.saved_at = Some(self.undo.len());
    }

    /// A change outside the undo history (the part's new file, a name
    /// from the PDM, an autosave recovered): unsaved whatever undo does.
    pub fn mark_unsaved(&mut self) {
        self.modified = true;
        self.saved_at = None;
    }

    /// Views whose scale a change altered (a sheet's scale, a view's) stay
    /// centred where they were rather than growing from their origin.
    fn keep_centres(&mut self, before: &Drawing) {
        let mut moves = Vec::new();
        for v in &self.drawing.views {
            let Some(old) = before.view(v.id) else {
                continue;
            };
            if old.at != v.at || matches!(v.kind, ViewKind::Detail { .. }) {
                continue;
            }
            let (s0, s1) = (
                before.view_scale(v.id).value(),
                self.drawing.view_scale(v.id).value(),
            );
            if (s0 - s1).abs() < 1e-12 {
                continue;
            }
            let Some(info) = self.layout.views.get(&v.id) else {
                continue;
            };
            let c = info.bounds.center();
            let cv = info.xform.to_view(c);
            moves.push((v.id, [c[0] - cv[0] * s1, c[1] + cv[1] * s1]));
        }
        for (id, at) in moves {
            if let Some(v) = self.drawing.view_mut(id) {
                v.at = at;
            }
        }
    }

    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|u| u.0.as_str())
    }

    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|u| u.0.as_str())
    }

    pub fn undo(&mut self) -> bool {
        let Some((label, d)) = self.undo.pop() else {
            return false;
        };
        self.nudged = None;
        let now = std::mem::replace(&mut self.drawing, d);
        self.keep_filed(&now, &label);
        self.redo.push((label, now));
        self.after_history();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some((label, d)) = self.redo.pop() else {
            return false;
        };
        self.nudged = None;
        let now = std::mem::replace(&mut self.drawing, d);
        self.keep_filed(&now, &label);
        self.keep_undo((label, now));
        self.after_history();
        true
    }

    /// Its file and its parts' files are no step of its history: what a
    /// save noted of them (its name is its file's) stays as that moves. A
    /// merge's step, `label` says, may have taken another version of a part.
    fn keep_filed(&mut self, now: &Drawing, label: &str) {
        // nor is what Imbrex says of its releases
        self.drawing.revisions.released = now.revisions.released.clone();
        if self.path.is_some() && self.template.is_none() {
            self.drawing.name = now.name.clone();
        }
        if label.starts_with("Merge ") {
            return self.link_as(now);
        }
        for l in &mut self.drawing.models {
            if let Some(n) = now.models.iter().find(|n| n.id == l.id) {
                l.path = n.path.clone();
                l.rel = n.rel.clone();
                l.uid = n.uid.clone();
            }
        }
    }

    fn after_history(&mut self) {
        self.tool = None;
        self.editing = None;
        self.modified = self.saved_at != Some(self.undo.len());
        self.prune_selection();
        self.sketch_after_history();
        // an annotation back whose reference a save removed from the part
        self.remake_pruned_refs();
        self.resolve_stale();
        self.relayout();
        self.pump();
    }

    pub(crate) fn prune_selection(&mut self) {
        let d = &self.drawing;
        // a view or an annotation hidden stays selected by its row, so Hide
        // goes back to Show on it; what is
        // picked on the sheet of a hidden view, not drawn, goes
        self.selection.retain(|s| match s {
            Sel::View(v) => d.view(*v).is_some(),
            // a line, a vertex goes with its view
            Sel::Edge(v, _) | Sel::Vertex(v, _) => {
                d.view(*v).is_some() && !d.is_hidden(Node::View(*v))
            }
            // a ghost goes with its view's ghosts
            Sel::Ghost(v, _) => d
                .view(*v)
                .is_some_and(|v| v.ghosts && !v.hidden_parts.is_empty()),
            Sel::Ann(a) => d.annotation(*a).is_some(),
            Sel::Sheet(s) | Sel::Field(s, _) => d.sheet(*s).is_some(),
            Sel::Mark(s, m) => own_mark(d, *s, *m).is_some(),
        });
        if let Some(h) = self.hover
            && !match h {
                Sel::View(v) | Sel::Edge(v, _) | Sel::Vertex(v, _) => d.view(v).is_some(),
                Sel::Ghost(v, _) => d.view(v).is_some_and(|v| v.ghosts),
                Sel::Ann(a) => d.annotation(a).is_some(),
                Sel::Sheet(s) | Sel::Field(s, _) => d.sheet(s).is_some(),
                Sel::Mark(s, m) => own_mark(d, s, m).is_some(),
            }
        {
            self.hover = None;
        }
    }

    /// Each view's projection as the layout wants it.
    /// The model element a view's curve shows (a detail's, what it
    /// enlarges): what an edge's line style is kept by.
    pub fn curve_element(&self, view: ViewId, curve: u32) -> Option<String> {
        let mut id = view;
        for _ in 0..32 {
            match self.drawing.view(id)?.kind {
                ViewKind::Detail { parent, .. } => id = parent,
                _ => break,
            }
        }
        let c = self.cache.get(&self.view_key(id))?;
        Some(
            c.result
                .curves
                .get(curve as usize)?
                .source
                .as_ref()?
                .0
                .clone(),
        )
    }

    /// The lines a view shows (a detail: its parent's) and how they
    /// stand: the engine's of the model as it is, else the mesh's of it
    /// (with Quick views on), else what the engine gave before.
    fn shown(&self, id: ViewId) -> Option<(&ProjectResult, Shown)> {
        let v = self.drawing.view(id)?;
        let id = match v.kind {
            ViewKind::Detail { parent, .. } => parent,
            _ => id,
        };
        let key = self.view_key(id);
        let generation = self.models.get(&v.model).map_or(0, |m| m.generation);
        let exact = self.cache.get(&key);
        if let Some(c) = exact.filter(|c| c.generation >= generation) {
            let how = match lacks_hidden(v, c) {
                true => Shown::HiddenComing,
                false => Shown::Exact,
            };
            return Some((&c.result, how));
        }
        // what the file kept, while the engine checks the model is still
        // what it was of: the engine's lines, before the mesh's
        if let Some(c) = exact.filter(|c| c.saved) {
            return Some((&c.result, Shown::Saved));
        }
        // a view the engine could not draw shows that, not the mesh's
        // lines dimmed as if they were coming: they never
        // would, and exports waited for them for ever
        let quick = self
            .quick
            .get(&key)
            .filter(|_| self.quick_views && self.view_failure(id).is_none());
        if let Some(q) = quick.filter(|q| q.generation >= generation) {
            return Some((&q.result, Shown::Quick));
        }
        match (exact, quick) {
            (Some(c), _) => Some((&c.result, Shown::Stale)),
            (None, Some(q)) => Some((&q.result, Shown::Quick)),
            (None, None) => None,
        }
    }

    /// What a view whose lines are not final says: "Projecting…" until it
    /// has had the engine's, "Updating…" after.
    pub fn pending_label(&self, v: ViewId) -> &'static str {
        match self.shown(v) {
            Some((_, Shown::Quick))
                if self.view_projection_params(v).is_some_and(|(m, f, s)| {
                    !self.cache.contains_key(
                        &self
                            .key_in(m, &f, s.as_ref(), self.view_hides(v))
                            .as_exploded(self.drawing.exploded_of(v)),
                    )
                }) =>
            {
                words::PROJECTING.text()
            }
            _ => words::UPDATING.text(),
        }
    }

    /// Some view shows the mesh's lines, not the engine's, or the file's
    /// while the engine checks its part is as it was (a
    /// part not open keeps what it showed, as a part closed does): what
    /// exports wait for.
    pub fn exports_wait(&self) -> bool {
        self.drawing.views.iter().any(|v| match self.shown(v.id) {
            Some((_, Shown::Quick)) => true,
            Some((_, Shown::Saved | Shown::HiddenComing)) => {
                self.models.get(&v.model).is_some_and(|m| !m.missing)
            }
            _ => false,
        })
    }

    /// Each assembly view's ghosts, as last projected (Shift+H).
    pub fn ghost_projections(&self) -> BTreeMap<ViewId, ProjectResult> {
        let mut out = BTreeMap::new();
        for v in &self.drawing.views {
            if let Some(key) = self.ghost_key(v.id)
                && let Some(c) = self.cache.get(&key)
            {
                out.insert(v.id, c.result.clone());
            }
        }
        out
    }

    pub fn relayout(&mut self) {
        let projections = self.projections();
        let ghosts = self.ghost_projections();
        self.layout = layout::layout(&Input {
            ghosts: &ghosts,
            drawing: &self.drawing,
            projections: &projections,
            refs: &self.refs,
            system: self.system.clone(),
        });
        self.version += 1;
    }

    /// Views whose lines are not final (shown dimmed, "Updating…" or
    /// "Projecting…"): the engine's of the model before it changed, or the
    /// mesh's while the engine's are coming.
    pub fn stale_views(&self) -> Vec<ViewId> {
        self.drawing
            .views
            .iter()
            .filter(|v| {
                matches!(
                    self.shown(v.id),
                    Some((_, Shown::Stale | Shown::Quick | Shown::HiddenComing))
                )
            })
            // one the engine could not draw says so instead
            .filter(|v| self.view_failure(v.id).is_none())
            .map(|v| v.id)
            .collect()
    }

    /// A view whose lines are still coming from the engine: none yet, or
    /// only the mesh's, which name no model element to dimension, or the file's until the engine says they are still
    /// the model's. Not one that failed, nor of a part not
    /// open.
    pub fn projecting(&self, v: ViewId) -> bool {
        let Some(view) = self.drawing.view(v) else {
            return false;
        };
        if self.models.get(&view.model).is_none_or(|m| m.missing) || self.view_failure(v).is_some()
        {
            return false;
        }
        matches!(self.shown(v), None | Some((_, Shown::Quick | Shown::Saved)))
    }

    /// The names of the views the engine could not draw: what an export
    /// leaves out.
    pub fn failed_view_names(&self) -> Vec<String> {
        self.drawing
            .views
            .iter()
            .filter(|v| self.view_failure(v.id).is_some())
            .map(|v| v.name.clone())
            .collect()
    }

    // -------------------------------------------------------- projections

    /// The frame and cut a view projects with.
    pub fn view_projection_params(
        &self,
        id: ViewId,
    ) -> Option<(ModelId, ViewFrame, Option<SectionCut>)> {
        let d = &self.drawing;
        let v = d.view(id)?;
        match &v.kind {
            ViewKind::Section { parent, a, b, flip } => {
                let pf = d.view_frame(*parent);
                let (f, _) = section_frame(&pf, *a, *b, *flip);
                let cut = d.section_cut(id)?;
                Some((v.model, f, Some(cut)))
            }
            ViewKind::Detail { parent, .. } => self.view_projection_params(*parent),
            _ => Some((v.model, d.view_frame(id), None)),
        }
    }

    /// The components hidden in a view of an assembly (a detail: its
    /// parent's).
    pub fn view_hidden_parts(&self, id: ViewId) -> Vec<ObjectName> {
        let d = &self.drawing;
        let mut id = id;
        for _ in 0..32 {
            let Some(v) = d.view(id) else { break };
            match v.kind {
                ViewKind::Detail { parent, .. } => id = parent,
                _ => return v.hidden_parts.clone(),
            }
        }
        Vec::new()
    }

    /// What the display state a view shows hides; none
    /// while its model's states are not known.
    fn view_hides(&self, id: ViewId) -> Option<&StateHides> {
        self.drawing.state_of(id).map(|s| &s.hides)
    }

    /// The view the tool running makes one of `model` from, which the new one
    /// looks as.
    fn tool_parent(&self, model: ModelId) -> Option<ViewId> {
        match &self.tool {
            Some(Tool::Projected { parent, .. } | Tool::Section { parent, .. }) => *parent,
            _ => None,
        }
        .filter(|p| self.drawing.view(*p).is_some_and(|v| v.model == model))
    }

    /// What a new view of the model hides: as the view it is made from, else
    /// its default state's.
    fn model_hides(&self, model: ModelId) -> Option<&StateHides> {
        match self.tool_parent(model) {
            Some(p) => self.view_hides(p),
            None => Some(&self.drawing.model(model)?.state(None)?.hides),
        }
    }

    /// The exploded view a new view of the model shows: that of the view it is
    /// made from, else none.
    fn model_exploded(&self, model: ModelId) -> Option<&ModelExploded> {
        self.drawing.exploded_of(self.tool_parent(model)?)
    }

    /// The key of a view of `model` in a state hiding `hides`.
    fn key_in(
        &self,
        model: ModelId,
        frame: &ViewFrame,
        section: Option<&SectionCut>,
        hides: Option<&StateHides>,
    ) -> ProjKey {
        ProjKey::new(model, frame, section).as_state(hides)
    }

    /// The key of a new view of `model`, in its default state.
    fn key_new(&self, model: ModelId, frame: &ViewFrame, section: Option<&SectionCut>) -> ProjKey {
        self.key_in(model, frame, section, self.model_hides(model))
            .as_exploded(self.model_exploded(model))
    }

    fn view_key(&self, id: ViewId) -> ProjKey {
        match self.view_projection_params(id) {
            Some((m, f, s)) => self
                .key_in(m, &f, s.as_ref(), self.view_hides(id))
                .as_exploded(self.drawing.exploded_of(id))
                .hiding(&self.view_hidden_parts(id), false)
                .flat(self.view_flat(id).as_ref()),
            None => ProjKey::new(ModelId(0), &Orient::Front.frame(), None),
        }
    }

    /// The sheet metal body a flat pattern view lays flat (a detail of
    /// one: its parent's); none for any other view.
    pub fn view_flat(&self, id: ViewId) -> Option<ObjectName> {
        let mut id = id;
        for _ in 0..32 {
            match &self.drawing.view(id)?.kind {
                ViewKind::Detail { parent, .. } => id = *parent,
                ViewKind::Flat { body } => return Some(body.clone()),
                _ => return None,
            }
        }
        None
    }

    /// The key of a view's ghosts, when it shows them.
    fn ghost_key(&self, id: ViewId) -> Option<ProjKey> {
        let v = self.drawing.view(id)?;
        if !v.ghosts || v.hidden_parts.is_empty() || matches!(v.kind, ViewKind::Detail { .. }) {
            return None;
        }
        let (m, f, s) = self.view_projection_params(id)?;
        Some(
            self.key_in(m, &f, s.as_ref(), self.view_hides(id))
                .as_exploded(self.drawing.exploded_of(id))
                .hiding(&v.hidden_parts, true),
        )
    }

    /// Asks for a projection unless it is cached for the model's current
    /// generation or already asked for.
    fn want(&mut self, model: ModelId, frame: ViewFrame, section: Option<SectionCut>) -> ProjKey {
        let state = self.model_hides(model).cloned();
        let exploded = self.model_exploded(model).cloned();
        let none = Vec::new();
        self.want_with(model, frame, section, none, false, None, state, exploded)
    }

    /// [`Self::want`] of an assembly's view leaving `hide` out, or
    /// (`ghosts`) of just `hide`.
    #[allow(clippy::too_many_arguments)]
    fn want_with(
        &mut self,
        model: ModelId,
        frame: ViewFrame,
        section: Option<SectionCut>,
        hide: Vec<ObjectName>,
        ghosts: bool,
        flat: Option<ObjectName>,
        state: Option<StateHides>,
        exploded: Option<ModelExploded>,
    ) -> ProjKey {
        let key = self
            .key_in(model, &frame, section.as_ref(), state.as_ref())
            .as_exploded(exploded.as_ref())
            .hiding(&hide, ghosts)
            .flat(flat.as_ref());
        let Some(m) = self.models.get(&model) else {
            return key;
        };
        if m.missing {
            return key;
        }
        let cached = self.cache.get(&key);
        let hidden = self.with_hidden.contains(&key);
        let lacks = |c: &Cached| hidden && c.result.hidden_left_out;
        let fresh = cached.is_some_and(|c| c.generation >= m.generation && !lacks(c));
        // the file's: only whether the model still has its revision
        let check = cached
            .filter(|c| c.saved && !lacks(c))
            .map(|c| c.result.revision.clone());
        let asked = self.asked.get(&key).is_some_and(|g| *g >= m.generation);
        let failed = self.failed.get(&key).is_some_and(|f| f.0 >= m.generation);
        if !fresh && !asked && !failed {
            self.asked.insert(key.clone(), m.generation);
            self.wanted.insert(key.clone());
            // the same lines asked for at an older generation and not sent
            // yet (a drawing in the background) are not wanted now
            self.requests
                .retain(|r| !matches!(r, Request::Project { key: k, .. } if *k == key));
            let (hide, only) = if ghosts {
                (Vec::new(), hide)
            } else {
                (hide, Vec::new())
            };
            let configuration = self.drawing.model(model).and_then(|l| l.configuration);
            self.requests.push(Request::Project {
                key: key.clone(),
                generation: m.generation,
                doc: m.doc,
                configuration,
                object: m.object.clone(),
                frame,
                section,
                hide,
                only,
                flat,
                check,
                state,
                exploded,
                hidden,
            });
        }
        key
    }

    /// Asks for a view's lines from the part's mesh
    /// unless the engine's for the model's current generation are in, or
    /// the mesh's at `pixels` or more, or asked for. Not of an assembly
    /// (its components' meshes are not one shape) or a part not open.
    fn want_quick(&mut self, model: ModelId, frame: ViewFrame, pixels: u32) {
        // the mesh is the whole part: nothing of it can be left out
        if self.model_hides(model).is_some_and(|h| !h.is_empty()) {
            return;
        }
        let key = self.key_new(model, &frame, None);
        let Some(m) = self.models.get(&model) else {
            return;
        };
        let generation = m.generation;
        if !self.has_mesh(model) {
            return;
        }
        let enough = |g: u64, px: u32| g >= generation && px >= pixels;
        // the file's lines show until the engine has checked them: the mesh's would not show
        if self
            .cache
            .get(&key)
            .is_some_and(|c| c.saved || c.generation >= generation)
            || self
                .quick
                .get(&key)
                .is_some_and(|q| enough(q.generation, q.pixels))
            || self
                .quick_asked
                .get(&key)
                .is_some_and(|(g, px)| enough(*g, *px))
        {
            return;
        }
        self.quick_asked.insert(key.clone(), (generation, pixels));
        self.requests.push(Request::Quick {
            key,
            generation,
            doc: m.doc,
            configuration: self.drawing.model(model).and_then(|l| l.configuration),
            object: m.object.clone(),
            frame,
            pixels,
        });
    }

    /// The model's views can have lines from its mesh: a part open, shown
    /// in the app (not an assembly, nor one whose mesh was not there).
    fn has_mesh(&self, model: ModelId) -> bool {
        self.models.get(&model).is_some_and(|m| {
            !m.missing && !self.meshless(model) && !self.no_mesh.contains(&(model, m.generation))
        })
    }

    /// The model has no one mesh to draw from: an assembly.
    fn meshless(&self, model: ModelId) -> bool {
        self.drawing
            .models
            .iter()
            .any(|l| l.id == model && l.assembly)
    }

    /// Queues what the views and the running tool need.
    pub fn pump(&mut self) {
        let mut wanted = std::collections::HashSet::new();
        let views: Vec<ViewId> = self.drawing.views.iter().map(|v| v.id).collect();
        self.with_hidden = self
            .drawing
            .views
            .iter()
            .filter(|v| v.hidden_lines != HiddenLines::Removed)
            .flat_map(|v| [Some(self.view_key(v.id)), self.ghost_key(v.id)])
            .flatten()
            .collect();
        for id in views {
            if let Some((m, f, s)) = self.view_projection_params(id) {
                let hide = self.view_hidden_parts(id);
                let flat = self.view_flat(id);
                let state = self.view_hides(id).cloned();
                let exploded = self.drawing.exploded_of(id).cloned();
                if self.ghost_key(id).is_some() {
                    wanted.insert(self.want_with(
                        m,
                        f,
                        s.clone(),
                        hide.clone(),
                        true,
                        None,
                        state.clone(),
                        exploded.clone(),
                    ));
                }
                // a flat is already 2D: nothing to draw from the mesh first
                let whole = state.as_ref().is_none_or(StateHides::is_empty);
                if self.quick_views && s.is_none() && flat.is_none() && whole {
                    self.want_quick(m, f, cad_drawing::quick::VIEW_PIXELS);
                    wanted.insert(self.key_new(m, &f, None));
                }
                wanted.insert(self.want_with(m, f, s, hide, false, flat, state, exploded));
            }
        }
        // the flat a Flat Pattern tool places, to preview it
        if let Some(Tool::FlatView { body }) = self.tool.clone()
            && let Some(m) = self.model_for_new_view()
        {
            wanted.insert(self.want_with(
                m,
                cad_drawing::model::flat_frame(),
                None,
                Vec::new(),
                false,
                Some(body),
                None,
                None,
            ));
        }
        for (m, f, s) in self.tool_needs() {
            wanted.insert(self.want(m, f, s));
        }
        for (m, f) in self.tool_quick_needs() {
            self.want_quick(m, f, cad_drawing::quick::TILE_PIXELS);
            wanted.insert(self.key_new(m, &f, None));
        }
        if let Some(sheet) = self.pending_std3 {
            if let Some(m) = self.model_for_new_view() {
                for f in self.standard_3_frames() {
                    if self.quick_views {
                        self.want_quick(m, f, cad_drawing::quick::VIEW_PIXELS);
                    }
                    // asked again where they are not what was asked for: an
                    // assembly's display states, known once its parts are,
                    // hide something
                    wanted.insert(self.want(m, f, None));
                }
            }
            self.try_standard_3(sheet);
        }
        self.evict(&wanted);
        self.wanted = wanted;
    }

    /// The projections asked for that nothing wants any more (a view
    /// cancelled or undone while it projected, a tool put away before it
    /// placed one): asked for again if they are wanted again. The app stops
    /// the engine working one out, which would hold up all that comes after
    /// it.
    pub(crate) fn take_dropped(&mut self) -> Vec<ProjKey> {
        let gone: Vec<ProjKey> = self
            .asked
            .keys()
            .filter(|k| !self.wanted.contains(*k))
            .cloned()
            .collect();
        for key in &gone {
            self.asked.remove(key);
        }
        self.requests
            .retain(|r| !matches!(r, Request::Project { key, .. } if gone.contains(key)));
        gone
    }

    /// Keeps what the views and the tool want, and of the rest the
    /// [`SPARE_PROJECTIONS`] most lately wanted.
    fn evict(&mut self, wanted: &std::collections::HashSet<ProjKey>) {
        self.pumps += 1;
        let now = self.pumps;
        for k in wanted {
            if let Some(c) = self.cache.get_mut(k) {
                c.wanted = now;
            }
            if let Some(q) = self.quick.get_mut(k) {
                q.wanted = now;
            }
        }
        fn spare<V>(
            map: &mut HashMap<ProjKey, V>,
            wanted: &std::collections::HashSet<ProjKey>,
            when: impl Fn(&V) -> u64,
        ) {
            let mut rest: Vec<(u64, ProjKey)> = map
                .iter()
                .filter(|(k, _)| !wanted.contains(*k))
                .map(|(k, v)| (when(v), k.clone()))
                .collect();
            if rest.len() <= SPARE_PROJECTIONS {
                return;
            }
            rest.sort_unstable_by(|a, b| b.cmp(a));
            for (_, k) in rest.into_iter().skip(SPARE_PROJECTIONS) {
                map.remove(&k);
            }
        }
        spare(&mut self.cache, wanted, |c| c.wanted);
        spare(&mut self.quick, wanted, |q| q.wanted);
        // a generation gone by has nothing more to say of its mesh
        let models = &self.models;
        self.no_mesh
            .retain(|(m, g)| models.get(m).is_some_and(|x| x.generation == *g));
    }

    /// What the running tool previews from the part's mesh: Model View's
    /// tiles, whatever the setting (thumbnails, never on paper), and with
    /// Quick views on, a projected view's every way.
    fn tool_quick_needs(&self) -> Vec<(ModelId, ViewFrame)> {
        let d = &self.drawing;
        match &self.tool {
            Some(Tool::ModelView { .. }) => self
                .model_for_new_view()
                .map(|m| Orient::PICKER.iter().map(|o| (m, o.frame())).collect())
                .unwrap_or_default(),
            Some(Tool::Projected {
                parent: Some(p), ..
            }) if self.quick_views => {
                let Some(v) = d.view(*p) else { return vec![] };
                let pf = d.view_frame(*p);
                PROJECTED_DIRS
                    .iter()
                    .map(|dir| (v.model, projected_frame(&pf, *dir, d.settings.projection)))
                    .collect()
            }
            _ => vec![],
        }
    }

    /// The projections the running tool previews with.
    fn tool_needs(&self) -> Vec<(ModelId, ViewFrame, Option<SectionCut>)> {
        let d = &self.drawing;
        let model = self.model_for_new_view();
        match &self.tool {
            // the one it would place: its tiles come from the mesh, and
            // each was an exact projection, seconds on a big part, queued
            // ahead of the view placed; the tiles of a
            // model with no mesh (an assembly) still are
            Some(Tool::ModelView { orient }) => match model {
                Some(m) if !self.has_mesh(m) => Orient::PICKER
                    .iter()
                    .map(|o| (m, o.frame(), None))
                    .collect(),
                Some(m) => vec![(m, orient.frame(), None)],
                None => vec![],
            },
            Some(Tool::Projected {
                parent: Some(p), ..
            }) if !self.quick_views || d.view(*p).is_none_or(|v| !self.has_mesh(v.model)) => {
                let Some(v) = d.view(*p) else { return vec![] };
                let pf = d.view_frame(*p);
                PROJECTED_DIRS
                    .iter()
                    .map(|dir| {
                        (
                            v.model,
                            projected_frame(&pf, *dir, d.settings.projection),
                            None,
                        )
                    })
                    .collect()
            }
            Some(Tool::Section {
                parent: Some(p),
                a: Some(a),
                b: Some(b),
                flip,
                ..
            }) => {
                let Some(v) = d.view(*p) else { return vec![] };
                let (f, mut cut) = section_frame(&d.view_frame(*p), *a, *b, *flip);
                let (f2, mut cut2) = section_frame(&d.view_frame(*p), *a, *b, !*flip);
                cut.parents = d.section_parents(*p);
                cut2.parents = cut.parents.clone();
                vec![(v.model, f, Some(cut)), (v.model, f2, Some(cut2))]
            }
            _ => vec![],
        }
    }

    /// A projection came back.
    pub fn on_projected(&mut self, key: ProjKey, generation: u64, result: ProjectResult) {
        if self.asked.get(&key) == Some(&generation) {
            self.asked.remove(&key);
        }
        log::debug!(
            target: "cad::drawings",
            "projected model {:?} at generation {generation}: {}",
            key.model,
            result.revision
        );
        let newer = self
            .cache
            .get(&key)
            .is_none_or(|c| c.generation <= generation);
        if newer {
            let wanted = self.pumps;
            self.cache.insert(
                key,
                Cached {
                    result,
                    generation,
                    wanted,
                    saved: false,
                },
            );
        }
        self.took_lines();
    }

    /// The engine answered a check of the projection the file kept
    /// (`Request::Project::check`) with the revision the
    /// model has now: the same, and the file's lines are the model's as it
    /// is at `generation`, never projected again; another, and they show
    /// as before it changed (dimmed, "Updating…") while it projects anew.
    /// An engine that projects instead (FreeCAD's) answers the same way.
    pub fn on_checked(&mut self, key: ProjKey, generation: u64, revision: String) {
        if self.asked.get(&key) == Some(&generation) {
            self.asked.remove(&key);
        }
        log::debug!(
            target: "cad::drawings",
            "checked model {:?} at generation {generation}: {revision}, the file's {:?}",
            key.model,
            self.cache.get(&key).map(|c| (&c.result.revision, c.saved))
        );
        if let Some(c) = self.cache.get_mut(&key) {
            if c.result.revision == revision {
                // the model at `generation` has these lines (a check
                // answered after another is as true); a newer one is
                // checked again
                c.generation = c.generation.max(generation);
            } else if c.saved {
                // of the model before it changed: older than it, and
                // projected anew
                c.saved = false;
            }
        }
        // the lines shown are the same: nothing to lay out again (the
        // canvas dims by `stale_views`), what is still wanted asked for
        self.pump();
    }

    /// The engine's projections of the views as they show now, to keep in
    /// the drawing's file: each view's, its ghosts', the
    /// file's own not yet checked; never the mesh's.
    pub fn saved_views(&self) -> Vec<SavedView> {
        let mut keys: Vec<ProjKey> = Vec::new();
        for v in &self.drawing.views {
            if matches!(v.kind, ViewKind::Detail { .. }) {
                continue;
            }
            keys.push(self.view_key(v.id));
            keys.extend(self.ghost_key(v.id));
        }
        keys.sort();
        keys.dedup();
        keys.into_iter()
            .filter_map(|key| {
                let c = self.cache.get(&key)?;
                Some(SavedView {
                    key,
                    result: c.result.clone(),
                })
            })
            .collect()
    }

    /// Each section view's keys as a file saved before that changed
    /// has them, and what they are now.
    fn older_keys(&self) -> HashMap<ProjKey, ProjKey> {
        let mut out = HashMap::new();
        for v in &self.drawing.views {
            let Some((m, f, Some(s))) = self.view_projection_params(v.id) else {
                continue;
            };
            let old = ProjKey::by_line_end(m, &f, Some(&s)).as_state(self.view_hides(v.id));
            if let Some(now) = self.ghost_key(v.id) {
                out.insert(old.clone().hiding(&v.hidden_parts, true), now);
            }
            out.insert(
                old.hiding(&self.view_hidden_parts(v.id), false)
                    .flat(self.view_flat(v.id).as_ref()),
                self.view_key(v.id),
            );
        }
        out
    }

    /// The projections the drawing's file kept: shown at
    /// once, each checked with the engine before it is taken as the
    /// model's.
    pub fn seed_saved(&mut self, views: Vec<SavedView>) {
        if views.is_empty() {
            return;
        }
        let older = self.older_keys();
        for SavedView { key, result } in views {
            let key = older.get(&key).cloned().unwrap_or(key);
            if self.cache.contains_key(&key) || !self.models.contains_key(&key.model) {
                continue;
            }
            // what the opening asked of these lines is not wanted now
            self.requests.retain(|r| match r {
                Request::Project { key: k, .. } | Request::Quick { key: k, .. } => *k != key,
                _ => true,
            });
            self.asked.remove(&key);
            self.quick_asked.remove(&key);
            let wanted = self.pumps;
            self.cache.insert(
                key,
                Cached {
                    result,
                    generation: 0,
                    wanted,
                    saved: true,
                },
            );
        }
        // what the file kept is of the model as it was saved, older than
        // anything the engine says of it now: a check that finds it
        // changed leaves it before the model (dimmed, "Updating…")
        for m in self.models.values_mut() {
            m.generation = m.generation.max(1);
        }
        self.pump();
        self.relayout();
    }

    /// Lines from the part's mesh came back.
    pub fn on_quick(&mut self, key: ProjKey, generation: u64, pixels: u32, result: ProjectResult) {
        if self.quick_asked.get(&key) == Some(&(generation, pixels)) {
            self.quick_asked.remove(&key);
        }
        let better = self.quick.get(&key).is_none_or(|q| {
            q.generation < generation || (q.generation == generation && q.pixels <= pixels)
        });
        if better {
            self.quick.insert(
                key,
                Quick {
                    result,
                    generation,
                    pixels,
                    wanted: self.pumps,
                },
            );
        }
        self.took_lines();
    }

    /// The part had no mesh to draw `keys` from (not shown in the app):
    /// they wait for the engine's.
    pub fn on_quick_unavailable(&mut self, keys: Vec<(ProjKey, u64)>) {
        for (key, generation) in keys {
            self.quick_asked.remove(&key);
            self.no_mesh.insert((key.model, generation));
        }
        // what the running tool previews comes from the engine instead
        self.pump();
    }

    /// New lines are in: the views show them (fading in the first time),
    /// and what waited for them goes on.
    fn took_lines(&mut self) {
        let waiting: Vec<ViewId> = self
            .layout
            .views
            .iter()
            .filter(|(_, i)| !i.ready)
            .map(|(v, _)| *v)
            .collect();
        self.relayout();
        let now = std::time::Instant::now();
        self.appeared.retain(|_, t| t.elapsed() < FADE_IN);
        for v in waiting {
            if self.layout.views.get(&v).is_some_and(|i| i.ready) {
                self.appeared.insert(v, now);
            }
        }
        if let Some(sheet) = self.pending_std3 {
            self.try_standard_3(sheet);
        }
        if !self.fitted_views && self.fit_pending_after_views() {
            self.fitted_views = true;
            if self.fitted.is_none_or(|c| c == self.camera) {
                self.fit_pending = true;
            }
        }
    }

    /// The first projection of a new drawing's views: fit once they are in.
    fn fit_pending_after_views(&self) -> bool {
        self.undo.len() <= 1
            && self
                .drawing
                .views
                .iter()
                .all(|v| self.layout.views.get(&v.id).is_some_and(|i| i.ready))
            && !self.drawing.views.is_empty()
            && self.version < 40
    }

    /// A projection the engine could not make: kept as failed for the
    /// model as it is (asked again once it changes), said once, naming
    /// the views it is of.
    pub fn on_project_failed(&mut self, key: ProjKey, message: cad_words::Text) {
        let generation = self
            .asked
            .remove(&key)
            .or_else(|| self.models.get(&key.model).map(|m| m.generation))
            .unwrap_or(0);
        let names: Vec<String> = self
            .drawing
            .views
            .iter()
            .filter(|v| self.view_key(v.id) == key || self.ghost_key(v.id).as_ref() == Some(&key))
            .map(|v| v.name.clone())
            .collect();
        let who = match names.as_slice() {
            [] => words::A_PREVIEW.text().to_owned(),
            [one] => one.clone(),
            [first, rest @ ..] => words::first_and_count_more(&rest.len(), &first).to_string(),
        };
        self.say(
            words::who_could_not_be_drawn_message(message.clone(), &who),
            true,
        );
        // the three views wait for it no longer
        if self.pending_std3.is_some()
            && let Some(m) = self.model_for_new_view()
            && self
                .standard_3_frames()
                .iter()
                .any(|f| self.key_new(m, f, None) == key)
        {
            self.pending_std3 = None;
        }
        self.failed.insert(key, (generation, message));
        // the mesh's lines it showed meanwhile go: it says it failed
        self.relayout();
    }

    /// Why a view could not be drawn, while its model is as it was then
    /// (a detail's is its parent's).
    pub fn view_failure(&self, id: ViewId) -> Option<&cad_words::Text> {
        if self.failed.is_empty() {
            return None;
        }
        let v = self.drawing.view(id)?;
        let of = match v.kind {
            ViewKind::Detail { parent, .. } => parent,
            _ => id,
        };
        let generation = self.models.get(&v.model).map_or(0, |m| m.generation);
        self.failed
            .get(&self.view_key(of))
            .filter(|f| f.0 >= generation)
            .map(|f| &f.1)
    }

    /// A view that could not be drawn: where its box goes on its sheet
    /// (as a placeholder's), and why.
    pub fn failed_view(&self, v: ViewId) -> Option<(SheetId, Bounds, &cad_words::Text)> {
        let why = self.view_failure(v)?;
        let view = self.drawing.view(v)?;
        let info = self.layout.views.get(&v)?;
        // over the lines it had before the part changed, if it has them:
        // they are not the part as it is
        if info.ready {
            return Some((info.sheet, info.bounds, why));
        }
        let b = match self.view_extent(view.model, &info.frame) {
            Some(e) => info.xform.bounds_to_sheet(&e),
            None => info.bounds,
        };
        Some((info.sheet, b, why))
    }

    /// The part `doc` changed: every view of it re-projects (the old
    /// result stays up, dimmed, until the new one comes) and references
    /// are asked again.
    pub fn model_changed(&mut self, doc: DocId) {
        let mut any = false;
        for m in self.models.values_mut() {
            if m.doc == doc {
                m.generation += 1;
                any = true;
            }
        }
        if any {
            self.pump();
            self.resolve_all();
        }
    }

    /// The part `doc` closed: its views keep what they show, and what is
    /// placed on them meanwhile waits for it (`model_opened`).
    pub fn model_closed(&mut self, doc: DocId) {
        for m in self.models.values_mut() {
            if m.doc == doc {
                m.missing = true;
            }
        }
    }

    /// A model's part is open again (or found): its views project again,
    /// and what was placed on them while it was away, or saved before the
    /// engine answered, gets its references.
    pub fn model_opened(&mut self, doc: DocId) {
        self.ask_waiting_refs(Some(doc));
        self.model_changed(doc);
    }

    /// The drawing opened while parts it shows were open: where its references
    /// are on them now, which its file has only as it was saved. Its views ask
    /// for themselves ([`Self::seed_saved`]).
    pub(crate) fn parts_were_open(&mut self) {
        self.ask_waiting_refs(None);
        self.resolve_all();
    }

    /// The models whose parts are closed (or were not found), each with
    /// its name: what the canvas's banner says.
    pub fn closed_models(&self) -> Vec<(ModelId, String)> {
        self.drawing
            .models
            .iter()
            .filter(|l| self.models.get(&l.id).is_some_and(|m| m.missing))
            .map(|l| (l.id, l.label.clone()))
            .collect()
    }

    /// The projection cached for a frame of a model, for previews: the
    /// engine's, else (with Quick views on) the mesh's.
    pub fn cached(
        &self,
        model: ModelId,
        frame: &ViewFrame,
        section: Option<&SectionCut>,
    ) -> Option<&ProjectResult> {
        let key = self.key_new(model, frame, section);
        self.cache.get(&key).map(|c| &c.result).or_else(|| {
            self.quick
                .get(&key)
                .filter(|_| self.quick_views)
                .map(|q| &q.result)
        })
    }

    /// Settings › Quick views on or off: views show the mesh's lines
    /// until the engine's come, or wait for them.
    /// Settings' Curve quality changed: every view drawn
    /// again at it, each showing its lines dimmed until the new ones come,
    /// as after the part changed.
    pub fn curves_changed(&mut self) {
        if self.models.is_empty() {
            return;
        }
        for m in self.models.values_mut() {
            m.generation += 1;
        }
        self.pump();
        self.relayout();
    }

    pub fn set_quick_views(&mut self, on: bool) {
        if self.quick_views == on {
            return;
        }
        self.quick_views = on;
        self.pump();
        self.relayout();
    }

    /// What a Model View tile shows: the engine's lines if in, else the
    /// mesh's, whatever the setting (a thumbnail, never on paper).
    pub fn tile(&self, model: ModelId, frame: &ViewFrame) -> Option<&ProjectResult> {
        let key = self.key_new(model, frame, None);
        self.cache
            .get(&key)
            .map(|c| &c.result)
            .or_else(|| self.quick.get(&key).map(|q| &q.result))
    }

    /// A part becomes one of the drawing's models (Add Model, or Model View
    /// in a blank drawing).
    /// Which of its part's configurations model `model`'s views show; none:
    /// the part's default.
    pub fn configuration_of(&self, model: ModelId) -> Option<cad_core::ids::ConfigurationId> {
        self.drawing.model(model).and_then(|l| l.configuration)
    }

    /// The family of `view` (its root and every view hanging from it) shows
    /// its part as `configuration` (none: the part's
    /// default), `name` what the part calls it. One undo step; the views
    /// project again as it. Whether anything changed.
    pub fn set_view_configuration(
        &mut self,
        view: ViewId,
        configuration: Option<cad_core::ids::ConfigurationId>,
        name: Option<String>,
    ) -> bool {
        let Some(was) = self.drawing.view(view).map(|v| v.model) else {
            return false;
        };
        let mut changed = false;
        self.change(words::SHOW_CONFIGURATION.text(), |d| {
            changed = d.set_view_configuration(view, configuration, name.clone());
        });
        if !changed {
            return false;
        }
        // the link they went to is of the same open part
        if let Some(now) = self.drawing.view(view).map(|v| v.model)
            && let Some(from) = self.models.get(&was).cloned()
        {
            self.models.entry(now).or_insert(from);
        }
        self.relayout();
        self.resolve_all();
        self.pump();
        true
    }

    /// [`Self::set_view_configuration`] for every view of model `model`:
    /// the model's row picks it for all of them.
    pub fn set_model_configuration(
        &mut self,
        model: ModelId,
        configuration: Option<cad_core::ids::ConfigurationId>,
        name: Option<String>,
    ) -> bool {
        let view = self
            .drawing
            .views
            .iter()
            .find(|v| v.model == model)
            .map(|v| v.id);
        let mut to = None;
        self.change(words::SHOW_CONFIGURATION.text(), |d| {
            if d.set_model_configuration(model, configuration, name.clone()) {
                to = match view {
                    Some(v) => d.view(v).map(|v| v.model),
                    None => d
                        .models
                        .iter()
                        .rev()
                        .find(|m| m.configuration == configuration)
                        .map(|m| m.id),
                };
            }
        });
        let Some(to) = to else {
            return false;
        };
        if let Some(from) = self.models.get(&model).cloned() {
            self.models.entry(to).or_insert(from);
        }
        if self.view_model == Some(model) {
            self.view_model = Some(to);
        }
        self.relayout();
        self.resolve_all();
        self.pump();
        true
    }

    pub fn add_model(&mut self, label: &str, object: ObjectName, doc: DocId) -> ModelId {
        let mut id = None;
        self.change(words::ADD_MODEL.text(), |d| {
            id = Some(d.add_model(label, object.clone()))
        });
        let id = id.expect("change runs its closure");
        self.view_model = Some(id);
        self.choosing_model = false;
        self.models.insert(
            id,
            ModelDoc {
                doc,
                object,
                generation: 0,
                missing: false,
            },
        );
        self.pump();
        id
    }

    /// How far a view is through fading in, 0 to 1 (1 when not fading).
    pub fn fade(&self, v: ViewId) -> f32 {
        self.appeared.get(&v).map_or(1.0, |t| {
            (t.elapsed().as_secs_f32() / FADE_IN.as_secs_f32()).min(1.0)
        })
    }

    /// A view is fading in.
    pub fn fading(&self) -> bool {
        self.appeared.values().any(|t| t.elapsed() < FADE_IN)
    }

    /// The ticker's step: true while fades run, and once more as the last
    /// ends, so the frame that shows them done is drawn.
    pub fn step_fades(&mut self) -> bool {
        let any = !self.appeared.is_empty();
        self.appeared.retain(|_, t| t.elapsed() < FADE_IN);
        any
    }

    /// The model's box (model mm), as far as the projections in hand tell:
    /// each axis-aligned view's extent along its sheet axes.
    fn model_box(&self, model: ModelId) -> Option<([f64; 3], [f64; 3])> {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for (k, c) in &self.cache {
            if k.model != model || k.section.is_some() {
                continue;
            }
            let f = |i: usize| k.frame[i] as f64 / 1e6;
            let toward = [f(0), f(1), f(2)];
            let right = [f(3), f(4), f(5)];
            let up = cad_drawing::model::v3::cross(toward, right);
            let b = c.result.bounds;
            for (dir, (a, z)) in [(right, (b[0][0], b[1][0])), (up, (b[0][1], b[1][1]))] {
                // only a view looking along an axis tells an axis's range
                let Some(i) = (0..3).find(|i| (dir[*i].abs() - 1.0).abs() < 1e-6) else {
                    continue;
                };
                let (a, z) = if dir[i] > 0.0 { (a, z) } else { (-z, -a) };
                lo[i] = lo[i].min(a);
                hi[i] = hi[i].max(z);
            }
        }
        // an axis no view has shown yet is guessed as big as the others
        let known: Vec<f64> = (0..3)
            .filter(|i| lo[*i].is_finite())
            .map(|i| hi[i] - lo[i])
            .collect();
        if known.is_empty() {
            return None;
        }
        let guess = known.iter().sum::<f64>() / known.len() as f64;
        for i in 0..3 {
            if !lo[i].is_finite() {
                (lo[i], hi[i]) = (-guess / 2.0, guess / 2.0);
            }
        }
        Some((lo, hi))
    }

    /// How big a view of the model will be on `frame` (its frame, mm),
    /// from the model's box: a ghost the size of what is coming.
    pub fn view_extent(&self, model: ModelId, frame: &ViewFrame) -> Option<Bounds> {
        let (lo, hi) = self.model_box(model)?;
        let mut b = Bounds::EMPTY;
        for k in 0..8 {
            let c = [
                if k & 1 == 0 { lo[0] } else { hi[0] },
                if k & 2 == 0 { lo[1] } else { hi[1] },
                if k & 4 == 0 { lo[2] } else { hi[2] },
            ];
            let p = frame.map(c);
            b = b.union(&Bounds::new(p, p));
        }
        Some(b)
    }

    /// A view's direction named as a user knows it ("Right View",
    /// "Isometric View").
    pub fn direction_name(frame: &ViewFrame) -> String {
        let named = [
            Orient::Front,
            Orient::Back,
            Orient::Top,
            Orient::Bottom,
            Orient::Left,
            Orient::Right,
            Orient::ISO,
        ]
        .into_iter()
        .find(|o| {
            let t = o.frame().toward_viewer;
            (0..3).all(|i| (t[i] - frame.toward_viewer[i]).abs() < 1e-3)
        });
        match named {
            Some(o) => words::name_view(o.shown()).to_string(),
            None => words::PROJECTED_VIEW.text().into(),
        }
    }

    /// A view placed but not projected yet: where its placeholder goes on
    /// its sheet (estimated from the model's box), or a small box.
    pub fn placeholder(&self, v: ViewId) -> Option<(SheetId, Bounds)> {
        let view = self.drawing.view(v)?;
        let info = self.layout.views.get(&v)?;
        if info.ready {
            return None;
        }
        // projecting, not failed or missing its part
        self.view_projection_params(v)?;
        if !self.asked.contains_key(&self.view_key(v)) {
            return None;
        }
        let b = match self.view_extent(view.model, &info.frame) {
            Some(e) => info.xform.bounds_to_sheet(&e),
            None => info.bounds,
        };
        Some((info.sheet, b))
    }

    /// Cancel on a view still projecting: it goes, and so does the step
    /// that made it.
    pub fn cancel_projection(&mut self, v: ViewId) {
        if self.undo.last().is_some_and(|u| u.1.view(v).is_none()) {
            self.undo();
            self.redo.clear();
        } else {
            self.change(words::CANCEL_VIEW.text(), |d| {
                d.remove_view(v);
            });
        }
        self.tool = None;
    }

    /// The sheet waiting for its three standard views, none placed yet.
    pub fn pending_three(&self) -> Option<SheetId> {
        self.pending_std3
            .filter(|s| self.drawing.sheet(*s).is_some())
    }

    /// Cancel on them.
    pub fn cancel_three(&mut self) {
        self.pending_std3 = None;
        self.pump();
    }

    // --------------------------------------------------------- references

    /// Asks the engine for references to an annotation's model elements,
    /// just placed: while its part is closed it keeps what it measured and
    /// waits, and says so.
    pub(crate) fn queue_refs(&mut self, ann: AnnId) {
        if let Some(label) = self.ask_refs(ann) {
            self.say(words::label_is_closed_what_you_add(&label), false);
        }
    }

    /// [`Self::queue_refs`] saying nothing: the name of the closed part it
    /// waits for, if it does.
    fn ask_refs(&mut self, ann: AnnId) -> Option<String> {
        let d = &self.drawing;
        let a = d.annotation(ann)?;
        let Placement::View(v) = a.placement else {
            return None;
        };
        let view = d.view(v)?;
        let m = self.models.get(&view.model)?;
        // an assembly's lines are its components' parts':
        // referenced through their component, each component's together; one
        // with no component (picked before they took references) none
        let of_assembly = self.meshless(view.model);
        let mut by_component: Vec<(Option<ObjectName>, Vec<(usize, ElementName)>)> = vec![];
        for (i, x) in a.anchors().iter().enumerate() {
            // the drawing's own sketch geometry needs no engine reference
            if !x.reference.is_empty()
                || cad_drawing::sketch_geo::is_sketch(&x.element)
                || of_assembly != x.component.is_some()
            {
                continue;
            }
            match by_component.iter_mut().find(|g| g.0 == x.component) {
                Some(g) => g.1.push((i, x.element.clone())),
                None => by_component.push((x.component.clone(), vec![(i, x.element.clone())])),
            }
        }
        if by_component.is_empty() {
            return None;
        }
        if m.missing {
            return Some(
                d.model(view.model)
                    .map_or_else(String::new, |l| l.label.clone()),
            );
        }
        let flat = match &view.kind {
            ViewKind::Flat { body } => Some(body.clone()),
            _ => None,
        };
        for (component, elements) in by_component {
            self.requests.push(Request::AddRefs {
                doc: m.doc,
                configuration: d.model(view.model).and_then(|l| l.configuration),
                object: m.object.clone(),
                holder: d.key.clone(),
                ann,
                elements,
                flat: flat.clone(),
                component,
            });
        }
        None
    }

    /// Asks for the references of every annotation and view sketch of an
    /// open part (`doc`, else every one) that has none yet: placed while
    /// its part was closed, saved before the engine answered, or brought
    /// back by undo after a save removed them.
    fn ask_waiting_refs(&mut self, doc: Option<DocId>) {
        // an assembly's view sketches take none (an assembly's lines are
        // referenced through components for annotations alone)
        let shown = |e: &Self, model: ModelId| {
            e.models
                .get(&model)
                .is_some_and(|m| !m.missing && doc.is_none_or(|d| d == m.doc))
        };
        let open = |e: &Self, model: ModelId| !e.meshless(model) && shown(e, model);
        let model_of = |e: &Self, v: ViewId| e.drawing.view(v).map(|v| v.model);
        let anns: Vec<AnnId> = self
            .drawing
            .annotations
            .iter()
            .filter(|a| match a.placement {
                Placement::View(v) => model_of(self, v).is_some_and(|m| shown(self, m)),
                Placement::Sheet(_) => false,
            })
            .filter(|a| {
                // on an assembly, only what names its component can be
                // referenced: asking for the rest would say so on every open
                let of_assembly = match a.placement {
                    Placement::View(v) => model_of(self, v).is_some_and(|m| self.meshless(m)),
                    Placement::Sheet(_) => false,
                };
                a.anchors().iter().any(|x| {
                    x.reference.is_empty()
                        && !cad_drawing::sketch_geo::is_sketch(&x.element)
                        && of_assembly == x.component.is_some()
                })
            })
            .map(|a| a.id)
            .collect();
        for a in anns {
            self.ask_refs(a);
        }
        let views: Vec<ViewId> = self
            .drawing
            .views
            .iter()
            .filter(|v| open(self, v.model))
            .filter(|v| {
                v.sketch
                    .as_ref()
                    .is_some_and(|s| s.externals.iter().any(|x| x.reference.is_empty()))
            })
            .map(|v| v.id)
            .collect();
        for v in views {
            self.queue_sketch_refs(cad_drawing::sketches::SketchOf::View(v), 0);
        }
    }

    /// Whether `reference` is one the engine holds for this drawing in
    /// its part (`<key>:<n>`, written into the part's holder). An id
    /// (`id:…`) is the part's own: nothing is kept for it.
    fn held_here(&self, reference: &str) -> bool {
        reference.rsplit_once(':').is_some_and(|(k, n)| {
            k == self.drawing.key && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())
        })
    }

    /// The drawing's own held references it uses now, by model.
    fn held_refs(&self) -> BTreeMap<String, ModelId> {
        self.drawing
            .references()
            .into_iter()
            .filter(|(_, r)| self.held_here(r))
            .map(|(m, r)| (r, m))
            .collect()
    }

    /// The model an annotation is of: where it is now, else where undo or
    /// redo has it (deleted before its references came back).
    fn model_of_annotation(&self, ann: AnnId) -> Option<ModelId> {
        std::iter::once(&self.drawing)
            .chain(self.undo.iter().map(|u| &u.1))
            .chain(self.redo.iter().map(|u| &u.1))
            .find_map(|d| match d.annotation(ann)?.placement {
                Placement::View(v) => d.view(v).map(|v| v.model),
                Placement::Sheet(_) => None,
            })
    }

    /// References the engine made for this drawing: what a save or a
    /// close without one prunes if unused.
    pub(crate) fn note_made_refs(&mut self, model: Option<ModelId>, refs: &[String]) {
        let Some(model) = model else { return };
        for r in refs {
            if self.held_here(r) && !self.saved_refs.contains(r) {
                self.made_refs.insert(r.clone(), model);
            }
        }
    }

    /// The drawing is being saved: references the engine made for it since it was last saved that it
    /// no longer uses (an annotation deleted, a dimension re-attached) go
    /// from their parts, and its file's references are what it uses now.
    /// Those a saved file has are kept: a copy of the file (its Save As,
    /// a PDM version) may use them. The parts
    /// written into.
    pub fn prune_refs(&mut self) -> Vec<DocId> {
        let used = self.held_refs();
        let gone: Vec<(String, ModelId)> = self
            .made_refs
            .iter()
            .filter(|(r, _)| !used.contains_key(*r) && !self.saved_refs.contains(*r))
            .map(|(r, m)| (r.clone(), *m))
            .collect();
        let docs = self.remove_refs(gone);
        self.saved_refs = used.into_keys().collect();
        // in the file now; what is left was of a part not open
        let saved = &self.saved_refs;
        self.made_refs.retain(|r, _| !saved.contains(r));
        docs
    }

    /// The drawing closes without its changes: the references made for it
    /// since it was saved are of nothing any file keeps, and go from their
    /// parts.
    pub fn discard_refs(&mut self) -> Vec<Request> {
        let gone: Vec<(String, ModelId)> = self
            .made_refs
            .iter()
            .filter(|(r, _)| !self.saved_refs.contains(*r))
            .map(|(r, m)| (r.clone(), *m))
            .collect();
        self.remove_refs(gone);
        std::mem::take(&mut self.requests)
            .into_iter()
            .filter(|r| matches!(r, Request::RemoveRefs { .. }))
            .collect()
    }

    /// Asks the parts to forget `gone`, by document; those of a part not
    /// open stay made, for a later save or close. The parts written into.
    fn remove_refs(&mut self, gone: Vec<(String, ModelId)>) -> Vec<DocId> {
        // by document and the configuration of it their views show
        let mut by_doc: BTreeMap<(DocId, Option<u64>), Vec<String>> = BTreeMap::new();
        for (r, model) in gone {
            let Some(m) = self.models.get(&model).filter(|m| !m.missing) else {
                continue;
            };
            self.made_refs.remove(&r);
            self.pruned_refs.insert(r.clone());
            by_doc
                .entry((m.doc, self.configuration_of(model).map(|c| c.0)))
                .or_default()
                .push(r);
        }
        let mut docs: Vec<DocId> = by_doc.keys().map(|(d, _)| *d).collect();
        docs.dedup();
        for ((doc, configuration), refs) in by_doc {
            self.requests.push(Request::RemoveRefs {
                doc,
                configuration: configuration.map(cad_core::ids::ConfigurationId),
                refs,
            });
        }
        docs
    }

    /// Undo or redo brought back an annotation (or a view's sketch) whose
    /// references a save removed from the part: they are made again, and
    /// the old ones go from the history so they are not asked twice.
    fn remake_pruned_refs(&mut self) {
        if self.pruned_refs.is_empty() {
            return;
        }
        let back: std::collections::BTreeSet<String> = self
            .drawing
            .references()
            .into_iter()
            .map(|(_, r)| r)
            .filter(|r| self.pruned_refs.contains(r))
            .collect();
        if back.is_empty() {
            return;
        }
        let clear = |d: &mut Drawing| {
            for a in &mut d.annotations {
                for x in a.anchors_mut() {
                    if back.contains(&x.reference) {
                        x.reference.clear();
                    }
                }
            }
            for v in &mut d.views {
                for x in v.sketch.iter_mut().flat_map(|s| &mut s.externals) {
                    if back.contains(&x.reference) {
                        x.reference.clear();
                    }
                }
            }
        };
        clear(&mut self.drawing);
        for (_, d) in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            clear(d);
        }
        for r in &back {
            self.pruned_refs.remove(r);
        }
        self.ask_waiting_refs(None);
    }

    /// The engine made references for an annotation's anchors. They are
    /// set wherever that annotation is, in the history too, so undo and
    /// redo keep them.
    pub fn on_refs_added(&mut self, ann: AnnId, indices: Vec<usize>, refs: Vec<String>) {
        let set = |d: &mut Drawing| {
            if let Some(a) = d.annotation_mut(ann) {
                let mut anchors = a.anchors_mut();
                for (i, r) in indices.iter().zip(&refs) {
                    if let Some(x) = anchors.get_mut(*i)
                        && x.reference.is_empty()
                    {
                        x.reference = r.clone();
                    }
                }
            }
        };
        set(&mut self.drawing);
        for (_, d) in self.undo.iter_mut().chain(self.redo.iter_mut()) {
            set(d);
        }
        let model = self.model_of_annotation(ann);
        self.note_made_refs(model, &refs);
        self.unresolved_refs.extend(refs);
        self.resolve_all();
    }

    /// The anchors whose reference `r` the engine now says the geometry of for
    /// the first time, as picked until now: an edge's end is the one picked,
    /// whichever way the edge runs (`pick::end_as_resolved`), in the history
    /// too, so undo and redo keep it.
    fn settle_ends(&mut self, r: &str, now: &cad_protocol::methods::drawing::ElementGeometry) {
        let frames: BTreeMap<ViewId, ViewFrame> = self
            .drawing
            .views
            .iter()
            .map(|v| (v.id, self.drawing.view_frame(v.id)))
            .collect();
        let drawings = std::iter::once(&mut self.drawing).chain(
            self.undo
                .iter_mut()
                .chain(self.redo.iter_mut())
                .map(|h| &mut h.1),
        );
        for d in drawings {
            for a in &mut d.annotations {
                let Placement::View(v) = a.placement else {
                    continue;
                };
                let Some(frame) = frames.get(&v) else {
                    continue;
                };
                for x in a.anchors_mut() {
                    if x.reference == r
                        && matches!(x.at, AnchorAt::Start | AnchorAt::End)
                        && let Some(was) = &x.last
                    {
                        x.at = cad_drawing::pick::end_as_resolved(frame, was, now, x.at);
                        x.last = Some(now.clone());
                    }
                }
            }
        }
    }

    pub fn resolve_all(&mut self) {
        self.resolve(false);
    }

    /// Asks again for the references that undo or redo brought back to a part
    /// other than the one they were last asked of: another configuration of
    /// it, or the part before it changed (a drawing taken back
    /// to a tray 120 long kept the other size's 180).
    fn resolve_stale(&mut self) {
        self.resolve(true);
    }

    fn resolve(&mut self, stale: bool) {
        // by document and the configuration of it their views show: each
        // is resolved on the part as its view shows it
        let mut by_doc: BTreeMap<(DocId, Option<u64>), Vec<String>> = BTreeMap::new();
        for (model, r) in self.drawing.references() {
            if let Some(m) = self.models.get(&model)
                && !m.missing
            {
                let of = self.configuration_of(model).map(|c| c.0);
                let on = (m.generation, of);
                if stale && self.resolved_on.get(&r) == Some(&on) {
                    continue;
                }
                self.resolved_on.insert(r.clone(), on);
                by_doc.entry((m.doc, of)).or_default().push(r);
            }
        }
        for ((doc, configuration), refs) in by_doc {
            self.requests.push(Request::Resolve {
                doc,
                configuration: configuration.map(cad_core::ids::ConfigurationId),
                refs,
            });
        }
    }

    /// What the engine says the references name now. A lost one keeps its
    /// last geometry (the anchor's `last`); a good one updates it.
    pub fn on_resolved(&mut self, results: Vec<Resolved>) {
        let mut newly_lost = 0;
        for r in results {
            let was = self.refs.get(&r.reference).map(|x| x.state);
            if r.state != RefState::Ok && was != Some(r.state) {
                newly_lost += 1;
            }
            if r.state == RefState::Ok
                && let Some(g) = &r.geometry
            {
                if self.unresolved_refs.remove(&r.reference) {
                    self.settle_ends(&r.reference, g);
                }
                for a in &mut self.drawing.annotations {
                    for x in a.anchors_mut() {
                        if x.reference == r.reference {
                            // a silhouette keeps the line it was picked
                            // on: the face alone does not say which side;
                            // a curved outline's extreme its point
                            if !matches!(x.at, AnchorAt::Silhouette | AnchorAt::Outline(_)) {
                                x.last = Some(g.clone());
                            }
                            if let Some(e) = &r.element {
                                x.element = e.clone();
                            }
                            x.hole.clone_from(&r.hole);
                        }
                    }
                }
            }
            self.refs.insert(
                r.reference.clone(),
                RefInfo {
                    state: r.state,
                    geometry: r.geometry.clone(),
                    candidates: r.candidates.clone(),
                    body: r.body.clone(),
                    hole: r.hole.clone(),
                },
            );
        }
        self.refresh_sketch_externals();
        if newly_lost > 0 {
            self.say(words::newly_lost_reference_are_lost_the(newly_lost), true);
        }
        self.relayout();
    }

    /// Annotations with a lost or ambiguous reference.
    pub fn lost(&self) -> Vec<AnnId> {
        self.layout
            .annotations
            .iter()
            .filter(|(_, i)| i.lost)
            .map(|(a, _)| *a)
            .collect()
    }

    /// Those of [`Self::lost`] whose geometry is gone, to re-attach, and
    /// those on what their view's display state only hides, there again in
    /// another state.
    pub fn lost_and_hidden(&self) -> (Vec<AnnId>, Vec<AnnId>) {
        self.lost().into_iter().partition(|a| {
            self.layout
                .annotations
                .get(a)
                .is_none_or(|i| !i.state_hides)
        })
    }

    // ---------------------------------------------------------- the canvas

    /// The sheet whose drawing is under a canvas point: the paper there,
    /// else a sheet with something drawn there past its paper (a view or
    /// annotation put off it), so that picks and drags as it would on the
    /// paper (a detail off the sheet had no lines to pick).
    fn sheet_hit(&self, p: P2) -> Option<SheetId> {
        if let Some(s) = self.drawing.sheet_at(p) {
            return Some(s);
        }
        let tol = self.tol();
        self.layout
            .sheets
            .iter()
            .find(|sd| {
                let local = self.to_local(sd.sheet, p);
                sd.items
                    .iter()
                    .any(|i| i.bounds().inflate(tol).contains(local))
            })
            .map(|sd| sd.sheet)
    }

    /// The sheet under a canvas point, or the nearest one.
    pub fn sheet_near(&self, p: P2) -> Option<SheetId> {
        if let Some(s) = self.drawing.sheet_at(p) {
            return Some(s);
        }
        self.drawing
            .sheets
            .iter()
            .map(|s| {
                let o = self.drawing.sheet_origin(s.id);
                let b = Bounds::new(o, geom::add(o, s.size()));
                let c = geom::Bounds::center(&b);
                (s.id, geom::dist(c, p))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(s, _)| s)
    }

    pub fn to_local(&self, sheet: SheetId, p: P2) -> P2 {
        geom::sub(p, self.drawing.sheet_origin(sheet))
    }

    pub fn to_canvas(&self, sheet: SheetId, p: P2) -> P2 {
        geom::add(p, self.drawing.sheet_origin(sheet))
    }

    fn tol(&self) -> f64 {
        PICK_PX / self.camera.px_per_mm.max(1e-6)
    }

    /// Everything's extent on the canvas, for fitting.
    pub fn extent(&self) -> Bounds {
        let mut b = Bounds::EMPTY;
        for s in &self.drawing.sheets {
            let o = self.drawing.sheet_origin(s.id);
            b = b.union(&Bounds::new(o, geom::add(o, s.size())));
        }
        if b.is_empty() {
            Bounds::new([0.0, 0.0], [420.0, 297.0])
        } else {
            b
        }
    }

    pub fn fit(&mut self, w: f64, h: f64) {
        let b = self.extent();
        self.camera.fit([b.min, b.max], w, h, 48.0);
        self.fit_pending = false;
        self.fitted = Some(self.camera);
    }

    /// Model geometry under a canvas point (in any view), within a tool's
    /// reach: an assembly's lines too, referenced through their component.
    pub(crate) fn model_under(&self, p: P2) -> Option<(SheetId, ModelPick)> {
        self.any_model_under(p)
    }

    /// The model element under a canvas point, a component's included.
    fn any_model_under(&self, p: P2) -> Option<(SheetId, ModelPick)> {
        let sheet = self.sheet_hit(p)?;
        let local = self.to_local(sheet, p);
        let projections = self.projections();
        pick::model_pick(
            &self.drawing,
            &self.layout,
            &projections,
            sheet,
            local,
            TOOL_PICK_PX / self.camera.px_per_mm.max(1e-6),
            self.wants_extremes(),
            self.view_takes(),
        )
        .map(|m| (sheet, m))
    }

    /// What a click in a view takes now, by the running tool's named set:
    /// a centre mark a circle or an arc or its centre,
    /// an intersection point straight edges, anything else (Automode
    /// Dimension, a note's leader, a centreline, a balloon, re-attaching, a
    /// click with no tool) a view's edges, vertices and centres. What the
    /// set does not take is looked past, so hover lights only what a click
    /// takes; each tool's own rule (`click_centre_mark`...) still says why
    /// it refuses one it takes.
    fn view_takes(&self) -> cad_tools::Picks {
        use cad_tools::Picks;
        match &self.tool {
            Some(Tool::CentreMark | Tool::HoleCallout { .. }) => Picks::CENTRE,
            Some(Tool::Intersection { .. }) => Picks::LINE,
            _ => Picks::IN_VIEW,
        }
    }

    /// Which extremes are points to pick now: every circle's and arc's on a
    /// dimension's second pick, or in Horizontal and Vertical from the
    /// first; only arcs' on a first Smart click (a first click on a circle
    /// is the circle, for its diameter, but hovering an arc first must find
    /// its extreme as a second pick would:).
    fn wants_extremes(&self) -> pick::Extremes {
        match &self.tool {
            Some(Tool::Dimension { picks, mode, .. })
                if !picks.is_empty() || matches!(mode, DimMode::Horizontal | DimMode::Vertical) =>
            {
                pick::Extremes::All
            }
            Some(Tool::Dimension { .. }) => pick::Extremes::Arcs,
            _ => pick::Extremes::Off,
        }
    }

    /// What a press or hover at `p` would take.
    /// What a click selects: a model vertex near the pointer before the
    /// line or the view it is on, else what
    /// [`Self::owner_under`] finds.
    /// What a right-click at `p` opens the menu of: what a click there
    /// would select, while no tool, sketch or format edit is at work
    /// (then a right-click is OK, `right_click`).
    pub fn menu_target(&self, p: P2) -> Option<Sel> {
        if self.tool.is_some()
            || self.sketch_tool.is_some()
            || self.sketching()
            || self.editing.is_some()
        {
            return None;
        }
        self.select_under(p)
    }

    pub(crate) fn select_under(&self, p: P2) -> Option<Sel> {
        let owner = self.owner_under(p);
        // a sheet's or a view's grip keeps its place first
        if self.grip_at(p).is_some() || self.view_grip_at(p).is_some() {
            return owner;
        }
        let on_view = |v: ViewId| match owner {
            Some(Sel::Edge(w, _) | Sel::View(w)) => w == v,
            None => true,
            _ => false,
        };
        if let Some((_, m)) = self.model_under(p)
            && m.kind == pick::PickKind::Vertex
            && on_view(m.view)
            && let Some(i) = pick::point_index(&self.drawing, &self.projections(), &m)
        {
            return Some(Sel::Vertex(m.view, i));
        }
        // nothing drawn there: a template's own mark, else a title
        // block's cell
        owner
            .or_else(|| self.own_mark_under(p))
            .or_else(|| self.cell_under(p))
    }

    fn owner_under(&self, p: P2) -> Option<Sel> {
        if let Some(s) = self.grip_at(p) {
            return Some(Sel::Sheet(s));
        }
        if let Some(v) = self.view_grip_at(p) {
            return Some(Sel::View(v));
        }
        let sheet = self.sheet_hit(p)?;
        let local = self.to_local(sheet, p);
        pick::hit(&self.layout, sheet, local, self.tol())
            .and_then(Sel::of)
            .map(|s| match s {
                // the mesh's lines name nothing, and the engine's that
                // follow are other curves: the view takes them; the file's name what the model may no
                // longer be until the engine says
                Sel::Edge(v, _)
                    if matches!(self.shown(v), Some((_, Shown::Quick | Shown::Saved))) =>
                {
                    Sel::View(v)
                }
                s => s,
            })
    }

    /// A sheet's grip on the canvas (millimetres): min and max corners.
    pub fn grip_box(&self, sheet: SheetId) -> Option<Bounds> {
        let s = self.drawing.sheet(sheet)?;
        let o = self.drawing.sheet_origin(sheet);
        let z = s.size();
        let k = 1.0 / self.camera.px_per_mm.max(1e-6);
        let max = [
            o[0] + z[0] - GRIP_INSET_PX * k,
            o[1] + z[1] - GRIP_INSET_PX * k,
        ];
        Some(Bounds {
            min: [max[0] - GRIP_PX.0 * k, max[1] - GRIP_PX.1 * k],
            max,
        })
    }

    /// Whether a sheet shows its grip: hovered with no tool running and
    /// nothing but sheets selected, or selected.
    pub fn shows_grip(&self, sheet: SheetId) -> bool {
        if self.selection.contains(&Sel::Sheet(sheet)) {
            return true;
        }
        // a locked sheet shows no grip: the outliner selects it
        self.tool.is_none()
            && self.hover_sheet == Some(sheet)
            && !self.drawing.is_locked(Node::Sheet(sheet))
            && self.selection.iter().all(|s| matches!(s, Sel::Sheet(_)))
    }

    /// The sheet whose (showing) grip is under a canvas point.
    fn grip_at(&self, p: P2) -> Option<SheetId> {
        self.drawing
            .sheets
            .iter()
            .map(|s| s.id)
            .filter(|&s| self.shows_grip(s))
            .find(|&s| self.grip_box(s).is_some_and(|b| b.contains(p)))
    }

    /// A view's hover box on the canvas: its lines' extent padded 20 px.
    pub fn view_box(&self, v: ViewId) -> Option<Bounds> {
        let info = self.layout.views.get(&v)?;
        let o = self.drawing.sheet_origin(info.sheet);
        let pad = VIEW_PAD_PX / self.camera.px_per_mm.max(1e-6);
        let b = info.bounds;
        Some(Bounds {
            min: [b.min[0] + o[0] - pad, b.min[1] + o[1] - pad],
            max: [b.max[0] + o[0] + pad, b.max[1] + o[1] + pad],
        })
    }

    /// Whether a view shows its dashed box: near the pointer, lit from
    /// the outliner, or selected, and not locked.
    pub fn shows_view_box(&self, v: ViewId) -> bool {
        !self.drawing.is_locked(Node::View(v))
            && (self.hover_view == Some(v)
                // the view a sketch at work belongs to
                || (self.sketch_active()
                    && self.sketch.as_ref().map(|h| h.of)
                        == Some(cad_drawing::sketches::SketchOf::View(v)))
                || self.hover == Some(Sel::View(v))
                || self.selection.contains(&Sel::View(v)))
    }

    /// Its grip too, while no tool runs: the one way to take a view.
    pub fn shows_view_grip(&self, v: ViewId) -> bool {
        self.tool.is_none() && !self.sketching() && self.shows_view_box(v)
    }

    /// A view's grip on the canvas: in its box's corner, inset 5 px.
    pub fn view_grip_box(&self, v: ViewId) -> Option<Bounds> {
        let b = self.view_box(v)?;
        let k = 1.0 / self.camera.px_per_mm.max(1e-6);
        let max = [b.max[0] - GRIP_INSET_PX * k, b.max[1] - GRIP_INSET_PX * k];
        Some(Bounds {
            min: [max[0] - GRIP_PX.0 * k, max[1] - GRIP_PX.1 * k],
            max,
        })
    }

    fn view_grip_at(&self, p: P2) -> Option<ViewId> {
        self.layout
            .views
            .keys()
            .copied()
            .filter(|v| self.shows_view_grip(*v))
            .find(|v| self.view_grip_box(*v).is_some_and(|b| b.contains(p)))
    }

    /// The sketch geometry a placed Section
    /// or Detail took goes from its sketch (the solver renumbers what is
    /// left).
    fn drop_from_sketch(
        &mut self,
        taken: Option<(cad_drawing::sketches::SketchOf, cad_protocol::sketch::GeoId)>,
    ) {
        let Some((of, geo)) = taken else { return };
        let Some(state) = self.drawing.sketch(of).map(|s| s.state.clone()) else {
            return;
        };
        self.requests.push(Request::SketchSolve {
            of,
            name: words::DELETE.into(),
            state,
            ops: vec![cad_protocol::sketch::SketchOp::DeleteGeometry { geo }],
            drag: None,
            then: crate::sketch_edit::AfterApply::Amend,
            new_externals: Vec::new(),
        });
        if let Some(h) = &mut self.sketch {
            h.editor.select(vec![], false);
        }
    }

    pub fn view_near_pub(&self, p: P2) -> Option<ViewId> {
        self.view_near(p)
    }

    pub(crate) fn view_near(&self, p: P2) -> Option<ViewId> {
        self.layout
            .views
            .keys()
            .copied()
            .filter_map(|v| self.view_box(v).filter(|b| b.contains(p)).map(|b| (v, b)))
            .min_by(|a, b| geom::dist(a.1.center(), p).total_cmp(&geom::dist(b.1.center(), p)))
            .map(|x| x.0)
    }

    /// The view whose box holds a canvas point.
    pub(crate) fn view_at(&self, p: P2) -> Option<ViewId> {
        let sheet = self.sheet_hit(p)?;
        let local = self.to_local(sheet, p);
        self.layout
            .views
            .iter()
            .filter(|(_, v)| v.sheet == sheet && v.bounds.inflate(2.0).contains(local))
            .min_by(|a, b| {
                let ar = |x: &Bounds| x.size()[0] * x.size()[1];
                ar(&a.1.bounds).total_cmp(&ar(&b.1.bounds))
            })
            .map(|(id, _)| *id)
    }

    /// The view a cut line starting at `p` is for: the one it is in, else
    /// the nearest within 40 px, since a cut usually starts just off the
    /// part.
    fn view_to_cut(&self, p: P2) -> Option<ViewId> {
        if let Some(v) = self.view_at(p) {
            return Some(v);
        }
        let sheet = self.sheet_near(p)?;
        let local = self.to_local(sheet, p);
        let reach = 40.0 / self.camera.px_per_mm;
        let off = |b: &Bounds| {
            let dx = (b.min[0] - local[0]).max(local[0] - b.max[0]).max(0.0);
            let dy = (b.min[1] - local[1]).max(local[1] - b.max[1]).max(0.0);
            dx.hypot(dy)
        };
        self.layout
            .views
            .iter()
            .filter(|(_, v)| v.sheet == sheet)
            .map(|(id, v)| (*id, off(&v.bounds)))
            .filter(|(_, d)| *d <= reach)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    pub fn wants_model(&self) -> bool {
        matches!(
            self.tool,
            Some(Tool::Dimension { .. })
                | Some(Tool::Note { tip: None, .. })
                | Some(Tool::Leader { .. })
                | Some(Tool::CentreMark)
                | Some(Tool::HoleCallout { at: None, .. })
                | Some(Tool::Centreline { .. })
                | Some(Tool::Intersection { .. })
                | Some(Tool::Reattach { .. })
                | Some(Tool::Balloon { pick: None })
                | Some(Tool::Section { a: None, .. } | Tool::Section { b: None, .. })
        ) || matches!(&self.tool, Some(Tool::Symbol(t)) if t.on.is_none()
        )
    }

    /// The keys the part sketcher reads.
    pub fn sketch_mods(&self) -> crate::sketch_edit::Mods {
        crate::sketch_edit::Mods::from_keys(self.cmd, self.alt, self.shift)
    }

    /// A sketch tool runs, or the sketch's Automode Dimension or a relation
    /// is picking: input goes to the hosted part-sketch editor.
    pub fn sketching(&self) -> bool {
        self.sketch_tool.is_some()
            || self.sketch_relation.is_some()
            || self
                .sketch
                .as_ref()
                .is_some_and(|h| !matches!(h.editor.mode, crate::sketch_edit::EditMode::Select))
    }

    /// What `command` does when it would start a tool while another runs: `Err` where the running
    /// one makes way first, kept as OK keeps it (`make_way`; it was refused with `FINISH_FIRST`).
    /// The running tool asked for again carries on; a dimension tool takes another mode, its picks
    /// kept (`start_dimension`); the part sketcher's tools and relations change among themselves,
    /// as in a part sketch. `None`: the command goes on.
    pub fn second_tool(&self, command: &str) -> Option<Result<(), cad_words::Text>> {
        let refused = || Some(Err(crate::app_state::FINISH_FIRST.into()));
        match (starts(command)?, &self.tool) {
            (Starts::Sketch, Some(_)) => refused(),
            (Starts::Sketch, None) => None,
            (Starts::Dimension, Some(Tool::Dimension { .. })) => None,
            (Starts::Drawing, Some(t)) if t.command() == command => Some(Ok(())),
            (_, Some(_)) => refused(),
            (_, None) if self.sketching() => refused(),
            (_, None) => None,
        }
    }

    /// Whether a tool chosen makes the one at work make way first
    /// ([`Self::second_tool`]). Nothing greys on it now.
    pub fn tool_waits(&self, command: &str) -> bool {
        matches!(self.second_tool(command), Some(Err(_)))
    }

    /// The pointer moved (canvas mm). Returns whether anything changed.
    pub fn pointer_move(&mut self, p: P2) -> bool {
        if self.sketching() {
            self.cursor = Some(p);
            return self.sketch_pointer_move(p, self.sketch_mods());
        }
        if self.sketch_press_move(p) {
            return true;
        }
        self.cursor = Some(p);
        // sketch geometry lights where a click takes it: with no tool, and
        // under Automode Dimension's first pick, which goes to the sketch's
        // own
        let sketch_first =
            matches!(&self.tool, Some(Tool::Dimension { picks, .. }) if picks.is_empty());
        let sketch_lit =
            (self.tool.is_none() || sketch_first) && self.drag.is_none() && self.sketch_hover(p);
        let before = (
            self.hover,
            self.hover_pick.clone(),
            self.hover_sheet,
            self.hover_view,
        );
        self.hover_sheet = self.drawing.sheet_at(p);
        if self.drag.is_none() {
            self.hover_view = if self.tool.is_none() {
                self.view_near(p)
            } else {
                None
            };
        }
        if let Some(d) = self.drag.clone() {
            self.drag_to(d, p);
            return true;
        }
        if let Some(Tool::Grab(c)) = self.tool.clone() {
            self.carry_to(&c, p);
            return true;
        }
        let on_sketch = sketch_first
            && self
                .sketch
                .as_ref()
                .is_some_and(|h| h.editor.hover.is_some());
        self.hover_pick = if self.wants_model() && !on_sketch {
            let under = self.model_under(p).map(|m| m.1);
            match &self.tool {
                // lit only where a click would take it; where a click
                // places the dimension, nothing lights
                Some(Tool::Dimension { mode, picks, .. }) => under.filter(|m| {
                    let ready = self.dimension_preview(p).is_some();
                    let same = picks.iter().any(|x| pick::same(x, m));
                    !same && picks.len() < 2 && (!ready || self.can_refine(*mode, picks, m))
                }),
                Some(Tool::Symbol(_)) => self.symbol_under(p).and_then(|u| u.1),
                _ => under,
            }
        } else {
            None
        };
        self.hover = match &self.tool {
            None => self.select_under(p),
            Some(Tool::Section { parent: None, .. }) => self.view_to_cut(p).map(Sel::View),
            Some(Tool::Projected { parent: None, .. })
            | Some(Tool::Detail { parent: None, .. }) => self.view_at(p).map(Sel::View),
            Some(Tool::AutoBalloon) => self
                .view_at(p)
                .filter(|v| self.of_assembly(*v))
                .map(Sel::View),
            // the size or the frame a click puts the symbol on
            Some(Tool::Symbol(t)) if t.on.is_none() => match self.symbol_under(p) {
                Some(((_, cad_drawing::symbols::On::Annotation(a), _), _)) => Some(Sel::Ann(a)),
                _ => None,
            },
            // the note or the symbol a click gives a leader
            Some(Tool::Leader { ann: None }) => self
                .select_under(p)
                .filter(|s| matches!(s, Sel::Ann(a) if self.takes_leaders(*a))),
            _ => None,
        };
        sketch_lit
            || self.tool.is_some()
            || before
                != (
                    self.hover,
                    self.hover_pick.clone(),
                    self.hover_sheet,
                    self.hover_view,
                )
    }

    pub fn pointer_left(&mut self) {
        self.cursor = None;
        self.hover = None;
        self.hover_sheet = None;
        self.hover_view = None;
        self.hover_pick = None;
    }

    // -------------------------------------------------------------- tools

    /// Asks for the part to draw, as Model View does, then goes on with `command`.
    pub fn ask_for_model(&mut self, command: &'static str) {
        self.start(Tool::ModelView {
            orient: Orient::Front,
        });
        self.wants_model = Some(command);
    }

    /// The command that waited for a model, once: the drawing shows one now and the
    /// question is still open.
    pub fn take_wanted(&mut self) -> Option<&'static str> {
        if !matches!(self.tool, Some(Tool::ModelView { .. })) {
            self.wants_model = None;
        }
        self.model_for_new_view()?;
        let command = self.wants_model.take()?;
        self.tool = None;
        Some(command)
    }

    pub fn start(&mut self, tool: Tool) {
        self.wants_model = None;
        self.editing = None;
        self.guides.clear();
        // Input picked first: a selected view is the parent, a
        // selected annotation is what to re-attach.
        let sel_view = self.selection.iter().find_map(|s| match s {
            Sel::View(v) | Sel::Edge(v, _) | Sel::Vertex(v, _) => Some(*v),
            _ => None,
        });
        // a sketch line in a view starts a Section cut there, a circle a
        // Detail: the tool goes straight on to placing
        // a sketch line selected in a view (the sketch's own selection)
        let sketch = self.sketch.as_ref().and_then(|h| {
            let cad_drawing::sketches::SketchOf::View(v) = h.of else {
                return None;
            };
            let [cad_sketch::items::SketchItem::Edge { geo }] = h.editor.selection.as_slice()
            else {
                return None;
            };
            let g = h.editor.model.geometry(*geo)?.geometry.clone();
            Some((h.of, *geo, v, g))
        });
        self.from_sketch = None;
        let tool = match (tool, sketch) {
            (
                Tool::Section {
                    parent: None,
                    a: None,
                    b: None,
                    flip,
                    aligned,
                },
                Some((of, geo, v, cad_sketch::Geometry::Line { start, end })),
            ) => {
                self.from_sketch = Some((of, geo));
                Tool::Section {
                    parent: Some(v),
                    a: Some(start),
                    b: Some(end),
                    flip,
                    aligned,
                }
            }
            (
                Tool::Detail {
                    parent: None,
                    center: None,
                    radius: None,
                },
                Some((of, geo, v, cad_sketch::Geometry::Circle { center, radius })),
            ) => {
                self.from_sketch = Some((of, geo));
                Tool::Detail {
                    parent: Some(v),
                    center: Some(center),
                    radius: Some(radius),
                }
            }
            (t, _) => t,
        };
        // a flat pattern is drawn as it lies: nothing projects or cuts
        // from it (a detail of it enlarges it, as of any view)
        let unflat = sel_view.filter(|v| self.view_flat(*v).is_none());
        let tool = match tool {
            Tool::Projected {
                parent: None,
                aligned,
            } => Tool::Projected {
                parent: unflat,
                aligned,
            },
            Tool::Section {
                parent: None,
                a,
                b,
                flip,
                aligned,
            } => Tool::Section {
                parent: unflat,
                a,
                b,
                flip,
                aligned,
            },
            Tool::Detail {
                parent: None,
                center,
                radius,
            } => Tool::Detail {
                parent: sel_view,
                center,
                radius,
            },
            t => t,
        };
        // edges selected first are the tool's first picks (the tool first
        // or the items first)
        let projections = self.projections();
        let picked: Vec<ModelPick> = self
            .selection
            .iter()
            .filter_map(|s| match s {
                Sel::Edge(v, c) => {
                    pick::curve_pick(&self.drawing, &self.layout, &projections, *v, *c)
                }
                Sel::Vertex(v, i) => {
                    pick::point_pick(&self.drawing, &self.layout, &projections, *v, *i)
                }
                _ => None,
            })
            .collect();
        self.tool = Some(tool);
        if !matches!(self.tool, Some(Tool::Grab(..))) {
            self.selection.clear();
        }
        if !picked.is_empty() {
            self.take_first_picks(picked);
        }
        self.pump();
    }

    /// What a tool does with the edges selected before it: a centre mark
    /// on each circle and arc, a centreline between two, a note's leader
    /// on one.
    fn take_first_picks(&mut self, picked: Vec<ModelPick>) {
        match self.tool.clone() {
            Some(Tool::CentreMark) => {
                let round: Vec<ModelPick> = picked
                    .into_iter()
                    .filter(|m| {
                        matches!(
                            m.curve,
                            Some(Curve2::Circle { .. }) | Some(Curve2::Arc { .. })
                        )
                    })
                    .collect();
                let mut made = vec![];
                if !round.is_empty() {
                    self.change(words::CENTRE_MARK.text(), |d| {
                        for m in &round {
                            let mut anchor = Self::anchor_of(m);
                            anchor.at = AnchorAt::Whole;
                            made.push(d.add_annotation(
                                Placement::View(m.view),
                                AnnKind::CentreMark { anchor },
                            ));
                        }
                    });
                }
                for a in made {
                    self.queue_refs(a);
                }
            }
            Some(Tool::HoleCallout { at: None, .. }) => {
                let round = |m: &ModelPick| {
                    matches!(
                        m.curve,
                        Some(Curve2::Circle { .. }) | Some(Curve2::Arc { .. })
                    )
                };
                if let Some(m) = picked.into_iter().find(round) {
                    self.hole_pick(m);
                }
            }
            Some(Tool::Centreline { first: None }) => {
                let mut it = picked.into_iter();
                if let Some(first) = it.next() {
                    let second = it.find(|m| m.view == first.view);
                    self.centreline_pick(None, first.clone());
                    if let Some(second) = second {
                        self.centreline_pick(Some(first), second);
                    }
                }
            }
            Some(Tool::Note {
                tip: None,
                on_sheet,
            }) => {
                if let Some(m) = picked.into_iter().next()
                    && let Some(sheet) = self.layout.views.get(&m.view).map(|i| i.sheet)
                {
                    self.tool = Some(Tool::Note {
                        tip: Some((sheet, m.point, Some(m))),
                        on_sheet,
                    });
                }
            }
            _ => {}
        }
    }

    pub fn start_dimension(&mut self, mode: DimMode) {
        // A dimension tool keeps its sticky choices when switching modes.
        let (align, place, diameter) = match &self.tool {
            Some(Tool::Dimension {
                align,
                place,
                diameter,
                ..
            }) => (*align, *place, *diameter),
            _ => (
                match self.drawing.settings.standard {
                    cad_drawing::standard::Standard::Iso => TextAlign::Parallel,
                    cad_drawing::standard::Standard::Ansi => TextAlign::Horizontal,
                },
                // in the line by default, either standard
                TextPlace::Inline,
                true,
            ),
        };
        // lines selected before the tool are its first picks (tools take
        // their input before or after they start)
        let picks = match &self.tool {
            Some(Tool::Dimension { picks, .. }) => picks.clone(),
            _ => {
                let projections = self.projections();
                self.selection
                    .iter()
                    .filter_map(|s| match s {
                        Sel::Edge(v, c) => {
                            pick::curve_pick(&self.drawing, &self.layout, &projections, *v, *c)
                        }
                        // vertices too
                        Sel::Vertex(v, i) => {
                            pick::point_pick(&self.drawing, &self.layout, &projections, *v, *i)
                        }
                        _ => None,
                    })
                    .take(2)
                    .collect::<Vec<_>>()
            }
        };
        // a dimension measures within one view
        let mut picks = picks;
        if let Some(v) = picks.first().map(|m| m.view) {
            picks.retain(|m| m.view == v);
        }
        // two picked first that make no dimension do not stay picked
        // until Esc: the first goes on alone
        if picks.len() == 2 && self.dimension_from(mode, &picks, true, false).is_none() {
            picks.truncate(1);
            self.say(words::THOSE_TWO_MAKE_NO_DIMENSION_THE, false);
        }
        self.start(Tool::Dimension {
            mode,
            picks,
            align,
            place,
            arrows_out: false,
            far: false,
            reflex: false,
            diameter: diameter || mode == DimMode::Diameter,
        });
        if let Some(Tool::Dimension { diameter, .. }) = &mut self.tool {
            match mode {
                DimMode::Radius => *diameter = false,
                DimMode::Diameter => *diameter = true,
                _ => {}
            }
        }
    }

    /// Esc: the gesture first, then the tool, then the selection. Returns
    /// whether it did anything.
    pub fn escape(&mut self) -> bool {
        // an open drop-down closes first, as a menu does
        if self.dropdown.take().is_some() {
            return true;
        }
        // a sketch tool backs out as in a part sketch, then ends
        if self.sketching() {
            let used = self.sketch.as_mut().is_some_and(|h| h.editor.escape());
            if !used
                || self
                    .sketch
                    .as_ref()
                    .is_some_and(|h| h.editor.tool.is_none())
            {
                self.end_sketch_tool();
            }
            self.flush_sketch_requests();
            return true;
        }
        // a sketch's selection clears (the part sketcher's Esc): the sketch
        // is then at rest and the drawing's keys and commands come back
        if let Some(h) = &mut self.sketch
            && !h.editor.selection.is_empty()
        {
            h.editor.select(vec![], false);
            h.editor.hover = None;
            return true;
        }
        if self.editing.is_some() {
            self.cancel_editing();
            return true;
        }
        if self.dialog.is_some() {
            self.dialog = None;
            return true;
        }
        if self.drag.is_some() {
            self.cancel_drag();
            return true;
        }
        // the style panel's "Esc close"
        if self.tool.is_none()
            && (self.style_selected.take().is_some() || self.model_selected.take().is_some())
        {
            return true;
        }
        let gesture_cleared = match &mut self.tool {
            Some(Tool::Dimension { picks, .. }) if !picks.is_empty() => {
                picks.clear();
                true
            }
            Some(Tool::Section { a: Some(_), .. }) => {
                if let Some(Tool::Section { a, b, .. }) = &mut self.tool {
                    *a = None;
                    *b = None;
                }
                true
            }
            Some(Tool::Detail {
                center: Some(_), ..
            }) => {
                if let Some(Tool::Detail { center, radius, .. }) = &mut self.tool {
                    *center = None;
                    *radius = None;
                }
                true
            }
            Some(Tool::Note { tip: Some(_), .. }) => {
                self.tool = Some(Tool::Note {
                    tip: None,
                    on_sheet: false,
                });
                true
            }
            Some(Tool::Balloon { pick: Some(_) }) => {
                self.tool = Some(Tool::Balloon { pick: None });
                true
            }
            Some(Tool::HoleCallout { at: Some(_), .. }) => {
                self.tool = Some(Tool::HOLE_CALLOUT);
                true
            }
            // New Revision stops drawing, its typing kept
            Some(Tool::Revision(t)) => t.stops_drawing(),
            Some(Tool::Symbol(_)) => self.symbol_steps_back(),
            Some(Tool::Centreline { first: Some(_) }) => {
                self.tool = Some(Tool::Centreline { first: None });
                true
            }
            Some(Tool::Intersection { first: Some(_) }) => {
                self.tool = Some(Tool::Intersection { first: None });
                true
            }
            // G: everything back where it was, no undo step left
            Some(Tool::Grab(..)) => {
                self.cancel_grab();
                true
            }
            _ => false,
        };
        if gesture_cleared {
            return true;
        }
        if self.tool.take().is_some() {
            self.hover_pick = None;
            return true;
        }
        !std::mem::take(&mut self.selection).is_empty()
    }

    /// A right-click: "done" (the app's rule, every tool).
    pub fn right_click(&mut self) {
        // OK, as Enter is (the part sketcher's): what is typed applies, the
        // chain ends; with nothing left, the sketch tool is done
        if self.sketching() {
            let used = self.sketch.as_mut().is_some_and(|h| h.editor.right_click());
            if !used {
                self.end_sketch_tool();
                if let Some(h) = &mut self.sketch {
                    h.editor.mode = crate::sketch_edit::EditMode::Select;
                }
            }
            self.flush_sketch_requests();
            return;
        }
        match self.tool.clone() {
            // RMB is done, as for every tool: put it down
            Some(Tool::Grab(c)) => self.finish_grab(&c),
            Some(Tool::Revision(_)) => self.finish_revision(),
            Some(Tool::Symbol(_)) => self.finish_symbol(),
            // OK takes the candidate lit; with none it stays lost
            Some(Tool::Reattach { ann, index, .. }) => match self.reattach_choice() {
                Some((m, _, _)) => self.reattach_to(m, ann, index),
                None => {
                    self.tool = None;
                    self.hover_pick = None;
                }
            },
            Some(_) => {
                self.tool = None;
                self.hover_pick = None;
            }
            None => {}
        }
    }

    /// Enter: finishes what can finish (a sketch tool's chain).
    pub fn enter(&mut self) {
        if self.sketching()
            && let Some(h) = &mut self.sketch
        {
            h.editor.enter();
            self.flush_sketch_requests();
        }
    }

    /// A click on the canvas (canvas mm).
    pub fn click(&mut self, p: P2, extend: bool, count: usize) {
        self.cursor = Some(p);
        if self.sketching() {
            let mods = self.sketch_mods();
            self.sketch_click(p, mods);
            // a double click ends the chain, as right-click does
            if count >= 2
                && let Some(h) = &mut self.sketch
            {
                h.editor.finish();
                self.flush_sketch_requests();
            }
            return;
        }
        match self.tool.clone() {
            None => self.click_select(p, extend, count),
            Some(Tool::ModelView { orient }) => self.place_model_view(p, orient),
            Some(Tool::FlatView { body }) => self.place_flat_view(p, body),
            Some(Tool::Projected { parent, aligned }) => self.click_projected(p, parent, aligned),
            Some(Tool::Section { .. }) => self.click_section(p),
            Some(Tool::Detail { .. }) => self.click_detail(p),
            Some(Tool::Dimension { .. }) => self.click_dimension(p),
            Some(Tool::Note { tip, .. }) => self.click_note(p, tip),
            Some(Tool::Leader { ann: Some(ann) }) => self.click_leader(p, ann),
            Some(Tool::Leader { ann: None }) => self.click_leader_note(),
            Some(Tool::HoleCallout { .. }) => self.click_hole_callout(p),
            Some(Tool::CentreMark) => self.click_centre_mark(p),
            Some(Tool::Centreline { first }) => self.click_centreline(p, first),
            Some(Tool::Intersection { first }) => self.click_intersection(p, first),
            Some(Tool::Reattach { ann, index, .. }) => self.click_reattach(p, ann, index),
            Some(Tool::Balloon { .. }) => self.click_balloon(p),
            Some(Tool::AutoBalloon) => self.click_auto_balloon(p),
            Some(Tool::Revision(_)) => self.click_revision(p),
            Some(Tool::Symbol(_)) => self.click_symbol(p),
            Some(Tool::Grab(c)) => {
                self.carry_to(&c, p);
                self.finish_grab(&c);
            }
            Some(Tool::TemplateMark { kind, first }) => {
                let Some(sheet) = self.drawing.sheet_at(p) else {
                    return;
                };
                let q = self.template_snap(sheet, self.to_local(sheet, p));
                match first {
                    Some((s, a)) if s == sheet => self.place_template_mark(&kind, sheet, a, q),
                    _ => {
                        self.tool = Some(Tool::TemplateMark {
                            kind,
                            first: Some((sheet, q)),
                        })
                    }
                }
            }
        }
    }

    /// A mark of a template's own sheet under a canvas point (a field, a
    /// picture, the projection symbol): what its tools made.
    fn own_mark_under(&self, p: P2) -> Option<Sel> {
        let sheet = self.drawing.sheet_at(p)?;
        self.drawing.sheet(sheet)?.own.as_ref()?;
        let f = self.drawing.sheet_format(sheet)?;
        match f.part_at(self.to_local(sheet, p), self.tol())? {
            cad_drawing::format::Part::Mark(m) => Some(Sel::Mark(sheet, m.0)),
            _ => None,
        }
    }

    /// The title block field under a canvas point.
    fn field_under(&self, p: P2) -> Option<Sel> {
        let sheet = self.drawing.sheet_at(p)?;
        let f = self.drawing.sheet_format(sheet)?;
        f.field_at(self.to_local(sheet, p))
            .map(|i| Sel::Field(sheet, i as u8))
    }

    /// A title block's cell under a canvas point outside Edit Sheet
    /// Format, where nothing of the sheet's own is: its
    /// value is filled in there. Not on a locked sheet.
    fn cell_under(&self, p: P2) -> Option<Sel> {
        // a template's own sheet has no values to fill in: its fields are
        // marks (`own_mark_under`)
        if self.drawing.is_template() {
            return None;
        }
        self.field_under(p).filter(|s| match s {
            Sel::Field(sheet, _) => !self.drawing.is_locked(Node::Sheet(*sheet)),
            _ => false,
        })
    }

    /// What a double-click on a dimension offers to type over: its
    /// override, else the value it measures as its text writes it.
    fn override_offer(&self, a: AnnId) -> String {
        let own = field_text(self, &Field::DimOverride(a));
        if !own.is_empty() {
            return own;
        }
        let d = &self.drawing;
        let (Some(AnnKind::Dimension(dim)), Some(v)) = (
            d.annotation(a).map(|x| &x.kind),
            self.layout.annotations.get(&a).and_then(|i| i.value),
        ) else {
            return String::new();
        };
        let style = d
            .styles
            .dim(dim.style.as_deref().unwrap_or(&d.styles.dim_default));
        let (places, trim) = layout::number_format(d, dim.kind, dim.precision, &style);
        cad_drawing::vars::format_number(v, places, trim)
    }

    fn click_select(&mut self, p: P2, extend: bool, count: usize) {
        // a double-click on a sketch's curve selects its chain, as in a part
        if count >= 2
            && let Some((cad_sketch::items::SketchItem::Edge { geo }, _, false)) = self.sketch_press
            && geo.0 >= 0
        {
            self.sketch_press = None;
            if let Some(h) = &mut self.sketch {
                h.editor.select_chain(geo, extend);
            }
            return;
        }
        if self.sketch_click_select(p) {
            return;
        }
        let hit = self.select_under(p);
        // A double-click on a note edits it in place; on a dimension, its
        // Override value, offered the measured one to type over: what is
        // typed is an override, said and marked as one, never text typed
        // after the value
        if count >= 2
            && !self.read_only
            && let Some(Sel::Ann(a)) = hit
        {
            match self.drawing.annotation(a).map(|x| &x.kind) {
                Some(AnnKind::Note(n)) => {
                    let text = n.text.clone();
                    self.begin_edit(Field::Note(a), text);
                }
                Some(AnnKind::Dimension(_)) => {
                    let text = self.override_offer(a);
                    self.begin_edit(Field::DimOverride(a), text);
                }
                _ => {}
            }
        }
        // a title block's cell: a click lights it in the
        // Sheet panel, a double-click types into it, all of it selected
        if count >= 2
            && !self.read_only
            && let Some(Sel::Field(s, i)) = hit
            && let Some(name) = self
                .drawing
                .sheet_format(s)
                .and_then(|f| f.fields.get(i as usize).map(|f| f.name.clone()))
        {
            let field = Field::SheetField(s, name);
            let text = field_text(self, &field);
            self.begin_edit(field, text);
            if let Some(e) = &mut self.editing {
                e.buf.select_all();
            }
        }
        // a style and the sheet's items are not selected together
        if hit.is_some() {
            self.style_selected = None;
            self.model_selected = None;
        }
        match (hit, extend) {
            (Some(h), true) => {
                if let Some(i) = self.selection.iter().position(|s| *s == h) {
                    self.selection.remove(i);
                } else {
                    self.selection.push(h);
                }
            }
            (Some(h), false) => self.selection = vec![h],
            (None, false) => self.selection.clear(),
            (None, true) => {}
        }
    }

    /// Where a view's origin goes so its content centres on `p`. Where a
    /// new view's origin goes so it is centred on `p`: on its projection
    /// when in hand, else on the estimate its ghost shows.
    fn origin_for(
        &self,
        model: ModelId,
        frame: &ViewFrame,
        section: Option<&SectionCut>,
        sheet: SheetId,
        p: P2,
        scale: f64,
    ) -> P2 {
        let local = self.to_local(sheet, p);
        let c = match self.cached(model, frame, section) {
            Some(r) => Some(geom::mid(r.bounds[0], r.bounds[1])),
            None => self.view_extent(model, frame).map(|b| b.center()),
        };
        match c {
            Some(c) => [local[0] - c[0] * scale, local[1] + c[1] * scale],
            None => local,
        }
    }

    /// The model a new view shows: the one Add View was used on, else the
    /// one picked in the Models tab, else the first.
    pub fn model_for_new_view(&self) -> Option<ModelId> {
        let shown = |m: &ModelId| self.drawing.models.iter().any(|x| x.id == *m);
        self.view_model
            .filter(shown)
            .or(self.model_selected.filter(shown))
            .or_else(|| self.drawing.models.first().map(|m| m.id))
    }

    /// The scale `sheet` has once a view `extent` big (mm of the model) is on it: its
    /// own, but where the sheet is empty still and the view would run off it, the
    /// largest it fits at, as Standard 3 View's.
    fn scale_with_first(&self, sheet: SheetId, extent: Option<P2>) -> Scale {
        let d = &self.drawing;
        let now = d.sheet(sheet).map(|s| s.scale).unwrap_or_default();
        let (Some(extent), Some(sh)) = (extent, d.sheet(sheet)) else {
            return now;
        };
        if d.views.iter().any(|v| v.sheet == sheet) {
            return now;
        }
        let size = sh.size();
        let room = match d.sheet_format(sheet) {
            Some(f) => geom::sub(f.room().max, f.room().min),
            None => geom::sub(size, [30.0, 30.0]),
        };
        // clear of the border, with its label under it
        let room = geom::sub(room, [16.0, 28.0]);
        let k = now.value();
        if extent[0] * k <= room[0] && extent[1] * k <= room[1] {
            now
        } else {
            Scale::fitting(extent, room)
        }
    }

    fn scale_for_view(&self, model: ModelId, orient: Orient, sheet: SheetId) -> Scale {
        let frame = orient.frame();
        let extent = match self.cached(model, &frame, None) {
            Some(r) => Some(geom::sub(r.bounds[1], r.bounds[0])),
            None => self
                .view_extent(model, &frame)
                .map(|b| geom::sub(b.max, b.min)),
        };
        self.scale_with_first(sheet, extent)
    }

    fn scale_for_flat(&self, model: ModelId, body: &ObjectName, sheet: SheetId) -> Scale {
        let extent = self
            .cached_flat(model, body)
            .map(|r| geom::sub(r.bounds[1], r.bounds[0]));
        self.scale_with_first(sheet, extent)
    }

    /// Says so where the first view changes its sheet's scale.
    fn say_first_scale(&mut self, sheet: SheetId, scale: Scale) {
        if self.drawing.sheet(sheet).is_some_and(|s| s.scale != scale) {
            self.say(words::the_sheet_is_scale_now(&scale.to_string()), false);
        }
    }

    fn place_model_view(&mut self, p: P2, orient: Orient) {
        let Some(model) = self.model_for_new_view() else {
            self.say(words::THIS_DRAWING_SHOWS_NO_MODEL_ADD, true);
            return;
        };
        let Some(sheet) = self.sheet_near(p) else {
            return;
        };
        let scale = self.scale_for_view(model, orient, sheet);
        let at = self.origin_for(model, &orient.frame(), None, sheet, p, scale.value());
        let mut new_id = None;
        self.say_first_scale(sheet, scale);
        self.change(words::MODEL_VIEW.text(), |d| {
            if let Some(s) = d.sheet_mut(sheet) {
                s.scale = scale;
            }
            new_id = Some(d.add_view(sheet, model, ViewKind::Model { orient }, at));
        });
        // an isometric view shows the whole: nothing is projected from it
        if matches!(orient, Orient::Iso { .. }) {
            self.tool = None;
            if let Some(v) = new_id {
                self.selection = vec![Sel::View(v)];
            }
            self.pump();
            return;
        }
        // A placed view goes straight on to projecting.
        if let Some(v) = new_id {
            self.tool = Some(Tool::Projected {
                parent: Some(v),
                aligned: true,
            });
            self.pump();
        }
    }

    /// The flat a Flat Pattern tool places, as cached (the engine's).
    pub fn cached_flat(&self, model: ModelId, body: &ObjectName) -> Option<&ProjectResult> {
        let key = ProjKey::new(model, &cad_drawing::model::flat_frame(), None).flat(Some(body));
        self.cache.get(&key).map(|c| &c.result)
    }

    /// Where a flat goes for its middle to be at `p` on `sheet`.
    fn flat_origin(
        &self,
        model: ModelId,
        body: &ObjectName,
        sheet: SheetId,
        p: P2,
        scale: f64,
    ) -> P2 {
        let local = self.to_local(sheet, p);
        match self.cached_flat(model, body) {
            Some(r) => {
                let c = geom::mid(r.bounds[0], r.bounds[1]);
                [local[0] - c[0] * scale, local[1] + c[1] * scale]
            }
            None => local,
        }
    }

    /// A click with the Flat Pattern tool: the flat put down there, at the
    /// sheet's scale, selected; the tool done.
    fn place_flat_view(&mut self, p: P2, body: ObjectName) {
        let Some(model) = self.model_for_new_view() else {
            self.say(words::THIS_DRAWING_SHOWS_NO_MODEL_ADD, true);
            return;
        };
        let Some(sheet) = self.sheet_near(p) else {
            return;
        };
        let scale = self.scale_for_flat(model, &body, sheet);
        let at = self.flat_origin(model, &body, sheet, p, scale.value());
        let mut new_id = None;
        self.say_first_scale(sheet, scale);
        self.change(words::FLAT_PATTERN_VIEW.text(), |d| {
            if let Some(s) = d.sheet_mut(sheet) {
                s.scale = scale;
            }
            new_id = Some(d.add_view(sheet, model, ViewKind::Flat { body: body.clone() }, at));
        });
        self.tool = None;
        if let Some(v) = new_id {
            self.selection = vec![Sel::View(v)];
            self.pump();
        }
    }

    pub fn next_orientation(&mut self) {
        if let Some(Tool::ModelView { orient }) = &mut self.tool {
            let i = Orient::PICKER.iter().position(|o| o == orient).unwrap_or(0);
            *orient = Orient::PICKER[(i + 1) % Orient::PICKER.len()];
        }
    }

    pub fn set_orientation(&mut self, o: Orient) {
        match &mut self.tool {
            Some(Tool::ModelView { orient }) => *orient = o,
            _ => self.start(Tool::ModelView { orient: o }),
        }
    }

    /// The projection direction the cursor picks around `parent`.
    fn sector_dir(&self, parent: ViewId, p: P2) -> Option<[i8; 2]> {
        let info = self.layout.views.get(&parent)?;
        let c = self.to_canvas(info.sheet, info.bounds.center());
        let b = info.bounds;
        // Inside the parent's box there is no direction yet.
        let local = self.to_local(info.sheet, p);
        if b.contains(local) {
            return None;
        }
        Some(snap::sector(c, p))
    }

    /// A projected view's origin for the cursor, lined up with its parent
    /// when aligned.
    fn projected_at(
        &self,
        parent: ViewId,
        dir: [i8; 2],
        p: P2,
        aligned: bool,
    ) -> Option<(SheetId, P2, ViewFrame)> {
        let d = &self.drawing;
        let pv = d.view(parent)?;
        let frame = projected_frame(&d.view_frame(parent), dir, d.settings.projection);
        let sheet = pv.sheet;
        let scale = d.view_scale(parent).value();
        let mut at = self.origin_for(pv.model, &frame, None, sheet, p, scale);
        if aligned && (dir[0] == 0 || dir[1] == 0) {
            if dir[1] == 0 {
                at[1] = pv.at[1];
            } else {
                at[0] = pv.at[0];
            }
        }
        Some((sheet, at, frame))
    }

    fn click_projected(&mut self, p: P2, parent: Option<ViewId>, aligned: bool) {
        let Some(parent) = parent else {
            match self.view_at(p) {
                Some(v) if self.view_flat(v).is_some() => {
                    self.say(words::A_FLAT_PATTERN_IS_DRAWN_AS, true)
                }
                Some(v) => {
                    self.tool = Some(Tool::Projected {
                        parent: Some(v),
                        aligned,
                    });
                    self.pump();
                }
                None => self.say(words::PICK_THE_VIEW_TO_PROJECT_FROM, false),
            }
            return;
        };
        let Some(dir) = self.sector_dir(parent, p) else {
            self.say(words::MOVE_OUT_OF_THE_VIEW_TO, false);
            return;
        };
        let Some((sheet, at, _)) = self.projected_at(parent, dir, p, aligned) else {
            return;
        };
        let Some(model) = self.drawing.view(parent).map(|v| v.model) else {
            return;
        };
        let iso = dir[0] != 0 && dir[1] != 0;
        self.change(words::PROJECTED_VIEW.text(), |d| {
            let id = d.add_view(sheet, model, ViewKind::Projected { parent, dir }, at);
            if let Some(v) = d.view_mut(id) {
                v.aligned = aligned && !iso;
            }
        });
    }

    pub fn toggle_alignment(&mut self) {
        match &mut self.tool {
            Some(Tool::Projected { aligned, .. }) | Some(Tool::Section { aligned, .. }) => {
                *aligned = !*aligned
            }
            _ => {}
        }
    }

    /// The model's point near a canvas point that a cut line of `parent`
    /// snaps to, in its view frame.
    fn cut_snap(&self, parent: ViewId, p: P2) -> Option<P2> {
        let info = self.layout.views.get(&parent)?;
        self.model_under(p)
            .filter(|(_, m)| m.view == parent && m.kind != PickKind::Edge)
            .map(|(_, m)| info.xform.to_view(m.point))
    }

    /// A point of a section's cut line: snapped to model points, kept
    /// horizontal or vertical when near (or held with Shift).
    fn cut_point(&self, parent: ViewId, p: P2, from: Option<P2>) -> Option<P2> {
        let info = self.layout.views.get(&parent)?;
        let mut v = self
            .cut_snap(parent, p)
            .unwrap_or_else(|| info.xform.to_view(self.to_local(info.sheet, p)));
        if let Some(a) = from {
            let d = geom::sub(v, a);
            let ang = d[1].atan2(d[0]).to_degrees().rem_euclid(180.0);
            let near_h = !(4.0..=176.0).contains(&ang);
            let near_v = (ang - 90.0).abs() < 4.0;
            if self.shift || near_h || near_v {
                if d[0].abs() >= d[1].abs() {
                    v[1] = a[1];
                } else {
                    v[0] = a[0];
                }
            }
        }
        Some(v)
    }

    fn click_section(&mut self, p: P2) {
        let Some(Tool::Section {
            parent,
            a,
            b,
            flip,
            aligned,
        }) = self.tool.clone()
        else {
            return;
        };
        // The first click is in the view to cut and starts the cut line
        // there: two clicks, not three.
        let Some(parent) = parent else {
            match self.view_to_cut(p) {
                Some(v) if self.view_flat(v).is_some() => {
                    self.say(words::A_FLAT_PATTERN_IS_DRAWN_AS_2, true)
                }
                Some(v) => {
                    self.tool = Some(Tool::Section {
                        parent: Some(v),
                        a: self.cut_point(v, p, None),
                        b: None,
                        flip,
                        aligned,
                    });
                }
                None => self.say(words::CLICK_IN_THE_VIEW_TO_CUT, false),
            }
            return;
        };
        match (a, b) {
            (None, _) => {
                let a = self.cut_point(parent, p, None);
                self.tool = Some(Tool::Section {
                    parent: Some(parent),
                    a,
                    b: None,
                    flip,
                    aligned,
                });
            }
            (Some(a0), None) => {
                let Some(b0) = self.cut_point(parent, p, Some(a0)) else {
                    return;
                };
                if geom::dist(a0, b0) < 1e-3 {
                    return;
                }
                // Extend the line past the part so it cuts through it.
                let (a1, b1) = self.extend_cut(parent, a0, b0);
                self.tool = Some(Tool::Section {
                    parent: Some(parent),
                    a: Some(a1),
                    b: Some(b1),
                    flip,
                    aligned,
                });
                self.pump();
            }
            (Some(a0), Some(b0)) => {
                let Some((sheet, at, fl)) = self.section_at(parent, a0, b0, flip, aligned, p)
                else {
                    return;
                };
                let Some(model) = self.drawing.view(parent).map(|v| v.model) else {
                    return;
                };
                let axis = geom::norm(geom::sub(b0, a0));
                let axis_aligned = axis[0].abs() < 1e-9 || axis[1].abs() < 1e-9;
                let consumed = self.from_sketch.take();
                self.change(words::SECTION_VIEW.text(), |d| {
                    let id = d.add_view(
                        sheet,
                        model,
                        ViewKind::Section {
                            parent,
                            a: a0,
                            b: b0,
                            flip: fl,
                        },
                        at,
                    );
                    if let Some(v) = d.view_mut(id) {
                        v.aligned = aligned && axis_aligned;
                    }
                });
                self.drop_from_sketch(consumed);
                self.tool = None;
            }
        }
    }

    /// The cut line through the whole view, a little past it.
    pub(crate) fn extend_cut(&self, parent: ViewId, a: P2, b: P2) -> (P2, P2) {
        let Some(proj) = self.cached_for_view(parent) else {
            return (a, b);
        };
        let u = geom::norm(geom::sub(b, a));
        let bb = Bounds::new(proj.bounds[0], proj.bounds[1]);
        let mut lo = 0.0f64;
        let mut hi = geom::dist(a, b);
        for c in bb.corners() {
            let t = geom::dot(geom::sub(c, a), u);
            lo = lo.min(t);
            hi = hi.max(t);
        }
        let margin = 2.0;
        (
            geom::add(a, geom::mul(u, lo - margin)),
            geom::add(a, geom::mul(u, hi + margin)),
        )
    }

    fn cached_for_view(&self, id: ViewId) -> Option<&ProjectResult> {
        self.cache.get(&self.view_key(id)).map(|c| &c.result)
    }

    /// Where a section goes for the cursor, and which way it looks: the
    /// side the cursor is on decides (third angle: the viewer's side; first
    /// angle: the other), F flips.
    fn section_at(
        &self,
        parent: ViewId,
        a: P2,
        b: P2,
        flip: bool,
        aligned: bool,
        p: P2,
    ) -> Option<(SheetId, P2, bool)> {
        let d = &self.drawing;
        let pv = d.view(parent)?;
        let info = self.layout.views.get(&parent)?;
        let cursor_view = info.xform.to_view(self.to_local(info.sheet, p));
        let n = geom::perp(geom::norm(geom::sub(b, a)));
        let side = geom::dot(geom::sub(cursor_view, a), n) >= 0.0;
        let third = d.settings.projection == cad_drawing::standard::Projection::Third;
        let fl = (side != third) ^ flip;
        let (frame, mut cut) = section_frame(&d.view_frame(parent), a, b, fl);
        cut.parents = d.section_parents(parent);
        let scale = d.view_scale(parent).value();
        let mut at = self.origin_for(pv.model, &frame, Some(&cut), pv.sheet, p, scale);
        let u = geom::norm(geom::sub(b, a));
        if aligned {
            if u[1].abs() < 1e-9 {
                at[0] = pv.at[0];
            } else if u[0].abs() < 1e-9 {
                at[1] = pv.at[1];
            }
        }
        Some((pv.sheet, at, fl))
    }

    pub fn flip_section(&mut self) {
        if let Some(Tool::Section { flip, .. }) = &mut self.tool {
            *flip = !*flip;
        }
        self.pump();
    }

    fn click_detail(&mut self, p: P2) {
        let Some(Tool::Detail {
            parent,
            center,
            radius,
        }) = self.tool.clone()
        else {
            return;
        };
        let parent = match parent {
            Some(v) => v,
            None => match self.view_at(p) {
                Some(v) => v,
                None => {
                    self.say(words::CLICK_IN_THE_VIEW_TO_ENLARGE, false);
                    return;
                }
            },
        };
        let Some(info) = self.layout.views.get(&parent).cloned() else {
            return;
        };
        let here = info.xform.to_view(self.to_local(info.sheet, p));
        match (center, radius) {
            (None, _) => {
                self.tool = Some(Tool::Detail {
                    parent: Some(parent),
                    center: Some(here),
                    radius: None,
                });
            }
            (Some(c), None) => {
                let r = geom::dist(c, here);
                if r * info.xform.scale < 1.0 {
                    return;
                }
                self.tool = Some(Tool::Detail {
                    parent: Some(parent),
                    center: Some(c),
                    radius: Some(r),
                });
            }
            (Some(c), Some(r)) => {
                let Some(model) = self.drawing.view(parent).map(|v| v.model) else {
                    return;
                };
                let Some(sheet) = self.sheet_near(p) else {
                    return;
                };
                let at = self.to_local(sheet, p);
                let consumed = self.from_sketch.take();
                self.change(words::DETAIL_VIEW.text(), |d| {
                    d.add_view(
                        sheet,
                        model,
                        ViewKind::Detail {
                            parent,
                            center: c,
                            radius: r,
                        },
                        at,
                    );
                });
                self.drop_from_sketch(consumed);
                self.tool = None;
            }
        }
    }

    // ---------------------------------------------------------- dimensions

    /// The dimension the picks make with the text at `p`, or `None`
    /// while more picks are needed.
    pub fn dimension_from(
        &self,
        mode: DimMode,
        picks: &[ModelPick],
        diameter: bool,
        reflex: bool,
    ) -> Option<(ViewId, DimKind)> {
        let view = picks.first()?.view;
        if picks.iter().any(|m| m.view != view) {
            return None;
        }
        let is_circle = |m: &ModelPick| {
            m.kind == PickKind::Edge
                && matches!(
                    m.curve,
                    Some(Curve2::Circle { .. }) | Some(Curve2::Arc { .. })
                )
        };
        let is_line = |m: &ModelPick| {
            m.kind == PickKind::Edge && matches!(m.curve, Some(Curve2::Line { .. }))
        };
        let measure = match mode {
            DimMode::Horizontal => Measure::Horizontal,
            DimMode::Vertical => Measure::Vertical,
            DimMode::Aligned => Measure::Aligned,
            _ => Measure::Auto,
        };
        let kind = match (mode, picks) {
            (DimMode::Radius, [m]) if is_circle(m) => DimKind::Radius,
            (DimMode::Diameter, [m]) if is_circle(m) => DimKind::Diameter,
            (DimMode::Smart, [m]) if is_circle(m) => {
                // arcs take a radius, whole circles a diameter (M swaps)
                let arc = matches!(m.curve, Some(Curve2::Arc { .. }));
                if diameter != arc {
                    DimKind::Diameter
                } else {
                    DimKind::Radius
                }
            }
            (DimMode::Angle | DimMode::Smart, [a, b]) if is_line(a) && is_line(b) => {
                let (
                    Some(Curve2::Line { start: s1, end: e1 }),
                    Some(Curve2::Line { start: s2, end: e2 }),
                ) = (&a.curve, &b.curve)
                else {
                    return None;
                };
                // within half a degree is parallel
                let parallel = geom::cross(
                    geom::norm(geom::sub(*e1, *s1)),
                    geom::norm(geom::sub(*e2, *s2)),
                )
                .abs()
                    < dims::PARALLEL_SIN;
                if parallel && mode == DimMode::Smart {
                    DimKind::Linear { measure }
                } else if parallel {
                    return None;
                } else {
                    DimKind::Angle {
                        reflex,
                        sides: None,
                    }
                }
            }
            (DimMode::Angle, _) => return None,
            (DimMode::Radius | DimMode::Diameter, _) => return None,
            (_, [m]) if is_line(m) => DimKind::Linear { measure },
            (_, [_, _]) => DimKind::Linear { measure },
            _ => return None,
        };
        Some((view, kind))
    }

    /// What a pick names, for a tool's box.
    pub(crate) fn pick_name(&self, m: &ModelPick) -> String {
        self.pick_labels(&[m]).pop().unwrap_or_default()
    }

    /// How far (sheet mm) a tool reaches for the model.
    pub(crate) fn reach(&self) -> f64 {
        TOOL_PICK_PX / self.camera.px_per_mm.max(1e-6)
    }

    pub(crate) fn anchor_of(m: &ModelPick) -> Anchor {
        Anchor {
            reference: String::new(),
            element: m.element.clone(),
            at: m.at,
            last: Some(m.provisional.clone()),
            component: m.component.clone(),
            hole: None,
        }
    }

    /// The dimension a tool would place with its text at `p`.
    pub fn dimension_preview(&self, p: P2) -> Option<(SheetId, AnnKind, ViewId)> {
        let Some(Tool::Dimension {
            mode,
            picks,
            align,
            place,
            arrows_out,
            far,
            reflex,
            diameter,
        }) = &self.tool
        else {
            return None;
        };
        let picks = alone(*mode, picks);
        let (view, kind) = self.dimension_from(*mode, &picks, *diameter, *reflex)?;
        let info = self.layout.views.get(&view)?;
        let text_at = info.xform.to_view(self.to_local(info.sheet, p));
        Some((
            info.sheet,
            AnnKind::Dimension(Dimension {
                kind,
                anchors: picks.iter().map(Self::anchor_of).collect(),
                text_at,
                centred: false,
                beyond: None,
                text: String::new(),
                tolerance: Tolerance::None,
                align: *align,
                place: *place,
                arrows_out: *arrows_out,
                value_override: None,
                far_side: *far,
                precision: None,
                style: None,
            }),
            view,
        ))
    }

    /// [`DrawingEditor::dimension_preview`] as a click at `p` places it: its
    /// text midway between its extension lines, or on its angle's bisector,
    /// where that is within reach, as a drag of it snaps (Alt: not), and the
    /// guide to show then.
    fn dimension_placed(&self, p: P2) -> Option<(SheetId, AnnKind, ViewId, Option<[P2; 2]>)> {
        let (sheet, mut kind, view) = self.dimension_preview(p)?;
        let tol = ALIGN_PX / self.camera.px_per_mm.max(1e-6);
        let mut at = self.to_local(sheet, p);
        let laid = self.trial_layout(Placement::View(view), kind.clone());
        let (Some((_, _, laid)), Some(info)) = (laid, self.layout.views.get(&view)) else {
            return Some((sheet, kind, view, None));
        };
        let snapped = laid
            .centre
            .and_then(|c| c.snap(at, tol))
            .filter(|_| !self.alt);
        if let AnnKind::Dimension(dim) = &mut kind {
            if let Some((to, _)) = snapped {
                at = to;
                dim.text_at = info.xform.to_view(to);
                dim.centred = true;
            }
            // outside its view, it stays as far outside it
            dim.beyond = laid.beyond(at, info);
        }
        Some((sheet, kind, view, snapped.map(|s| s.1)))
    }

    fn click_dimension(&mut self, p: P2) {
        let Some(Tool::Dimension { mode, picks, .. }) = self.tool.clone() else {
            return;
        };
        // first on sketch geometry: the sketch's own Automode Dimension, a
        // driving dimension
        if picks.is_empty()
            && let Some((of, sheet, x)) = self.sketch_under(p)
        {
            self.tool = None;
            self.host_sketch(of, sheet, x);
            let mods = self.sketch_mods();
            if let (Some(q), Some(h)) = (self.to_sketch(p), self.sketch.as_mut()) {
                h.editor.start_dimension();
                h.editor.pointer_move(q, mods);
                h.editor.click(q, mods);
            }
            self.flush_sketch_requests();
            return;
        }
        let under = self.model_under(p).map(|m| m.1);
        let ready = self.dimension_preview(p).is_some();
        // A click on more geometry refines; a click in space places
        // (never the other way round).
        let refine = match &under {
            Some(m) => {
                let same = picks.iter().any(|x| pick::same(x, m));
                !same && picks.len() < 2 && (!ready || self.can_refine(mode, &picks, m))
            }
            None => false,
        };
        if refine {
            if let Some(Tool::Dimension { picks, .. }) = &mut self.tool
                && let Some(m) = under
            {
                if picks.first().is_some_and(|f| f.view != m.view) {
                    picks.clear();
                }
                picks.push(m);
            }
            return;
        }
        if !ready {
            if picks.is_empty() {
                // a view still projecting has no edges to take yet: the
                // mesh's lines name none
                if under.is_none() && self.view_at(p).is_some_and(|v| self.projecting(v)) {
                    self.say(PROJECTING_WAITS, false);
                } else {
                    self.say(words::CLICK_AN_EDGE_A_VERTEX_OR, false);
                }
            }
            return;
        }
        let Some((_, kind, view, _)) = self.dimension_placed(p) else {
            return;
        };
        let mut made = None;
        self.change(words::DIMENSION.text(), |d| {
            made = Some(d.add_annotation(Placement::View(view), kind));
        });
        if let Some(a) = made {
            // What Smart chose and the angle's sector are kept from here:
            // moving the text later never turns a horizontal into a vertical,
            // or 30° into 150°.
            if let Some(k) = self.layout.annotations.get(&a).and_then(|i| i.resolved)
                && let Some(AnnKind::Dimension(dim)) =
                    self.drawing.annotation_mut(a).map(|x| &mut x.kind)
                && dim.kind != k
            {
                dim.kind = k;
                self.relayout();
            }
            self.queue_refs(a);
        }
        if let Some(Tool::Dimension { picks, .. }) = &mut self.tool {
            picks.clear();
        }
    }

    /// Whether a second pick turns a ready dimension into another one
    /// (an edge's length into edge-to-edge or an angle).
    fn can_refine(&self, mode: DimMode, picks: &[ModelPick], m: &ModelPick) -> bool {
        if picks.len() != 1 || picks[0].view != m.view {
            return false;
        }
        let mut two = picks.to_vec();
        two.push(m.clone());
        self.dimension_from(mode, &two, true, false).is_some()
    }

    pub fn dimension_modifier(&mut self, which: &str) {
        let Some(Tool::Dimension {
            mode,
            align,
            place,
            arrows_out,
            far,
            reflex,
            diameter,
            ..
        }) = &mut self.tool
        else {
            return;
        };
        match which {
            "dimension.measure_horizontal" => *mode = DimMode::Horizontal,
            "dimension.measure_vertical" => *mode = DimMode::Vertical,
            "dimension.measure_aligned" => *mode = DimMode::Aligned,
            "dimension.measure_smart" => *mode = DimMode::Smart,
            "dimension.cycle_text" => {
                *align = match align {
                    TextAlign::Parallel => TextAlign::Perpendicular,
                    TextAlign::Perpendicular => TextAlign::Horizontal,
                    TextAlign::Horizontal => TextAlign::Parallel,
                }
            }
            "dimension.toggle_text_place" => {
                *place = match place {
                    TextPlace::Inline => TextPlace::Offset,
                    TextPlace::Offset => TextPlace::Inline,
                }
            }
            "dimension.flip_arrows" => *arrows_out = !*arrows_out,
            "dimension.toggle_diameter" => *diameter = !*diameter,
            "dimension.far_side" => *far = !*far,
            "dimension.reflex" => *reflex = !*reflex,
            _ => {}
        }
    }

    // ---------------------------------------------------- notes and marks

    fn click_note(&mut self, p: P2, tip: Option<(SheetId, P2, Option<ModelPick>)>) {
        // a click on the model starts a leader there; one in empty space
        // places the note itself, with no leader (every
        // note had one, ending in a dot in the air)
        let starts_leader = tip.is_none() && self.model_under(p).is_some();
        match tip {
            None if starts_leader => {
                let Some(sheet) = self.sheet_near(p) else {
                    return;
                };
                let Some(m) = self.model_under(p).map(|m| m.1) else {
                    return;
                };
                let on_sheet = matches!(self.tool, Some(Tool::Note { on_sheet: true, .. }));
                self.tool = Some(Tool::Note {
                    tip: Some((sheet, m.point, Some(m))),
                    on_sheet,
                });
            }
            _ => {
                let Some((_, placement, note)) = self.note_from(p) else {
                    return;
                };
                let mut made = None;
                self.change(words::NOTE.text(), |d| {
                    made = Some(d.add_annotation(placement, AnnKind::Note(note)));
                });
                if let Some(a) = made {
                    self.queue_refs(a);
                    self.tool = None;
                    self.selection = vec![Sel::Ann(a)];
                    // straight to typing, "Note" selected: typing replaces
                    // it, Enter keeps it
                    self.begin_edit(Field::Note(a), words::NOTE.english().into());
                    if let Some(e) = &mut self.editing {
                        e.buf.select_all();
                    }
                }
            }
        }
    }

    /// The note the Note tool would place with its text at `p`: its
    /// sheet, where it belongs, and the note. A leader on the model
    /// keeps it in that view; else the view under the text, or the sheet
    /// (Tab).
    fn note_from(&self, p: P2) -> Option<(SheetId, Placement, Note)> {
        let Some(Tool::Note { tip, on_sheet }) = &self.tool else {
            return None;
        };
        // no leader: the note alone, in the view under it or on the sheet
        // (Tab), where the click is
        let Some((sheet, tip_at, model)) = tip else {
            let sheet = self.sheet_near(p)?;
            let placement = match self.view_at(p) {
                Some(v) if !*on_sheet => Placement::View(v),
                _ => Placement::Sheet(sheet),
            };
            let at = layout::from_sheet(&self.drawing, placement, self.to_local(sheet, p));
            return Some((
                sheet,
                placement,
                Note {
                    at,
                    text: words::NOTE.english().into(),
                    leaders: Vec::new(),
                    ..Default::default()
                },
            ));
        };
        let sheet = *sheet;
        let box_at = self.to_local(sheet, p);
        let placement = match model {
            Some(m) => Placement::View(m.view),
            None if *on_sheet => Placement::Sheet(sheet),
            None => match self.view_at(p) {
                Some(v) => Placement::View(v),
                None => Placement::Sheet(sheet),
            },
        };
        let d = &self.drawing;
        let tip_owner = layout::from_sheet(d, placement, *tip_at);
        let leader = match model {
            Some(m) => Tip::Model {
                anchor: Self::anchor_of(m),
                at: tip_owner,
                bend: None,
            },
            None => Tip::Free {
                at: tip_owner,
                bend: None,
            },
        };
        Some((
            sheet,
            placement,
            Note {
                at: layout::from_sheet(d, placement, box_at),
                text: words::NOTE.english().into(),
                leaders: vec![leader],
                ..Default::default()
            },
        ))
    }

    /// Tab while placing a note: in the view under it, or on the sheet.
    pub fn toggle_note_placement(&mut self) {
        if let Some(Tool::Note {
            tip: None | Some((_, _, None)),
            on_sheet,
        }) = &mut self.tool
        {
            *on_sheet = !*on_sheet;
        }
    }

    /// Add Leader: where the next leader of a note points (an arrow on
    /// the model, a dot in space).
    fn click_leader(&mut self, p: P2, ann: AnnId) {
        let Some(a) = self.drawing.annotation(ann) else {
            self.tool = None;
            return;
        };
        let placement = a.placement;
        let under = match a.kind {
            AnnKind::Symbol(_) => self.edge_under(p),
            _ => self.model_under(p).map(|m| m.1),
        };
        // the model only in the note's own view
        let under = under.filter(|m| placement == Placement::View(m.view));
        let at = match &under {
            Some(m) => {
                let sheet = self.layout.views.get(&m.view).map(|i| i.sheet);
                match sheet {
                    Some(_) => layout::from_sheet(&self.drawing, placement, m.point),
                    None => return,
                }
            }
            None => {
                let Some(sheet) = self.drawing.annotation_sheet(a) else {
                    return;
                };
                layout::from_sheet(&self.drawing, placement, self.to_local(sheet, p))
            }
        };
        let tip = match &under {
            Some(m) => Tip::Model {
                anchor: Self::anchor_of(m),
                at,
                bend: None,
            },
            None => Tip::Free { at, bend: None },
        };
        self.change(words::ADD_LEADER.text(), |d| {
            match d.annotation_mut(ann).map(|x| &mut x.kind) {
                Some(AnnKind::Note(n)) => {
                    n.leaders.push(tip);
                    n.hide_leaders = false;
                }
                Some(AnnKind::Symbol(s)) => s.more.push(tip),
                _ => {}
            }
        });
        self.queue_refs(ann);
        self.selection = vec![Sel::Ann(ann)];
    }

    /// A note, or a symbol but a datum, which has the one place.
    pub fn takes_leaders(&self, a: AnnId) -> bool {
        match self.drawing.annotation(a).map(|x| &x.kind) {
            Some(AnnKind::Note(_)) => true,
            Some(AnnKind::Symbol(s)) => !matches!(s.what, cad_drawing::symbols::What::Datum { .. }),
            _ => false,
        }
    }

    /// Add Leader started with no note: the note clicked is the one.
    fn click_leader_note(&mut self) {
        let note = match self.hover {
            Some(Sel::Ann(a)) if self.takes_leaders(a) => a,
            _ => {
                self.say(words::CLICK_THE_NOTE_TO_ADD_A, false);
                return;
            }
        };
        self.tool = Some(Tool::Leader { ann: Some(note) });
        self.selection = vec![Sel::Ann(note)];
    }

    /// Hole Callout: the hole's edge, then where the text goes. It carries on
    /// with the next hole.
    fn click_hole_callout(&mut self, p: P2) {
        if let Some((placement, note)) = self.hole_note(p) {
            let mut made = None;
            self.change(words::HOLE_CALLOUT.text(), |d| {
                made = Some(d.add_annotation(placement, AnnKind::Note(note)));
            });
            self.tool = Some(Tool::HOLE_CALLOUT);
            if let Some(a) = made {
                self.queue_refs(a);
            }
            return;
        }
        match self.model_under(p) {
            Some((_, m)) => self.hole_pick(m),
            None if matches!(self.tool, Some(Tool::HoleCallout { at: Some(_), .. })) => {
                self.say(words::READING_THE_HOLE, false);
            }
            None => self.say(words::SELECT_THE_EDGE_OF_A_HOLE, false),
        }
    }

    /// Takes the hole `m` is an edge of, and asks the engine what it is.
    fn hole_pick(&mut self, m: ModelPick) {
        let d = &self.drawing;
        let (Some(view), Some(sheet)) = (
            d.view(m.view),
            self.layout.views.get(&m.view).map(|i| i.sheet),
        ) else {
            return;
        };
        let Some(model) = self.models.get(&view.model) else {
            return;
        };
        let link = d.model(view.model);
        if model.missing {
            let label = link.map_or_else(String::new, |l| l.label.clone());
            self.say(words::open_it_for_a_callout(&label), false);
            return;
        }
        self.requests.push(Request::Hole {
            doc: model.doc,
            configuration: link.and_then(|l| l.configuration),
            object: model.object.clone(),
            holder: d.key.clone(),
            element: m.element.clone(),
            flat: match &view.kind {
                ViewKind::Flat { body } => Some(body.clone()),
                _ => None,
            },
            component: m.component.clone(),
        });
        self.tool = Some(Tool::HoleCallout {
            at: Some(Box::new(HolePicked {
                sheet,
                pick: m,
                callout: None,
            })),
            refused: false,
        });
    }

    /// What the engine says of the hole `element` is an edge of: none where no
    /// Hole feature made it.
    pub fn on_hole(
        &mut self,
        element: &ElementName,
        component: Option<&ObjectName>,
        callout: Option<HoleCallout>,
    ) {
        let Some(Tool::HoleCallout { at, refused }) = &mut self.tool else {
            return;
        };
        let Some(on) = at
            .as_mut()
            .filter(|a| a.pick.element == *element && a.pick.component.as_ref() == component)
        else {
            return;
        };
        match callout {
            Some(_) => on.callout = callout,
            None => {
                *at = None;
                *refused = true;
                self.say(words::CALLOUTS_GO_ON_HOLES, false);
            }
        }
    }

    /// The callout Hole Callout would place with its text at `p`; none until
    /// it is known what the hole is. Its leader comes straight out of the hole
    /// toward the text.
    fn hole_note(&self, p: P2) -> Option<(Placement, Note)> {
        let Some(Tool::HoleCallout { at: Some(on), .. }) = &self.tool else {
            return None;
        };
        let callout = on.callout.clone()?;
        let placement = Placement::View(on.pick.view);
        let at = layout::from_sheet(&self.drawing, placement, self.to_local(on.sheet, p));
        let anchor = Anchor {
            at: AnchorAt::Whole,
            hole: Some(callout),
            ..Self::anchor_of(&on.pick)
        };
        Some((
            placement,
            Note {
                at,
                text: cad_drawing::holes::TEXT.into(),
                leaders: vec![Tip::Model {
                    anchor,
                    at,
                    bend: None,
                }],
                ..Default::default()
            },
        ))
    }

    fn click_centre_mark(&mut self, p: P2) {
        let Some((_, m)) = self.model_under(p) else {
            self.say(words::CLICK_A_CIRCLE_OR_AN_ARC, false);
            return;
        };
        if !matches!(
            m.curve,
            Some(Curve2::Circle { .. }) | Some(Curve2::Arc { .. })
        ) {
            self.say(words::CENTRE_MARKS_GO_ON_CIRCLES_AND, false);
            return;
        }
        let mut anchor = Self::anchor_of(&m);
        anchor.at = AnchorAt::Whole;
        let mut made = None;
        self.change(words::CENTRE_MARK.text(), |d| {
            made = Some(d.add_annotation(Placement::View(m.view), AnnKind::CentreMark { anchor }));
        });
        if let Some(a) = made {
            self.queue_refs(a);
        }
    }

    fn click_centreline(&mut self, p: P2, first: Option<ModelPick>) {
        let Some((_, m)) = self.model_under(p) else {
            self.say(words::CLICK_TWO_CIRCLES_OR_TWO_EDGES, false);
            return;
        };
        self.centreline_pick(first, m);
    }

    /// A centreline's pick: the first, or the second, which makes it.
    fn centreline_pick(&mut self, first: Option<ModelPick>, m: ModelPick) {
        let Some(f) = first else {
            self.tool = Some(Tool::Centreline { first: Some(m) });
            return;
        };
        if f.view != m.view {
            self.tool = Some(Tool::Centreline { first: Some(m) });
            return;
        }
        let centre = |x: &ModelPick| {
            let mut a = Self::anchor_of(x);
            if matches!(
                x.curve,
                Some(Curve2::Circle { .. }) | Some(Curve2::Arc { .. })
            ) {
                a.at = AnchorAt::Centre;
            }
            a
        };
        let (a, b) = (centre(&f), centre(&m));
        let mut made = None;
        self.change(words::CENTRELINE.text(), |d| {
            made = Some(d.add_annotation(Placement::View(f.view), AnnKind::Centreline { a, b }));
        });
        if let Some(x) = made {
            self.queue_refs(x);
        }
        self.tool = Some(Tool::Centreline { first: None });
    }

    /// Intersection Point: two straight edges in one view, the point
    /// where they meet carried on (it follows them).
    fn click_intersection(&mut self, p: P2, first: Option<ModelPick>) {
        let straight = |m: &ModelPick| {
            m.kind == PickKind::Edge && matches!(m.curve, Some(Curve2::Line { .. }))
        };
        let Some((_, m)) = self.model_under(p).filter(|(_, m)| straight(m)) else {
            self.say(words::CLICK_A_STRAIGHT_EDGE, false);
            return;
        };
        match first {
            None => self.tool = Some(Tool::Intersection { first: Some(m) }),
            Some(f) if f.view != m.view => {
                self.say(words::THE_SECOND_EDGE_MUST_BE_IN, true);
            }
            Some(f) => {
                self.place_intersection(&f, &m);
            }
        }
    }

    /// The intersection of two picked straight edges; parallel ones never
    /// meet. Leaves the tool and selects the point.
    fn place_intersection(&mut self, f: &ModelPick, m: &ModelPick) -> bool {
        let line = |x: &ModelPick| match x.curve {
            Some(Curve2::Line { start, end }) => Some((start, end)),
            _ => None,
        };
        let (Some((a1, a2)), Some((b1, b2))) = (line(f), line(m)) else {
            return false;
        };
        if geom::line_intersection(a1, a2, b1, b2).is_none() {
            self.say(words::THOSE_EDGES_ARE_PARALLEL_THEY_NEVER, true);
            self.tool = Some(Tool::Intersection { first: None });
            return false;
        }
        let (a, b) = (Self::anchor_of(f), Self::anchor_of(m));
        let mut made = None;
        self.change(words::INTERSECTION_POINT.text(), |d| {
            made = Some(d.add_annotation(Placement::View(f.view), AnnKind::Intersection { a, b }));
        });
        self.tool = None;
        if let Some(x) = made {
            self.queue_refs(x);
            self.selection = vec![Sel::Ann(x)];
        }
        true
    }

    /// Intersection Point: two straight edges already selected in one view
    /// make it at once; otherwise the tool waits for them.
    pub fn start_intersection(&mut self) {
        let projections = self.projections();
        let picks: Vec<ModelPick> = self
            .selection
            .iter()
            .filter_map(|s| match s {
                Sel::Edge(v, c) => {
                    pick::curve_pick(&self.drawing, &self.layout, &projections, *v, *c)
                }
                _ => None,
            })
            .filter(|m| matches!(m.curve, Some(Curve2::Line { .. })))
            .collect();
        if let [f, m] = picks.as_slice()
            && f.view == m.view
            && self.place_intersection(f, m)
        {
            return;
        }
        let first = (picks.len() == 1).then(|| picks[0].clone());
        self.start(Tool::Intersection { first });
    }

    // ------------------------------------------------------------ reattach

    /// Starts re-attaching the first lost reference of an annotation (or
    /// of the first lost one).
    pub fn start_reattach(&mut self) -> bool {
        let ann = self
            .selection
            .iter()
            .find_map(|s| match s {
                Sel::Ann(a) if self.lost_and_hidden().0.contains(a) => Some(*a),
                _ => None,
            })
            .or_else(|| self.lost_and_hidden().0.first().copied());
        let Some(ann) = ann else {
            self.say(words::NOTHING_IS_LOST_EVERY_REFERENCE_HOLDS, false);
            return false;
        };
        let index = self
            .drawing
            .annotation(ann)
            .map(|a| {
                a.anchors()
                    .iter()
                    .position(|x| {
                        self.refs
                            .get(&x.reference)
                            .is_some_and(|r| r.state != RefState::Ok)
                    })
                    .unwrap_or(0)
            })
            .unwrap_or(0);
        self.start(Tool::Reattach {
            ann,
            index,
            choice: 0,
        });
        self.selection = vec![Sel::Ann(ann)];
        true
    }

    /// What Re-attach offers anchor `index` of `ann`, best first: the pieces the engine says a split one became,
    /// else the elements of its view like the one lost, nearest where it
    /// was. Never taken without the user's OK.
    pub fn reattach_options(&self, ann: AnnId, index: usize) -> Vec<ModelPick> {
        let Some(a) = self.drawing.annotation(ann) else {
            return vec![];
        };
        let (Placement::View(v), Some(x)) = (a.placement, a.anchors().get(index).copied()) else {
            return vec![];
        };
        let named = self
            .refs
            .get(&x.reference)
            .map(|r| r.candidates.clone())
            .unwrap_or_default();
        pick::reattach_candidates(
            &self.drawing,
            &self.layout,
            &self.projections(),
            v,
            x,
            &named,
        )
    }

    /// The candidate Re-attach lights now, its place among them and how
    /// many there are.
    pub fn reattach_choice(&self) -> Option<(ModelPick, usize, usize)> {
        let Some(Tool::Reattach { ann, index, choice }) = &self.tool else {
            return None;
        };
        let all = self.reattach_options(*ann, *index);
        let n = all.len();
        let at = choice % n.max(1);
        all.into_iter().nth(at).map(|m| (m, at, n))
    }

    /// Tab in Re-attach: the next candidate lit.
    pub fn next_reattach_candidate(&mut self) {
        let Some(Tool::Reattach { ann, index, .. }) = self.tool.clone() else {
            return;
        };
        let n = self.reattach_options(ann, index).len();
        if n == 0 {
            self.say(words::NOTHING_LIKE_IT_IS_LEFT_IN, false);
            return;
        }
        if let Some(Tool::Reattach { choice, .. }) = &mut self.tool {
            *choice = (*choice + 1) % n;
        }
    }

    /// What anchor `index` of `ann` measured and what became of it, for
    /// Re-attach's panel: "the centre of a Ø20 circle, gone from Showcase".
    pub fn reattach_was(&self, ann: AnnId, index: usize) -> String {
        let d = &self.drawing;
        let Some(a) = d.annotation(ann) else {
            return String::new();
        };
        let Some(x) = a.anchors().get(index).copied() else {
            return String::new();
        };
        let what = x
            .last
            .as_ref()
            .map(|g| pick::describe(g, x.at, d.units()))
            .unwrap_or_else(|| words::WHAT_IT_MEASURED.text().into());
        let model = match a.placement {
            Placement::View(v) => d
                .view(v)
                .and_then(|v| d.model(v.model))
                .map(|m| m.label.clone()),
            Placement::Sheet(_) => None,
        }
        .unwrap_or_else(|| words::THE_MODEL.text().into());
        match self.refs.get(&x.reference) {
            Some(r) if r.state == RefState::Ambiguous && r.candidates.len() > 1 => {
                words::what_split_in_count_by_a(&r.candidates.len(), &model, &what).to_string()
            }
            Some(r) if r.state != RefState::Ok => {
                words::what_gone_from_model(&model, &what).to_string()
            }
            _ => what,
        }
    }

    /// What Re-attach asks for: what a dimension should measure now, what a
    /// note's leader or a mark should point at.
    fn reattach_ask(&self, ann: AnnId) -> cad_words::Msg {
        match self.drawing.annotation(ann).map(|a| &a.kind) {
            Some(AnnKind::Dimension(_)) => words::CLICK_THE_EDGE_OR_POINT_IT,
            _ => words::CLICK_THE_EDGE_OR_POINT_IT_2,
        }
    }

    fn click_reattach(&mut self, p: P2, ann: AnnId, index: usize) {
        let Some((_, m)) = self.model_under(p) else {
            let ask = self.reattach_ask(ann);
            self.say(ask, false);
            return;
        };
        self.reattach_to(m, ann, index);
    }

    /// The anchor re-pointed at `m`, one undo step, its place, style and
    /// text kept; the tool done.
    pub(crate) fn reattach_to(&mut self, m: ModelPick, ann: AnnId, index: usize) {
        // an element id names one element, through a component too: re-attached, it is a new reference
        fn names_one(reference: &str) -> bool {
            reference.starts_with("id:")
                || reference.starts_with(cad_protocol::methods::drawing::THROUGH_COMPONENT)
        }
        let reference = self
            .drawing
            .annotation(ann)
            .and_then(|a| a.anchors().get(index).map(|x| x.reference.clone()))
            .unwrap_or_default();
        let model = self.drawing.view(m.view).map(|v| v.model);
        // the drawing's own sketch geometry holds no engine reference
        let sketch = cad_drawing::sketch_geo::is_sketch(&m.element);
        self.change(words::RE_ATTACH.text(), |d| {
            if let Some(a) = d.annotation_mut(ann)
                && let Some(x) = a.anchors_mut().into_iter().nth(index)
            {
                x.element = m.element.clone();
                x.at = m.at;
                x.last = Some(m.provisional.clone());
                x.component = m.component.clone();
                if sketch || names_one(&x.reference) {
                    x.reference.clear();
                }
            }
        });
        if sketch {
            self.relayout();
            self.tool = None;
            return;
        }
        if let Some(md) = model.and_then(|m| self.models.get(&m)).cloned() {
            // an element id names one element: re-attached, a new
            // reference (cleared above); a held one is re-pointed
            if reference.is_empty() || names_one(&reference) {
                self.queue_refs(ann);
            } else {
                self.unresolved_refs.insert(reference.clone());
                self.requests.push(Request::Rebind {
                    doc: md.doc,
                    configuration: model.and_then(|m| self.configuration_of(m)),
                    reference: reference.clone(),
                    element: m.element.clone(),
                });
                self.refs.insert(
                    reference,
                    RefInfo {
                        state: RefState::Ok,
                        geometry: Some(m.provisional.clone()),
                        candidates: vec![],
                        body: None,
                        hole: None,
                    },
                );
                self.resolve_all();
            }
        }
        self.relayout();
        self.tool = None;
        // the next lost one, if any
        if !self.lost_and_hidden().0.is_empty() {
            self.say(words::RE_ATTACHED_MORE_ARE_LOST, false);
        }
    }

    // -------------------------------------------------- moving and editing

    /// A press on the canvas without a tool: starts dragging what is under
    /// it (a view, an annotation, a detail circle) or a selection box.
    /// A press with no tool. `extend` (Shift or ⌘) leaves the selection to
    /// the click (which toggles) and a drag boxes more in.
    pub fn press(&mut self, p: P2, extend: bool) {
        if !self.read_only {
            return self.press_editing(p, extend);
        }
        if self.tool.is_some() {
            return;
        }
        // read-only: what is under the press selects, nothing moves
        self.press_editing(p, extend);
        if !matches!(self.drag, None | Some(Drag::Box { .. })) {
            self.drag = None;
            self.drag_snapshot = None;
        }
    }

    fn press_editing(&mut self, p: P2, extend: bool) {
        if self.tool.is_some() {
            return;
        }
        // sketch geometry: its sketch's editor selects and drags it
        if self.sketch_press_at(p) {
            return;
        }
        // a handle takes the press first
        if !extend && let Some(grip) = self.grip_under(p) {
            self.drag = Some(Drag::Handle {
                grip,
                from: p,
                now: p,
            });
            self.drag_snapshot = Some(self.drawing.clone());
            return;
        }
        let hit = self.owner_under(p);
        // a view's label drags on its own; its callouts select it
        if !extend && self.view_grip_at(p).is_none() {
            match self.hit_owner(p) {
                Some(Owner::Label(v)) => {
                    self.selection = vec![Sel::View(v)];
                    if !self.drawing.is_locked(Node::View(v)) {
                        let from = self
                            .drawing
                            .view(v)
                            .and_then(|x| x.label_at)
                            .unwrap_or([0.0, 0.0]);
                        self.drag = Some(Drag::Label {
                            view: v,
                            start: p,
                            from,
                        });
                        self.drag_snapshot = Some(self.drawing.clone());
                    }
                    return;
                }
                Some(Owner::Callout(v)) => {
                    self.selection = vec![Sel::View(v)];
                    // a detail's circle moves what it enlarges
                    if let Some(ViewKind::Detail { center, .. }) =
                        self.drawing.view(v).map(|x| x.kind.clone())
                        && self.on_detail_circle(v, p)
                        && !self.drawing.is_locked(Node::View(v))
                    {
                        self.drag = Some(Drag::DetailCircle {
                            view: v,
                            start: p,
                            center,
                        });
                        self.drag_snapshot = Some(self.drawing.clone());
                    }
                    return;
                }
                _ => {}
            }
        }
        if extend {
            self.drag = Some(Drag::Box {
                start: p,
                now: p,
                base: self.selection.clone(),
            });
            self.drag_snapshot = Some(self.drawing.clone());
            return;
        }
        match hit {
            // the grip selects its sheet and drags it anywhere on the
            // canvas; a locked sheet stays
            Some(Sel::Sheet(s)) => {
                self.selection = vec![Sel::Sheet(s)];
                if self.grip_at(p) == Some(s) && !self.drawing.is_locked(Node::Sheet(s)) {
                    self.drag = Some(Drag::Sheet {
                        sheet: s,
                        start: p,
                        from: self.drawing.sheet_origin(s),
                    });
                    self.drag_snapshot = Some(self.drawing.clone());
                }
                return;
            }
            Some(Sel::View(v)) => {
                // a detail's circle on its parent moves the detail's centre
                if let Some(ViewKind::Detail { center, .. }) =
                    self.drawing.view(v).map(|x| x.kind.clone())
                    && self.on_detail_circle(v, p)
                    && !self.drawing.is_locked(Node::View(v))
                {
                    self.drag = Some(Drag::DetailCircle {
                        view: v,
                        start: p,
                        center,
                    });
                    // one undo step, as from the callout above
                    self.drag_snapshot = Some(self.drawing.clone());
                    return;
                }
                if !self.selection.contains(&Sel::View(v)) {
                    self.selection = vec![Sel::View(v)];
                }
                // everything selected goes with it, by one offset
                self.drag = Some(Drag::Move(self.carry(p)));
            }
            Some(Sel::Ann(a)) => {
                if !self.selection.contains(&Sel::Ann(a)) {
                    self.selection = vec![Sel::Ann(a)];
                }
                if self.drawing.is_locked(Node::Ann(a)) {
                    return;
                }
                self.drag = Some(Drag::Move(self.carry(p)));
            }
            // a template's own mark goes where it is dragged
            Some(Sel::Mark(s, m)) => {
                if !self.selection.contains(&Sel::Mark(s, m)) {
                    self.selection = vec![Sel::Mark(s, m)];
                }
                self.drag = Some(Drag::Move(self.carry(p)));
            }
            // a line is selected by the click; pressing it starts nothing
            Some(Sel::Edge(..)) => return,
            _ => {
                self.drag = Some(Drag::Box {
                    start: p,
                    now: p,
                    base: Vec::new(),
                })
            }
        }
        // A drag is one undo step: remember where it started.
        self.drag_snapshot = Some(self.drawing.clone());
    }

    /// The handles showing (canvas mm): on a selected or pointed-at sketch
    /// shape or note, a selected section's cut ends, a selected detail's
    /// size; none while a tool runs.
    pub fn grips(&self) -> Vec<(Grip, P2)> {
        if self.tool.is_some() {
            return Vec::new();
        }
        let d = &self.drawing;
        let mut out = Vec::new();
        let anns = self
            .selection
            .iter()
            .chain(self.hover.iter())
            .filter_map(|s| match s {
                Sel::Ann(a) => Some(*a),
                _ => None,
            });
        let mut seen = Vec::new();
        for ann in anns {
            if seen.contains(&ann) || d.is_locked(Node::Ann(ann)) {
                continue;
            }
            seen.push(ann);
            let Some(a) = d.annotation(ann) else { continue };
            let Some(sheet) = d.annotation_sheet(a) else {
                continue;
            };
            let Some(info) = self.layout.annotations.get(&ann) else {
                continue;
            };
            // a finish standing on its edge has no leader to its first
            let (first, bends) = match &a.kind {
                AnnKind::Note(_) => (0, true),
                AnnKind::Symbol(s) => (
                    s.tips().count().saturating_sub(info.leaders.len()),
                    matches!(s.what, cad_drawing::symbols::What::Tolerance(_)),
                ),
                _ => continue,
            };
            for (k, (tip, bend)) in info.leaders.iter().enumerate() {
                let k = k + first;
                out.push((Grip::LeaderTip { ann, k }, self.to_canvas(sheet, *tip)));
                if bends {
                    out.push((Grip::LeaderBend { ann, k }, self.to_canvas(sheet, *bend)));
                }
            }
        }
        // a selected template mark's corners
        for s in &self.selection {
            let Sel::Mark(sheet, mark) = s else { continue };
            let Some(size) = d.sheet(*sheet).map(|x| x.size()) else {
                continue;
            };
            let Some(kind) = d
                .sheet(*sheet)
                .and_then(|x| x.own.as_ref())
                .and_then(|def| def.mark_on_sheet(size, cad_drawing::format::MarkId(*mark)))
            else {
                continue;
            };
            let Some((min, max)) = mark_box(&kind) else {
                continue;
            };
            for (corner, q) in box_corners(min, max).into_iter().enumerate() {
                out.push((
                    Grip::MarkCorner {
                        sheet: *sheet,
                        mark: *mark,
                        corner: corner as u8,
                    },
                    self.to_canvas(*sheet, q),
                ));
            }
        }
        for s in &self.selection {
            let Sel::View(v) = s else { continue };
            if d.is_locked(Node::View(*v)) {
                continue;
            }
            match d.view(*v).map(|x| &x.kind) {
                Some(ViewKind::Section { parent, a, b, .. }) => {
                    if let Some(info) = self.layout.views.get(parent) {
                        for (end, q) in [*a, *b].into_iter().enumerate() {
                            out.push((
                                Grip::Cut { view: *v, end },
                                self.to_canvas(info.sheet, info.xform.to_sheet(q)),
                            ));
                        }
                    }
                }
                Some(ViewKind::Detail {
                    parent,
                    center,
                    radius,
                }) => {
                    if let Some(info) = self.layout.views.get(parent) {
                        let east = [center[0] + radius, center[1]];
                        out.push((
                            Grip::DetailRadius { view: *v },
                            self.to_canvas(info.sheet, info.xform.to_sheet(east)),
                        ));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The handle under a canvas point, the nearest within 8 px.
    pub fn grip_under(&self, p: P2) -> Option<Grip> {
        let tol = GRIP_HIT_PX / self.camera.px_per_mm.max(1e-6);
        self.grips()
            .into_iter()
            .map(|(g, at)| (g, geom::dist(at, p)))
            .filter(|x| x.1 <= tol)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|x| x.0)
    }

    /// What is drawn under a canvas point: its owner (a label, a callout,
    /// a line, an annotation).
    fn hit_owner(&self, p: P2) -> Option<Owner> {
        let sheet = self.sheet_hit(p)?;
        let local = self.to_local(sheet, p);
        pick::hit(&self.layout, sheet, local, self.tol())
    }

    /// A handle pressed at `from` and dragged to `p`: applied to the
    /// drawing as it was when the drag began, snapping to model points
    /// within reach.
    fn grip_to(&mut self, grip: Grip, from: P2, p: P2) {
        if let Some(b) = &self.drag_snapshot {
            self.drawing = b.clone();
        }
        let d = &self.drawing;
        match grip {
            Grip::LeaderTip { ann, k } | Grip::LeaderBend { ann, k } => {
                let Some(a) = d.annotation(ann) else { return };
                let placement = a.placement;
                let Some(sheet) = d.annotation_sheet(a) else {
                    return;
                };
                let tip = matches!(grip, Grip::LeaderTip { .. });
                // a tip dropped on the model points there (in its view)
                let model = if tip {
                    self.model_under(p)
                        .map(|x| x.1)
                        .filter(|m| placement == Placement::View(m.view))
                } else {
                    None
                };
                let local = match &model {
                    Some(m) => m.point,
                    None => self.to_local(sheet, p),
                };
                let q = layout::from_sheet(d, placement, local);
                let tips = match self.drawing.annotation_mut(ann).map(|x| &mut x.kind) {
                    Some(AnnKind::Note(n)) => n.leaders.iter_mut().nth(k),
                    Some(AnnKind::Symbol(s)) => s.tips_mut().nth(k),
                    _ => None,
                };
                if let Some(t) = tips {
                    let bend = t.bend();
                    *t = if !tip {
                        match t.clone() {
                            Tip::Model { anchor, at, .. } => Tip::Model {
                                anchor,
                                at,
                                bend: Some(q),
                            },
                            Tip::Free { at, .. } => Tip::Free { at, bend: Some(q) },
                        }
                    } else {
                        match &model {
                            Some(m) => Tip::Model {
                                anchor: Self::anchor_of(m),
                                at: q,
                                bend,
                            },
                            None => Tip::Free { at: q, bend },
                        }
                    };
                }
            }
            Grip::DetailRadius { view } => {
                if let Some(ViewKind::Detail { parent, .. }) = d.view(view).map(|x| x.kind.clone())
                    && let Some(info) = self.layout.views.get(&parent).cloned()
                {
                    let q = info.xform.to_view(self.to_local(info.sheet, p));
                    if let Some(ViewKind::Detail { center, radius, .. }) =
                        self.drawing.view_mut(view).map(|x| &mut x.kind)
                    {
                        *radius = geom::dist(*center, q).max(0.5);
                    }
                }
            }
            // a new length shows as it comes; a new cut is made when let
            // go, the line shown where it would be
            Grip::Cut { view, end } => {
                if let Some(to) = self.cut_dragged(d, view, end, from, p)
                    && to.length
                {
                    self.set_cut_line(view, &to);
                }
            }
            Grip::MarkCorner {
                sheet,
                mark,
                corner,
            } => {
                use cad_drawing::format::{MarkId, MarkKind};
                let Some(size) = d.sheet(sheet).map(|x| x.size()) else {
                    return;
                };
                let Some(kind) = d
                    .sheet(sheet)
                    .and_then(|x| x.own.as_ref())
                    .and_then(|def| def.mark_on_sheet(size, MarkId(mark)))
                else {
                    return;
                };
                let Some((min, max)) = mark_box(&kind) else {
                    return;
                };
                let corners = box_corners(min, max);
                let stay = corners[(corner as usize + 2) % 4];
                let mut to = self.template_snap(sheet, self.to_local(sheet, p));
                // a picture keeping its shape: the corner along the box's
                // diagonal, as far as the pointer is
                if let MarkKind::Picture {
                    keep_aspect: true,
                    picture,
                    ..
                } = &kind
                {
                    let [pw, ph] = picture.size();
                    let k = f64::from(ph.max(1)) / f64::from(pw.max(1));
                    let w = (to[0] - stay[0]).abs().max(((to[1] - stay[1]).abs()) / k);
                    to = [
                        stay[0] + w * (to[0] - stay[0]).signum(),
                        stay[1] + w * k * (to[1] - stay[1]).signum(),
                    ];
                }
                let (lo, hi) = (
                    [stay[0].min(to[0]), stay[1].min(to[1])],
                    [stay[0].max(to[0]), stay[1].max(to[1])],
                );
                // too small to click: as it was
                if hi[0] - lo[0] < 1.0 || hi[1] - lo[1] < 1.0 {
                    self.relayout();
                    return;
                }
                let mut kind = kind;
                match &mut kind {
                    MarkKind::Field(f) => {
                        f.min = lo;
                        f.max = hi;
                    }
                    MarkKind::Picture { min, max, .. } | MarkKind::Symbol { min, max } => {
                        *min = lo;
                        *max = hi;
                    }
                    _ => {}
                }
                if let Some(def) = self.drawing.sheet_mut(sheet).and_then(|x| x.own.as_mut()) {
                    let _ = def.set_mark_on_sheet(size, MarkId(mark), kind);
                }
            }
        }
        self.relayout();
    }

    /// What a section's cut line comes to with an end's handle pressed at
    /// `from` and dragged to `p`, from the drawing as the drag began. The
    /// line keeps its angle: dragged along it, the end slides and the other
    /// stays, so only its length changes; dragged across
    /// it, or off it onto a point of the model, the whole line moves
    /// across, through that point. With Alt
    /// or Cmd the end goes where it is dragged.
    fn cut_dragged(
        &self,
        began: &Drawing,
        view: ViewId,
        end: usize,
        from: P2,
        p: P2,
    ) -> Option<CutDrag> {
        let ViewKind::Section { parent, a, b, .. } = began.view(view)?.kind else {
            return None;
        };
        let info = self.layout.views.get(&parent)?;
        let (at, other) = if end == 0 { (a, b) } else { (b, a) };
        let with_end = |q: P2, length: bool| CutDrag {
            parent,
            a: if end == 0 { q } else { other },
            b: if end == 0 { other } else { q },
            length,
        };
        if self.alt || self.cmd {
            return Some(with_end(self.cut_point(parent, p, Some(other))?, false));
        }
        let out = geom::sub(at, other);
        let u = geom::norm(out);
        let n = geom::perp(u);
        // by how far it was dragged, not where to: a press beside the handle
        // is no move across
        let here = info.xform.to_view(self.to_local(info.sheet, p));
        let by = geom::sub(here, info.xform.to_view(self.to_local(info.sheet, from)));
        let (along, across) = (geom::dot(by, u), geom::dot(by, n));
        let point = self.cut_snap(parent, p);
        // a drag along the line passes points beside it: one is meant when
        // the pointer is nearer it than the line
        let onto = point.is_some_and(|q| geom::dist(q, here) < across.abs());
        if !onto && along.abs() >= across.abs() {
            let len = geom::len(out);
            let least = (CUT_LEAST_MM / info.xform.scale.max(1e-9)).min(len);
            let q = geom::add(at, geom::mul(u, along.max(least - len)));
            return Some(with_end(q, true));
        }
        let across = match point {
            Some(q) => geom::dot(geom::sub(q, at), n),
            None => across,
        };
        let off = geom::mul(n, across);
        Some(CutDrag {
            parent,
            a: geom::add(a, off),
            b: geom::add(b, off),
            length: false,
        })
    }

    /// A section's cut line run between `a` and `b`.
    fn set_cut_line(&mut self, view: ViewId, to: &CutDrag) {
        if let Some(ViewKind::Section { a, b, .. }) =
            self.drawing.view_mut(view).map(|x| &mut x.kind)
        {
            *a = to.a;
            *b = to.b;
        }
    }

    fn on_detail_circle(&self, detail: ViewId, p: P2) -> bool {
        let Some(v) = self.drawing.view(detail) else {
            return false;
        };
        let ViewKind::Detail {
            parent,
            center,
            radius,
        } = v.kind
        else {
            return false;
        };
        let Some(info) = self.layout.views.get(&parent) else {
            return false;
        };
        let c = self.to_canvas(info.sheet, info.xform.to_sheet(center));
        (geom::dist(c, p) - radius * info.xform.scale).abs() <= self.tol()
    }

    fn drag_to(&mut self, drag: Drag, p: P2) {
        match drag {
            Drag::Move(c) => self.carry_to(&c, p),
            Drag::Handle { grip, from, .. } => {
                self.drag = Some(Drag::Handle { grip, from, now: p });
                self.grip_to(grip, from, p);
            }
            Drag::Label { view, start, from } => {
                let at = geom::add(from, geom::sub(p, start));
                if let Some(v) = self.drawing.view_mut(view) {
                    v.label_at = Some(at);
                }
                self.relayout();
            }
            Drag::Sheet { sheet, start, from } => {
                // the others pinned where they show, so none moves with it
                if self.drawing.sheets.iter().any(|s| s.at.is_none()) {
                    self.drawing.place_sheets();
                }
                let mut at = geom::add(from, geom::sub(p, start));
                self.guides.clear();
                if !self.alt && self.snap_views {
                    let tol = ALIGN_PX / self.camera.px_per_mm.max(1e-6);
                    let (snapped, guides) = snap::snap_sheet(&self.drawing, sheet, at, tol);
                    at = snapped;
                    // the canvas draws guides from the current sheet's
                    // corner, which is this one's
                    self.guides = guides
                        .into_iter()
                        .map(|g| Guide {
                            a: geom::sub(g.a, at),
                            b: geom::sub(g.b, at),
                        })
                        .collect();
                }
                if let Some(s) = self.drawing.sheet_mut(sheet) {
                    s.at = Some(at);
                }
                // only where it sits changed: what is on it is laid out
                // in its own millimetres, so the layout stands
                self.version += 1;
            }
            Drag::DetailCircle {
                view,
                start,
                center,
            } => {
                let Some(ViewKind::Detail { parent, .. }) =
                    self.drawing.view(view).map(|x| x.kind.clone())
                else {
                    return;
                };
                let Some(info) = self.layout.views.get(&parent) else {
                    return;
                };
                let s = info.xform.scale;
                let delta = geom::sub(p, start);
                let c = [center[0] + delta[0] / s, center[1] - delta[1] / s];
                if let Some(v) = self.drawing.view_mut(view)
                    && let ViewKind::Detail { center, .. } = &mut v.kind
                {
                    *center = c;
                }
                self.relayout();
            }
            // the box selects as it grows, across sheets
            Drag::Box { start, base, .. } => {
                self.selection = base.clone();
                self.box_select(start, p, true);
                self.drag = Some(Drag::Box {
                    start,
                    now: p,
                    base,
                });
            }
        }
    }

    /// A dimension dragged to have its text at `to` (sheet), on its centre or
    /// off it: one that was kept on it goes on from where it was shown, not
    /// from where it was put before the model changed.
    fn centre_text(&mut self, a: AnnId, on: bool, centre: &layout::TextCentre, to: P2) {
        let x = match self.drawing.annotation(a).map(|x| x.placement) {
            Some(Placement::View(v)) => self.layout.views.get(&v).map(|i| i.xform),
            _ => None,
        };
        if let Some(x) = x
            && let Some(AnnKind::Dimension(dim)) =
                self.drawing.annotation_mut(a).map(|x| &mut x.kind)
        {
            if dim.centred && !on {
                dim.text_at = x.to_view(centre.slid(x.to_sheet(dim.text_at), to));
            }
            dim.centred = on;
        }
    }

    /// Moves an annotation by a canvas delta.
    pub(crate) fn move_annotation(&mut self, ann: AnnId, delta: P2) {
        let d = &self.drawing;
        let Some(a) = d.annotation(ann) else { return };
        let view = match a.placement {
            Placement::View(v) => d.view(v),
            Placement::Sheet(_) => None,
        };
        // on the sheet's axes, in a view that is turned too
        let dv = view.map_or(delta, |v| {
            let x = layout::view_xform(d, v);
            geom::sub(x.to_view(delta), x.to_view([0.0, 0.0]))
        });
        let shown = view.and_then(|v| self.layout.views.get(&v.id)).cloned();
        let laid = self.layout.annotations.get(&ann).cloned();
        let shift = |p: &mut P2| *p = geom::add(*p, dv);
        let Some(a) = self.drawing.annotation_mut(ann) else {
            return;
        };
        match &mut a.kind {
            AnnKind::Dimension(dim) => match shown {
                Some(v) => {
                    // from where its line shows, which is not where it was
                    // put once the model has changed
                    let mut t = v.xform.to_sheet(dim.text_at);
                    if let Some(b) = dim.beyond {
                        let way = laid.as_ref().and_then(|i| i.way()).unwrap_or(b.way());
                        t = b.place(way, t, &v.bounds);
                    }
                    t = geom::add(t, delta);
                    dim.text_at = v.xform.to_view(t);
                    dim.beyond = match (&laid, dim.beyond) {
                        (Some(i), _) => i.beyond(t, &v),
                        // a copy, not laid out yet
                        (None, Some(b)) => Beyond::of(b.way(), t, &v.bounds),
                        (None, None) => None,
                    };
                }
                None => shift(&mut dim.text_at),
            },
            AnnKind::Note(n) => shift(&mut n.at),
            AnnKind::Bom(b) => shift(&mut b.at),
            AnnKind::BendTable(t) => shift(&mut t.at),
            AnnKind::RevisionTable(t) => shift(&mut t.at),
            AnnKind::RevisionCloud(c) => c.outline.iter_mut().for_each(shift),
            AnnKind::RevisionMark(m) => shift(&mut m.at),
            // what it points at stays; on a size, it is so far from it
            AnnKind::Symbol(s) if s.by_offset() => s.at = geom::add(s.at, delta),
            AnnKind::Symbol(s) => shift(&mut s.at),
            // the circle moves, from where it shows; the leader stays on
            // its component
            AnnKind::Balloon(b) => match shown {
                Some(v) => {
                    let at = geom::add(v.balloon_at(b), delta);
                    b.at = v.xform.to_view(at);
                    b.beyond = v.beyond(at);
                }
                None => shift(&mut b.at),
            },
            AnnKind::CentreMark { .. }
            | AnnKind::Centreline { .. }
            | AnnKind::Intersection { .. } => {}
        }
    }

    /// What the selection carries when a move starts at `p`: unlocked
    /// views (not ones another carried view already takes along) and
    /// unlocked annotations outside them.
    fn carry(&self, p: P2) -> Carry {
        let d = &self.drawing;
        let picked: Vec<ViewId> = self
            .selection
            .iter()
            .filter_map(|s| match s {
                Sel::View(v) if !d.is_locked(Node::View(*v)) => Some(*v),
                _ => None,
            })
            .collect();
        // parents first: a view moved with another in line with it takes
        // only its line's share, then the rest
        // of the move itself, so every picked view moves the whole way
        let depth = |v: ViewId| {
            std::iter::successors(Some(v), |v| d.view(*v).and_then(|x| x.kind.parent())).count()
        };
        let mut views: Vec<(ViewId, P2)> = picked
            .iter()
            .copied()
            .filter_map(|v| d.view(v).map(|x| (v, x.at)))
            .collect();
        views.sort_by_key(|(v, _)| depth(*v));
        // one in a picked view goes with it; one in a view that moves only
        // part of the way (in line with a picked one) takes the rest
        // itself (`carry_to`)
        let inside = |a: &cad_drawing::model::Annotation| match a.placement {
            Placement::View(v) => picked.contains(&v),
            Placement::Sheet(_) => false,
        };
        let anns: Vec<AnnId> = self
            .selection
            .iter()
            .filter_map(|s| match s {
                Sel::Ann(a) => d.annotation(*a),
                _ => None,
            })
            .filter(|a| !d.is_locked(Node::Ann(a.id)) && !inside(a))
            .map(|a| a.id)
            .collect();
        let texts = anns
            .iter()
            .filter_map(|a| {
                let info = self.layout.annotations.get(a)?;
                info.centre?;
                Some((*a, info.text_box?.center()))
            })
            .collect();
        let marks = self
            .selection
            .iter()
            .filter_map(|s| match s {
                Sel::Mark(s, m) => Some((*s, *m)),
                _ => None,
            })
            .collect();
        Carry {
            start: p,
            views,
            anns,
            texts,
            marks,
        }
    }

    /// Puts what a move carries where the pointer says: from the drawing
    /// as the move began, by one offset; a lone view snaps into line with
    /// others (Alt: not), and the offset follows its snap.
    fn carry_to(&mut self, c: &Carry, p: P2) {
        // the moving view's box as the layout has it, before the drawing
        // goes back to where the drag began (the layout stays as it was)
        let rel = match c.views.as_slice() {
            [(v, _)] => self
                .drawing
                .view(*v)
                .and_then(|x| snap::extent(&self.layout, *v, x.at)),
            _ => None,
        };
        // a lone table's box the same way
        let table = match c.anns.as_slice() {
            [a] if c.views.is_empty() && c.marks.is_empty() => {
                self.table_extent(*a).map(|rel| (*a, rel))
            }
            _ => None,
        };
        if let Some(b) = &self.drag_snapshot {
            self.drawing = b.clone();
        }
        let mut delta = geom::sub(p, c.start);
        self.guides.clear();
        if let [(v, at)] = c.views.as_slice()
            && !self.alt
            && self.snap_views
        {
            let tol = ALIGN_PX / self.camera.px_per_mm.max(1e-6);
            let (snapped, guides) = snap::snap_view_sized(
                &self.drawing,
                &self.layout,
                *v,
                geom::add(*at, delta),
                rel,
                tol,
            );
            self.guides = guides;
            delta = geom::sub(snapped, *at);
        }
        // a table's edges snap to the border's, the title block's and other
        // tables' (Alt: not)
        if let Some((a, rel)) = table
            && !self.alt
            && self.snap_views
        {
            let tol = ALIGN_PX / self.camera.px_per_mm.max(1e-6);
            let (by, guides) = self.table_snap(a, rel, delta, tol);
            delta = geom::add(delta, by);
            self.guides = guides;
        }
        // a lone dimension's text snaps midway between its extension
        // lines, or onto its angle's bisector (Alt: not)
        let mut lone = None;
        if c.views.is_empty()
            && let [(a, t0)] = c.texts.as_slice()
            && c.anns.len() == 1
            && let Some(centre) = self.layout.annotations.get(a).and_then(|i| i.centre)
        {
            let tol = ALIGN_PX / self.camera.px_per_mm.max(1e-6);
            let snapped = centre
                .snap(geom::add(*t0, delta), tol)
                .filter(|_| !self.alt);
            lone = Some((*a, *t0, centre, snapped.is_some()));
            if let Some((at, guide)) = snapped {
                delta = geom::sub(at, *t0);
                self.guides.push(Guide {
                    a: guide[0],
                    b: guide[1],
                });
            }
        }
        // where each carried annotation's view is before the views move
        let in_view = |d: &cad_drawing::model::Drawing, a: AnnId| {
            let v = match d.annotation(a)?.placement {
                Placement::View(v) => v,
                Placement::Sheet(_) => return None,
            };
            Some((v, d.view(v)?.at))
        };
        let anns: Vec<(AnnId, Option<(ViewId, P2)>)> = c
            .anns
            .iter()
            .map(|a| (*a, in_view(&self.drawing, *a)))
            .collect();
        for (v, at) in &c.views {
            self.drawing.move_view(*v, geom::add(*at, delta));
        }
        for (a, view) in anns {
            // the share its view did not take
            let took = view
                .and_then(|(v, at)| Some(geom::sub(self.drawing.view(v)?.at, at)))
                .unwrap_or([0.0, 0.0]);
            self.move_annotation(a, geom::sub(delta, took));
        }
        if let Some((a, t0, centre, on)) = lone {
            self.centre_text(a, on, &centre, geom::add(t0, delta));
        }
        // a lone template mark: the corner of its box nearest a corner of
        // the sheet's lines lands on it, as the tools' clicks do (Alt: not)
        if let [(s, m)] = c.marks.as_slice()
            && c.views.is_empty()
            && c.anns.is_empty()
            && !self.alt
            && let Some(size) = self.drawing.sheet(*s).map(|x| x.size())
            && let Some(kind) = self
                .drawing
                .sheet(*s)
                .and_then(|x| x.own.as_ref())
                .and_then(|def| def.mark_on_sheet(size, cad_drawing::format::MarkId(*m)))
            && let Some((min, max)) = mark_box(&kind)
        {
            let best = box_corners(min, max)
                .into_iter()
                .map(|q| {
                    let moved = geom::add(q, delta);
                    geom::sub(self.template_snap(*s, moved), moved)
                })
                .filter(|by| geom::len(*by) > 0.0)
                .min_by(|a, b| geom::len(*a).total_cmp(&geom::len(*b)));
            if let Some(by) = best {
                delta = geom::add(delta, by);
            }
        }
        for (s, m) in &c.marks {
            let Some(sheet) = self.drawing.sheet_mut(*s) else {
                continue;
            };
            let size = sheet.size();
            if let Some(def) = sheet.own.as_mut() {
                def.move_marks(size, &[cad_drawing::format::MarkId(*m)], delta);
            }
        }
        self.relayout();
    }

    /// A press is held that its release must end: the drawing's drag or a
    /// sketch's (the canvas released only the drawing's,
    /// so a dragged sketch line followed the pointer after the button was
    /// up).
    pub fn holding(&self) -> bool {
        self.drag.is_some() || self.sketch_press.is_some()
    }

    /// The press ended: a drag becomes one undo step, a box selects.
    pub fn release(&mut self, p: P2, moved: bool, _extend: bool) {
        if self.sketch_release() {
            return;
        }
        let drag = self.drag.take();
        self.guides.clear();
        let before = self.drag_snapshot.take();
        match drag {
            Some(Drag::Box { start, base, .. }) if moved => {
                self.selection = base;
                self.box_select(start, p, true);
            }
            Some(Drag::Handle { grip, from, now }) if moved => {
                // a section is cut again where its line was let go, unless
                // only the line's length changed
                let mut length = false;
                if let Grip::Cut { view, end } = grip
                    && let began = before.as_ref().unwrap_or(&self.drawing)
                    && let Some(to) = self.cut_dragged(began, view, end, from, now)
                {
                    length = to.length;
                    self.set_cut_line(view, &to);
                }
                let label = match grip {
                    Grip::Cut { .. } if length => words::CUT_LINE_LENGTH.text(),
                    Grip::Cut { .. } => words::CUT_AGAIN.text(),
                    Grip::DetailRadius { .. } => words::DETAIL_SIZE.text(),
                    Grip::LeaderTip { .. } => words::MOVE_LEADER_TIP.text(),
                    Grip::LeaderBend { .. } => words::MOVE_LEADER_BEND.text(),
                    Grip::MarkCorner { .. } => words::RESIZE.text(),
                };
                if let Some(b) = before
                    && b != self.drawing
                {
                    self.push_undo(label, b);
                }
                // a tip put on new geometry wants its reference
                if let Grip::LeaderTip { ann, .. } = grip {
                    self.queue_refs(ann);
                }
                self.pump();
            }
            Some(Drag::Label { .. }) if moved => {
                if let Some(b) = before
                    && b != self.drawing
                {
                    self.push_undo(words::MOVE_LABEL.text(), b);
                }
            }
            Some(Drag::Sheet { .. }) => {
                match before {
                    Some(b) if moved && b != self.drawing => {
                        self.push_undo(words::MOVE_SHEET.text(), b)
                    }
                    // a press on the grip without a move pins nothing
                    Some(b) if !moved => self.drawing = b,
                    _ => {}
                }
                self.version += 1;
            }
            Some(Drag::Move(..)) | Some(Drag::DetailCircle { .. }) if moved => {
                if let Some(Drag::Move(c)) = &drag {
                    self.views_change_sheet(c.views.iter().map(|f| f.0).collect(), before.as_ref());
                    self.settle_boms(&c.anns);
                }
                if let Some(b) = before
                    && b != self.drawing
                {
                    let label = match &drag {
                        Some(Drag::DetailCircle { .. }) => words::MOVE_DETAIL.text(),
                        Some(Drag::Move(c)) => c.label(),
                        _ => words::MOVE.text(),
                    };
                    self.push_undo(label, b);
                }
                self.pump();
            }
            _ => {}
        }
        self.relayout();
    }

    /// Views dropped over another sheet go to it, with what hangs off
    /// them; they keep their place on the canvas.
    fn views_change_sheet(&mut self, moved: Vec<ViewId>, before: Option<&Drawing>) {
        let mut todo: Vec<(ViewId, SheetId)> = Vec::new();
        for v in moved {
            let (Some(view), Some(info)) = (self.drawing.view(v), self.layout.views.get(&v)) else {
                continue;
            };
            let c = self.to_canvas(view.sheet, info.bounds.center());
            if let Some(to) = self.drawing.sheet_at(c)
                && to != view.sheet
            {
                todo.push((v, to));
            }
        }
        for (v, to) in todo {
            let mut group = vec![v];
            let mut i = 0;
            while i < group.len() {
                let kids = self.drawing.children_of(group[i]);
                group.extend(kids);
                i += 1;
            }
            // what it takes over keeps where it was from it as the move
            // began: on its sheet an aligned view followed only partway, and would land off the new one
            if let Some(b) = before
                && let (Some(now), Some(was)) = (self.drawing.view(v), b.view(v))
            {
                let (now, was, sheet) = (now.at, was.at, was.sheet);
                for id in &group[1..] {
                    let Some(start) = b.view(*id).filter(|x| x.sheet == sheet).map(|x| x.at) else {
                        continue;
                    };
                    if let Some(x) = self.drawing.view_mut(*id) {
                        x.at = geom::add(now, geom::sub(start, was));
                    }
                }
            }
            let o_to = self.drawing.sheet_origin(to);
            for id in group {
                let Some(from) = self.drawing.view(id).map(|x| x.sheet) else {
                    continue;
                };
                let o_from = self.drawing.sheet_origin(from);
                if let Some(x) = self.drawing.view_mut(id) {
                    x.at = geom::sub(geom::add(x.at, o_from), o_to);
                    x.sheet = to;
                }
            }
        }
    }

    fn cancel_drag(&mut self) {
        if let Some(b) = self.drag_snapshot.take() {
            self.drawing = b;
        }
        self.drag = None;
        self.guides.clear();
        self.relayout();
    }

    /// Selects what a box takes, on any sheet it crosses: left to right
    /// what lies wholly inside (a window), right to left what it touches
    /// (crossing).
    fn box_select(&mut self, a: P2, b: P2, extend: bool) {
        let r = Bounds::new(a, b);
        let window = b[0] >= a[0];
        let take = |x: &Bounds| {
            if window {
                r.contains(x.min) && r.contains(x.max)
            } else {
                r.intersects(x)
            }
        };
        let on_canvas = |sheet: SheetId, x: &Bounds| {
            let o = self.drawing.sheet_origin(sheet);
            Bounds::new(geom::add(x.min, o), geom::add(x.max, o))
        };
        let mut found: Vec<Sel> = Vec::new();
        for (id, v) in &self.layout.views {
            if !v.bounds.is_empty() && take(&on_canvas(v.sheet, &v.bounds)) {
                found.push(Sel::View(*id));
            }
        }
        for (id, i) in &self.layout.annotations {
            if !i.bounds.is_empty() && take(&on_canvas(i.sheet, &i.bounds)) {
                found.push(Sel::Ann(*id));
            }
        }
        if !extend {
            self.selection.clear();
        }
        for f in found {
            if !self.selection.contains(&f) {
                self.selection.push(f);
            }
        }
    }

    /// G: everything selected follows the pointer, by one offset, until a click
    /// (or a right-click: done) puts it down, views going to the sheet they land
    /// on; Esc puts it all back and leaves no undo step.
    pub fn grab(&mut self) -> bool {
        // a line or a point selected moves its view, as its panel is the
        // view's
        let as_view = |s: Sel| match s {
            Sel::View(v) | Sel::Edge(v, _) | Sel::Vertex(v, _) | Sel::Ghost(v, _) => {
                Some(Sel::View(v))
            }
            Sel::Ann(a) => Some(Sel::Ann(a)),
            _ => None,
        };
        let mut moving: Vec<Sel> = Vec::new();
        for s in self.selection.iter().copied().filter_map(as_view) {
            if !moving.contains(&s) {
                moving.push(s);
            }
        }
        // nothing to move selected: what the pointer is on, a view's line
        // or the view whose box it is in (G needed a
        // selection though it takes what is under the pointer)
        if moving.is_empty() {
            moving.extend(
                self.hover
                    .and_then(as_view)
                    .or_else(|| self.hover_view.map(Sel::View)),
            );
        }
        if moving.is_empty() {
            return false;
        }
        self.selection = moving;
        // the pointer off the drawing (Move in the outliner's menu, or G
        // over it): the pointer takes it by its middle once it is over a
        // sheet
        let c = self.cursor.or_else(|| {
            let bounds = self
                .selection
                .iter()
                .filter_map(|s| match s {
                    Sel::View(v) => self.node_bounds(Node::View(*v)),
                    Sel::Ann(a) => self.node_bounds(Node::Ann(*a)),
                    _ => None,
                })
                .fold(Bounds::EMPTY, |b, x| b.union(&x));
            (!bounds.is_empty()).then(|| bounds.center())
        });
        let Some(c) = c else {
            return false;
        };
        let carry = self.carry(c);
        if carry.views.is_empty() && carry.anns.is_empty() {
            self.say(words::WHAT_IS_SELECTED_IS_LOCKED_UNLOCK, true);
            return true;
        }
        self.drag_snapshot = Some(self.drawing.clone());
        self.tool = Some(Tool::Grab(carry));
        true
    }

    fn finish_grab(&mut self, c: &Carry) {
        self.tool = None;
        self.guides.clear();
        let before = self.drag_snapshot.clone();
        self.views_change_sheet(c.views.iter().map(|v| v.0).collect(), before.as_ref());
        self.settle_boms(&c.anns);
        if let Some(b) = self.drag_snapshot.take()
            && b != self.drawing
        {
            self.push_undo(c.label(), b);
        }
        self.relayout();
        self.pump();
    }

    fn cancel_grab(&mut self) {
        self.tool = None;
        self.guides.clear();
        if let Some(b) = self.drag_snapshot.take() {
            self.drawing = b;
        }
        self.relayout();
    }

    /// The arrows: what is selected moves `by` paper
    /// millimetres (y down), views with what is in them as a drag moves
    /// them, without snapping; the arrows held down are one undo step.
    /// Nothing while a tool, a drag or typing is at work, or what is
    /// selected cannot move (locked, a sheet, a title block cell).
    pub fn nudge(&mut self, by: P2) -> bool {
        if self.read_only
            || self.tool.is_some()
            || self.drag.is_some()
            || self.editing.is_some()
            || self.sketching()
        {
            return false;
        }
        // a line or a point selected nudges its view, as G moves it
        let picked = self.selection.clone();
        let mut moving: Vec<Sel> = Vec::new();
        for s in picked.iter().map(|s| match *s {
            Sel::Edge(v, _) | Sel::Vertex(v, _) | Sel::Ghost(v, _) => Sel::View(v),
            s => s,
        }) {
            if !moving.contains(&s) {
                moving.push(s);
            }
        }
        self.selection = moving;
        let c = self.carry([0.0, 0.0]);
        self.selection = picked;
        if c.views.is_empty() && c.anns.is_empty() {
            return false;
        }
        let before = self.drawing.clone();
        self.drag_snapshot = Some(before.clone());
        // Alt's: no view snaps into line, no text to its centre
        let alt = std::mem::replace(&mut self.alt, true);
        self.carry_to(&c, by);
        self.settle_boms(&c.anns);
        self.alt = alt;
        self.drag_snapshot = None;
        self.guides.clear();
        if self.drawing == before {
            return true;
        }
        let joins = self.nudged.as_ref() == Some(&self.selection)
            && self.undo_label() == Some(NUDGE.text())
            && self.redo.is_empty()
            && self.saved_at != Some(self.undo.len());
        if joins {
            self.modified = true;
        } else {
            self.push_undo(NUDGE.text(), before);
        }
        self.nudged = Some(self.selection.clone());
        self.pump();
        true
    }

    // ------------------------------------------------- copy and paste

    /// ⌘C: the selection and everything under it.
    pub fn copy(&mut self) -> bool {
        let d = &self.drawing;
        let seeds: Vec<Node> = self
            .selection
            .iter()
            .filter_map(|s| match s {
                Sel::Sheet(x) => Some(Node::Sheet(*x)),
                Sel::View(x) => Some(Node::View(*x)),
                Sel::Ann(x) => Some(Node::Ann(*x)),
                _ => None,
            })
            .collect();
        if seeds.is_empty() {
            return false;
        }
        // a sheet brings everything on it, its projected views too, which the
        // tree lists under their parents; a view its annotations, not the views
        // projected from it
        let mut all = seeds.clone();
        all.extend(
            d.views
                .iter()
                .filter(|v| seeds.contains(&Node::Sheet(v.sheet)))
                .map(|v| Node::View(v.id))
                .filter(|v| !seeds.contains(v)),
        );
        let mut i = 0;
        while i < all.len() {
            let from_view = matches!(all[i], Node::View(_));
            for k in d.children_in_tree(Some(all[i])) {
                let take = !from_view || matches!(k, Node::Ann(_));
                if take && !all.contains(&k) {
                    all.push(k);
                }
            }
            i += 1;
        }
        let mut b = Bounds::EMPTY;
        for n in &seeds {
            if let Some(x) = self.node_bounds(*n) {
                b = b.union(&x);
            }
        }
        let origins = d
            .sheets
            .iter()
            .map(|s| (s.id, d.sheet_origin(s.id)))
            .collect();
        self.clip = Some(Clip {
            // in drawing order, so parents come before what hangs off them
            sheets: d
                .sheets
                .iter()
                .filter(|s| all.contains(&Node::Sheet(s.id)))
                .cloned()
                .collect(),
            views: d
                .views
                .iter()
                .filter(|v| all.contains(&Node::View(v.id)))
                .cloned()
                .collect(),
            anns: d
                .annotations
                .iter()
                .filter(|a| all.contains(&Node::Ann(a.id)))
                .cloned()
                .collect(),
            origins,
            centre: if b.is_empty() {
                self.camera.center
            } else {
                b.center()
            },
        });
        true
    }

    /// ⌘V: the copy, centred on `at` (where the pointer is) on the sheet
    /// there. Copied sheets come as new sheets after the last. Views stay
    /// views of the model (projected ones from their copied parent, else
    /// from the same one, no longer in line); names and letters are fresh;
    /// references are made anew. One undo step; the copy selected.
    pub fn paste(&mut self, at: P2) -> bool {
        let Some(clip) = self.clip.clone() else {
            return false;
        };
        let before = self.drawing.clone();
        let delta = geom::sub(at, clip.centre);
        let target = self
            .drawing
            .sheet_at(at)
            .or_else(|| self.current_sheet())
            .or_else(|| self.drawing.sheets.first().map(|s| s.id));
        let Some(target) = target else {
            return false;
        };
        // a template has one sheet for each paper and place: a sheet copied
        // there is a New Sheet started from it, its paper and place picked
        if self.is_template_doc() && !clip.sheets.is_empty() {
            let src = clip.sheets[0].id;
            let from = if self.drawing.sheet(src).is_some() {
                cad_drawing::template::SheetFrom::Sheet(src)
            } else {
                cad_drawing::template::SheetFrom::Border
            };
            let fit = self.drawing.free_fit(Some(src));
            self.new_sheet = Some(crate::template_docs::NewSheetChoice {
                paper: fit.paper,
                orientation: fit.orientation,
                role: fit.role,
                from,
            });
            self.say(words::A_TEMPLATE_HAS_ONE_SHEET_FOR, false);
            return true;
        }
        let mut sheets: BTreeMap<SheetId, SheetId> = BTreeMap::new();
        for s in &clip.sheets {
            let n = self
                .drawing
                .add_sheet(s.paper, s.orientation, s.template.clone());
            if let Some(x) = self.drawing.sheet_mut(n) {
                x.custom = s.custom;
                x.scale = s.scale;
                x.fields = s.fields.clone();
                x.sketch = s.sketch.clone();
            }
            sheets.insert(s.id, n);
        }
        let mut views: BTreeMap<ViewId, ViewId> = BTreeMap::new();
        for v in &clip.views {
            // into a copied sheet as it was; else onto the sheet under the
            // pointer, moved with the rest
            let (sheet, at_) = match sheets.get(&v.sheet) {
                Some(n) => (*n, v.at),
                None => {
                    let o = clip.origins.get(&v.sheet).copied().unwrap_or([0.0, 0.0]);
                    let canvas = geom::add(geom::add(v.at, o), delta);
                    (target, geom::sub(canvas, self.drawing.sheet_origin(target)))
                }
            };
            let parent_copied = v.kind.parent().is_some_and(|p| views.contains_key(&p));
            let mut kind = v.kind.clone();
            match &mut kind {
                ViewKind::Projected { parent, .. }
                | ViewKind::Section { parent, .. }
                | ViewKind::Detail { parent, .. } => {
                    if let Some(n) = views.get(parent) {
                        *parent = *n;
                    }
                }
                ViewKind::Model { .. } | ViewKind::Flat { .. } => {}
            }
            let n = self.drawing.add_view(sheet, v.model, kind, at_);
            if let Some(x) = self.drawing.view_mut(n) {
                // all it is but what a view has of its own, so a field added
                // to a view is copied with it
                *x = cad_drawing::model::View {
                    id: x.id,
                    sheet: x.sheet,
                    name: std::mem::take(&mut x.name),
                    letter: std::mem::take(&mut x.letter),
                    kind: x.kind.clone(),
                    at: x.at,
                    // in line with a copied parent; free of one left behind
                    aligned: v.aligned && (parent_copied || v.kind.parent().is_none()),
                    // on a copied sheet as it was; else there to see and move
                    hidden: v.hidden && sheets.contains_key(&v.sheet),
                    locked: v.locked && sheets.contains_key(&v.sheet),
                    ..v.clone()
                };
            }
            views.insert(v.id, n);
        }
        let mut made = Vec::new();
        let mut copies: BTreeMap<AnnId, AnnId> = BTreeMap::new();
        for a in &clip.anns {
            let mut kind = a.kind.clone();
            // new references, made by the engine for the copy
            match &mut kind {
                AnnKind::Dimension(x) => x.anchors.iter_mut().for_each(|y| y.reference.clear()),
                AnnKind::Note(n) => n.leaders.iter_mut().for_each(|t| {
                    if let Tip::Model { anchor, .. } = t {
                        anchor.reference.clear()
                    }
                }),
                AnnKind::Symbol(s) => s.tips_mut().for_each(|t| {
                    if let Tip::Model { anchor, .. } = t {
                        anchor.reference.clear()
                    }
                }),
                AnnKind::CentreMark { anchor } => anchor.reference.clear(),
                AnnKind::Centreline { a, b } | AnnKind::Intersection { a, b } => {
                    a.reference.clear();
                    b.reference.clear();
                }
                AnnKind::Bom(_)
                | AnnKind::Balloon(_)
                | AnnKind::RevisionTable(_)
                | AnnKind::RevisionCloud(_)
                | AnnKind::RevisionMark(_) => {}
                // the copy of its view, when that was copied too
                AnnKind::BendTable(t) => {
                    if let Some(n) = views.get(&t.view) {
                        t.view = *n;
                    }
                }
            }
            let (placement, shift) = match a.placement {
                Placement::View(v) => match views.get(&v) {
                    Some(n) => (Placement::View(*n), None),
                    None => (Placement::View(v), Some(delta)),
                },
                Placement::Sheet(s) => match sheets.get(&s) {
                    Some(n) => (Placement::Sheet(*n), None),
                    None => {
                        let o = clip.origins.get(&s).copied().unwrap_or([0.0, 0.0]);
                        let off = geom::sub(o, self.drawing.sheet_origin(target));
                        (Placement::Sheet(target), Some(geom::add(off, delta)))
                    }
                },
            };
            let n = self.drawing.add_annotation(placement, kind);
            if let Some(x) = self.drawing.annotation_mut(n) {
                x.line = a.line.clone();
                x.name = a.name.clone();
            }
            if let Some(dd) = shift {
                self.move_annotation(n, dd);
            }
            copies.insert(a.id, n);
            made.push(n);
        }
        // a symbol on a size goes on the size's copy; on one not copied it
        // stays with that, or goes if it is gone
        let mut alone = Vec::new();
        for n in &made {
            let Some(host) = self.drawing.annotation(*n).and_then(|a| a.on_annotation()) else {
                continue;
            };
            match copies.get(&host) {
                Some(c) => {
                    if let Some(AnnKind::Symbol(s)) =
                        self.drawing.annotation_mut(*n).map(|a| &mut a.kind)
                    {
                        // its own share of the move is the size's
                        if let Some(was) = clip.anns.iter().find_map(|a| match &a.kind {
                            AnnKind::Symbol(w) if copies.get(&a.id) == Some(n) => Some(w.at),
                            _ => None,
                        }) {
                            s.at = was;
                        }
                        s.on = cad_drawing::symbols::On::Annotation(*c);
                    }
                }
                None => {
                    let place = self.drawing.annotation(host).map(|a| a.placement);
                    if place.is_none() || place != self.drawing.annotation(*n).map(|a| a.placement)
                    {
                        alone.push(*n);
                    }
                }
            }
        }
        for n in alone {
            self.drawing.remove_annotation(n);
            made.retain(|m| *m != n);
        }
        if self.drawing == before {
            return false;
        }
        self.push_undo(words::PASTE.text(), before);
        self.relayout();
        for a in &made {
            self.queue_refs(*a);
        }
        // what was picked is what is selected now
        let picked: Vec<Sel> = if !sheets.is_empty() {
            sheets.values().map(|s| Sel::Sheet(*s)).collect()
        } else {
            views
                .values()
                .map(|v| Sel::View(*v))
                .chain(made.iter().map(|a| Sel::Ann(*a)))
                .collect()
        };
        self.selection = picked;
        // a sheet made goes after the last, often out of sight: shown, as New
        // Sheet's is
        if let Some(n) = sheets.values().next()
            && let Some(sh) = self.drawing.sheet(*n)
        {
            self.camera.center =
                geom::add(self.drawing.sheet_origin(*n), geom::mul(sh.size(), 0.5));
        }
        self.pump();
        true
    }

    /// ⌘D: a copy a little down and to the right of what is selected.
    pub fn duplicate(&mut self) -> bool {
        let keep = self.clip.clone();
        let done = self.copy()
            && self
                .clip
                .as_ref()
                .map(|c| geom::add(c.centre, [10.0, 10.0]))
                .is_some_and(|at| self.paste(at));
        self.clip = keep;
        done
    }

    // ----------------------------------------------------------- outliner

    /// What a row says: a sheet's or view's name; an annotation's given
    /// name, or what it is ("Dimension 42", "Note: Ø6 THRU").
    pub fn row_label(&self, it: Node) -> String {
        let d = &self.drawing;
        match it {
            Node::Sheet(s) => d.sheet(s).map(|s| s.name.clone()).unwrap_or_default(),
            Node::View(v) => d.view(v).map(|v| v.name.clone()).unwrap_or_default(),
            Node::Ann(a) => {
                let Some(a) = d.annotation(a) else {
                    return String::new();
                };
                if let Some(n) = &a.name {
                    return n.clone();
                }
                let text = self
                    .layout
                    .annotations
                    .get(&a.id)
                    .and_then(|i| i.text.clone());
                match &a.kind {
                    AnnKind::Dimension(_) => {
                        format!("{} {}", a.kind_name(), text.unwrap_or_default())
                    }
                    AnnKind::Note(n) => words::note_unwrap_or(
                        &(text
                            .unwrap_or_else(|| n.text.clone())
                            .lines()
                            .next()
                            .unwrap_or("")),
                    )
                    .to_string(),
                    // its number and what it numbers
                    AnnKind::Balloon(b) => {
                        let comp = match a.placement {
                            Placement::View(v) => d
                                .view(v)
                                .and_then(|v| d.model(v.model))
                                .and_then(|m| m.components.iter().find(|c| c.name == b.component))
                                .map(|c| c.display.clone()),
                            _ => None,
                        }
                        .unwrap_or_else(|| b.component.to_string());
                        words::balloon_text_comp(&comp, &text.unwrap_or_default()).to_string()
                    }
                    AnnKind::Symbol(_) => format!("{} {}", a.kind_name(), text.unwrap_or_default())
                        .trim_end()
                        .to_owned(),
                    _ => a.kind_name().to_owned(),
                }
            }
        }
    }

    /// The outliner's rows as shown: tree order, closed rows' children
    /// left out, and the filter applied (with "Hide Children", what is
    /// under a filtered row goes with it).
    pub fn outline_rows(&self) -> Vec<OutlineRow> {
        let d = &self.drawing;
        let mut out = Vec::new();
        fn walk(e: &DrawingEditor, it: Node, depth: usize, out: &mut Vec<OutlineRow>) {
            let d = &e.drawing;
            let kids = d.children_in_tree(Some(it));
            let filtered = RowSort::of(d, it).is_some_and(|k| e.outline_filter.contains(&k));
            let (depth_next, show) = if filtered {
                if e.filter_children {
                    return;
                }
                (depth, false)
            } else {
                (depth + 1, true)
            };
            if show {
                out.push(OutlineRow {
                    node: it,
                    depth,
                    has_children: !kids.is_empty(),
                });
            }
            if !show || !e.outline_collapsed.contains(&it) {
                for k in kids {
                    walk(e, k, depth_next, out);
                }
            }
        }
        for s in d.children_in_tree(None) {
            walk(self, s, 0, &mut out);
        }
        out
    }

    /// The row's item as a selection.
    pub fn sel_of(it: Node) -> Sel {
        match it {
            Node::Sheet(s) => Sel::Sheet(s),
            Node::View(v) => Sel::View(v),
            Node::Ann(a) => Sel::Ann(a),
        }
    }

    /// A row clicked: selects its item (Shift or ⌘ toggles it into the
    /// selection), ends any tool (back to Select), and brings the item into
    /// sight when it is off screen.
    pub fn outline_select(&mut self, it: Node, extend: bool, w: f64, h: f64) {
        self.outline_pick(it, extend, false, w, h);
    }

    /// A row clicked, as [`Self::outline_select`], or with Shift (`range`) every row of its kind (sheets, views or annotations)
    /// shown from the last one clicked to it, in place of what was
    /// selected. The last one clicked must still be selected and shown;
    /// else the click is a plain one.
    pub fn outline_pick(&mut self, it: Node, extend: bool, range: bool, w: f64, h: f64) {
        self.commit_editing();
        // a tool waiting for this row takes it and goes on
        if !extend && !range && self.outline_feeds_tool(it) {
            return;
        }
        self.tool = None;
        self.style_selected = None;
        self.model_selected = None;
        // the list's brain: a range over rows of the clicked
        // one's kind alone, from one still selected; Shift with no range to
        // make is a plain click, as in a part's tree
        use cad_core::rows::{Click, pick};
        let s = Self::sel_of(it);
        let kind = |n: &Node| std::mem::discriminant(n);
        let click = if range {
            Click::Range
        } else if extend {
            Click::Toggle
        } else {
            Click::Plain
        };
        let order: Vec<Sel> = if range {
            self.outline_rows()
                .into_iter()
                .map(|r| r.node)
                .filter(|n| kind(n) == kind(&it))
                .map(Self::sel_of)
                .collect()
        } else {
            Vec::new()
        };
        let anchor = self
            .outline_anchor
            .filter(|a| kind(a) == kind(&it))
            .map(Self::sel_of);
        let picked = pick(&order, &self.selection, anchor.as_ref(), &s, click);
        if picked.anchor == Some(s) {
            self.outline_anchor = Some(it);
        }
        self.selection = picked.rows;
        self.reveal(it, w, h);
    }

    /// A row of the outline clicked while a tool waits for what the row is: the view to project from, cut or enlarge, or the
    /// note to add a leader to, taken as a click on it on the sheet takes
    /// it, and the tool goes on to its next click. `false` when the tool
    /// waits for no such row: the row is selected and the tool put down.
    fn outline_feeds_tool(&mut self, it: Node) -> bool {
        match (it, self.tool.clone()) {
            (
                Node::View(v),
                Some(Tool::Projected {
                    parent: None,
                    aligned,
                }),
            ) => {
                if self.view_flat(v).is_some() {
                    self.say(words::A_FLAT_PATTERN_IS_DRAWN_AS, true);
                } else {
                    self.tool = Some(Tool::Projected {
                        parent: Some(v),
                        aligned,
                    });
                    self.pump();
                }
                true
            }
            (
                Node::View(v),
                Some(Tool::Section {
                    parent: None,
                    a: None,
                    b: None,
                    flip,
                    aligned,
                }),
            ) => {
                if self.view_flat(v).is_some() {
                    self.say(words::A_FLAT_PATTERN_IS_DRAWN_AS_2, true);
                } else {
                    self.tool = Some(Tool::Section {
                        parent: Some(v),
                        a: None,
                        b: None,
                        flip,
                        aligned,
                    });
                }
                true
            }
            (
                Node::View(v),
                Some(Tool::Detail {
                    parent: None,
                    center: None,
                    radius: None,
                }),
            ) => {
                self.tool = Some(Tool::Detail {
                    parent: Some(v),
                    center: None,
                    radius: None,
                });
                true
            }
            (Node::Ann(a), Some(Tool::Leader { ann: None }))
                if matches!(
                    self.drawing.annotation(a).map(|x| &x.kind),
                    Some(AnnKind::Note(_))
                ) =>
            {
                self.tool = Some(Tool::Leader { ann: Some(a) });
                self.selection = vec![Sel::Ann(a)];
                true
            }
            _ => false,
        }
    }

    /// An item's extent on the canvas.
    fn node_bounds(&self, it: Node) -> Option<Bounds> {
        let (sheet, b) = match it {
            Node::Sheet(s) => {
                let z = self.drawing.sheet(s)?.size();
                (s, Bounds::new([0.0, 0.0], z))
            }
            Node::View(v) => {
                let i = self.layout.views.get(&v)?;
                (i.sheet, i.bounds)
            }
            Node::Ann(a) => {
                let i = self.layout.annotations.get(&a)?;
                (i.sheet, i.bounds)
            }
        };
        (!b.is_empty())
            .then(|| Bounds::new(self.to_canvas(sheet, b.min), self.to_canvas(sheet, b.max)))
    }

    /// Pans (never zooms) so an item off screen comes into the middle.
    pub fn reveal(&mut self, it: Node, w: f64, h: f64) {
        let Some(b) = self.node_bounds(it) else {
            return;
        };
        let k = self.camera.px_per_mm.max(1e-6);
        let half = [w / 2.0 / k, h / 2.0 / k];
        let c = self.camera.center;
        let seen = b.max[0] > c[0] - half[0]
            && b.min[0] < c[0] + half[0]
            && b.max[1] > c[1] - half[1]
            && b.min[1] < c[1] + half[1];
        if !seen {
            self.camera.center = b.center();
        }
    }

    /// Centres the canvas on a view (the Models tab's rows).
    pub fn centre_on(&mut self, it: Node) {
        if let Some(b) = self.node_bounds(it) {
            self.camera.center = b.center();
        }
    }

    /// The rows selected, each once: a line or point of a view stands for
    /// its view, as its row does.
    pub fn selected_rows(&self) -> Vec<Node> {
        let mut out: Vec<Node> = Vec::new();
        for s in &self.selection {
            if let Some(n) = crate::drawing_state::sel_node(*s)
                && !out.contains(&n)
            {
                out.push(n);
            }
        }
        out
    }

    /// Hide or Show on every row selected, one step: Show
    /// only when every one is hidden already (`rows::shows`). They stay
    /// selected, so it goes back.
    pub fn toggle_hidden_selected(&mut self) -> bool {
        let rows = self.selected_rows();
        if rows.is_empty() {
            return false;
        }
        let show = cad_core::rows::shows(rows.iter().map(|n| self.drawing.own_hidden(*n)));
        self.change(
            if show {
                words::SHOW.text()
            } else {
                words::HIDE.text()
            },
            |d| {
                for n in &rows {
                    d.set_hidden(*n, !show);
                }
            },
        );
        true
    }

    /// Lock or Unlock on every row selected, one step: Unlock only when
    /// every one is locked already.
    pub fn toggle_locked_selected(&mut self) -> bool {
        let rows = self.selected_rows();
        if rows.is_empty() {
            return false;
        }
        let unlock = cad_core::rows::shows(rows.iter().map(|n| self.drawing.own_locked(*n)));
        self.change(
            if unlock {
                words::UNLOCK.text()
            } else {
                words::LOCK.text()
            },
            |d| {
                for n in &rows {
                    d.set_locked(*n, !unlock);
                }
            },
        );
        true
    }

    /// The eye: hides or shows the row's item and what is under it.
    pub fn toggle_hidden(&mut self, it: Node) {
        let on = !self.drawing.own_hidden(it);
        let label = if on {
            words::HIDE.text()
        } else {
            words::SHOW.text()
        };
        self.change(label, |d| d.set_hidden(it, on));
    }

    /// The padlock: what is locked does not move.
    pub fn toggle_locked(&mut self, it: Node) {
        let on = !self.drawing.own_locked(it);
        let label = if on {
            words::LOCK.text()
        } else {
            words::UNLOCK.text()
        };
        self.change(label, |d| d.set_locked(it, on));
    }

    pub fn toggle_row(&mut self, it: Node) {
        if !self.outline_collapsed.remove(&it) {
            self.outline_collapsed.insert(it);
        }
    }

    /// A row dragged over another: where it would land, if it can.
    pub fn outline_drag_over(&mut self, drag: Node, target: Node, at: DropAt) {
        self.outline_drop = self
            .drawing
            .drop_parent(drag, target, at)
            .map(|_| (target, at));
    }

    /// A row dropped where the last drag-over said.
    pub fn outline_drop_row(&mut self, drag: Node) -> bool {
        self.outline_dragging = None;
        let Some((target, at)) = self.outline_drop.take() else {
            return false;
        };
        let mut moved = false;
        self.change(words::MOVE_IN_OUTLINER.text(), |d| {
            moved = d.move_item(drag, target, at)
        });
        if moved && at == DropAt::Into {
            self.outline_collapsed.remove(&target);
        }
        moved
    }

    /// F2 / double-click: renames the item in its outliner row, opening
    /// the rows above it.
    pub fn rename_row(&mut self, it: Node) {
        let mut up = self.drawing.parent_of(it);
        while let Some(p) = up {
            self.outline_collapsed.remove(&p);
            up = self.drawing.parent_of(p);
        }
        self.left_tab = LeftTab::Outliner;
        let text = self.row_label(it);
        self.begin_edit(Field::ItemName(it), text);
    }

    /// Deletes what is selected (views take what hangs off them).
    pub fn delete_selection(&mut self) -> bool {
        let sel = std::mem::take(&mut self.selection);
        if sel.is_empty() {
            return false;
        }
        // a view's lines and points are the model's: nothing of the
        // drawing to delete
        if sel
            .iter()
            .all(|s| matches!(s, Sel::Edge(..) | Sel::Vertex(..)))
        {
            self.selection = sel;
            self.say(words::LINES_AND_POINTS_BELONG_TO_THE, true);
            return true;
        }
        // a drawing has a sheet: the last one stays, and says why
        let sheets = self.drawing.sheets.len();
        let sheets_picked = sel.iter().filter(|s| matches!(s, Sel::Sheet(_))).count();
        if sheets_picked > 0 && sheets_picked >= sheets {
            self.say(
                if sheets == 1 {
                    words::A_DRAWING_KEEPS_AT_LEAST_ONE
                } else {
                    words::A_DRAWING_KEEPS_AT_LEAST_ONE_2
                },
                true,
            );
            if sheets == 1 && sel.iter().all(|s| matches!(s, Sel::Sheet(_))) {
                self.selection = sel;
                return true;
            }
        }
        let n = sel.len();
        let mut left = sheets;
        self.change(&words::delete_items(&n).to_string(), |d| {
            for s in sel {
                match s {
                    Sel::View(v) => {
                        d.remove_view(v);
                    }
                    Sel::Ann(a) => {
                        d.remove_annotation(a);
                    }
                    Sel::Sheet(s) if left > 1 => {
                        d.remove_sheet(s);
                        left -= 1;
                    }
                    // a template's own mark
                    Sel::Mark(s, m) => {
                        if let Some(def) = d.sheet_mut(s).and_then(|x| x.own.as_mut()) {
                            def.delete(&[cad_drawing::format::MarkId(m)]);
                        }
                    }
                    Sel::Sheet(_)
                    | Sel::Field(..)
                    | Sel::Edge(..)
                    | Sel::Ghost(..)
                    | Sel::Vertex(..) => {}
                }
            }
        });
        true
    }

    // ------------------------------------------------------------- views

    pub fn toggle_hidden_lines(&mut self) {
        let targets = self.target_views();
        if targets.is_empty() {
            self.say_no_views();
            return;
        }
        let on = targets.iter().any(|v| {
            self.drawing
                .view(*v)
                .is_some_and(|x| x.hidden_lines == HiddenLines::Removed)
        });
        self.change(
            if on {
                words::SHOW_HIDDEN_LINES.text()
            } else {
                words::REMOVE_HIDDEN_LINES.text()
            },
            |d| {
                for v in targets {
                    if let Some(x) = d.view_mut(v) {
                        x.hidden_lines = if on {
                            HiddenLines::Visible
                        } else {
                            HiddenLines::Removed
                        };
                    }
                }
            },
        );
    }

    pub fn toggle_tangent_edges(&mut self) {
        use cad_drawing::model::TangentEdges;
        let targets = self.target_views();
        if targets.is_empty() {
            self.say_no_views();
            return;
        }
        let on = targets.iter().any(|v| {
            self.drawing
                .view(*v)
                .is_some_and(|x| x.tangent == TangentEdges::Removed)
        });
        self.change(words::TANGENT_EDGES.text(), |d| {
            for v in targets {
                if let Some(x) = d.view_mut(v) {
                    x.tangent = if on {
                        TangentEdges::Font
                    } else {
                        TangentEdges::Removed
                    };
                }
            }
        });
    }

    /// What a change to every view says when there is none.
    fn say_no_views(&mut self) {
        self.say(words::THERE_ARE_NO_VIEWS_YET_MODEL, false);
    }

    /// Selected views, or every view when none is: empty only when the
    /// drawing has no views.
    fn target_views(&self) -> Vec<ViewId> {
        let sel: Vec<ViewId> = self
            .selection
            .iter()
            .filter_map(|s| match s {
                Sel::View(v) => Some(*v),
                _ => None,
            })
            .collect();
        if sel.is_empty() {
            self.drawing.views.iter().map(|v| v.id).collect()
        } else {
            sel
        }
    }

    pub fn break_alignment(&mut self) {
        let targets: Vec<ViewId> = self
            .selection
            .iter()
            .filter_map(|s| match s {
                Sel::View(v) => Some(*v),
                _ => None,
            })
            .collect();
        if targets.is_empty() {
            self.say(words::SELECT_THE_VIEWS_TO_BREAK_THEIR, false);
            return;
        }
        self.change(words::BREAK_ALIGNMENT.text(), |d| {
            for v in targets {
                if let Some(x) = d.view_mut(v) {
                    x.aligned = false;
                }
            }
        });
    }

    /// Standard 3 View on a sheet: front, top and side (by the projection
    /// angle), at a scale that fits, once their projections are in.
    pub fn standard_3_view(&mut self, sheet: SheetId) {
        // a sheet laid out already would get three more views on top of
        // its own, at its old scale
        if let Some(why) = self.standard_3_refusal(sheet) {
            self.say(why, true);
            return;
        }
        self.pending_std3 = Some(sheet);
        if let Some(m) = self.model_for_new_view() {
            // only the three it places: all five standard views were
            // projected, two for nothing, seconds each on a big part, one
            // of them before a view it waited for
            for f in self.standard_3_frames() {
                self.want(m, f, None);
                if self.quick_views {
                    self.want_quick(m, f, cad_drawing::quick::VIEW_PIXELS);
                }
            }
        }
        self.try_standard_3(sheet);
    }

    /// Why Standard 3 View will not lay out `sheet`: it already has views. It lays out an empty sheet, as a new
    /// drawing's.
    pub fn standard_3_refusal(&self, sheet: SheetId) -> Option<cad_words::Text> {
        let d = &self.drawing;
        let v = d.views.iter().find(|v| v.sheet == sheet)?;
        let shows = d
            .model(v.model)
            .map(|m| cad_words::Text::verbatim(m.label.clone()))
            .unwrap_or_else(|| words::A_MODEL.into());
        Some(words::name_already_shows_shows_standard_3(&v.name, shows))
    }

    /// The frames of Standard 3 View's front, side and top, by the
    /// drawing's projection angle: the top goes below the front in first
    /// angle, above it in third.
    fn standard_3_frames(&self) -> [ViewFrame; 3] {
        let projection = self.drawing.settings.projection;
        let front = Orient::Front.frame();
        let side = projected_frame(&front, [1, 0], projection);
        let top = projected_frame(&front, standard_3_vertical(projection), projection);
        [front, side, top]
    }

    fn try_standard_3(&mut self, sheet: SheetId) {
        let Some(model) = self.model_for_new_view() else {
            self.pending_std3 = None;
            return;
        };
        let d = &self.drawing;
        let third = d.settings.projection == cad_drawing::standard::Projection::Third;
        let side_dir: [i8; 2] = [1, 0];
        // the top view, laid out by its own projection (the bottom view's,
        // mirrored, placed a third-angle top off by its centre)
        let [front, side_f, below_f] = self.standard_3_frames();
        let (Some(fr), Some(sr), Some(br)) = (
            self.cached(model, &front, None).cloned(),
            self.cached(model, &side_f, None).cloned(),
            self.cached(model, &below_f, None).cloned(),
        ) else {
            return;
        };
        self.pending_std3 = None;
        let Some(sh) = d.sheet(sheet) else { return };
        let size = sh.size();
        // Room: the sheet inside its border, above the title block.
        let (room_min, room_max) = match d.sheet_format(sheet) {
            // inside the border, clear of the title block (and any block a
            // format keeps views clear of)
            Some(f) => {
                let r = f.room();
                (geom::add(r.min, [8.0, 8.0]), geom::sub(r.max, [8.0, 8.0]))
            }
            None => ([15.0, 15.0], [size[0] - 15.0, size[1] - 15.0]),
        };
        let ext = |r: &ProjectResult| geom::sub(r.bounds[1], r.bounds[0]);
        let (ef, es, eb) = (ext(&fr), ext(&sr), ext(&br));
        let gap = 25.0;
        let need = [ef[0] + es[0], ef[1] + eb[1]];
        let room = geom::sub(room_max, room_min);
        let scale = Scale::fitting(need, [room[0] - gap, room[1] - gap]);
        let s = scale.value();
        // Lay out: front and its side in a row, the view below under the
        // front; centred in the room.
        let total = [need[0] * s + gap, need[1] * s + gap];
        let left = room_min[0] + (room[0] - total[0]) / 2.0;
        let top = room_min[1] + (room[1] - total[1]) / 2.0;
        let front_c = if third {
            // third angle: top view above, right view right
            [
                left + ef[0] * s / 2.0,
                top + eb[1] * s + gap + ef[1] * s / 2.0,
            ]
        } else {
            [left + ef[0] * s / 2.0, top + ef[1] * s / 2.0]
        };
        let origin = |r: &ProjectResult, c: P2| {
            let m = geom::mid(r.bounds[0], r.bounds[1]);
            [c[0] - m[0] * s, c[1] + m[1] * s]
        };
        let f_at = origin(&fr, front_c);
        let side_c = [
            front_c[0] + ef[0] * s / 2.0 + gap + es[0] * s / 2.0,
            front_c[1],
        ];
        let below_c = if third {
            [
                front_c[0],
                front_c[1] - ef[1] * s / 2.0 - gap - eb[1] * s / 2.0,
            ]
        } else {
            [
                front_c[0],
                front_c[1] + ef[1] * s / 2.0 + gap + eb[1] * s / 2.0,
            ]
        };
        let (s_at, b_at) = (origin(&sr, side_c), origin(&br, below_c));
        // a third-angle top goes above: its direction is up
        let vertical = standard_3_vertical(d.settings.projection);
        let mut s_at = s_at;
        let mut b_at = b_at;
        s_at[1] = f_at[1];
        b_at[0] = f_at[0];
        self.change(words::STANDARD_3_VIEW.text(), |d| {
            if d.views.is_empty()
                && let Some(sh) = d.sheet_mut(sheet)
            {
                sh.scale = scale;
            }
            let front = d.add_view(
                sheet,
                model,
                ViewKind::Model {
                    orient: Orient::Front,
                },
                f_at,
            );
            d.add_view(
                sheet,
                model,
                ViewKind::Projected {
                    parent: front,
                    dir: vertical,
                },
                b_at,
            );
            d.add_view(
                sheet,
                model,
                ViewKind::Projected {
                    parent: front,
                    dir: side_dir,
                },
                s_at,
            );
        });
        self.fit_pending = true;
    }

    // ------------------------------------------------------------- sheets

    pub fn add_sheet(&mut self) {
        let last = self.drawing.sheets.last().cloned();
        let mut id = None;
        self.change(words::NEW_SHEET.text(), |d| {
            let (paper, orient, format) = last
                .map(|s| (s.paper, s.orientation, s.template))
                .unwrap_or_default();
            let s = d.add_sheet(paper, orient, format);
            id = Some(s);
        });
        if let Some(s) = id {
            self.selection = vec![Sel::Sheet(s)];
            // show it: it may be off screen
            let o = self.drawing.sheet_origin(s);
            if let Some(sh) = self.drawing.sheet(s) {
                self.camera.center = geom::add(o, geom::mul(sh.size(), 0.5));
            }
        }
    }

    /// The sheet the user is on: the selected one, the one under the
    /// cursor, or the first.
    pub fn current_sheet(&self) -> Option<SheetId> {
        self.selection
            .iter()
            .find_map(|s| match s {
                Sel::Sheet(s) | Sel::Field(s, _) | Sel::Mark(s, _) => Some(*s),
                Sel::View(v) | Sel::Edge(v, _) | Sel::Ghost(v, _) | Sel::Vertex(v, _) => {
                    self.drawing.view(*v).map(|v| v.sheet)
                }
                Sel::Ann(a) => self
                    .drawing
                    .annotation(*a)
                    .and_then(|a| self.drawing.annotation_sheet(a)),
            })
            .or_else(|| {
                let c = self.camera.center;
                self.drawing.sheet_at(c).or_else(|| self.sheet_near(c))
            })
            .or_else(|| self.drawing.sheets.first().map(|s| s.id))
    }

    pub fn go_to_sheet(&mut self, step: i32, w: f64, h: f64) {
        let Some(cur) = self.current_sheet() else {
            return;
        };
        let i = self.drawing.sheet_index(cur).unwrap_or(0) as i32;
        let n = self.drawing.sheets.len() as i32;
        let j = (i + step).clamp(0, n - 1) as usize;
        let s = self.drawing.sheets[j].id;
        let o = self.drawing.sheet_origin(s);
        let size = self.drawing.sheets[j].size();
        self.camera.fit([o, geom::add(o, size)], w, h, 48.0);
        self.selection = vec![Sel::Sheet(s)];
    }

    // -------------------------------------------------------- text editing

    pub fn begin_edit(&mut self, target: Field, text: String) {
        let select = target.selects_on_entry();
        // a field already open commits first (a click into the next one)
        if self.editing.as_ref().is_some_and(|e| e.target != target) {
            self.commit_editing();
        }
        self.editing = Some(FieldEdit {
            start: text.clone(),
            buf: match target.takes_number() {
                true => TextField::number(text, select),
                false => TextField::new(text, select),
            },
            suggestion: 0,
            suggest_closed: false,
            base: None,
            target,
        });
    }

    /// Shows a field's typed value on the sheet as it is typed: applied to
    /// the drawing as it was before typing began; text that does not read
    /// yet ("1:", "0.") keeps the last good preview.
    fn preview_edit(&mut self) {
        // half a variable (`{{ma`) would only show as a problem: wait
        if self.variable_prefix().is_some() {
            return;
        }
        let pivot = self.editing.as_ref().and_then(|e| self.pivot_of(&e.target));
        let Some(e) = &mut self.editing else { return };
        if !e.target.previews() {
            return;
        }
        let base = e.base.get_or_insert_with(|| Box::new(self.drawing.clone()));
        let mut d = (**base).clone();
        if apply_field_at(&mut d, &e.target, &e.text, pivot).is_none() && d != self.drawing {
            self.drawing = d;
            self.relayout();
            self.pump();
        }
    }

    /// Where a field that turns a view turns it about: the middle of what
    /// the view draws on the sheet, which a turn about it leaves in place.
    fn pivot_of(&self, target: &Field) -> Option<P2> {
        let Field::ViewTurn(v) = target else {
            return None;
        };
        self.layout()
            .views
            .get(v)
            .filter(|i| i.ready && !i.bounds.is_empty())
            .map(|i| i.bounds.center())
    }

    /// Puts the drawing back as it was before a previewed edit.
    fn unpreview(&mut self) {
        if let Some(base) = self.editing.as_mut().and_then(|e| e.base.take()) {
            self.drawing = *base;
            self.relayout();
        }
    }

    /// Up and Down in a number field: the value plus or minus its step
    /// (Shift ten steps, Option a tenth); a scale steps through the
    /// standard scales, a line width through ISO 128's.
    fn step_value(&mut self, up: bool, m: KeyMods) -> bool {
        let Some(e) = &mut self.editing else {
            return false;
        };
        let text = e.text.trim().to_owned();
        let next = if e.target.is_scale() {
            let now = Scale::parse(&text).map(|s| s.value()).unwrap_or(1.0);
            let list = Scale::PRESETS;
            let pick = if up {
                list.iter().find(|s| s.value() > now * 1.0001)
            } else {
                list.iter().rev().find(|s| s.value() < now / 1.0001)
            };
            match pick {
                Some(s) => s.to_string(),
                None => return true,
            }
        } else if matches!(e.target, Field::StyleNumber(StyleKind::Line, _, "width")) && !m.alt {
            // a line's width is the paper's, in millimetres as ISO 128 gives it
            let now = cad_sketch::entry::parse(&text, cad_sketch::tools::FieldKind::Length, PAPER)
                .unwrap_or(0.25);
            let pick = if up {
                ISO_WIDTHS.iter().find(|w| **w > now + 1e-6)
            } else {
                ISO_WIDTHS.iter().rev().find(|w| **w < now - 1e-6)
            };
            match pick {
                Some(w) => number_text(*w),
                None => return true,
            }
        } else if let Some((step, kind)) = e.target.number() {
            let Ok(now) = cad_sketch::entry::parse(&text, kind, PAPER) else {
                return true;
            };
            let k = if m.shift {
                10.0
            } else if m.alt {
                0.1
            } else {
                1.0
            };
            let v = now + if up { step * k } else { -step * k };
            number_text((v / (step * k)).round() * step * k)
        } else {
            return false;
        };
        e.buf.replace_all(&next, true);
        self.preview_edit();
        true
    }

    pub fn cancel_editing(&mut self) {
        self.unpreview();
        // A new note left empty goes away.
        if let Some(FieldEdit {
            target: Field::Note(a),
            ..
        }) = &self.editing
            && self
                .drawing
                .annotation(*a)
                .is_some_and(|x| matches!(&x.kind, AnnKind::Note(n) if words::NOTE.made(&n.text)))
            && self.undo.last().is_some_and(|u| words::NOTE.made(&u.0))
        {
            self.undo();
            self.redo.clear();
        }
        self.editing = None;
    }

    /// The `{{` being typed before the caret, if any: its prefix.
    pub fn variable_prefix(&self) -> Option<String> {
        let e = self.editing.as_ref()?;
        cad_drawing::vars::variable_prefix(&e.text[..e.caret.min(e.text.len())])
    }

    /// The resolver text in the edited field sees (for autocomplete).
    pub fn field_resolver(&self) -> cad_drawing::vars::Resolver {
        let d = &self.drawing;
        let system = &self.system;
        let ann_view = |a: AnnId| {
            d.annotation(a).and_then(|x| match x.placement {
                Placement::View(v) => d.view(v),
                Placement::Sheet(_) => None,
            })
        };
        let view = match self.editing.as_ref().map(|e| &e.target) {
            Some(Field::Note(a) | Field::DimText(a) | Field::DimBefore(a) | Field::DimAfter(a)) => {
                ann_view(*a)
            }
            _ => None,
        };
        let mut r = match (view, self.current_sheet().and_then(|s| d.sheet(s))) {
            (Some(v), _) => layout::view_resolver(d, v, system),
            (None, Some(s)) => layout::sheet_resolver(d, s, system),
            _ => cad_drawing::vars::Resolver::new(d.settings.precision),
        };
        if let Some(Field::DimText(a) | Field::DimBefore(a) | Field::DimAfter(a)) =
            self.editing.as_ref().map(|e| &e.target)
        {
            let mut scope = cad_drawing::vars::Scope::new(words::DIMENSION.text());
            let v = self
                .layout
                .annotations
                .get(a)
                .and_then(|i| i.value)
                .unwrap_or(0.0);
            scope.number("dim", v, words::THE_MEASURED_VALUE.text());
            r = r.inner(scope);
        }
        r
    }

    pub fn suggestions(&self) -> Vec<cad_drawing::vars::Suggestion> {
        match self.variable_prefix() {
            Some(p) => self.field_resolver().suggest(&p),
            None => Vec::new(),
        }
    }

    /// A key while typing (tests and callers without Shift or Option).
    pub fn type_key(&mut self, key: &str, ch: Option<char>, cmd: bool) -> bool {
        self.type_key_mods(
            key,
            ch,
            KeyMods {
                cmd,
                ..Default::default()
            },
        )
    }

    /// A key while typing. Returns whether the editor took it. Tab and
    /// Shift-Tab commit and leave [`DrawingEditor::tab_to`] set for the
    /// panel to open the next field.
    pub fn type_key_mods(&mut self, key: &str, ch: Option<char>, m: KeyMods) -> bool {
        let suggestions = match &self.editing {
            Some(e) if !e.suggest_closed => self.suggestions(),
            _ => Vec::new(),
        };
        let multiline = matches!(&self.editing, Some(e) if matches!(e.target, Field::Note(_)));
        // a number steps
        if matches!(key, "up" | "down")
            && !m.cmd
            && !multiline
            && suggestions.is_empty()
            && self.step_value(key == "up", m)
        {
            return true;
        }
        let Some(e) = &mut self.editing else {
            return false;
        };
        let mut changed = false;
        match key {
            // Esc closes the list first (the text stays), then the field
            "escape" if !suggestions.is_empty() => e.suggest_closed = true,
            "escape" => self.cancel_editing(),
            // ⌘↵ always finishes, list or not
            "enter" if m.cmd => {
                self.commit_editing();
            }
            "enter" | "tab" if !suggestions.is_empty() => {
                let pick = &suggestions[e.suggestion.min(suggestions.len() - 1)];
                let before = &e.text[..e.caret];
                if let Some(open) = before.rfind("{{") {
                    let rest = e.text[e.caret..].to_owned();
                    let rest = rest.strip_prefix("}}").unwrap_or(&rest).to_owned();
                    let text = format!("{}{{{{{}}}}}{}", &e.text[..open], pick.name, rest);
                    let caret = open + pick.name.len() + 4;
                    e.buf.replace_all(&text, false);
                    e.buf.move_to(caret, false);
                    e.suggestion = 0;
                    changed = true;
                }
            }
            "up" if !suggestions.is_empty() => e.suggestion = e.suggestion.saturating_sub(1),
            "down" if !suggestions.is_empty() => {
                e.suggestion = (e.suggestion + 1).min(suggestions.len().saturating_sub(1))
            }
            "enter" if multiline => {
                e.buf.insert("\n");
                changed = true;
            }
            "enter" => {
                self.commit_editing();
            }
            "tab" => {
                let target = e.target.clone();
                self.commit_editing();
                self.tab_to = Some((target, !m.shift));
            }
            "up" | "down" if multiline => {
                let to = e.buf.vertical(e.caret, key == "up");
                e.buf.move_to(to, m.shift);
            }
            // a one-line field: up to the start, down to the end
            "up" | "down" => {
                let to = if key == "up" { 0 } else { e.text.len() };
                e.buf.move_to(to, m.shift);
            }
            "left" | "right" => e.buf.arrow(key == "right", m),
            "home" => e.buf.move_to(0, m.shift),
            "end" => {
                let n = e.text.len();
                e.buf.move_to(n, m.shift)
            }
            "backspace" | "delete" => {
                e.buf.erase(key == "delete", m);
                changed = true;
            }
            "a" if m.cmd => e.buf.select_all(),
            "z" if m.cmd && m.shift => changed = e.buf.redo(),
            "z" if m.cmd => changed = e.buf.undo(),
            "space" if ch.is_none() => {
                e.buf.insert(" ");
                changed = true;
            }
            _ if m.cmd => return false,
            _ => {
                let Some(c) = ch.filter(|c| !c.is_control()) else {
                    return true;
                };
                e.buf.type_char(c);
                e.suggestion = 0;
                e.suggest_closed = false;
                // `{{` closes itself, so the list can open between braces
                if c == '{'
                    && e.text[..e.caret].ends_with("{{")
                    && !e.text[e.caret..].starts_with("}}")
                {
                    let at = e.caret;
                    e.buf.text.insert_str(at, "}}");
                }
                changed = true;
            }
        }
        if changed {
            self.preview_edit();
        }
        true
    }

    /// ⌘C / ⌘X in a field: the selected text (cut takes it out).
    pub fn field_copy(&mut self, cut: bool) -> Option<String> {
        let e = self.editing.as_mut()?;
        let s = if cut { e.buf.cut() } else { e.copied() };
        if cut && s.is_some() {
            self.preview_edit();
        }
        s
    }

    /// ⌘V in a field: the clipboard's text over the selection (one line
    /// unless the field takes several).
    pub fn field_paste(&mut self, text: &str) {
        let Some(e) = self.editing.as_mut() else {
            return;
        };
        let text = if matches!(e.target, Field::Note(_)) {
            text.to_owned()
        } else {
            text.lines().collect::<Vec<_>>().join(" ")
        };
        e.buf.type_str(&text);
        self.preview_edit();
    }

    /// A spinner pressed: the field's value one step up or down (Shift
    /// ten), committed at once unless the field is being typed in.
    pub fn spin(&mut self, field: Field, up: bool, shift: bool) {
        let typing = self.editing.as_ref().is_some_and(|e| e.target == field);
        if !typing {
            let text = field_text(self, &field);
            self.begin_edit(field, text);
        }
        self.step_value(
            up,
            KeyMods {
                shift,
                ..Default::default()
            },
        );
        if !typing {
            self.commit_editing();
        }
    }

    /// The `{{` list's row `i`, clicked.
    pub fn pick_suggestion(&mut self, i: usize) {
        if let Some(e) = self.editing.as_mut() {
            e.suggestion = i;
        }
        self.type_key("enter", None, false);
    }

    /// Whether a press at window pixel (x, y) lands on the field being
    /// typed (or its list).
    pub fn in_edit_box(&self, x: f32, y: f32) -> bool {
        self.editing.is_some()
            && self
                .edit_boxes
                .borrow()
                .iter()
                .any(|b| x >= b[0] && y >= b[1] && x <= b[0] + b[2] && y <= b[1] + b[3])
    }

    /// A press in the field being typed: at byte `at`, `count` clicks.
    pub fn field_click(&mut self, at: usize, count: usize, extend: bool) {
        if let Some(e) = self.editing.as_mut() {
            e.buf.click(at, count, extend);
        }
    }

    pub fn field_drag(&mut self, at: usize) {
        if let Some(e) = self.editing.as_mut() {
            e.buf.drag_to(at);
        }
    }

    /// Commits what is typed. Returns whether a value changed.
    pub fn commit_editing(&mut self) -> bool {
        // the preview goes; the value lands as one undo step
        self.unpreview();
        let Some(e) = self.editing.take() else {
            return false;
        };
        let text = e.text.trim_end_matches('\n').to_owned();
        if let Field::RevisionForm(which) = e.target {
            self.set_revision_form(which, &text);
            return true;
        }
        if let Field::Symbol(None, name) = &e.target {
            self.set_symbol_text(name, &text);
            return true;
        }
        // the measured value offered by a double-click and kept as it was
        // overrides nothing
        if matches!(e.target, Field::DimOverride(_)) && text == e.start {
            return true;
        }
        let label = match &e.target {
            Field::Note(_) => words::EDIT_NOTE.text(),
            Field::NoteHeight(_) => words::NOTE_SIZE.text(),
            Field::DimText(_)
            | Field::DimBefore(_)
            | Field::DimAfter(_)
            | Field::DimOverride(_)
            | Field::DimTolerance(_)
            | Field::SketchDimText(..)
            | Field::SketchDimTolerance(..) => words::EDIT_DIMENSION.text(),
            Field::SheetField(..)
            | Field::SheetScale(_)
            | Field::SheetName(_)
            | Field::CustomSize(_) => words::SHEET_PROPERTIES.text(),
            Field::ViewScale(_) => words::VIEW_SCALE.text(),
            Field::ViewTurn(_) => words::TURN_VIEW.text(),
            Field::TemplateField(..) | Field::TemplateBorder(..) | Field::TemplateText(_) => {
                words::EDIT_SHEET_TEMPLATE.text()
            }
            Field::VariableName(_) | Field::VariableValue(_) => words::EDIT_VARIABLE.text(),
            Field::ModelProperty(..) => words::MODEL_PROPERTY.text(),
            Field::BomCell(..) | Field::BomRows(_) => words::EDIT_BILL_OF_MATERIALS.text(),
            Field::DrawingText(_) => words::DRAWING_PROPERTIES.text(),
            Field::StyleNumber(..) | Field::StyleColor(..) => words::EDIT_STYLE.text(),
            Field::StyleName(..) => words::RENAME_STYLE.text(),
            Field::StyleFolder(..) => words::RENAME_FOLDER.text(),
            Field::ItemName(_) => words::RENAME.text(),
            Field::RevisionNext | Field::RevisionForm(_) => {
                cad_words::ui::drawing_revisions::NEXT_REVISION.text()
            }
            Field::Symbol(..) => cad_words::ui::drawing_symbols::CHANGE_SYMBOL.text(),
        };
        let mut problem = None;
        let target = e.target.clone();
        let pivot = self.pivot_of(&target);
        let was = match &target {
            Field::BomRows(a) => self.layout().annotations.get(a).map(|i| i.bounds),
            _ => None,
        };
        self.change(label, |d| {
            problem = apply_field_at(d, &target, &text, pivot);
        });
        if let Field::BomRows(a) = &target {
            self.keep_table_left(*a, was);
        }
        if let Some(p) = problem {
            self.say(p, true);
            return false;
        }
        // a renamed style stays selected under its new name
        if let Field::StyleName(kind, old) = &target
            && self.style_selected.as_ref() == Some(&(*kind, old.clone()))
        {
            self.style_selected = Some((*kind, text.trim().to_owned()));
        }
        if let Field::StyleFolder(kind, old) = &target
            && self.style_collapsed.remove(&(*kind, old.clone()))
        {
            self.style_collapsed.insert((*kind, text.trim().to_owned()));
        }
        true
    }

    // ------------------------------------------------------------ previews

    /// The dimension a hosted sketch's Automode Dimension would place, laid
    /// out by the very code that lays out the placed one (the drawing's
    /// dimension style, not the sketcher's chip), so it does not change
    /// when clicked.
    fn sketch_dimension_preview(
        &self,
        h: &crate::drawing_sketch::HostedSketch,
    ) -> Vec<(SheetId, Item)> {
        use cad_protocol::sketch::{Constraint, ConstraintId};
        let ed = &h.editor;
        let (Some(spec), Some(at)) = (ed.dimension_preview(), ed.cursor) else {
            return Vec::new();
        };
        // the sketch alone, not the drawing
        let mut sk = self.drawing.sketch(h.of).cloned().unwrap_or_default();
        sk.state = ed.model.state.clone();
        let id = ConstraintId(
            sk.state
                .constraints
                .iter()
                .map(|c| c.id.0 + 1)
                .max()
                .unwrap_or(1),
        );
        sk.state.constraints.push(Constraint {
            id,
            kind: spec.kind,
            first: spec.refs[0],
            second: spec.refs.get(1).copied(),
            third: spec.refs.get(2).copied(),
            value: Some(spec.value),
            name: None,
            driving: spec.driving,
            active: true,
            label: cad_sketch::dimension::label_at(&ed.model, &spec, at),
            expression: None,
        });
        let owner = Owner::SketchDim(h.of, id.0);
        self.with_layout_input(|input| layout::layout_sketch(input, h.of, &sk))
            .into_iter()
            .filter(|i| i.owner() == owner)
            .map(|i| (h.sheet, i))
            .collect()
    }

    /// `f` with what a layout of the drawing as it is takes.
    fn with_layout_input<R>(&self, f: impl FnOnce(&Input) -> R) -> R {
        f(&Input {
            ghosts: &NO_GHOSTS,
            drawing: &self.drawing,
            projections: &self.projections(),
            refs: &self.refs,
            system: self.system.clone(),
        })
    }

    /// An annotation about to be placed, laid out as it will be by the
    /// code that lays out the placed one: its sheet, its items and what
    /// it says of itself. Only it: neither a copy of the drawing nor the
    /// rest laid out again, every pointer move.
    pub(crate) fn trial_layout(
        &self,
        placement: Placement,
        kind: AnnKind,
    ) -> Option<(SheetId, Vec<Item>, layout::AnnInfo)> {
        self.trial_layout_with(placement, kind, None)
    }

    /// [`DrawingEditor::trial_layout`] with the revisions the drawing will
    /// have.
    pub(crate) fn trial_layout_with(
        &self,
        placement: Placement,
        kind: AnnKind,
        revisions: Option<&cad_drawing::revisions::Revisions>,
    ) -> Option<(SheetId, Vec<Item>, layout::AnnInfo)> {
        // an id no annotation has
        let a = cad_drawing::model::Annotation {
            id: AnnId(u32::MAX),
            placement,
            kind,
            line: None,
            name: None,
            hidden: false,
            locked: false,
        };
        let (sheet, items, info) = self.with_layout_input(|input| {
            layout::layout_annotation(input, &a, revisions, &self.layout)
        })?;
        let items = items
            .into_iter()
            .filter(|i| i.owner() == Owner::Annotation(a.id))
            .collect();
        Some((sheet, items, info))
    }

    /// What the running tool shows: ghost views, preview dimensions,
    /// guides, picks. Per sheet, sheet millimetres; `true` items are the
    /// ghost's fill boxes.
    pub fn preview(&self) -> Preview {
        let mut out = Preview::default();
        let Some(p) = self.cursor else {
            return out;
        };
        let d = &self.drawing;
        // a sketch tool says where what it draws belongs
        if self.sketching()
            && let Some(h) = &self.sketch
        {
            let placement = match h.of {
                cad_drawing::sketches::SketchOf::View(v) => Placement::View(v),
                cad_drawing::sketches::SketchOf::Sheet(s) => Placement::Sheet(s),
            };
            // on the lit view box's corner (clear of the tool's readouts
            // round the pointer); on a sheet, below right of the pointer
            let k = 1.0 / self.camera.px_per_mm.max(1e-9);
            let at = match h.of {
                cad_drawing::sketches::SketchOf::View(v) => self
                    .view_box(v)
                    .map(|b| self.to_local(h.sheet, b.min))
                    .unwrap_or_else(|| self.to_local(h.sheet, p)),
                cad_drawing::sketches::SketchOf::Sheet(_) => {
                    geom::add(self.to_local(h.sheet, p), [18.0 * k, 52.0 * k])
                }
            };
            out.labels.push((h.sheet, at, placement_text(d, placement)));
            out.items.extend(self.sketch_dimension_preview(h));
        }
        match &self.tool {
            Some(Tool::FlatView { body }) => {
                if let (Some(model), Some(sheet)) = (self.model_for_new_view(), self.sheet_near(p))
                {
                    let scale = self.scale_for_flat(model, body, sheet).value();
                    let at = self.flat_origin(model, body, sheet, p, scale);
                    out.ghost(
                        sheet,
                        self.cached_flat(model, body),
                        ViewXform {
                            origin: at,
                            scale,
                            turn: 0.0,
                        },
                        words::FLAT_PATTERN.text(),
                        None,
                    );
                }
            }
            Some(Tool::ModelView { orient }) => {
                if let (Some(model), Some(sheet)) = (self.model_for_new_view(), self.sheet_near(p))
                {
                    let scale = self.scale_for_view(model, *orient, sheet).value();
                    let r = self.cached(model, &orient.frame(), None);
                    let at = self.origin_for(model, &orient.frame(), None, sheet, p, scale);
                    let est = self.view_extent(model, &orient.frame());
                    out.ghost(
                        sheet,
                        r,
                        ViewXform {
                            origin: at,
                            scale,
                            turn: 0.0,
                        },
                        &words::name_view(orient.shown()).to_string(),
                        est,
                    );
                }
            }
            Some(Tool::Projected {
                parent: Some(parent),
                aligned,
            }) => {
                if let Some(dir) = self.sector_dir(*parent, p)
                    && let Some((sheet, at, frame)) = self.projected_at(*parent, dir, p, *aligned)
                {
                    let model = d.view(*parent).map(|v| v.model).unwrap_or_default();
                    let scale = d.view_scale(*parent).value();
                    let name = Self::direction_name(&frame);
                    let est = self.view_extent(model, &frame);
                    out.ghost(
                        sheet,
                        self.cached(model, &frame, None),
                        ViewXform {
                            origin: at,
                            scale,
                            turn: 0.0,
                        },
                        &name,
                        est,
                    );
                    if let Some(info) = self.layout.views.get(parent) {
                        out.rays = Some((sheet, info.bounds.center(), dir));
                    }
                }
            }
            Some(Tool::Section {
                parent: Some(parent),
                a,
                b,
                flip,
                aligned,
            }) => {
                let info = self.layout.views.get(parent);
                if let (Some(a0), Some(info)) = (a, info) {
                    let b0 = match b {
                        Some(b) => *b,
                        None => self.cut_point(*parent, p, Some(*a0)).unwrap_or(*a0),
                    };
                    out.lines.push((
                        info.sheet,
                        vec![info.xform.to_sheet(*a0), info.xform.to_sheet(b0)],
                    ));
                    if b.is_some()
                        && let Some((sheet, at, fl)) =
                            self.section_at(*parent, *a0, b0, *flip, *aligned, p)
                    {
                        let model = d.view(*parent).map(|v| v.model).unwrap_or_default();
                        let (frame, mut cut) = section_frame(&d.view_frame(*parent), *a0, b0, fl);
                        cut.parents = d.section_parents(*parent);
                        let scale = d.view_scale(*parent).value();
                        let letter = d.next_letter();
                        let est = self.view_extent(model, &frame);
                        out.ghost(
                            sheet,
                            self.cached(model, &frame, Some(&cut)),
                            ViewXform {
                                origin: at,
                                scale,
                                turn: 0.0,
                            },
                            &words::section_letter_letter(&letter).to_string(),
                            est,
                        );
                    }
                }
            }
            Some(Tool::Detail {
                parent: Some(parent),
                center: Some(c),
                radius,
            }) => {
                if let Some(info) = self.layout.views.get(parent) {
                    let here = info.xform.to_view(self.to_local(info.sheet, p));
                    let r = radius.unwrap_or_else(|| geom::dist(*c, here));
                    out.circles
                        .push((info.sheet, info.xform.to_sheet(*c), r * info.xform.scale));
                    if radius.is_some()
                        && let Some(sheet) = self.sheet_near(p)
                        && let Some(src) = self.cached_for_view(*parent)
                    {
                        let scale = d.view_scale(*parent).value() * 2.0;
                        let at = self.to_local(sheet, p);
                        // turned as the view it enlarges is
                        let x = layout::detail_xform(at, *c, scale, info.xform.turn);
                        out.detail_ghost(
                            sheet,
                            src,
                            x,
                            *c,
                            r,
                            &words::detail_next_letter(&d.next_letter()).to_string(),
                        );
                    }
                }
            }
            Some(Tool::Dimension { .. }) => {
                if let Some((_, kind, view, guide)) = self.dimension_placed(p)
                    && let Some((sheet, items, _)) = self.trial_layout(Placement::View(view), kind)
                {
                    // laid out by the very code that lays out the result
                    out.items.extend(items.into_iter().map(|i| (sheet, i)));
                    out.guides.extend(guide.map(|g| (sheet, g)));
                }
            }
            // the note as it will be, by the code that lays it out, and
            // where it will belong (Tab switches)
            // with no leader yet, the note where a click in empty space
            // puts it; over the model, the edge a leader would take is lit
            // instead
            Some(Tool::Note { tip, .. }) if tip.is_some() || self.hover_pick.is_none() => {
                if let Some((_, placement, note)) = self.note_from(p)
                    && let Some((sheet, items, info)) =
                        self.trial_layout(placement, AnnKind::Note(note))
                {
                    out.items.extend(items.into_iter().map(|i| (sheet, i)));
                    if let Some(b) = info.text_box {
                        out.labels
                            .push((sheet, b.min, placement_text(d, placement)));
                    }
                }
            }
            Some(Tool::HoleCallout { at: Some(_), .. }) => {
                if let Some((placement, note)) = self.hole_note(p)
                    && let Some((sheet, items, _)) =
                        self.trial_layout(placement, AnnKind::Note(note))
                {
                    out.items.extend(items.into_iter().map(|i| (sheet, i)));
                }
            }
            Some(Tool::Revision(_)) => self.preview_revision(&mut out),
            Some(Tool::Symbol(_)) => self.preview_symbol(&mut out),
            // the annotation as it would be on what a click there takes, else
            // on the candidate lit: its place, style and text kept
            Some(Tool::Reattach { ann, index, .. }) => {
                let on = self
                    .hover_pick
                    .clone()
                    .or_else(|| self.reattach_choice().map(|c| c.0));
                if let Some(m) = on
                    && let Some(mut a) = d.annotation(*ann).cloned()
                {
                    if let Some(x) = a.anchors_mut().into_iter().nth(*index) {
                        x.reference.clear();
                        x.element = m.element.clone();
                        x.at = m.at;
                        x.last = Some(m.provisional.clone());
                    }
                    if let Some((sheet, items, _)) = self.trial_layout(a.placement, a.kind) {
                        out.items.extend(items.into_iter().map(|i| (sheet, i)));
                    }
                }
            }
            Some(Tool::Leader { ann: Some(ann) }) => {
                if let Some(info) = self.layout.annotations.get(ann)
                    && let Some(b) = info.text_box
                {
                    out.lines
                        .push((info.sheet, vec![b.center(), self.to_local(info.sheet, p)]));
                }
            }
            _ => {}
        }
        // a section's cut end being dragged: where the cut would run (a new
        // length shows on the line itself)
        if let Some(Drag::Handle {
            grip: Grip::Cut { view, end },
            from,
            now,
        }) = &self.drag
            && let began = self.drag_snapshot.as_ref().unwrap_or(&self.drawing)
            && let Some(to) = self.cut_dragged(began, *view, *end, *from, *now)
            && !to.length
            && let Some(info) = self.layout.views.get(&to.parent)
        {
            out.lines.push((
                info.sheet,
                vec![info.xform.to_sheet(to.a), info.xform.to_sheet(to.b)],
            ));
        }
        if let Some(Tool::Centreline { first: Some(f) }) = &self.tool
            && let Some(info) = self.layout.views.get(&f.view)
        {
            out.lines
                .push((info.sheet, vec![f.point, self.to_local(info.sheet, p)]));
        }
        // a balloon about to be placed, laid out as it will be
        if let Some((sheet, items)) = self.balloon_preview(p) {
            out.items.extend(items.into_iter().map(|i| (sheet, i)));
        }
        out
    }

    /// The picks a dimension tool holds, to light them.
    pub fn picked(&self) -> Vec<ModelPick> {
        match &self.tool {
            Some(Tool::Dimension { picks, .. }) => picks.clone(),
            Some(Tool::Centreline { first: Some(f) })
            | Some(Tool::Intersection { first: Some(f) }) => {
                vec![f.clone()]
            }
            Some(Tool::Note {
                tip: Some((_, _, Some(m))),
                ..
            }) => vec![m.clone()],
            Some(Tool::HoleCallout { at: Some(on), .. }) => vec![on.pick.clone()],
            // the candidate OK would take, lit while nothing is hovered
            Some(Tool::Reattach { .. }) if self.hover_pick.is_none() => {
                self.reattach_choice().map(|c| c.0).into_iter().collect()
            }
            _ => vec![],
        }
    }

    /// The tool's steps, for its panel: text and whether done.
    pub fn steps(&self) -> Vec<(String, bool)> {
        let d = &self.drawing;
        let vname = |v: &Option<ViewId>| v.and_then(|v| d.view(v)).map(|v| v.name.clone());
        match &self.tool {
            None => vec![],
            Some(Tool::FlatView { .. }) => {
                vec![(words::CLICK_ON_THE_SHEET_TO_PLACE.text().into(), false)]
            }
            Some(Tool::TemplateMark { kind, first }) => vec![
                (
                    words::click_one_corner_of_the_title(kind.title()).to_string(),
                    first.is_some(),
                ),
                (
                    words::CLICK_THE_OPPOSITE_CORNER_IT_SNAPS.text().into(),
                    false,
                ),
            ],
            Some(Tool::ModelView { orient }) => match self
                .model_for_new_view()
                .and_then(|m| d.models.iter().find(|x| x.id == m))
            {
                Some(m) => vec![
                    (words::model_label(&m.label).to_string(), true),
                    (words::orientation_name(orient.shown()).to_string(), true),
                    (words::CLICK_ON_THE_SHEET_TO_PLACE_2.text().into(), false),
                ],
                None => vec![(words::PICK_THE_PART_TO_DRAW.text().into(), false)],
            },
            Some(Tool::Projected { parent, .. }) => match vname(parent) {
                Some(n) => vec![
                    (words::from_n(&n).to_string(), true),
                    (words::MOVE_AROUND_IT_TO_CHOOSE_CLICK.text().into(), false),
                ],
                None => vec![(words::CLICK_THE_VIEW_TO_PROJECT_FROM.text().into(), false)],
            },
            Some(Tool::Section { parent, a, b, .. }) => {
                let mut s = vec![match vname(parent) {
                    Some(n) => (words::cutting_n(&n).to_string(), true),
                    None => (words::CLICK_IN_THE_VIEW_TO_CUT.text().into(), false),
                }];
                if parent.is_some() {
                    s.push(match a {
                        Some(_) => (words::START_OF_THE_CUT_LINE.text().into(), true),
                        None => (words::CLICK_WHERE_THE_CUT_LINE_STARTS.text().into(), false),
                    });
                }
                if a.is_some() {
                    s.push(match b {
                        Some(_) => (words::END_OF_THE_CUT_LINE.text().into(), true),
                        None => (
                            words::CLICK_WHERE_IT_ENDS_SHIFT_STRAIGHT.text().into(),
                            false,
                        ),
                    });
                }
                if b.is_some() {
                    let l = d.next_letter();
                    s.push((words::click_to_place_section_l_l(&l).to_string(), false));
                }
                s
            }
            Some(Tool::Detail {
                parent,
                center,
                radius,
            }) => {
                let mut s = vec![match vname(parent) {
                    Some(n) => (words::in_n(&n).to_string(), true),
                    None => (words::CLICK_THE_CENTRE_OF_WHAT_TO.text().into(), false),
                }];
                if parent.is_some() {
                    s.push(match center {
                        Some(_) => (words::CENTRE.text().into(), true),
                        None => (words::CLICK_THE_CENTRE.text().into(), false),
                    });
                }
                if center.is_some() {
                    s.push(match radius {
                        Some(_) => (words::RADIUS.text().into(), true),
                        None => (words::CLICK_THE_RADIUS.text().into(), false),
                    });
                }
                if radius.is_some() {
                    s.push((
                        words::click_to_place_detail_next_letter(&d.next_letter()).to_string(),
                        false,
                    ));
                }
                s
            }
            Some(Tool::Dimension {
                mode,
                picks,
                diameter,
                reflex,
                ..
            }) => {
                let mut s: Vec<(String, bool)> = picks
                    .iter()
                    .map(|m| {
                        let what = match m.kind {
                            PickKind::Vertex => match m.at {
                                AnchorAt::Quadrant(_) => words::EXTREME.text().to_owned(),
                                AnchorAt::Start | AnchorAt::End => words::ARC_END.text().to_owned(),
                                _ => words::POINT.text().to_owned(),
                            },
                            PickKind::Centre => words::CIRCLE_CENTRE.text().to_owned(),
                            PickKind::Edge if m.at == AnchorAt::Silhouette => {
                                words::OUTLINE.text().into()
                            }
                            PickKind::Edge => match m.curve {
                                Some(Curve2::Circle { .. }) => words::CIRCLE.text().into(),
                                Some(Curve2::Arc { .. }) => words::ARC.text().into(),
                                _ => words::EDGE.text().into(),
                            },
                        };
                        let view = d.view(m.view).map(|v| v.name.clone()).unwrap_or_default();
                        (words::what_of_view(&view, &what).to_string(), true)
                    })
                    .collect();
                let ready = self
                    .dimension_from(*mode, &alone(*mode, picks), *diameter, *reflex)
                    .is_some();
                let projecting = self
                    .cursor
                    .and_then(|p| self.view_at(p))
                    .is_some_and(|v| self.projecting(v));
                s.push(if ready {
                    (words::CLICK_TO_PLACE_OR_ANOTHER_EDGE.text().into(), false)
                } else if picks.is_empty() && projecting {
                    (PROJECTING_WAITS.text().into(), false)
                } else if picks.is_empty() {
                    (words::CLICK_AN_EDGE_A_POINT_OR.text().into(), false)
                } else {
                    (words::CLICK_THE_SECOND_EDGE_OR_POINT.text().into(), false)
                });
                s
            }
            Some(Tool::Note { tip, .. }) => match tip {
                None => vec![(words::CLICK_AN_EDGE_FOR_A_LEADER.text().into(), false)],
                Some((_, _, model)) => vec![
                    (words::LEADER.text().into(), true),
                    (
                        if model.is_some() {
                            words::CLICK_WHERE_THE_TEXT_GOES_IN.text().into()
                        } else {
                            words::CLICK_WHERE_THE_TEXT_GOES_TAB.text().into()
                        },
                        false,
                    ),
                ],
            },
            Some(Tool::Leader { ann: None }) => vec![
                (words::CLICK_THE_NOTE_TO_ADD_A.text().into(), false),
                (words::CLICK_WHAT_IT_POINTS_AT_OR.text().into(), false),
            ],
            Some(Tool::Leader { .. }) => vec![
                (words::NOTE.text().into(), true),
                (words::CLICK_WHAT_THE_NEW_LEADER_POINTS.text().into(), false),
            ],
            Some(Tool::HoleCallout { at, .. }) => match at {
                None => vec![(words::SELECT_THE_EDGE_OF_A_HOLE.text().into(), false)],
                Some(on) => vec![
                    (words::HOLE.text().into(), true),
                    (
                        if on.callout.is_some() {
                            words::CLICK_WHERE_THE_TEXT_GOES_IN.text().into()
                        } else {
                            words::READING_THE_HOLE.text().into()
                        },
                        false,
                    ),
                ],
            },
            Some(Tool::CentreMark) => vec![(words::CLICK_CIRCLES_AND_ARCS.text().into(), false)],
            Some(Tool::Centreline { first }) => match first {
                None => vec![(words::CLICK_THE_FIRST_CIRCLE_OR_EDGE.text().into(), false)],
                Some(_) => vec![
                    (words::FIRST.text().into(), true),
                    (words::CLICK_THE_SECOND.text().into(), false),
                ],
            },
            Some(Tool::Intersection { first }) => match first {
                None => vec![(words::CLICK_THE_FIRST_STRAIGHT_EDGE.text().into(), false)],
                Some(_) => vec![
                    (words::FIRST_EDGE.text().into(), true),
                    (words::CLICK_THE_EDGE_IT_MEETS_IN.text().into(), false),
                ],
            },
            Some(Tool::Reattach { ann, index, .. }) => {
                let mut steps = vec![(
                    words::was_index(&self.reattach_was(*ann, *index)).to_string(),
                    true,
                )];
                let ask = self.reattach_ask(*ann);
                steps.push(match self.reattach_choice() {
                    Some((_, at, n)) => (
                        words::ask_or_ok_for_the_one(ask, &(at + 1), &n).to_string(),
                        false,
                    ),
                    None => (ask.text().to_owned(), false),
                });
                steps
            }
            Some(Tool::Balloon { pick }) => {
                let step = self.balloon_step().unwrap_or_default();
                match pick {
                    None => vec![(step, false)],
                    Some(_) => vec![(words::COMPONENT.text().into(), true), (step, false)],
                }
            }
            Some(Tool::AutoBalloon) => vec![(
                assembly_words::CLICK_THE_VIEW_TO_BALLOON.text().into(),
                false,
            )],
            Some(Tool::Revision(t)) => {
                let form = crate::drawing_revisions::words::TYPE_WHAT_CHANGED.text();
                vec![(t.step().unwrap_or(form).to_owned(), false)]
            }
            Some(Tool::Symbol(t)) => vec![(t.step().to_owned(), false)],
            Some(Tool::Grab(..)) => vec![(words::CLICK_TO_PUT_IT_DOWN.text().into(), false)],
        }
    }

    /// What a pick names in a tool's box: its kind and its view
    /// ("Circle of Drawing View1"), never the engine's numbering.
    fn pick_what(&self, m: &ModelPick) -> (String, String) {
        let what = match m.kind {
            PickKind::Vertex => match m.at {
                AnchorAt::Quadrant(_) => words::EXTREME.text(),
                AnchorAt::Start | AnchorAt::End => words::ARC_END.text(),
                _ => words::POINT.text(),
            },
            PickKind::Centre => words::CIRCLE_CENTRE.text(),
            PickKind::Edge if m.at == AnchorAt::Silhouette => words::OUTLINE.text(),
            PickKind::Edge => match m.curve {
                Some(Curve2::Circle { .. }) => words::CIRCLE.text(),
                Some(Curve2::Arc { .. }) => words::ARC.text(),
                _ => words::EDGE.text(),
            },
        };
        let view = self
            .drawing
            .view(m.view)
            .map(|v| v.name.clone())
            .unwrap_or_default();
        (what.to_owned(), view)
    }

    /// Picks' names in a box: by kind and view, numbered in pick order
    /// where the box holds more than one of a kind in a view.
    fn pick_labels(&self, picks: &[&ModelPick]) -> Vec<String> {
        let whats: Vec<(String, String)> = picks.iter().map(|m| self.pick_what(m)).collect();
        let mut seen: HashMap<&(String, String), usize> = HashMap::new();
        whats
            .iter()
            .map(|w| {
                let total = whats.iter().filter(|x| *x == w).count();
                let n = seen.entry(w).or_default();
                *n += 1;
                if total > 1 {
                    words::w_n_of_w2(&n, &w.0, &w.1).to_string()
                } else {
                    words::w_of_w2(&w.0, &w.1).to_string()
                }
            })
            .collect()
    }

    /// The running tool's inputs as its panel's pick boxes show them
    /// (as a part's tools): each with what was picked into it, ringed while
    /// clicks go into it. A drawing tool's inputs come in order (a view,
    /// then points in it), so the box ringed is the first not filled.
    pub fn tool_inputs(&self) -> Vec<ToolInput> {
        let d = &self.drawing;
        let view_entry = |v: &Option<ViewId>| {
            v.and_then(|v| d.view(v))
                .map(|x| InputEntry::new(x.name.clone()))
                .into_iter()
                .collect::<Vec<_>>()
        };
        let Some(tool) = &self.tool else {
            return Vec::new();
        };
        match tool {
            Tool::ModelView { .. } | Tool::FlatView { .. } | Tool::Grab(..) => Vec::new(),
            Tool::Revision(t) => t.inputs(),
            Tool::Symbol(t) => t.inputs(),
            // a template's own mark: two corners of its box
            Tool::TemplateMark { kind, first } => vec![ToolInput {
                id: "box",
                title: words::ITS_BOX.text(),
                entries: Vec::new(),
                active: true,
                waiting: match first {
                    None => words::click_one_corner_of_the_title_2(kind.title()).to_string(),
                    Some(_) => words::CLICK_THE_OPPOSITE_CORNER.text().to_owned(),
                },
                idle: "",
            }],
            Tool::Projected { parent, .. } => vec![ToolInput {
                id: "view",
                title: words::PROJECT_FROM.text(),
                entries: view_entry(parent),
                active: parent.is_none(),
                waiting: words::CLICK_THE_VIEW_TO_PROJECT_FROM.text().into(),
                idle: words::NONE_YET.text(),
            }],
            Tool::Section { parent, a, b, .. } => {
                let mut cut = Vec::new();
                if a.is_some() {
                    cut.push(InputEntry::new(words::START.text()));
                }
                if b.is_some() {
                    cut.push(InputEntry::new(words::END.text()));
                }
                vec![
                    ToolInput {
                        id: "view",
                        title: words::VIEW_TO_CUT.text(),
                        entries: view_entry(parent),
                        active: parent.is_none(),
                        waiting: words::CLICK_IN_THE_VIEW_TO_CUT.text().into(),
                        idle: words::NONE_YET.text(),
                    },
                    ToolInput {
                        id: "cut",
                        title: words::CUT_LINE.text(),
                        entries: cut,
                        active: parent.is_some() && b.is_none(),
                        waiting: if a.is_some() {
                            words::CLICK_WHERE_IT_ENDS_SHIFT_STRAIGHT.text().into()
                        } else {
                            words::CLICK_WHERE_THE_CUT_LINE_STARTS.text().into()
                        },
                        idle: words::ITS_TWO_ENDS_IN_THE_VIEW.text(),
                    },
                ]
            }
            Tool::Detail {
                parent,
                center,
                radius,
            } => {
                let mut circle = Vec::new();
                if center.is_some() {
                    circle.push(InputEntry::new(words::CENTRE.text()));
                }
                if let Some(r) = radius {
                    circle.push(InputEntry::new(
                        words::radius_show(d.units().show(*r, Quantity::Length)).to_string(),
                    ));
                }
                vec![
                    ToolInput {
                        id: "view",
                        title: words::VIEW_TO_ENLARGE.text(),
                        entries: view_entry(parent),
                        active: parent.is_none(),
                        waiting: words::CLICK_THE_CENTRE_OF_WHAT_TO.text().into(),
                        idle: words::NONE_YET.text(),
                    },
                    ToolInput {
                        id: "circle",
                        title: words::CIRCLE.text(),
                        entries: circle,
                        active: parent.is_some() && radius.is_none(),
                        waiting: if center.is_some() {
                            words::CLICK_THE_RADIUS.text().into()
                        } else {
                            words::CLICK_THE_CENTRE.text().into()
                        },
                        idle: words::ITS_CENTRE_AND_RADIUS_IN_THE.text(),
                    },
                ]
            }
            Tool::Dimension { picks, .. } => {
                let labels = self.pick_labels(&picks.iter().collect::<Vec<_>>());
                vec![ToolInput {
                    id: "picks",
                    title: words::DIMENSION.text(),
                    entries: labels.into_iter().map(InputEntry::new).collect(),
                    active: true,
                    waiting: words::CLICK_AN_EDGE_A_POINT_OR.text().into(),
                    idle: words::NONE_YET.text(),
                }]
            }
            Tool::Note { tip, .. } => {
                let entries = match tip {
                    Some((_, _, Some(m))) => self.pick_labels(&[m]),
                    _ => Vec::new(),
                };
                vec![ToolInput {
                    id: "leader",
                    title: words::LEADER.text(),
                    entries: entries.into_iter().map(InputEntry::new).collect(),
                    active: tip.is_none(),
                    waiting: words::CLICK_AN_EDGE_FOR_A_LEADER.text().into(),
                    idle: words::NONE.text(),
                }]
            }
            Tool::Leader { ann } => {
                let note = ann
                    .and_then(|a| d.annotation(a))
                    .map(|a| InputEntry::new(self.row_label(Node::Ann(a.id))));
                vec![
                    ToolInput {
                        id: "note",
                        title: words::NOTE.text(),
                        entries: note.into_iter().collect(),
                        active: ann.is_none(),
                        waiting: words::CLICK_THE_NOTE_TO_ADD_A.text().into(),
                        idle: words::NONE_YET.text(),
                    },
                    ToolInput {
                        id: "tip",
                        title: words::POINTS_AT.text(),
                        entries: Vec::new(),
                        active: ann.is_some(),
                        waiting: words::CLICK_WHAT_THE_NEW_LEADER_POINTS_2.text().into(),
                        idle: words::ONCE_THE_NOTE_IS_PICKED.text(),
                    },
                ]
            }
            Tool::HoleCallout { at, refused } => vec![ToolInput {
                id: "hole",
                title: words::HOLE.text(),
                entries: at
                    .iter()
                    .flat_map(|on| self.pick_labels(&[&on.pick]))
                    .map(InputEntry::new)
                    .collect(),
                active: at.is_none(),
                waiting: if *refused {
                    words::CALLOUTS_GO_ON_HOLES.text().into()
                } else {
                    words::SELECT_THE_EDGE_OF_A_HOLE.text().into()
                },
                idle: words::NONE_YET.text(),
            }],
            Tool::CentreMark => vec![ToolInput {
                id: "round",
                title: words::CIRCLES_AND_ARCS.text(),
                entries: Vec::new(),
                active: true,
                waiting: words::CLICK_CIRCLES_AND_ARCS_EACH_GETS.text().into(),
                idle: words::NONE_YET.text(),
            }],
            Tool::Centreline { first } | Tool::Intersection { first } => {
                let entries = first
                    .as_ref()
                    .map(|m| self.pick_labels(&[m]))
                    .unwrap_or_default();
                let centreline = matches!(tool, Tool::Centreline { .. });
                vec![ToolInput {
                    id: "picks",
                    title: if centreline {
                        words::CIRCLES_OR_EDGES.text()
                    } else {
                        words::STRAIGHT_EDGES.text()
                    },
                    entries: entries.into_iter().map(InputEntry::new).collect(),
                    active: true,
                    waiting: match (centreline, first.is_some()) {
                        (true, false) => words::CLICK_THE_FIRST_CIRCLE_OR_EDGE.text().into(),
                        (true, true) => words::CLICK_THE_SECOND.text().into(),
                        (false, false) => words::CLICK_THE_FIRST_STRAIGHT_EDGE.text().into(),
                        (false, true) => words::CLICK_THE_EDGE_IT_MEETS_IN.text().into(),
                    },
                    idle: words::NONE_YET.text(),
                }]
            }
            Tool::Reattach { ann, index, .. } => {
                let was = self.reattach_was(*ann, *index);
                let what = d
                    .annotation(*ann)
                    .and_then(|a| a.anchors().get(*index).copied())
                    .and_then(|x| x.last.as_ref().map(|g| pick::describe(g, x.at, d.units())))
                    .unwrap_or_else(|| words::WHAT_IT_MEASURED_2.text().into());
                let lost = self.lost().contains(ann);
                let mut label = what;
                if let Some(c) = label.get_mut(0..1) {
                    c.make_ascii_uppercase();
                }
                let entry = InputEntry {
                    label,
                    lost: lost.then(|| words::was_was_click_what_it_measures(&was)),
                    removable: false,
                };
                vec![ToolInput {
                    id: "reference",
                    title: words::REFERENCE.text(),
                    entries: vec![entry],
                    active: true,
                    waiting: self.reattach_ask(*ann).text().into(),
                    idle: words::NONE_YET.text(),
                }]
            }
            Tool::AutoBalloon => vec![ToolInput {
                id: "view",
                title: assembly_words::VIEW.text(),
                entries: vec![],
                active: true,
                waiting: assembly_words::CLICK_THE_VIEW_TO_BALLOON.text().into(),
                idle: "",
            }],
            Tool::Balloon { pick } => {
                let entries = pick
                    .as_ref()
                    .map(|(v, comp, ..)| InputEntry::new(self.component_display(*v, comp)))
                    .into_iter()
                    .collect();
                vec![ToolInput {
                    id: "component",
                    title: words::COMPONENT.text(),
                    entries,
                    active: pick.is_none(),
                    waiting: words::CLICK_A_COMPONENTS_EDGE_IN_A.text().into(),
                    idle: words::NONE_YET.text(),
                }]
            }
        }
    }

    /// What the next click does, for the panel under its boxes: the last
    /// of the tool's steps (where it is placed, the second pick), unless
    /// an empty box taking clicks says it already.
    pub fn tool_next(&self) -> Option<String> {
        if self
            .tool_inputs()
            .iter()
            .any(|i| i.active && i.entries.is_empty())
        {
            return None;
        }
        self.steps().into_iter().rev().find(|s| !s.1).map(|s| s.0)
    }

    /// A pick taken out of a running tool's box by its × (`index`), or
    /// the box clicked to pick into it again (`None`: all of it). What
    /// was picked after it in order goes too: a cut line's ends are in
    /// its view, a detail's circle too.
    pub fn tool_unpick(&mut self, input: &str, index: Option<usize>) {
        let Some(tool) = &mut self.tool else { return };
        let all = index.is_none();
        let i = index.unwrap_or(0);
        match (tool, input) {
            (Tool::Projected { parent, .. }, "view") => *parent = None,
            (Tool::Section { parent, a, b, .. }, "view") => {
                *parent = None;
                *a = None;
                *b = None;
            }
            (Tool::Section { a, b, .. }, "cut") => {
                if all || i == 0 {
                    *a = None;
                }
                *b = None;
            }
            (
                Tool::Detail {
                    parent,
                    center,
                    radius,
                },
                "view",
            ) => {
                *parent = None;
                *center = None;
                *radius = None;
            }
            (Tool::Detail { center, radius, .. }, "circle") => {
                if all || i == 0 {
                    *center = None;
                }
                *radius = None;
            }
            (Tool::Dimension { picks, .. }, "picks") => {
                if all {
                    picks.clear();
                } else if i < picks.len() {
                    picks.remove(i);
                }
            }
            (Tool::Note { tip, .. }, "leader") => *tip = None,
            (Tool::HoleCallout { at, .. }, "hole") => *at = None,
            (Tool::Leader { ann }, "note") => *ann = None,
            (Tool::Centreline { first } | Tool::Intersection { first }, "picks") => *first = None,
            (Tool::Balloon { pick }, "component") => *pick = None,
            (Tool::Revision(t), "around") => t.made.clear(),
            (Tool::Symbol(t), "on") => t.unpick(),
            _ => return,
        }
        // a sketch's line or circle the tool started from is no longer
        // what it places
        if matches!(input, "view" | "cut" | "circle") {
            self.from_sketch = None;
        }
        self.hover_pick = None;
        self.pump();
    }
}

/// One input of a running drawing tool, as its panel's pick box shows it
/// ([`DrawingEditor::tool_inputs`]).
#[derive(Clone, Debug, PartialEq)]
pub struct ToolInput {
    /// Its name among the tool's: `drawing.tool_unpick {"input", "index"}`
    /// and `drawing.tool_input {"input"}` name it.
    pub id: &'static str,
    /// Its heading.
    pub title: &'static str,
    pub entries: Vec<InputEntry>,
    /// Clicks in the view go into it now: ringed.
    pub active: bool,
    /// What it says empty while it takes clicks, and while another does.
    pub waiting: String,
    pub idle: &'static str,
}

/// Something picked into a drawing tool's box.
#[derive(Clone, Debug, PartialEq)]
pub struct InputEntry {
    pub label: String,
    /// Gone from the model, and what to do (a lost reference re-attached).
    pub lost: Option<cad_words::Text>,
    /// Its × takes it out.
    pub removable: bool,
}

impl InputEntry {
    pub(crate) fn new(label: impl Into<String>) -> Self {
        InputEntry {
            label: label.into(),
            lost: None,
            removable: true,
        }
    }
}

/// "In Drawing View2 · moves with it" or "On Sheet1 · stays put".
/// Where Standard 3 View's top view goes from the front, on the sheet:
/// below it in first angle, above it in third.
fn standard_3_vertical(projection: cad_drawing::standard::Projection) -> [i8; 2] {
    match projection {
        cad_drawing::standard::Projection::Third => [0, 1],
        cad_drawing::standard::Projection::First => [0, -1],
    }
}

pub fn placement_text(d: &Drawing, p: Placement) -> String {
    match p {
        Placement::View(v) => words::in_view_moves_with_it(
            &(d.view(v)
                .map(|v| v.name.as_str())
                .unwrap_or(words::THE_VIEW.text())),
        )
        .to_string(),
        Placement::Sheet(s) => words::on_sheet_stays_put(
            &(d.sheet(s)
                .map(|s| s.name.as_str())
                .unwrap_or(words::THE_SHEET.text())),
        )
        .to_string(),
    }
}

/// What a dimension's `picks` measure as they stand. A circle's extreme or
/// its centre picked alone is the circle: placed in space, its diameter (an
/// arc's radius). The extreme is offered from the first hover, for a dimension
/// to it, and a small hole's centre is all a click on it
/// takes until the sheet is zoomed into.
fn alone(mode: DimMode, picks: &[ModelPick]) -> std::borrow::Cow<'_, [ModelPick]> {
    match picks {
        [m] if (matches!(m.at, AnchorAt::Quadrant(_)) || m.kind == PickKind::Centre)
            && matches!(m.curve, Some(Curve2::Circle { .. } | Curve2::Arc { .. }))
            && matches!(mode, DimMode::Smart | DimMode::Radius | DimMode::Diameter) =>
        {
            std::borrow::Cow::Owned(vec![ModelPick {
                kind: PickKind::Edge,
                at: AnchorAt::Whole,
                ..m.clone()
            }])
        }
        _ => std::borrow::Cow::Borrowed(picks),
    }
}

/// A field's current text, to start editing from.
/// A tolerance as its field reads: `0.1` (±) or `+0.1/-0.05`.
/// What a dimension keeps of typed `text`: nothing (it follows the
/// drawing) when it is blank or the drawing's own template.
fn own_text(d: &Drawing, kind: DimKind, text: &str) -> String {
    let text = text.trim();
    if text.is_empty() || text == cad_drawing::layout::inherited_text(d, kind).trim() {
        String::new()
    } else {
        text.to_owned()
    }
}

/// Millimetres per unit a tolerance is typed and read in:
/// a length's in the drawing's units, kept in millimetres as every
/// length is; an angle's in degrees, as kept.
fn tolerance_per(d: &Drawing, angle: bool) -> f64 {
    if angle {
        1.0
    } else {
        d.units().per(Quantity::Length)
    }
}

/// Whether a drawing sketch's dimension `id` measures an angle.
fn sketch_dim_is_angle(d: &Drawing, of: cad_drawing::sketches::SketchOf, id: u32) -> bool {
    d.sketch(of).is_some_and(|sk| {
        sk.state
            .constraints
            .iter()
            .any(|c| c.id.0 == id && c.kind == cad_protocol::sketch::ConstraintKind::Angle)
    })
}

/// A tolerance as its field reads, `per` millimetres a unit: `0.1` (±)
/// or `+0.1/-0.05`.
fn tolerance_text(t: Tolerance, per: f64) -> String {
    let n = |v: f64| cad_drawing::vars::format_number(v / per, 6, true);
    match t {
        Tolerance::Symmetric { value } => n(value),
        Tolerance::Deviation { upper, lower } => format!("+{}/-{}", n(upper), n(lower)),
        _ => String::new(),
    }
}

/// A typed tolerance, `per` millimetres a unit typed: blank for none,
/// `0.1` (±) or `+0.1/-0.05`.
fn parse_tolerance(text: &str, per: f64) -> Result<Tolerance, cad_words::Text> {
    let t = text.trim().trim_start_matches('±');
    let bad = || words::text_is_not_a_tolerance_write(&text);
    let num = |s: &str| s.trim().trim_end_matches('°').trim().parse::<f64>();
    let tol = if t.is_empty() {
        Tolerance::None
    } else if let Some((u, l)) = t.split_once('/') {
        match (
            num(u.trim().trim_start_matches('+')),
            num(l.trim().trim_start_matches(['-', '−'])),
        ) {
            (Ok(u), Ok(l)) => Tolerance::Deviation { upper: u, lower: l },
            _ => return Err(bad()),
        }
    } else {
        num(t)
            .map(|v| Tolerance::Symmetric { value: v })
            .map_err(|_| bad())?
    };
    Ok(tol.scaled(per))
}

/// A mark of a template's own sheet, by sheet and id.
pub fn own_mark(
    d: &cad_drawing::Drawing,
    sheet: SheetId,
    mark: u32,
) -> Option<&cad_drawing::format::Mark> {
    d.sheet(sheet)?
        .own
        .as_ref()?
        .mark(cad_drawing::format::MarkId(mark))
        .map(|(_, m)| m)
}

pub fn field_text(e: &DrawingEditor, f: &Field) -> String {
    use cad_drawing::model::{AnnKind, ViewScale};
    let d = &e.drawing;
    match f {
        Field::RevisionForm(which) => e.revision_form(which),
        Field::RevisionNext => d.revisions.next_text().to_owned(),
        Field::Symbol(ann, name) => e.symbol_text(*ann, name),
        Field::StyleName(_, n) | Field::StyleFolder(_, n) => n.clone(),
        Field::StyleColor(_, n) => d
            .styles
            .lines
            .iter()
            .find(|x| &x.name == n)
            .and_then(|x| x.color.clone())
            .unwrap_or_default(),
        Field::ItemName(it) => e.row_label(*it),
        Field::Note(a) => match d.annotation(*a).map(|x| &x.kind) {
            Some(AnnKind::Note(n)) => n.text.clone(),
            _ => String::new(),
        },
        // its own height, else what its font style gives
        Field::NoteHeight(a) => match d.annotation(*a).map(|x| &x.kind) {
            Some(AnnKind::Note(n)) => {
                let h = n.height.unwrap_or_else(|| {
                    d.styles
                        .font(n.style.as_deref().unwrap_or(cad_drawing::style::role::TEXT))
                        .height
                });
                number_text(h)
            }
            _ => String::new(),
        },
        // blank while it follows the drawing (the panel's placeholder)
        Field::DimText(a) => match d.annotation(*a).map(|x| &x.kind) {
            Some(AnnKind::Dimension(dim)) => dim.text.clone(),
            _ => String::new(),
        },
        // either side of the value, as the text reads now (its own or the
        // drawing's)
        Field::DimBefore(a) | Field::DimAfter(a) => match d.annotation(*a).map(|x| &x.kind) {
            Some(AnnKind::Dimension(dim)) => {
                let (before, after) = layout::text_around(&layout::template_of(d, dim));
                if matches!(f, Field::DimBefore(_)) {
                    before
                } else {
                    after
                }
            }
            _ => String::new(),
        },
        // blank while the model's value shows
        Field::DimOverride(a) => match d.annotation(*a).map(|x| &x.kind) {
            Some(AnnKind::Dimension(dim)) => dim
                .value_override
                .map(|v| {
                    let angle = matches!(dim.kind, DimKind::Angle { .. });
                    cad_drawing::vars::format_number(v / tolerance_per(d, angle), 6, true)
                })
                .unwrap_or_default(),
            _ => String::new(),
        },
        Field::DimTolerance(a) => match d.annotation(*a).map(|x| &x.kind) {
            Some(AnnKind::Dimension(dim)) => tolerance_text(
                dim.tolerance,
                tolerance_per(d, matches!(dim.kind, DimKind::Angle { .. })),
            ),
            _ => String::new(),
        },
        Field::SketchDimText(of, id) => d
            .sketch(*of)
            .and_then(|s| s.looks.get(id))
            .map(|l| l.text.clone())
            .unwrap_or_default(),
        Field::SketchDimTolerance(of, id) => d
            .sketch(*of)
            .and_then(|s| s.looks.get(id))
            .map(|l| {
                tolerance_text(
                    l.tolerance,
                    tolerance_per(d, sketch_dim_is_angle(d, *of, *id)),
                )
            })
            .unwrap_or_default(),
        Field::SheetField(s, name) => d
            .sheet(*s)
            .and_then(|sh| sh.fields.get(name).cloned())
            .or_else(|| {
                // the sheet's own format's default (ANSI's tolerance is
                // not ISO's)
                d.sheet_format(*s)?
                    .fields
                    .into_iter()
                    .find(|f| &f.name == name)
                    .map(|f| f.default)
            })
            .unwrap_or_default(),
        Field::SheetScale(s) => d
            .sheet(*s)
            .map(|sh| sh.scale.to_string())
            .unwrap_or_default(),
        Field::SheetName(s) => d.sheet(*s).map(|sh| sh.name.clone()).unwrap_or_default(),
        Field::CustomSize(s) => d
            .sheet(*s)
            .map(|sh| format!("{} × {}", sh.size()[0], sh.size()[1]))
            .unwrap_or_default(),
        Field::ViewScale(v) => d
            .view(*v)
            .map(|x| match x.scale {
                ViewScale::Custom(s) => s.to_string(),
                _ => d.view_scale(*v).to_string(),
            })
            .unwrap_or_default(),
        Field::ViewTurn(v) => d
            .view(*v)
            .map(|x| format!("{}°", number_text(x.turn)))
            .unwrap_or_default(),
        Field::TemplateField(sheet, name, prop) => d
            .sheet(*sheet)
            .and_then(|sh| sh.own.as_ref())
            .and_then(|def| def.field(name))
            .map(|x| match prop {
                TemplateProp::Name => x.name.clone(),
                TemplateProp::Label => x.label.clone(),
                TemplateProp::Default => x.default.clone(),
                TemplateProp::Height => number_text(x.height),
                TemplateProp::LabelHeight => number_text(x.label_height),
            })
            .unwrap_or_default(),
        Field::TemplateBorder(sheet, which) => d
            .sheet(*sheet)
            .and_then(|sh| sh.own.as_ref())
            .and_then(|def| match *which {
                "zones" => def.zones.as_ref().map(|z| z.size),
                side => def.border.as_ref().map(|b| match side {
                    "left" => b.margins.left,
                    "top" => b.margins.top,
                    "right" => b.margins.right,
                    _ => b.margins.bottom,
                }),
            })
            .map(number_text)
            .unwrap_or_default(),
        Field::TemplateText("description") => d.description.clone(),
        Field::TemplateText("draft") => d.draft_word(None),
        Field::TemplateText(_) => d.name.clone(),
        Field::VariableName(i) => d
            .variables
            .get(*i)
            .map(|v| v.name.clone())
            .unwrap_or_default(),
        Field::VariableValue(i) => d
            .variables
            .get(*i)
            .map(|v| v.value.clone())
            .unwrap_or_default(),
        Field::ModelProperty(m, k) => d
            .model(*m)
            .and_then(|l| l.properties.get(k).cloned())
            .unwrap_or_default(),
        Field::BomRows(a) => match d.annotation(*a).map(|x| &x.kind) {
            Some(AnnKind::Bom(b)) => b.rows_per_column.map(|n| n.to_string()),
            _ => None,
        }
        .unwrap_or_default(),
        Field::BomCell(a, part, col) => match d.annotation(*a).map(|x| &x.kind) {
            Some(AnnKind::Bom(b)) => {
                let row = d
                    .model(b.model)
                    .map(|l| cad_drawing::bom::rows(&l.components, &b.cells, &b.expanded))
                    .and_then(|rows| rows.into_iter().find(|r| &r.part == part));
                match (row, col) {
                    (Some(r), 1) => r.part_number,
                    (Some(r), _) => r.description,
                    (None, _) => String::new(),
                }
            }
            _ => String::new(),
        },
        Field::DrawingText(which) => match *which {
            "linear_text" => d.settings.linear_text.clone(),
            "angle_text" => d.settings.angle_text.clone(),
            "radius_text" => d.settings.radius_text.clone(),
            "diameter_text" => d.settings.diameter_text.clone(),
            "name" => d.name.clone(),
            _ => String::new(),
        },
        Field::StyleNumber(kind, name, field) => {
            let s = &d.styles;
            let v = match kind {
                StyleKind::Line => {
                    let l = s.line(name);
                    match *field {
                        "dash_scale" => l.dash_scale,
                        _ => l.width,
                    }
                }
                StyleKind::Hatch => {
                    let h = s.hatch(name);
                    match *field {
                        "spacing" => h.spacing,
                        "alternate_angle" => h.alternate_angle,
                        _ => h.angle,
                    }
                }
                StyleKind::Font => {
                    let f = s.font(name);
                    match *field {
                        "width_factor" => f.width_factor,
                        _ => f.height,
                    }
                }
                StyleKind::Dimension => {
                    let x = s.dim(name);
                    match *field {
                        "arrow_length" => x.arrow_length,
                        "arrow_width" => x.arrow_width,
                        "gap" => x.gap,
                        "overshoot" => x.overshoot,
                        "precision" => x.precision.unwrap_or(d.settings.precision) as f64,
                        _ => x.text_height,
                    }
                }
            };
            PAPER.field(v, Quantity::Length)
        }
    }
}

/// Applies a typed value to the drawing. `Some(message)` when it cannot.
pub fn apply_field(d: &mut Drawing, target: &Field, text: &str) -> Option<cad_words::Text> {
    apply_field_at(d, target, text, None)
}

/// [`apply_field`], a view's turn about `pivot` on the sheet (the middle
/// of what it draws) where given.
pub fn apply_field_at(
    d: &mut Drawing,
    target: &Field,
    text: &str,
    pivot: Option<P2>,
) -> Option<cad_words::Text> {
    use cad_drawing::model::{Variable, ViewScale};
    use cad_sketch::tools::FieldKind;
    match target {
        Field::StyleName(kind, name) => {
            if let Err(e) = d.rename_style(*kind, name, text) {
                return Some(e.text());
            }
        }
        Field::StyleFolder(kind, name) => {
            if let Err(e) = d.styles.rename_folder(*kind, name, text) {
                return Some(e.text());
            }
        }
        // blank is the theme's colour again
        Field::StyleColor(_, name) => {
            let t = text.trim();
            let color = if t.is_empty() {
                None
            } else {
                let Some([r, g, b]) = cad_drawing::style::parse_rgb(t) else {
                    return Some(words::A_COLOUR_IS_RRGGBB_LIKE_C62828.into());
                };
                Some(format!("#{r:02x}{g:02x}{b:02x}"))
            };
            if let Some(x) = d.styles.lines.iter_mut().find(|x| &x.name == name) {
                x.color = color;
            }
        }
        // a blank sheet or view name is let go
        Field::ItemName(it) => {
            let _ = d.rename_item(*it, text);
        }
        Field::Note(a) => {
            if let Some(AnnKind::Note(n)) = d.annotation_mut(*a).map(|x| &mut x.kind) {
                n.text = text.to_owned();
            }
        }
        // empty: the font style's height again
        Field::NoteHeight(a) => {
            let t = text.trim();
            let v = if t.is_empty() {
                None
            } else {
                match cad_sketch::entry::parse(t, FieldKind::Length, PAPER) {
                    Ok(v) if v > 0.0 => Some(v.max(0.5)),
                    Ok(_) => return Some(words::A_HEIGHT_IS_MORE_THAN_NOTHING.into()),
                    Err(e) => return Some(e.text()),
                }
            };
            if let Some(AnnKind::Note(n)) = d.annotation_mut(*a).map(|x| &mut x.kind) {
                n.height = v;
            }
        }
        Field::DimText(a) => {
            let kind = match d.annotation(*a).map(|x| &x.kind) {
                Some(AnnKind::Dimension(dim)) => dim.kind,
                _ => return None,
            };
            let own = own_text(d, kind, text);
            if let Some(AnnKind::Dimension(dim)) = d.annotation_mut(*a).map(|x| &mut x.kind) {
                dim.text = own;
            }
        }
        // the value stays the model's between them
        Field::DimBefore(a) | Field::DimAfter(a) => {
            let Some(AnnKind::Dimension(dim)) = d.annotation(*a).map(|x| &x.kind) else {
                return None;
            };
            let kind = dim.kind;
            let (before, after) = layout::text_around(&layout::template_of(d, dim));
            let text = text.trim_end_matches('\n');
            let template = match target {
                Field::DimBefore(_) => format!("{text}{}{after}", layout::DIM_VALUE),
                _ => format!("{before}{}{text}", layout::DIM_VALUE),
            };
            let own = own_text(d, kind, &template);
            if let Some(AnnKind::Dimension(dim)) = d.annotation_mut(*a).map(|x| &mut x.kind) {
                dim.text = own;
            }
        }
        // blank: the model's value again; else a number in the drawing's
        // units (a length) or degrees (an angle), kept as every value is
        Field::DimOverride(a) => {
            let angle = matches!(
                d.annotation(*a).map(|x| &x.kind),
                Some(AnnKind::Dimension(x)) if matches!(x.kind, DimKind::Angle { .. })
            );
            let t = text.trim();
            let value = if t.is_empty() {
                None
            } else {
                // in the drawing's units, a decimal comma taken as a point as
                // it always was here (`Units::read`)
                let q = if angle {
                    Quantity::Angle
                } else {
                    Quantity::Length
                };
                let n = t.trim_end_matches('°').trim().replace(',', ".");
                match d.units().read(&n, q, &NoScope) {
                    Ok(v) if v.is_finite() && v >= 0.0 => Some(v),
                    _ => {
                        return Some(words::t_is_not_a_value_type(&t));
                    }
                }
            };
            if let Some(AnnKind::Dimension(dim)) = d.annotation_mut(*a).map(|x| &mut x.kind) {
                dim.value_override = value;
            }
        }
        Field::DimTolerance(a) => {
            let angle = matches!(
                d.annotation(*a).map(|x| &x.kind),
                Some(AnnKind::Dimension(x)) if matches!(x.kind, DimKind::Angle { .. })
            );
            let tol = match parse_tolerance(text, tolerance_per(d, angle)) {
                Ok(t) => t,
                Err(e) => return Some(e),
            };
            if let Some(AnnKind::Dimension(dim)) = d.annotation_mut(*a).map(|x| &mut x.kind) {
                dim.tolerance = tol;
            }
        }
        Field::SketchDimText(of, id) => {
            let kind = d.sketch(*of).and_then(|sk| {
                let c = sk.state.constraints.iter().find(|c| c.id.0 == *id)?;
                let look = sk.looks.get(id).cloned().unwrap_or_default();
                Some(look.dimension(c.kind, Default::default())?.kind)
            })?;
            let own = own_text(d, kind, text);
            if let Some(sk) = d.sketch_mut(*of) {
                sk.looks.entry(*id).or_default().text = own;
            }
        }
        Field::SketchDimTolerance(of, id) => {
            let per = tolerance_per(d, sketch_dim_is_angle(d, *of, *id));
            let tol = match parse_tolerance(text, per) {
                Ok(t) => t,
                Err(e) => return Some(e),
            };
            if let Some(sk) = d.sketch_mut(*of) {
                sk.looks.entry(*id).or_default().tolerance = tol;
            }
        }
        Field::SheetField(s, name) => {
            if let Some(sh) = d.sheet_mut(*s) {
                if text.is_empty() {
                    sh.fields.remove(name);
                } else {
                    sh.fields.insert(name.clone(), text.to_owned());
                }
            }
        }
        Field::SheetScale(s) => match Scale::parse(text) {
            Some(scale) => {
                if let Some(sh) = d.sheet_mut(*s) {
                    sh.scale = scale;
                }
            }
            None => return Some(words::text_is_not_a_scale_write(&text)),
        },
        Field::SheetName(s) => {
            if let Some(sh) = d.sheet_mut(*s) {
                sh.name = text.to_owned();
            }
        }
        Field::CustomSize(s) => {
            let nums: Vec<f64> = text
                .split(['x', '×', ','])
                .filter(|p| !p.trim().is_empty())
                .filter_map(|p| PAPER.read(p, Quantity::Length, &NoScope).ok())
                .collect();
            let [w, h] = nums[..] else {
                return Some(words::write_the_size_as_width_height(
                    &PAPER.suffix(Quantity::Length),
                ));
            };
            if w < 50.0 || h < 50.0 {
                return Some(words::a_sheet_is_at_least_50(
                    PAPER.show(50.0, Quantity::Length),
                ));
            }
            if let Some(sh) = d.sheet_mut(*s) {
                sh.paper = cad_drawing::standard::Paper::Custom;
                sh.custom = Some([w.max(h), w.min(h)]);
                sh.orientation = if w >= h {
                    cad_drawing::standard::Orientation::Landscape
                } else {
                    cad_drawing::standard::Orientation::Portrait
                };
            }
        }
        Field::ViewScale(v) => {
            let scale = if text.trim().eq_ignore_ascii_case("sheet") || text.trim().is_empty() {
                Some(ViewScale::Sheet)
            } else {
                Scale::parse(text).map(ViewScale::Custom)
            };
            match scale {
                Some(s) => {
                    if let Some(view) = d.view_mut(*v) {
                        view.scale = s;
                    }
                }
                None => return Some(words::text_is_not_a_scale_write_2(&text)),
            }
        }
        // turned on the sheet, counter-clockwise
        Field::ViewTurn(v) => {
            let read = PAPER
                .read(text, Quantity::Angle, &NoScope)
                .ok()
                .or_else(|| text.trim().trim_end_matches('°').trim().parse::<f64>().ok());
            match read.filter(|t| t.is_finite()) {
                Some(t) => layout::turn_view(d, *v, t, pivot),
                None => return Some(words::text_is_not_an_angle_write(&text)),
            }
        }
        // a sheet template's own: a field's name, label
        // and default are the field's on every sheet, as values are kept by
        // name; its sizes are this sheet's
        Field::TemplateField(sheet, name, prop) => {
            let sizes = |t: &str| -> Result<f64, cad_words::Text> {
                match PAPER.read(t, Quantity::Length, &NoScope) {
                    Ok(h) if h >= 0.5 => Ok(h),
                    _ => Err(words::t_is_not_a_text_height(&t)),
                }
            };
            match prop {
                TemplateProp::Name => {
                    let to = text.trim();
                    if to == name {
                        return None;
                    }
                    if !cad_drawing::vars::is_name(to) {
                        return Some(words::to_cannot_be_a_fields_name(&to));
                    }
                    // a sheet with both would have two of one name; a sheet
                    // with only the new name's field joins it, the two then
                    // one field kept by name (a following sheet's named
                    // otherwise, made the first sheet's)
                    if let Some(s) = d.sheets.iter().find(|s| {
                        s.own
                            .as_ref()
                            .is_some_and(|def| def.field(to).is_some() && def.field(name).is_some())
                    }) {
                        return Some(words::name_has_a_field_called_to(&s.name, &to));
                    }
                    for s in &mut d.sheets {
                        if let Some(def) = s.own.as_mut()
                            && def.field(name).is_some()
                        {
                            let _ = def.rename_field(name, to);
                        }
                    }
                }
                TemplateProp::Label | TemplateProp::Default => {
                    for s in &mut d.sheets {
                        if let Some(f) = s.own.as_mut().and_then(|def| def.field_mut(name)) {
                            if *prop == TemplateProp::Label {
                                f.label = text.to_owned();
                            } else {
                                f.default = text.to_owned();
                            }
                        }
                    }
                }
                TemplateProp::Height | TemplateProp::LabelHeight => {
                    let h = match sizes(text) {
                        Ok(h) => h,
                        Err(e) => return Some(e),
                    };
                    let Some(f) = d
                        .sheet_mut(*sheet)
                        .and_then(|s| s.own.as_mut())
                        .and_then(|def| def.field_mut(name))
                    else {
                        return Some(words::this_sheet_has_no_field_name(&name));
                    };
                    if *prop == TemplateProp::Height {
                        f.height = h;
                    } else {
                        f.label_height = h;
                    }
                }
            }
        }
        Field::TemplateBorder(sheet, which) => {
            let v = match PAPER.read(text, Quantity::Length, &NoScope) {
                Ok(v) if (0.0..200.0).contains(&v) => v,
                _ => return Some(words::text_is_not_a_size_on(&text)),
            };
            let Some(def) = d.sheet_mut(*sheet).and_then(|s| s.own.as_mut()) else {
                return Some(words::THAT_SHEET_IS_NOT_A_TEMPLATES.into());
            };
            match *which {
                "zones" => match def.zones.as_mut() {
                    Some(z) if v >= 10.0 => z.size = v,
                    Some(_) => return Some(words::A_ZONE_IS_10_MM_AT.into()),
                    None => {}
                },
                side => {
                    let b = def.border.get_or_insert(cad_drawing::format::Border {
                        margins: cad_drawing::format::Margins::all(10.0),
                        centring_marks: false,
                    });
                    match side {
                        "left" => b.margins.left = v,
                        "top" => b.margins.top = v,
                        "right" => b.margins.right = v,
                        _ => b.margins.bottom = v,
                    }
                }
            }
        }
        Field::TemplateText(which) => {
            let v = text.trim();
            if *which == "description" {
                d.description = v.to_owned();
            } else if *which == "draft" {
                // on every sheet of it; blank, or the usual word: none its
                // own
                let word =
                    (!v.is_empty() && v != cad_drawing::revisions::DRAFT).then(|| v.to_owned());
                for own in d.sheets.iter_mut().filter_map(|s| s.own.as_mut()) {
                    own.draft = word.clone();
                }
            } else if v.is_empty() {
                return Some(words::A_TEMPLATE_NEEDS_A_TITLE.into());
            } else {
                d.name = v.to_owned();
            }
        }
        Field::VariableName(i) => {
            let name = text.trim();
            if !cad_drawing::vars::is_name(name) {
                return Some(words::name_cannot_be_a_name_a(&name));
            }
            let builtin = [
                "dim",
                "dim_unit",
                "date",
                "time",
                "file_name",
                "revision",
                "title",
                "units",
                "sheet_number",
                "sheet_count",
                "sheet_scale",
                "view_name",
                "view_scale",
                "scale",
                "view_label",
                "model_name",
                "projection",
                "drawing_name",
            ];
            if builtin.contains(&name) {
                return Some(words::name_is_built_in_pick_another(&name));
            }
            if d.variables
                .iter()
                .enumerate()
                .any(|(j, v)| j != *i && v.name == name)
            {
                return Some(words::there_is_already_a_variable_called(&name));
            }
            match d.variables.get_mut(*i) {
                Some(v) => {
                    // rename its uses too (decision 5: live text)
                    let old = v.name.clone();
                    v.name = name.to_owned();
                    rename_variable(d, &old, name);
                }
                None => d.variables.push(Variable {
                    name: name.to_owned(),
                    value: String::new(),
                    description: String::new(),
                }),
            }
        }
        Field::VariableValue(i) => {
            if let Some(v) = d.variables.get_mut(*i) {
                v.value = text.to_owned();
            }
        }
        Field::RevisionNext => d.revisions.set_next(text),
        // the tool's (`commit_editing`)
        Field::RevisionForm(_) | Field::Symbol(None, _) => {}
        Field::Symbol(Some(a), name) => {
            if let Some(AnnKind::Symbol(s)) = d.annotation_mut(*a).map(|a| &mut a.kind)
                && let Some(t) = s.what.text_mut(name)
            {
                *t = text.trim().to_owned();
            }
        }
        Field::BomRows(a) => {
            let text = text.trim();
            let n = match text.parse::<u32>() {
                _ if text.is_empty() => None,
                Ok(n) if n > 0 => Some(n),
                _ => return Some(words::TYPE_HOW_MANY_ROWS.into()),
            };
            if let Some(AnnKind::Bom(b)) = d.annotation_mut(*a).map(|x| &mut x.kind) {
                b.rows_per_column = n;
            }
        }
        Field::BomCell(a, part, col) => {
            // what the part says goes back to it: an empty cell, or the
            // part's own name, is no override
            let label = match d.annotation(*a).map(|x| &x.kind) {
                Some(AnnKind::Bom(b)) => d.model(b.model).and_then(|l| {
                    l.components
                        .iter()
                        .find(|c| &c.part == part)
                        .map(|c| c.label.clone())
                }),
                _ => None,
            };
            if let Some(AnnKind::Bom(b)) = d.annotation_mut(*a).map(|x| &mut x.kind) {
                let cells = b.cells.entry(part.clone()).or_default();
                let text = text.trim();
                let value = (!text.is_empty()).then(|| text.to_owned());
                if *col == 1 {
                    cells.part_number = value.filter(|v| Some(v) != label.as_ref());
                } else {
                    cells.description = value;
                }
                if cells.part_number.is_none() && cells.description.is_none() {
                    b.cells.remove(part);
                }
            }
        }
        Field::ModelProperty(m, key) => {
            if let Some(link) = d.models.iter_mut().find(|l| l.id == *m) {
                if text.is_empty() {
                    link.properties.remove(key);
                } else {
                    link.properties.insert(key.clone(), text.to_owned());
                }
            }
        }
        Field::DrawingText(which) => {
            let s = &mut d.settings;
            match *which {
                "linear_text" => s.linear_text = text.to_owned(),
                "angle_text" => s.angle_text = text.to_owned(),
                "radius_text" => s.radius_text = text.to_owned(),
                "diameter_text" => s.diameter_text = text.to_owned(),
                "name" => d.name = text.to_owned(),
                _ => {}
            }
        }
        Field::StyleNumber(kind, name, field) => {
            // empty: back to what the style is based on; otherwise a
            // number, with units and arithmetic (`0.5`, `1/4in`, `2*0.35`)
            let text = text.trim().trim_end_matches('°');
            let v = if text.is_empty() {
                None
            } else {
                let fk = target.number().map(|n| n.1).unwrap_or(FieldKind::Length);
                match cad_sketch::entry::parse(text, fk, PAPER) {
                    Ok(v) => Some(v),
                    Err(e) => return Some(e.text()),
                }
            };
            let st = &mut d.styles;
            match kind {
                StyleKind::Line => {
                    if let Some(s) = st.lines.iter_mut().find(|s| &s.name == name) {
                        match *field {
                            "width" => s.width = v.map(|v| v.max(0.05)),
                            "dash_scale" => s.dash_scale = v.map(|v| v.max(0.1)),
                            _ => {}
                        }
                    }
                }
                StyleKind::Hatch => {
                    if let Some(s) = st.hatches.iter_mut().find(|s| &s.name == name) {
                        match *field {
                            "angle" => s.angle = v,
                            "spacing" => s.spacing = v.map(|v| v.max(0.3)),
                            "alternate_angle" => s.alternate_angle = v,
                            _ => {}
                        }
                    }
                }
                StyleKind::Font => {
                    if let Some(s) = st.fonts.iter_mut().find(|s| &s.name == name) {
                        match *field {
                            "height" => s.height = v.map(|v| v.max(0.5)),
                            "width_factor" => s.width_factor = v.map(|v| v.clamp(0.3, 3.0)),
                            _ => {}
                        }
                    }
                }
                StyleKind::Dimension => {
                    if let Some(s) = st.dims.iter_mut().find(|s| &s.name == name) {
                        match *field {
                            "text_height" => s.text_height = v.map(|v| v.max(0.5)),
                            "arrow_length" => s.arrow_length = v.map(|v| v.max(0.2)),
                            "arrow_width" => s.arrow_width = v.map(|v| v.max(0.1)),
                            "gap" => s.gap = v.map(|v| v.max(0.0)),
                            "overshoot" => s.overshoot = v.map(|v| v.max(0.0)),
                            "precision" => s.precision = v.map(|v| v.clamp(0.0, 6.0) as u8),
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    None
}

/// Renames `{{old}}` to `{{new}}` in every text of the drawing.
fn rename_variable(d: &mut Drawing, old: &str, new: &str) {
    if old.is_empty() {
        return;
    }
    let from = format!("{{{{{old}}}}}");
    let to = format!("{{{{{new}}}}}");
    for a in &mut d.annotations {
        match &mut a.kind {
            AnnKind::Note(n) => n.text = n.text.replace(&from, &to),
            AnnKind::Dimension(dim) => dim.text = dim.text.replace(&from, &to),
            _ => {}
        }
    }
    for s in &mut d.sheets {
        for v in s.fields.values_mut() {
            *v = v.replace(&from, &to);
        }
    }
    for v in &mut d.variables {
        v.value = v.value.replace(&from, &to);
    }
}

/// Where each `{{name}}` is used in the drawing, for Drawing Properties.
pub fn uses_of(d: &Drawing, name: &str) -> usize {
    let n = |t: &str| {
        cad_drawing::vars::names_in(t)
            .iter()
            .filter(|x| *x == name)
            .count()
    };
    let mut count = 0;
    for a in &d.annotations {
        match &a.kind {
            AnnKind::Note(note) => count += n(&note.text),
            AnnKind::Dimension(dim) => count += n(&dim.text),
            _ => {}
        }
    }
    for s in &d.sheets {
        for v in s.fields.values() {
            count += n(v);
        }
    }
    for v in &d.variables {
        count += n(&v.value);
    }
    count
}

/// What a tool shows besides the drawing, per sheet (sheet millimetres).
#[derive(Clone, Debug, Default)]
pub struct Preview {
    /// Display items drawn in the preview colour.
    pub items: Vec<(SheetId, Item)>,
    /// Ghost views: their box (filled), label, and whether their lines are
    /// drawn (else the box alone stands for them, its name in the middle).
    pub ghosts: Vec<(SheetId, Bounds, String, bool)>,
    /// Labels on their own (where a note will belong), at a sheet point.
    pub labels: Vec<(SheetId, P2, String)>,
    /// Thin accent lines.
    pub lines: Vec<(SheetId, Vec<P2>)>,
    /// What it lines up with, drawn as a drag's guides are.
    pub guides: Vec<(SheetId, [P2; 2])>,
    pub circles: Vec<(SheetId, P2, f64)>,
    /// The projected-view gesture: rays from the parent's centre and the
    /// sector chosen.
    pub rays: Option<(SheetId, P2, [i8; 2])>,
}

impl Preview {
    /// A ghost of a view about to be placed: its lines when projected
    /// already, else a box the size the model will be (`est`, its frame).
    fn ghost(
        &mut self,
        sheet: SheetId,
        r: Option<&ProjectResult>,
        x: ViewXform,
        label: &str,
        est: Option<Bounds>,
    ) {
        let Some(r) = r else {
            let b = match est {
                Some(e) => x.bounds_to_sheet(&e),
                None => Bounds::new(x.origin, x.origin).inflate(20.0),
            };
            self.ghosts.push((sheet, b, label.to_owned(), false));
            return;
        };
        let mut b = Bounds::EMPTY;
        for c in r.curves.iter().filter(|c| c.visible) {
            let (pts, _) = layout::curve_on_sheet(&c.curve, &x);
            b = b.union(&Bounds::of(pts.iter().copied()));
            self.items.push((
                sheet,
                Item::Stroke(Stroke {
                    points: pts,
                    exact: None,
                    width: 0.35,
                    dash: None,
                    ink: Ink::Visible,
                    owner: Owner::None,
                    color: None,
                }),
            ));
        }
        if b.is_empty() {
            b = Bounds::new(x.origin, x.origin).inflate(10.0);
        }
        self.ghosts
            .push((sheet, b.inflate(3.0), label.to_owned(), true));
    }

    fn detail_ghost(
        &mut self,
        sheet: SheetId,
        r: &ProjectResult,
        x: ViewXform,
        c: P2,
        radius: f64,
        label: &str,
    ) {
        for cv in r.curves.iter().filter(|c| c.visible) {
            let fine = geom::flatten(&cv.curve, 0.01 / x.scale);
            for piece in geom::clip_to_circle(&fine, c, radius) {
                self.items.push((
                    sheet,
                    Item::Stroke(Stroke {
                        points: piece.into_iter().map(|q| x.to_sheet(q)).collect(),
                        exact: None,
                        width: 0.35,
                        dash: None,
                        ink: Ink::Visible,
                        owner: Owner::None,
                        color: None,
                    }),
                ));
            }
        }
        let center = x.to_sheet(c);
        let rr = radius * x.scale;
        self.circles.push((sheet, center, rr));
        self.ghosts.push((
            sheet,
            Bounds::new(center, center).inflate(rr),
            label.to_owned(),
            true,
        ));
    }
}

/// The pen previews and highlights draw dimensions with (unused fields
/// keep their defaults).
pub fn preview_pen(d: &Drawing) -> Pen {
    let dim = d.styles.default_dim();
    Pen {
        line: d.styles.line(role::ANNOTATION),
        dim,
        ink_line: Ink::Annotation,
        ink_text: Ink::AnnotationText,
        owner: Owner::None,
        dash: None,
    }
}

#[allow(dead_code)]
fn _uses(_: &dims::Drawn) {}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use cad_drawing::standard::{Orientation, Paper, Standard};
    use cad_protocol::methods::drawing::{EdgeClass, ProjectedCurve, ProjectedPoint, Resolved};

    /// A 40 × 20 plate with a Ø10 hole, as the engine would project it
    /// from any direction (the tests do not need the sides to differ).
    fn plate() -> ProjectResult {
        let l = |a: P2, b: P2, e: &str| ProjectedCurve {
            curve: Curve2::Line { start: a, end: b },
            visible: true,
            class: EdgeClass::Sharp,
            source: Some(ElementName(e.into())),
            component: None,
            edge_on: false,
        };
        ProjectResult {
            hidden_left_out: false,
            revision: "1".into(),
            curves: vec![
                l([0.0, 0.0], [40.0, 0.0], "Edge1"),
                l([40.0, 0.0], [40.0, 20.0], "Edge2"),
                l([40.0, 20.0], [0.0, 20.0], "Edge3"),
                l([0.0, 20.0], [0.0, 0.0], "Edge4"),
                ProjectedCurve {
                    curve: Curve2::Circle {
                        center: [20.0, 10.0],
                        radius: 5.0,
                    },
                    visible: true,
                    class: EdgeClass::Sharp,
                    source: Some(ElementName("Edge9".into())),
                    component: None,
                    edge_on: false,
                },
            ],
            points: vec![
                ProjectedPoint {
                    at: [0.0, 0.0],
                    visible: true,
                    source: ElementName("Vertex1".into()),
                    component: None,
                },
                ProjectedPoint {
                    at: [40.0, 0.0],
                    visible: true,
                    source: ElementName("Vertex2".into()),
                    component: None,
                },
            ],
            regions: vec![],
            bends: Vec::new(),
            bounds: [[0.0, 0.0], [40.0, 20.0]],
        }
    }

    fn editor() -> DrawingEditor {
        let mut d = Drawing::new("Plate", "D1", Standard::Iso);
        let m = d.add_model("Plate", "Body".into());
        d.add_sheet(Paper::A3, Orientation::Landscape, Some("iso".into()));
        let mut models = BTreeMap::new();
        models.insert(
            m,
            ModelDoc {
                doc: DocId(1),
                object: "Body".into(),
                generation: 0,
                missing: false,
            },
        );
        let mut e = DrawingEditor::new(DrawingId(1), d, models, System::default());
        e.camera = SheetCamera::new([210.0, 148.0], 3.0);
        e
    }

    /// Answers every projection request with the plate.
    fn serve(e: &mut DrawingEditor) {
        for _ in 0..4 {
            let reqs = e.take_requests();
            if reqs.is_empty() {
                break;
            }
            for r in reqs {
                if let Request::Project {
                    key, generation, ..
                } = r
                {
                    e.on_projected(key, generation, plate());
                }
            }
        }
    }

    /// A tolerance is typed and read in the drawing's units,
    /// kept in millimetres as every length; an angle's in degrees.
    #[test]
    fn a_tolerance_is_typed_in_the_drawings_units() {
        let mut d = editor().drawing;
        d.settings.units = cad_core::units::LengthUnit::In;
        let s = d.sheets[0].id;
        let dim = |kind| {
            AnnKind::Dimension(Dimension {
                kind,
                anchors: Vec::new(),
                text_at: [0.0, 0.0],
                centred: false,
                beyond: None,
                text: String::new(),
                tolerance: Tolerance::None,
                align: TextAlign::Parallel,
                place: Default::default(),
                arrows_out: false,
                value_override: None,
                far_side: false,
                precision: None,
                style: None,
            })
        };
        let length = d.add_annotation(
            Placement::Sheet(s),
            dim(DimKind::Linear {
                measure: cad_drawing::model::Measure::Auto,
            }),
        );
        let angle = d.add_annotation(
            Placement::Sheet(s),
            dim(DimKind::Angle {
                reflex: false,
                sides: None,
            }),
        );
        let tol = |d: &Drawing, a| match &d.annotation(a).unwrap().kind {
            AnnKind::Dimension(x) => x.tolerance,
            _ => Tolerance::None,
        };
        assert!(apply_field(&mut d, &Field::DimTolerance(length), "+0.01/-0.005").is_none());
        match tol(&d, length) {
            Tolerance::Deviation { upper, lower } => {
                assert!((upper - 0.254).abs() < 1e-12 && (lower - 0.127).abs() < 1e-12)
            }
            other => panic!("{other:?}"),
        }
        let e = DrawingEditor::new(DrawingId(1), d.clone(), BTreeMap::new(), System::default());
        assert_eq!(field_text(&e, &Field::DimTolerance(length)), "+0.01/-0.005");
        assert!(apply_field(&mut d, &Field::DimTolerance(angle), "0.5°").is_none());
        assert_eq!(tol(&d, angle), Tolerance::Symmetric { value: 0.5 });
    }

    /// While a tool runs another waits for its OK or
    /// Cancel, as in a part; the same tool carries on, a dimension tool
    /// changes mode keeping its picks, and the sketcher's tools change
    /// among themselves.
    #[test]
    fn a_running_tool_is_not_replaced_by_another() {
        let refused: Option<Result<(), cad_words::Text>> =
            Some(Err(crate::app_state::FINISH_FIRST.into()));
        let mut e = editor();
        assert_eq!(e.second_tool("drawing.section_view"), None, "nothing runs");
        e.start_dimension(DimMode::Smart);
        for cmd in [
            "drawing.section_view",
            "drawing.detail_view",
            "drawing.projected_view",
            "annotate.note",
            "drawing.grab",
            "drawing.line",
            "sketch.circle",
            "constraint.horizontal",
        ] {
            assert_eq!(e.second_tool(cmd), refused, "{cmd}");
            assert!(e.tool_waits(cmd), "{cmd} greyed");
        }
        assert_eq!(e.second_tool("annotate.radius"), None, "another mode");
        assert_eq!(
            e.second_tool("dimension.measure_horizontal"),
            None,
            "its own keys"
        );
        assert_eq!(e.second_tool("edit.undo"), None, "not a tool");
        e.escape();
        assert!(e.tool.is_none());
        e.start(Tool::Note {
            tip: None,
            on_sheet: false,
        });
        assert_eq!(e.second_tool("annotate.note"), Some(Ok(())), "carries on");
        assert_eq!(e.second_tool("annotate.smart_dimension"), refused);
        e.escape();
        e.start_sketch_tool(crate::app_state::SketchTool::Line)
            .unwrap();
        assert_eq!(e.second_tool("drawing.circle"), None, "as in a part sketch");
        assert_eq!(e.second_tool("annotate.smart_dimension"), refused);
        assert_eq!(e.second_tool("drawing.model_view"), refused);
    }

    #[test]
    fn standard_3_view_waits_for_projections_then_fits_the_sheet() {
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        e.standard_3_view(s);
        assert!(e.drawing.views.is_empty());
        serve(&mut e);
        assert_eq!(e.drawing.views.len(), 3);
        serve(&mut e);
        let l = e.layout();
        for v in &e.drawing.views {
            let info = &l.views[&v.id];
            assert!(info.ready, "{}", v.name);
            assert!(info.bounds.min[0] > 0.0 && info.bounds.max[0] < 420.0);
            assert!(
                info.bounds.max[1] < 297.0 - 40.0,
                "clear of the title block"
            );
        }
        // the plate is small: it is drawn bigger than life
        assert!(e.drawing.sheets[0].scale.value() >= 2.0);
        assert_eq!(e.undo_label(), Some("Standard 3 View"));
        assert!(e.undo());
        assert!(e.drawing.views.is_empty());
    }

    #[test]
    fn undo_back_to_the_saved_step_is_saved_again() {
        // One meaning of unsaved, as a part's
        let mut e = editor();
        let rename = |e: &mut DrawingEditor, n: &str| {
            let n = n.to_owned();
            e.change("Rename", move |d| d.name = n);
        };
        rename(&mut e, "A");
        e.mark_saved();
        assert!(!e.modified);
        rename(&mut e, "B");
        assert!(e.modified);
        e.undo();
        assert!(!e.modified, "back where it was saved");
        e.undo();
        assert!(e.modified, "before the save");
        e.redo();
        assert!(!e.modified);
        // undone past the save and changed: the saved step is gone
        e.undo();
        rename(&mut e, "C");
        e.undo();
        e.redo();
        assert!(e.modified);
        // a change outside the history stays unsaved through undo
        e.mark_saved();
        e.mark_unsaved();
        rename(&mut e, "D");
        e.undo();
        assert!(e.modified);
    }

    #[test]
    fn the_last_sheet_stays_and_says_so() {
        let mut e = editor();
        let first = e.drawing.sheets[0].id;
        e.selection = vec![Sel::Sheet(first)];
        assert!(e.delete_selection());
        assert_eq!(e.drawing.sheets.len(), 1);
        assert!(e.undo_label().is_none(), "no step for nothing");
        let said = e.take_messages();
        assert!(
            said.iter().any(|(m, err)| *err && m.contains("one sheet")),
            "{said:?}"
        );
        // both of two: one goes, one stays
        e.change("Add Sheet", |d| {
            d.add_sheet(Paper::A3, Orientation::Landscape, Some("iso".into()));
        });
        e.selection = e.drawing.sheets.iter().map(|s| Sel::Sheet(s.id)).collect();
        assert!(e.delete_selection());
        assert_eq!(e.drawing.sheets.len(), 1);
        // No views is said as such
        e.toggle_hidden_lines();
        let said = e.take_messages();
        assert!(
            said.iter()
                .any(|(m, _)| m.contains("does not have any views")),
            "{said:?}"
        );
    }

    #[test]
    fn standard_3_view_projects_only_the_three_views_it_places() {
        use cad_drawing::standard::Projection;
        for projection in [Projection::First, Projection::Third] {
            let mut e = editor();
            e.drawing.settings.projection = projection;
            let s = e.drawing.sheets[0].id;
            e.standard_3_view(s);
            let mut asked = 0;
            for _ in 0..4 {
                for r in e.take_requests() {
                    if let Request::Project {
                        key, generation, ..
                    } = r
                    {
                        asked += 1;
                        e.on_projected(key, generation, plate());
                    }
                }
            }
            assert_eq!(e.drawing.views.len(), 3, "{projection:?}");
            assert_eq!(asked, 3, "{projection:?}: one projection a view");
            assert!(e.layout().views.values().all(|i| i.ready));
        }
    }

    /// The plate as the part's mesh gives it (`cad_drawing::quick`):
    /// its lines, naming nothing.
    fn quick_plate() -> ProjectResult {
        let mut r = plate();
        r.revision = "mesh".into();
        for c in &mut r.curves {
            c.source = None;
        }
        r.points.clear();
        r
    }

    /// The mesh's lines asked for: key, generation and pixels.
    fn quick_asks(reqs: &[Request]) -> Vec<(ProjKey, u64, u32)> {
        reqs.iter()
            .filter_map(|r| match r {
                Request::Quick {
                    key,
                    generation,
                    pixels,
                    ..
                } => Some((key.clone(), *generation, *pixels)),
                _ => None,
            })
            .collect()
    }

    fn exact_asks(reqs: &[Request]) -> Vec<(ProjKey, u64)> {
        reqs.iter()
            .filter_map(|r| match r {
                Request::Project {
                    key, generation, ..
                } => Some((key.clone(), *generation)),
                _ => None,
            })
            .collect()
    }

    /// Model View asks the engine for the one orientation
    /// it would place (each was seconds on a big part, all seven queued
    /// ahead of the view placed), and its tiles of the part's mesh, which
    /// show whatever the Quick views setting.
    #[test]
    fn model_view_asks_one_projection_and_tiles_from_the_mesh() {
        let mut e = editor();
        let m = e.drawing.models[0].id;
        e.start(Tool::ModelView {
            orient: Orient::Front,
        });
        e.pump();
        let reqs = e.take_requests();
        assert_eq!(exact_asks(&reqs).len(), 1, "the orientation chosen");
        let tiles = quick_asks(&reqs);
        assert_eq!(tiles.len(), Orient::PICKER.len());
        assert!(tiles.iter().all(|t| t.2 == cad_drawing::quick::TILE_PIXELS));
        for (key, generation, pixels) in tiles {
            e.on_quick(key, generation, pixels, quick_plate());
        }
        e.set_quick_views(false);
        assert!(
            Orient::PICKER
                .iter()
                .all(|o| e.tile(m, &o.frame()).is_some())
        );
        // another orientation: one more of the engine, none of the mesh
        e.next_orientation();
        e.pump();
        let reqs = e.take_requests();
        assert_eq!(exact_asks(&reqs).len(), 1);
        assert!(quick_asks(&reqs).is_empty());
    }

    /// A drawing of one front view of the plate, its projection in.
    fn plate_view() -> (DrawingEditor, ViewId) {
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        let m = e.drawing.models[0].id;
        e.change("Model View", |d| {
            d.add_view(
                s,
                m,
                ViewKind::Model {
                    orient: Orient::Front,
                },
                [100.0, 150.0],
            );
        });
        serve(&mut e);
        let v = e.drawing.views[0].id;
        (e, v)
    }

    /// The drawing opened again from its file, its part open (or not)
    /// and nothing changed in it yet (generation 0), the file's views
    /// seeded as `drawing_files` does.
    fn reopened(e: &DrawingEditor, saved: Vec<SavedView>, missing: bool) -> DrawingEditor {
        let models = e
            .models
            .iter()
            .map(|(id, m)| {
                (
                    *id,
                    ModelDoc {
                        generation: 0,
                        missing,
                        ..m.clone()
                    },
                )
            })
            .collect();
        let mut o = DrawingEditor::new(DrawingId(2), e.drawing.clone(), models, System::default());
        o.camera = e.camera.clone();
        o.seed_saved(saved);
        o
    }

    /// A drawing keeps its views' projections in its file
    /// and opens with them drawn, undimmed, before the engine has said a
    /// word; nothing on them picks, measures or exports until the engine
    /// says the part still has their revision, which it only checks (no
    /// projecting, nor the mesh's lines). Then they are the part's, never
    /// asked again.
    #[test]
    fn a_drawing_opens_with_the_views_its_file_kept() {
        let (e, v) = plate_view();
        let saved = e.saved_views();
        assert_eq!(saved.len(), 1, "one view, one projection");
        assert_eq!(saved[0].result, plate());
        let mut o = reopened(&e, saved, false);
        assert!(o.layout().views[&v].ready, "drawn at once");
        assert!(o.stale_views().is_empty(), "not dimmed");
        assert!(o.projecting(v), "nothing measured on it yet");
        assert!(o.exports_wait(), "nor exported");
        o.pointer_move([120.0, 150.2]);
        assert!(!matches!(o.hover, Some(Sel::Edge(..))), "nor picked");
        let reqs = o.take_requests();
        assert!(quick_asks(&reqs).is_empty(), "no mesh's lines: {reqs:?}");
        let checks: Vec<(ProjKey, u64, Option<String>)> = reqs
            .iter()
            .filter_map(|r| match r {
                Request::Project {
                    key,
                    generation,
                    check,
                    ..
                } => Some((key.clone(), *generation, check.clone())),
                _ => None,
            })
            .collect();
        let Ok([(key, generation, check)]) = <[_; 1]>::try_from(checks) else {
            panic!("one check: {reqs:?}");
        };
        assert_eq!(check.as_deref(), Some("1"), "only checked, by its revision");
        o.on_checked(key, generation, "1".into());
        assert!(!o.projecting(v));
        assert!(!o.exports_wait());
        assert!(o.stale_views().is_empty());
        o.pointer_move([120.0, 150.3]);
        assert!(matches!(o.hover, Some(Sel::Edge(x, _)) if x == v), "picks");
        o.pump();
        assert!(exact_asks(&o.take_requests()).is_empty(), "never projected");
        // the part changes again as it opens (its meshes come): checked
        // again, undimmed meanwhile, not projected
        o.model_changed(DocId(1));
        let reqs = o.take_requests();
        assert!(quick_asks(&reqs).is_empty());
        let checks: Vec<(ProjKey, u64)> = reqs
            .iter()
            .filter_map(|r| match r {
                Request::Project {
                    key,
                    generation,
                    check,
                    ..
                } => {
                    assert_eq!(check.as_deref(), Some("1"), "{reqs:?}");
                    Some((key.clone(), *generation))
                }
                _ => None,
            })
            .collect();
        let Ok([(key, generation)]) = <[_; 1]>::try_from(checks) else {
            panic!("checked again: {reqs:?}");
        };
        assert!(o.stale_views().is_empty());
        o.on_checked(key, generation, "1".into());
        assert!(!o.projecting(v));
        // it saves again as it showed
        assert_eq!(o.saved_views(), e.saved_views());
    }

    /// An opened drawing's views projected anew as its part changed, and each
    /// view that came in fitted the drawing again, undoing every pan and zoom.
    /// Views coming in fit it once, and only where the camera is as the last
    /// fit left it.
    #[test]
    fn views_coming_in_leave_the_camera_where_it_was_moved() {
        let (e, v) = plate_view();
        let mut o = reopened(&e, e.saved_views(), false);
        o.fit(1200.0, 800.0);
        let fitted = o.camera;
        // zoomed in on a corner before the engine answers
        o.camera.zoom_at(4.0, 100.0, 100.0, 1200.0, 800.0);
        let moved = o.camera;
        assert_ne!(moved, fitted);
        let Ok([(key, generation)]) = <[_; 1]>::try_from(exact_asks(&o.take_requests())) else {
            panic!("one check");
        };
        o.on_checked(key, generation, "2".into());
        assert_eq!(o.stale_views(), vec![v]);
        for r in o.take_requests() {
            if let Request::Project {
                key,
                generation,
                check: None,
                state: None,
                ..
            } = r
            {
                let mut anew = plate();
                anew.revision = "2".into();
                o.on_projected(key, generation, anew);
            }
        }
        assert!(o.stale_views().is_empty());
        assert!(!o.fit_pending, "the moved camera is not fitted again");
        assert_eq!(o.camera, moved);
        // not moved: views coming in fit it, once
        let mut p = reopened(&e, e.saved_views(), false);
        p.fit(1200.0, 800.0);
        p.took_lines();
        assert!(
            p.fit_pending,
            "all in, the camera untouched: fitted to them"
        );
        p.fit(1200.0, 800.0);
        p.took_lines();
        assert!(!p.fit_pending, "once, not each time lines come");
    }

    /// The part changed since the drawing was saved: once
    /// the check says so, the file's lines show as a changed part's do
    /// (dimmed, "Updating…") while the engine projects it anew; a part not
    /// open keeps them as a part closed does, and exports them.
    #[test]
    fn a_saved_view_of_a_changed_part_updates() {
        let (e, v) = plate_view();
        let mut o = reopened(&e, e.saved_views(), false);
        let Ok([(key, generation)]) = <[_; 1]>::try_from(exact_asks(&o.take_requests())) else {
            panic!("one check");
        };
        o.on_checked(key, generation, "2".into());
        assert_eq!(o.stale_views(), vec![v]);
        assert_eq!(o.pending_label(v), "Updating…");
        let reqs = o.take_requests();
        let anew: Vec<&Request> = reqs
            .iter()
            .filter(|r| matches!(r, Request::Project { check: None, .. }))
            .collect();
        assert_eq!(anew.len(), 1, "projected anew: {reqs:?}");
        let Request::Project {
            key, generation, ..
        } = anew[0].clone()
        else {
            unreachable!()
        };
        let mut wider = plate();
        wider.revision = "2".into();
        o.on_projected(key, generation, wider);
        assert!(o.stale_views().is_empty());
        assert!(!o.projecting(v));
        assert_eq!(o.saved_views()[0].result.revision, "2");
        // its part not open: the file's lines, kept and exported
        let mut gone = reopened(&e, e.saved_views(), true);
        assert!(gone.layout().views[&v].ready);
        assert!(gone.stale_views().is_empty());
        assert!(!gone.exports_wait());
        assert!(exact_asks(&gone.take_requests()).is_empty());
    }

    /// A view placed shows the part's mesh's lines at once
    /// (dimmed, "Projecting…", picking nothing, not exported) until the
    /// engine's come; after a change, the changed part's ("Updating…").
    /// With Quick views off it waits for the engine's.
    #[test]
    fn a_view_shows_the_meshs_lines_until_the_engines_come() {
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        let m = e.drawing.models[0].id;
        e.change("Model View", |d| {
            d.add_view(
                s,
                m,
                ViewKind::Model {
                    orient: Orient::Front,
                },
                [100.0, 150.0],
            );
        });
        let v = e.drawing.views[0].id;
        let reqs = e.take_requests();
        let Ok([(qk, qg, qp)]) = <[_; 1]>::try_from(quick_asks(&reqs)) else {
            panic!("the view's lines asked of the mesh: {reqs:?}");
        };
        assert_eq!(qp, cad_drawing::quick::VIEW_PIXELS);
        let Ok([(k, g)]) = <[_; 1]>::try_from(exact_asks(&reqs)) else {
            panic!("and of the engine");
        };
        assert!(!e.layout().views[&v].ready);
        e.on_quick(qk, qg, qp, quick_plate());
        assert!(e.layout().views[&v].ready, "drawn at once");
        assert_eq!(e.stale_views(), vec![v]);
        assert_eq!(e.pending_label(v), "Projecting…");
        assert!(e.exports_wait(), "exports wait");
        e.pointer_move([120.0, 150.2]);
        assert!(
            !matches!(e.hover, Some(Sel::Edge(..))),
            "nothing on it picks"
        );
        e.on_projected(k, g, plate());
        assert!(e.stale_views().is_empty());
        assert!(!e.exports_wait());
        e.pointer_move([120.0, 150.3]);
        assert!(matches!(e.hover, Some(Sel::Edge(x, _)) if x == v));
        // the part changes: the changed part's mesh, at once
        e.model_changed(DocId(1));
        let reqs = e.take_requests();
        let Ok([(qk, qg, qp)]) = <[_; 1]>::try_from(quick_asks(&reqs)) else {
            panic!("the changed part's mesh: {reqs:?}");
        };
        assert_eq!(qg, 1);
        e.on_quick(qk, qg, qp, quick_plate());
        assert_eq!(e.pending_label(v), "Updating…");
        assert!(e.exports_wait());
        // off: the engine's as they were, dimmed, until the new ones come;
        // a new view asks nothing of the mesh
        e.set_quick_views(false);
        assert!(!e.exports_wait());
        assert_eq!(e.stale_views(), vec![v]);
        e.take_requests();
        e.change("Model View", |d| {
            d.add_view(
                s,
                m,
                ViewKind::Model {
                    orient: Orient::Top,
                },
                [300.0, 150.0],
            );
        });
        assert!(quick_asks(&e.take_requests()).is_empty());
    }

    /// Standard 3 View lays its views out by the mesh's lines, before the
    /// engine's are in (seconds each on a big part).
    #[test]
    fn standard_3_view_places_from_the_mesh() {
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        e.standard_3_view(s);
        let reqs = e.take_requests();
        assert_eq!(quick_asks(&reqs).len(), 3);
        for (key, generation, pixels) in quick_asks(&reqs) {
            e.on_quick(key, generation, pixels, quick_plate());
        }
        assert_eq!(e.drawing.views.len(), 3);
        assert!(e.layout().views.values().all(|i| i.ready));
    }

    /// An assembly's views wait for the engine: its components' meshes
    /// are not one shape to draw from. So does a part with no mesh.
    #[test]
    fn views_with_no_mesh_wait_for_the_engine() {
        let mut e = editor();
        e.drawing.models[0].assembly = true;
        let v = with_front(&mut e);
        assert!(quick_asks(&e.take_requests()).is_empty());
        assert!(e.layout().views[&v].ready);
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        let m = e.drawing.models[0].id;
        e.change("Model View", |d| {
            d.add_view(
                s,
                m,
                ViewKind::Model {
                    orient: Orient::Front,
                },
                [100.0, 150.0],
            );
        });
        let reqs = e.take_requests();
        e.on_quick_unavailable(
            quick_asks(&reqs)
                .into_iter()
                .map(|(k, g, _)| (k, g))
                .collect(),
        );
        e.pump();
        assert!(quick_asks(&e.take_requests()).is_empty(), "not asked again");
        // Model View's tiles of it are the engine's, every orientation
        e.start(Tool::ModelView {
            orient: Orient::Front,
        });
        e.pump();
        let reqs = e.take_requests();
        assert!(quick_asks(&reqs).is_empty());
        assert_eq!(
            exact_asks(&reqs).len(),
            Orient::PICKER.len() - 1,
            "the front's is in hand"
        );
    }

    fn with_front(e: &mut DrawingEditor) -> ViewId {
        let s = e.drawing.sheets[0].id;
        let m = e.drawing.models[0].id;
        e.change("Model View", |d| {
            d.add_view(
                s,
                m,
                ViewKind::Model {
                    orient: Orient::Front,
                },
                [100.0, 150.0],
            );
        });
        serve(e);
        e.drawing.views[0].id
    }

    #[test]
    fn a_click_takes_one_line_and_blank_space_in_a_view_lets_go() {
        let mut e = editor();
        let v = with_front(&mut e);
        // the plate's bottom edge, at y 150 on the sheet
        e.pointer_move([120.0, 150.2]);
        assert!(matches!(e.hover, Some(Sel::Edge(x, _)) if x == v));
        e.press([120.0, 150.2], false);
        e.release([120.0, 150.2], false, false);
        e.click([120.0, 150.2], false, 1);
        assert!(matches!(e.selection.as_slice(), [Sel::Edge(x, _)] if *x == v));
        // Delete leaves the model's lines alone
        e.delete_selection();
        assert_eq!(e.drawing.views.len(), 1);
        // inside the view, on nothing: deselects, and shows the view's box
        e.pointer_move([110.0, 140.0]);
        assert_eq!(e.hover, None);
        assert_eq!(e.hover_view, Some(v));
        assert!(e.shows_view_grip(v));
        e.click([110.0, 140.0], false, 1);
        assert!(e.selection.is_empty());
        // the grip takes the view
        let g = grip_of(&mut e, v);
        e.click(g, false, 1);
        assert_eq!(e.selection, vec![Sel::View(v)]);
    }

    #[test]
    fn smart_dimension_takes_the_lines_selected_before_it() {
        let mut e = editor();
        let v = with_front(&mut e);
        e.pointer_move([120.0, 150.2]);
        e.click([120.0, 150.2], false, 1);
        e.start_dimension(DimMode::Smart);
        let Some(Tool::Dimension { picks, .. }) = &e.tool else {
            panic!("a dimension tool")
        };
        assert_eq!(picks.len(), 1);
        assert_eq!((picks[0].view, picks[0].element.as_str()), (v, "Edge1"));
    }

    /// A line in `v`'s sketch, hosted and selected as the part sketcher
    /// would leave it.
    fn sketch_line_selected(e: &mut DrawingEditor, v: ViewId, a: P2, b: P2) {
        use cad_drawing::sketches::SketchOf;
        let of = SketchOf::View(v);
        e.change("Line", |d| {
            if let Some(sk) = d.sketch_mut(of) {
                sk.state.geometry.push(cad_protocol::sketch::GeometryItem {
                    id: cad_protocol::sketch::GeoId(0),
                    geometry: cad_sketch::Geometry::Line { start: a, end: b },
                    construction: false,
                });
            }
        });
        let x = e.layout().views[&v].xform;
        let sheet = e.drawing.sheets[0].id;
        e.host_sketch(of, sheet, x);
        if let Some(h) = &mut e.sketch {
            h.editor.select(
                vec![cad_sketch::items::SketchItem::Edge {
                    geo: cad_protocol::sketch::GeoId(0),
                }],
                false,
            );
        }
    }

    #[test]
    fn a_sketch_line_starts_a_section_and_goes_from_the_sketch() {
        let mut e = editor();
        let v = with_front(&mut e);
        sketch_line_selected(&mut e, v, [-5.0, 10.0], [45.0, 10.0]);
        e.start(Tool::Section {
            parent: None,
            a: None,
            b: None,
            flip: false,
            aligned: true,
        });
        assert!(matches!(
            e.tool,
            Some(Tool::Section { parent: Some(p), a: Some(a), b: Some(_), .. }) if p == v && a == [-5.0, 10.0]
        ));
        serve(&mut e);
        e.click([120.0, 60.0], false, 1);
        let reqs = e.take_requests();
        assert_eq!(e.drawing.views.len(), 2);
        assert!(
            reqs.iter().any(|r| matches!(r, Request::SketchSolve { ops, .. }
                if matches!(ops.as_slice(), [cad_protocol::sketch::SketchOp::DeleteGeometry { .. }]))),
            "the line goes from the sketch"
        );
    }

    #[test]
    fn a_box_selects_as_it_grows_across_sheets() {
        let mut e = editor();
        let v = with_front(&mut e);
        e.add_sheet();
        let o2 = e.drawing.sheet_origin(e.drawing.sheets[1].id);
        let m = e.drawing.models[0].id;
        let s2 = e.drawing.sheets[1].id;
        e.change("Model View", |d| {
            d.add_view(
                s2,
                m,
                ViewKind::Model {
                    orient: Orient::Top,
                },
                [100.0, 150.0],
            );
        });
        serve(&mut e);
        let w = e.drawing.views[1].id;
        // a window from above the first view to past the second
        e.press([60.0, 100.0], false);
        e.pointer_move([200.0, 200.0]);
        assert_eq!(e.selection, vec![Sel::View(v)], "live, before release");
        e.pointer_move(geom::add(o2, [200.0, 200.0]));
        e.release(geom::add(o2, [200.0, 200.0]), true, false);
        assert!(e.selection.contains(&Sel::View(v)) && e.selection.contains(&Sel::View(w)));
    }

    fn sheet_note(e: &mut DrawingEditor, at: P2) -> AnnId {
        let s = e.drawing.sheets[0].id;
        let mut id = None;
        e.change("Note", |d| {
            id = Some(d.add_annotation(
                Placement::Sheet(s),
                AnnKind::Note(cad_drawing::model::Note {
                    at,
                    text: "N".into(),
                    leaders: vec![],
                    border: false,
                    style: None,
                    ..Default::default()
                }),
            ))
        });
        id.unwrap()
    }

    fn note_at(e: &DrawingEditor, a: AnnId) -> P2 {
        match &e.drawing.annotation(a).unwrap().kind {
            AnnKind::Note(n) => n.at,
            _ => panic!(),
        }
    }

    #[test]
    fn what_is_selected_moves_together_by_one_offset() {
        let mut e = editor();
        let v = with_front(&mut e);
        let n = sheet_note(&mut e, [300.0, 40.0]);
        e.selection = vec![Sel::View(v), Sel::Ann(n)];
        e.alt = true; // no snapping: the offset is the pointer's
        let g = grip_of(&mut e, v);
        e.press(g, false);
        e.pointer_move(geom::add(g, [10.0, 5.0]));
        e.release(geom::add(g, [10.0, 5.0]), true, false);
        assert_eq!(e.drawing.view(v).unwrap().at, [110.0, 155.0]);
        assert_eq!(note_at(&e, n), [310.0, 45.0]);
        assert_eq!(e.undo_label(), Some("Move Items"));
    }

    #[test]
    fn g_carries_the_selection_and_esc_leaves_no_trace() {
        let mut e = editor();
        let v = with_front(&mut e);
        let n = sheet_note(&mut e, [300.0, 40.0]);
        let undo = e.undo.len();
        e.selection = vec![Sel::View(v), Sel::Ann(n)];
        e.alt = true;
        e.pointer_move([200.0, 200.0]);
        assert!(e.grab());
        e.pointer_move([220.0, 210.0]);
        assert_eq!(note_at(&e, n), [320.0, 50.0]);
        e.escape();
        assert_eq!(e.drawing.view(v).unwrap().at, [100.0, 150.0]);
        assert_eq!(note_at(&e, n), [300.0, 40.0]);
        assert_eq!(e.undo.len(), undo, "a cancelled grab leaves no undo step");
        assert!(e.guides.is_empty() && e.tool.is_none());
        // put down on the next sheet: the view goes to it
        e.add_sheet();
        let s2 = e.drawing.sheets[1].id;
        let o2 = e.drawing.sheet_origin(s2);
        e.selection = vec![Sel::View(v)];
        e.pointer_move([120.0, 140.0]);
        e.grab();
        e.pointer_move(geom::add([120.0, 140.0], o2));
        e.click(geom::add([120.0, 140.0], o2), false, 1);
        assert_eq!(e.drawing.view(v).unwrap().sheet, s2);
        assert_eq!(e.undo_label(), Some("Move View"));
    }

    #[test]
    fn a_placed_dimension_keeps_what_it_measures_when_its_text_moves() {
        let mut e = editor();
        let v = with_front(&mut e);
        // a corner and the hole's centre, diagonally apart: placed above
        // them, Smart measures the horizontal 20
        e.start_dimension(DimMode::Smart);
        e.pointer_move([100.0, 150.0]);
        e.click([100.0, 150.0], false, 1);
        e.pointer_move([120.0, 140.0]);
        e.click([120.0, 140.0], false, 1);
        e.pointer_move([110.0, 110.0]);
        e.click([110.0, 110.0], false, 1);
        let a = e.drawing.annotations.last().unwrap().id;
        let AnnKind::Dimension(dim) = &e.drawing.annotation(a).unwrap().kind else {
            panic!()
        };
        assert_eq!(
            dim.kind,
            DimKind::Linear {
                measure: Measure::Horizontal
            }
        );
        let before = e.layout().annotations[&a].value;
        assert!(
            before.is_some_and(|v| (v - 20.0).abs() < 1e-6),
            "{before:?}"
        );
        // its text dragged out to the side, where Smart would go vertical
        e.tool = None;
        if let Some(AnnKind::Dimension(dim)) = e.drawing.annotation_mut(a).map(|x| &mut x.kind) {
            dim.text_at = [80.0, 5.0];
        }
        e.relayout();
        assert_eq!(e.layout().annotations[&a].value, before);
        let _ = v;
    }

    #[test]
    fn two_edges_selected_make_an_intersection_point_at_once() {
        let mut e = editor();
        let v = with_front(&mut e);
        // the plate's bottom (Edge1) and right side (Edge2), selected
        // first: the point is made at once, where they meet
        e.selection = vec![Sel::Edge(v, 0), Sel::Edge(v, 1)];
        e.start_intersection();
        assert!(e.tool.is_none());
        let a = e.drawing.annotations.last().unwrap().id;
        assert!(matches!(
            e.drawing.annotation(a).unwrap().kind,
            AnnKind::Intersection { .. }
        ));
        assert_eq!(e.selection, vec![Sel::Ann(a)]);
        let at = e.layout().annotations[&a].point.unwrap();
        assert!(geom::dist(at, [140.0, 150.0]) < 1e-6, "{at:?}");
        // parallel edges never meet: nothing is made
        e.start(Tool::Intersection { first: None });
        e.pointer_move([120.0, 150.0]);
        e.click([120.0, 150.0], false, 1);
        e.pointer_move([120.0, 130.0]);
        e.click([120.0, 130.0], false, 1);
        assert_eq!(e.drawing.annotations.len(), 1);
        assert!(e.messages.iter().any(|m| m.0.contains("parallel")));
    }

    /// The tool first or the items first:
    /// a circle selected before Centre Mark gets its mark at once, two
    /// edges before Centreline their centreline, an edge before Note its
    /// leader.
    #[test]
    fn centre_marks_centrelines_and_notes_take_what_was_selected_first() {
        let mut e = editor();
        let v = with_front(&mut e);
        e.selection = vec![Sel::Edge(v, 4)];
        e.start(Tool::CentreMark);
        assert!(matches!(
            e.drawing.annotations.last().map(|a| &a.kind),
            Some(AnnKind::CentreMark { .. })
        ));
        assert!(
            matches!(e.tool, Some(Tool::CentreMark)),
            "still there for more"
        );
        e.tool = None;
        e.selection = vec![Sel::Edge(v, 1), Sel::Edge(v, 3)];
        e.start(Tool::Centreline { first: None });
        assert!(matches!(
            e.drawing.annotations.last().map(|a| &a.kind),
            Some(AnnKind::Centreline { .. })
        ));
        assert_eq!(e.drawing.annotations.len(), 2);
        e.tool = None;
        e.selection = vec![Sel::Edge(v, 0)];
        e.start(Tool::Note {
            tip: None,
            on_sheet: false,
        });
        assert!(matches!(
            &e.tool,
            Some(Tool::Note {
                tip: Some((_, _, Some(_))),
                ..
            })
        ));
    }

    /// Add Leader with no note selected waits for one; Grab with nothing
    /// selected takes what the pointer is on; Break Alignment says what it
    /// needs.
    #[test]
    fn add_leader_grab_and_break_alignment_with_nothing_selected() {
        let mut e = editor();
        let v = with_front(&mut e);
        let s = e.drawing.sheets[0].id;
        let mut a = None;
        e.change("Note", |d| {
            a = Some(d.add_annotation(
                Placement::Sheet(s),
                AnnKind::Note(Note {
                    at: [300.0, 60.0],
                    text: "Note".into(),
                    ..Default::default()
                }),
            ));
        });
        let a = a.unwrap();
        e.start(Tool::Leader { ann: None });
        e.click_leader_note();
        assert!(
            matches!(e.tool, Some(Tool::Leader { ann: None })),
            "not on a note"
        );
        e.hover = Some(Sel::Ann(a));
        e.click_leader_note();
        assert!(matches!(e.tool, Some(Tool::Leader { ann: Some(x) }) if x == a));
        e.tool = None;
        e.selection.clear();
        e.hover = Some(Sel::View(v));
        e.cursor = Some([120.0, 140.0]);
        assert!(e.grab(), "the view under the pointer");
        assert!(matches!(e.tool, Some(Tool::Grab(_))));
        e.tool = None;
        e.selection.clear();
        e.break_alignment();
        assert!(e.messages.iter().any(|m| m.0.contains("Select the views")));
    }

    #[test]
    fn a_view_off_the_paper_picks_as_on_it() {
        // The plate's bottom edge (y 150 from x 100 to
        // 140 on the paper) picks the same with the view 500 mm across
        let mut e = editor();
        let v = with_front(&mut e);
        assert!(matches!(e.owner_under([120.0, 150.0]), Some(Sel::Edge(w, _)) if w == v));
        let at = e.drawing.view(v).unwrap().at;
        e.drawing.move_view(v, geom::add(at, [500.0, 0.0]));
        e.relayout();
        let p = [620.0, 150.0];
        assert!(e.drawing.sheet_at(p).is_none(), "off the paper");
        assert!(matches!(e.owner_under(p), Some(Sel::Edge(w, _)) if w == v));
        assert_eq!(e.view_at([620.0, 140.0]), Some(v));
    }

    #[test]
    fn a_dimensions_text_is_its_own_or_follows_the_drawing() {
        // Blank or the drawing's template keeps it inherited
        let e = editor();
        let angle = DimKind::Angle {
            reflex: false,
            sides: None,
        };
        assert_eq!(own_text(&e.drawing, angle, "  "), "");
        assert_eq!(own_text(&e.drawing, angle, "{{dim}}°"), "");
        assert_eq!(own_text(&e.drawing, angle, "{{dim}}"), "{{dim}}");
        assert_eq!(own_text(&e.drawing, angle, "2X {{dim}}°"), "2X {{dim}}°");
    }

    #[test]
    fn a_dimension_reaches_a_circles_extreme() {
        let mut e = editor();
        with_front(&mut e);
        // the hole (centre 120,140 on the sheet, radius 5): its leftmost
        // point is 15 from the corner at x 100
        e.start_dimension(DimMode::Smart);
        e.pointer_move([100.0, 150.0]);
        e.click([100.0, 150.0], false, 1);
        e.pointer_move([115.0, 140.0]);
        assert!(matches!(
            e.hover_pick.as_ref().map(|m| m.at),
            Some(AnchorAt::Quadrant(2))
        ));
        e.click([115.0, 140.0], false, 1);
        e.pointer_move([107.5, 110.0]);
        e.click([107.5, 110.0], false, 1);
        let a = e.drawing.annotations.last().unwrap().id;
        let AnchorAt::Quadrant(2) = (match &e.drawing.annotation(a).unwrap().kind {
            AnnKind::Dimension(d) => d.anchors[1].at,
            _ => panic!(),
        }) else {
            panic!("the far side, not the centre")
        };
        let v = e.layout().annotations[&a].value;
        assert!(v.is_some_and(|v| (v - 15.0).abs() < 1e-6), "{v:?}");
    }

    #[test]
    fn an_arcs_extreme_alone_placed_in_space_is_its_radius() {
        let mut e = editor();
        let v = with_front(&mut e);
        let arc = Curve2::Arc {
            center: [20.0, 10.0],
            radius: 5.0,
            start: -1.0,
            end: 1.0,
        };
        let extreme = ModelPick {
            view: v,
            component: None,
            kind: PickKind::Vertex,
            element: ElementName("Edge9".into()),
            at: AnchorAt::Quadrant(0),
            point: [125.0, 140.0],
            curve: Some(arc.clone()),
            provisional: cad_drawing::pick::provisional(&e.drawing.view_frame(v), &arc),
        };
        e.start_dimension(DimMode::Smart);
        if let Some(Tool::Dimension { picks, .. }) = &mut e.tool {
            picks.push(extreme);
        }
        let (_, kind, _) = e.dimension_preview([150.0, 120.0]).expect("a radius");
        let AnnKind::Dimension(d) = kind else {
            panic!()
        };
        assert_eq!(d.kind, DimKind::Radius);
        assert_eq!(
            (d.anchors[0].at, d.anchors[0].element.as_str()),
            (AnchorAt::Whole, "Edge9")
        );
    }

    /// At the zoom a sheet shows whole a small hole's centre is
    /// what a click on it takes, its edge too near to be told from it.
    #[test]
    fn a_circles_centre_alone_placed_in_space_is_its_diameter() {
        let mut e = editor();
        with_front(&mut e);
        // the hole: centre 120,140 on the sheet, radius 5
        e.start_dimension(DimMode::Smart);
        e.pointer_move([120.0, 140.0]);
        e.click([120.0, 140.0], false, 1);
        let picks = |e: &DrawingEditor| match &e.tool {
            Some(Tool::Dimension { picks, .. }) => picks.clone(),
            _ => panic!(),
        };
        assert_eq!(picks(&e)[0].kind, PickKind::Centre);
        let (_, kind, _) = e.dimension_preview([150.0, 120.0]).expect("a diameter");
        let AnnKind::Dimension(d) = kind else {
            panic!()
        };
        assert_eq!(
            (d.kind, d.anchors[0].at),
            (DimKind::Diameter, AnchorAt::Whole)
        );
        // to a corner it is a distance still, from the centre
        e.pointer_move([100.0, 150.0]);
        e.click([100.0, 150.0], false, 1);
        assert_eq!(picks(&e).len(), 2);
        let (_, kind, _) = e.dimension_preview([110.0, 110.0]).expect("a distance");
        let AnnKind::Dimension(d) = kind else {
            panic!()
        };
        assert!(matches!(d.kind, DimKind::Linear { .. }));
        assert_eq!(d.anchors[0].at, AnchorAt::Centre);
        // and held to horizontal it waits for what it is measured to
        assert!(matches!(
            alone(DimMode::Horizontal, &picks(&e)[..1]).as_ref(),
            [m] if m.kind == PickKind::Centre
        ));
    }

    #[test]
    fn dimension_text_dragged_near_the_middle_snaps_to_it() {
        let mut e = editor();
        with_front(&mut e);
        // the horizontal 20 between a corner (x 100) and the hole (x 120)
        e.start_dimension(DimMode::Smart);
        e.pointer_move([100.0, 150.0]);
        e.click([100.0, 150.0], false, 1);
        e.pointer_move([120.0, 140.0]);
        e.click([120.0, 140.0], false, 1);
        e.pointer_move([110.0, 110.0]);
        e.click([110.0, 110.0], false, 1);
        e.tool = None;
        let a = e.drawing.annotations.last().unwrap().id;
        let centre = |e: &DrawingEditor| e.layout().annotations[&a].text_box.unwrap().center();
        let t = centre(&e);
        assert!((t[0] - 110.0).abs() < 1e-6);
        e.pointer_move(t);
        e.press(t, false);
        // 1 mm off the middle (the reach is 8 px, 2.7 mm here): onto it,
        // with a guide
        e.pointer_move(geom::add(t, [1.0, 6.0]));
        assert!((centre(&e)[0] - 110.0).abs() < 1e-6, "{:?}", centre(&e));
        assert!((centre(&e)[1] - (t[1] + 6.0)).abs() < 1e-6);
        assert_eq!(e.guides.len(), 1);
        // further off it goes where it is put
        e.pointer_move(geom::add(t, [5.0, 6.0]));
        assert!((centre(&e)[0] - 115.0).abs() < 1e-6, "{:?}", centre(&e));
        assert!(e.guides.is_empty());
        e.release(geom::add(t, [5.0, 6.0]), true, false);
    }

    fn drag(e: &mut DrawingEditor, from: P2, to: P2) {
        e.pointer_move(from);
        e.press(from, false);
        e.pointer_move(to);
        e.release(to, true, false);
    }

    #[test]
    fn handles_move_leaders_and_details() {
        let mut e = editor();
        let v = with_front(&mut e);
        // a note's free tip dropped on the plate's bottom edge points at it
        let n = sheet_note(&mut e, [200.0, 40.0]);
        let o = Placement::View(v);
        e.change("Into view", |d| d.reown(n, o));
        e.change("Leader", |d| {
            if let Some(AnnKind::Note(note)) = d.annotation_mut(n).map(|x| &mut x.kind) {
                note.leaders.push(Tip::Free {
                    at: [60.0, 30.0],
                    bend: None,
                });
            }
        });
        e.selection = vec![Sel::Ann(n)];
        let (tip, bend) = e.layout().annotations[&n].leaders[0];
        drag(&mut e, bend, geom::add(bend, [0.0, 5.0]));
        let AnnKind::Note(note) = &e.drawing.annotation(n).unwrap().kind else {
            panic!()
        };
        assert!(note.leaders[0].bend().is_some());
        let (tip, _) = (e.layout().annotations[&n].leaders[0].0, tip);
        drag(&mut e, tip, [125.0, 150.2]);
        let AnnKind::Note(note) = &e.drawing.annotation(n).unwrap().kind else {
            panic!()
        };
        assert!(matches!(note.leaders[0], Tip::Model { .. }));
        assert!(
            e.take_requests()
                .iter()
                .any(|r| matches!(r, Request::AddRefs { .. }))
        );
    }

    #[test]
    fn a_section_is_cut_again_where_its_line_is_let_go_and_labels_move_alone() {
        let mut e = editor();
        let front = with_front(&mut e);
        e.selection = vec![Sel::View(front)];
        e.start(Tool::Section {
            parent: None,
            a: None,
            b: None,
            flip: false,
            aligned: true,
        });
        e.click([95.0, 140.0], false, 1);
        e.click([145.0, 140.0], false, 1);
        serve(&mut e);
        e.click([125.0, 60.0], false, 1);
        serve(&mut e);
        let sec = e.drawing.views.last().unwrap().id;
        e.tool = None;
        e.selection = vec![Sel::View(sec)];
        let grips = e.grips();
        let (_, end) = grips
            .iter()
            .find(|g| matches!(g.0, Grip::Cut { end: 1, .. }))
            .copied()
            .expect("the cut's end handle");
        drag(&mut e, end, geom::add(end, [3.0, 5.0]));
        let Some(ViewKind::Section { a, b, .. }) = e.drawing.view(sec).map(|v| v.kind.clone())
        else {
            panic!()
        };
        // the line moves across, keeping its angle
        assert!((b[1] - 5.0).abs() < 1e-6, "cut again 5 mm lower: {b:?}");
        assert!((a[1] - 5.0).abs() < 1e-6, "both ends: {a:?}");
        assert_eq!(e.undo_label(), Some("Cut Again"));
        // with Alt the end goes where it is dragged
        let (_, end) = e
            .grips()
            .iter()
            .find(|g| matches!(g.0, Grip::Cut { end: 1, .. }))
            .copied()
            .expect("the cut's end handle");
        e.alt = true;
        drag(&mut e, end, geom::add(end, [0.0, 4.0]));
        e.alt = false;
        let Some(ViewKind::Section { a: a2, b: b2, .. }) =
            e.drawing.view(sec).map(|v| v.kind.clone())
        else {
            panic!()
        };
        assert_eq!(a2, a, "the other end stays");
        assert!((b2[1] - b[1]).abs() > 1.0, "{b:?} to {b2:?}");
        // its label drags on its own: the view stays
        let at = e.drawing.view(sec).unwrap().at;
        let label = e
            .layout()
            .sheets
            .iter()
            .flat_map(|s| &s.items)
            .find(|i| i.owner() == Owner::Label(sec))
            .map(|i| i.bounds().center())
            .expect("a label");
        e.selection.clear();
        drag(&mut e, label, geom::add(label, [10.0, 0.0]));
        assert_eq!(e.drawing.view(sec).unwrap().at, at);
        assert_eq!(e.drawing.view(sec).unwrap().label_at, Some([10.0, 0.0]));
    }

    #[test]
    fn copy_and_paste_bring_what_is_under_with_fresh_names_and_references() {
        let mut e = editor();
        let v = with_front(&mut e);
        // a length on the plate's bottom edge, in the view
        e.start_dimension(DimMode::Smart);
        e.pointer_move([120.0, 150.2]);
        e.click([120.0, 150.2], false, 1);
        e.click([120.0, 165.0], false, 1);
        e.tool = None;
        e.take_requests();
        let views = e.drawing.views.len();
        let anns = e.drawing.annotations.len();
        e.selection = vec![Sel::View(v)];
        assert!(e.copy());
        // pasted 60 mm to the right
        let c = e.clip.as_ref().unwrap().centre;
        assert!(e.paste(geom::add(c, [60.0, 0.0])));
        assert_eq!(e.drawing.views.len(), views + 1);
        assert_eq!(e.drawing.annotations.len(), anns + 1);
        let nv = e.drawing.views.last().unwrap().clone();
        assert_ne!(nv.name, e.drawing.view(v).unwrap().name);
        assert!((nv.at[0] - 160.0).abs() < 1e-6);
        // its dimension is in the new view and asks for its own reference
        let na = e.drawing.annotations.last().unwrap().clone();
        assert_eq!(na.placement, Placement::View(nv.id));
        assert!(
            e.take_requests()
                .iter()
                .any(|r| matches!(r, Request::AddRefs { .. }))
        );
        assert_eq!(e.undo_label(), Some("Paste"));
        assert_eq!(e.selection.first(), Some(&Sel::View(nv.id)));
        // Duplicate: another, 10 mm over
        let n = e.drawing.views.len();
        assert!(e.duplicate());
        assert_eq!(e.drawing.views.len(), n + 1);
        // Cut takes it away and keeps it to paste
        e.selection = vec![Sel::View(e.drawing.views.last().unwrap().id)];
        e.copy();
        e.delete_selection();
        assert_eq!(e.drawing.views.len(), n);
        assert!(e.paste([200.0, 200.0]));
        assert_eq!(e.drawing.views.len(), n + 1);
    }

    #[test]
    fn smart_dimension_measures_an_edge_and_asks_for_references() {
        let mut e = editor();
        let v = with_front(&mut e);
        e.start_dimension(DimMode::Smart);
        // the bottom edge at sheet (120, 150)
        e.pointer_move([120.0, 150.2]);
        assert_eq!(
            e.hover_pick.as_ref().map(|m| m.element.as_str()),
            Some("Edge1")
        );
        e.click([120.0, 150.2], false, 1);
        assert_eq!(
            e.steps().last().unwrap().0,
            "Click to place it, or select another edge to change what is measured"
        );
        // place it below: a click in space places
        e.pointer_move([120.0, 165.0]);
        assert!(!e.preview().items.is_empty());
        e.click([120.0, 165.0], false, 1);
        let a = e.drawing.annotations.last().unwrap().id;
        assert_eq!(e.layout().annotations[&a].text.as_deref(), Some("40"));
        let reqs = e.take_requests();
        let Some(Request::AddRefs {
            elements, holder, ..
        }) = reqs.iter().find(|r| matches!(r, Request::AddRefs { .. }))
        else {
            panic!("{reqs:?}")
        };
        assert_eq!(elements, &vec![(0, ElementName("Edge1".into()))]);
        assert_eq!(holder, "D1");
        // the tool stays on for the next one
        assert!(matches!(e.tool, Some(Tool::Dimension { ref picks, .. }) if picks.is_empty()));
        let _ = v;
    }

    #[test]
    fn a_circle_gets_a_diameter_and_m_makes_it_a_radius() {
        let mut e = editor();
        with_front(&mut e);
        e.start_dimension(DimMode::Smart);
        // the circle at view (25, 10) is sheet (125, 140)
        e.click([125.0, 140.0 + 0.1], false, 1);
        e.dimension_modifier("dimension.toggle_diameter");
        e.click([150.0, 120.0], false, 1);
        let a = e.drawing.annotations.last().unwrap().id;
        assert_eq!(e.layout().annotations[&a].text.as_deref(), Some("R5"));
    }

    #[test]
    fn references_resolve_lose_and_reattach() {
        let mut e = editor();
        with_front(&mut e);
        e.start_dimension(DimMode::Smart);
        e.click([120.0, 150.2], false, 1);
        e.click([120.0, 165.0], false, 1);
        let a = e.drawing.annotations[0].id;
        e.take_requests();
        e.on_refs_added(a, vec![0], vec!["D1:1".into()]);
        assert!(e.take_requests().iter().any(
            |r| matches!(r, Request::Resolve { refs, .. } if refs == &vec!["D1:1".to_string()])
        ));
        e.on_resolved(vec![Resolved {
            reference: "D1:1".into(),
            state: RefState::Lost,
            element: None,
            geometry: None,
            candidates: vec![],
            body: None,
            hole: None,
        }]);
        assert_eq!(e.lost(), vec![a]);
        assert!(e.take_messages().iter().any(|m| m.1));
        e.tool = None;
        assert!(e.start_reattach());
        e.click([140.0, 145.0], false, 1); // the right edge
        assert!(e.lost().is_empty());
        let reqs = e.take_requests();
        assert!(
            reqs.iter().any(
                |r| matches!(r, Request::Rebind { element, .. } if element.as_str() == "Edge2")
            )
        );
    }

    /// A reference an edit split offers the pieces the
    /// engine names, nearest where it was first, one lit at a time (Tab),
    /// the dimension previewed on it, and OK takes it as a click would; a
    /// lost one is offered the view's elements like it (straight edges,
    /// parallel first), and Esc leaves it lost.
    #[test]
    fn reattach_offers_the_candidates_and_ok_takes_the_one_lit() {
        let mut e = editor();
        with_front(&mut e);
        e.start_dimension(DimMode::Smart);
        e.click([120.0, 150.2], false, 1); // the bottom edge
        e.click([120.0, 165.0], false, 1);
        let a = e.drawing.annotations[0].id;
        e.take_requests();
        e.on_refs_added(a, vec![0], vec!["id:e1".into()]);
        e.take_requests();
        e.on_resolved(vec![Resolved {
            reference: "id:e1".into(),
            state: RefState::Ambiguous,
            element: None,
            geometry: None,
            candidates: vec![ElementName("Edge3".into()), ElementName("Edge1".into())],
            body: None,
            hole: None,
        }]);
        assert_eq!(e.lost(), vec![a]);
        e.tool = None;
        assert!(e.start_reattach());
        let (m, at, n) = e.reattach_choice().expect("the pieces offered");
        assert_eq!((m.element.as_str(), at, n), ("Edge1", 0, 2));
        assert_eq!(e.picked(), vec![m]);
        let was = e.reattach_was(a, 0);
        assert_eq!(was, "an edge 40 mm long split into 2 by a change to Plate");
        e.next_reattach_candidate();
        let (m, at, _) = e.reattach_choice().unwrap();
        assert_eq!((m.element.as_str(), at), ("Edge3", 1));
        // previewed on it, the pointer on nothing
        e.pointer_move([300.0, 60.0]);
        assert!(e.hover_pick.is_none());
        assert!(!e.preview().items.is_empty());
        // OK: re-attached to it, one step, a new reference asked
        e.right_click();
        assert_eq!(e.tool, None);
        assert_eq!(e.undo_label(), Some("Re-attach"));
        assert!(e.lost().is_empty());
        let reqs = e.take_requests();
        assert!(
            reqs.iter()
                .any(|r| matches!(r, Request::AddRefs { elements, .. }
            if elements.iter().any(|(_, el)| el.as_str() == "Edge3")))
        );

        // lost, nothing named: what is like it, parallel first, nearest first
        e.on_refs_added(a, vec![0], vec!["id:e2".into()]);
        e.take_requests();
        e.on_resolved(vec![Resolved {
            reference: "id:e2".into(),
            state: RefState::Lost,
            element: None,
            geometry: None,
            candidates: vec![],
            body: None,
            hole: None,
        }]);
        e.tool = None;
        assert!(e.start_reattach());
        let names: Vec<String> = e
            .reattach_options(a, 0)
            .iter()
            .map(|m| m.element.as_str().to_owned())
            .collect();
        assert_eq!(
            names.len(),
            4,
            "the four straight edges, not the hole: {names:?}"
        );
        assert_eq!(&names[..2], ["Edge3", "Edge1"]);
        e.escape();
        assert_eq!(e.tool, None);
        assert_eq!(e.lost(), vec![a]);
    }

    /// Places a Automode Dimension on the edge under `on`, its text at `at`.
    fn dimension_at(e: &mut DrawingEditor, on: P2, at: P2) -> AnnId {
        e.start_dimension(DimMode::Smart);
        e.pointer_move(on);
        e.click(on, false, 1);
        e.pointer_move(at);
        e.click(at, false, 1);
        e.tool = None;
        e.drawing.annotations.last().unwrap().id
    }

    /// A dimension picked while its part is closed kept
    /// the picked value for ever, never resolved, and was saved with no
    /// reference. It keeps its value and says it waits; once the part is
    /// open again it is referenced and follows it.
    #[test]
    fn a_dimension_placed_while_its_part_is_closed_waits_for_it() {
        let mut e = editor();
        with_front(&mut e);
        e.take_requests();
        e.model_closed(DocId(1));
        let m = e.drawing.models[0].id;
        assert_eq!(e.closed_models(), vec![(m, "Plate".to_owned())]);
        let a = dimension_at(&mut e, [120.0, 150.2], [120.0, 165.0]);
        assert_eq!(e.layout().annotations[&a].text.as_deref(), Some("40"));
        assert!(
            !e.take_requests()
                .iter()
                .any(|r| matches!(r, Request::AddRefs { .. })),
            "nothing asked of a part not open"
        );
        let said = e.take_messages();
        assert!(
            said.iter()
                .any(|(m, error)| !error && m.starts_with("Plate is closed")),
            "{said:?}"
        );
        // open again: it is referenced, and the views project again
        e.models.get_mut(&m).unwrap().missing = false;
        e.model_opened(DocId(1));
        assert!(e.closed_models().is_empty());
        let reqs = e.take_requests();
        assert!(
            reqs.iter().any(|r| matches!(r,
                Request::AddRefs { ann, elements, .. }
                    if *ann == a && elements == &vec![(0, ElementName("Edge1".into()))])),
            "{reqs:?}"
        );
        assert!(!exact_asks(&reqs).is_empty(), "its views project again");
        e.on_refs_added(a, vec![0], vec!["D1:1".into()]);
        assert!(e.take_requests().iter().any(
            |r| matches!(r, Request::Resolve { refs, .. } if refs == &vec!["D1:1".to_string()])
        ));
    }

    /// A drawing opened beside its part, open and changed since the drawing was
    /// saved, drew the part as it is with the dimensions of what it was: its
    /// references were asked only of a part that opened after it.
    #[test]
    fn a_drawing_opened_beside_its_part_asks_where_its_references_are() {
        let mut e = editor();
        with_front(&mut e);
        let m = e.drawing.models[0].id;
        let a = dimension_at(&mut e, [120.0, 150.2], [120.0, 165.0]);
        e.on_refs_added(a, vec![0], vec!["D1:1".into()]);
        e.take_requests();
        let asks = |e: &mut DrawingEditor| {
            e.parts_were_open();
            e.take_requests().iter().any(
                |r| matches!(r, Request::Resolve { refs, .. } if refs == &vec!["D1:1".to_string()]),
            )
        };
        assert!(asks(&mut e));
        e.models.get_mut(&m).unwrap().missing = true;
        assert!(!asks(&mut e), "one still to open asks as it opens");
    }

    /// A drawing taken back to its part's other configuration
    /// kept the dimensions of the one it left.
    #[test]
    fn undo_asks_again_where_references_are_on_the_part_it_goes_back_to() {
        let mut e = editor();
        with_front(&mut e);
        let m = e.drawing.models[0].id;
        let a = dimension_at(&mut e, [120.0, 150.2], [120.0, 165.0]);
        e.on_refs_added(a, vec![0], vec!["D1:1".into()]);
        let asked = |e: &mut DrawingEditor| -> Vec<Option<u64>> {
            (e.take_requests().into_iter())
                .filter_map(|r| match r {
                    Request::Resolve { configuration, .. } => Some(configuration.map(|c| c.0)),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(asked(&mut e), vec![None]);
        let large = cad_core::ids::ConfigurationId(2);
        assert!(e.set_model_configuration(m, Some(large), Some("Large".into())));
        assert_eq!(asked(&mut e), vec![Some(2)]);
        assert!(e.undo());
        assert_eq!(asked(&mut e), vec![None]);
        assert!(e.redo());
        assert_eq!(asked(&mut e), vec![Some(2)]);
        // nothing asked where the part is the one they were asked of
        e.change("Rename", |d| d.name = "B".into());
        assert!(e.undo());
        assert_eq!(asked(&mut e), Vec::<Option<u64>>::new());
    }

    /// A part that grew went past the dimensions put outside it.
    #[test]
    fn a_dimension_outside_its_view_stays_as_far_outside_it() {
        let mut e = editor();
        let v = with_front(&mut e);
        // the plate's length, 15 over its top
        let a = dimension_at(&mut e, [120.0, 130.2], [120.0, 115.0]);
        let out = |e: &DrawingEditor| {
            let line = e.layout().annotations[&a].ends.unwrap()[0][1];
            e.layout().views[&v].bounds.min[1] - line
        };
        assert!((out(&e) - 15.0).abs() < 1e-6, "{}", out(&e));
        let top = e.layout().views[&v].bounds.min[1];
        e.change("Scale", |d| {
            d.view_mut(v).unwrap().scale =
                cad_drawing::model::ViewScale::Custom(Scale::new(2.0, 1.0));
        });
        assert!(e.layout().views[&v].bounds.min[1] < top - 5.0, "it grew");
        assert!((out(&e) - 15.0).abs() < 1e-6, "{}", out(&e));
        // moved, it goes from where it shows
        e.move_annotation(a, [0.0, -5.0]);
        e.relayout();
        assert!((out(&e) - 20.0).abs() < 1e-6, "{}", out(&e));
        // dropped inside, it is held to nothing
        e.move_annotation(a, [0.0, 30.0]);
        e.relayout();
        assert!((out(&e) + 10.0).abs() < 1e-6, "{}", out(&e));
        assert!(matches!(&e.drawing.annotation(a).unwrap().kind,
            AnnKind::Dimension(d) if d.beyond.is_none()));
    }

    /// A part that grew ran into the balloons put outside it.
    #[test]
    fn a_balloon_outside_its_view_stays_as_far_outside_it() {
        let mut e = editor();
        let v = with_front(&mut e);
        let info = |e: &DrawingEditor| e.layout().views[&v].clone();
        let was = info(&e).bounds;
        // 12 under the plate, two thirds along it, and another beside it
        let under = [was.min[0] + was.size()[0] * 0.66, was.max[1] + 12.0];
        let beside = [was.max[0] + 9.0, was.max[1] + 2.0];
        let put = |e: &mut DrawingEditor, at: P2| {
            let b = info(e).balloon("Pin".into(), None, [0.0, 0.0], at);
            let mut made = None;
            e.change("Balloon", |d| {
                made = Some(d.add_annotation(Placement::View(v), AnnKind::Balloon(b)));
            });
            made.unwrap()
        };
        let (a, b) = (put(&mut e, under), put(&mut e, beside));
        let at = |e: &DrawingEditor, a: AnnId| {
            let AnnKind::Balloon(b) = &e.drawing.annotation(a).unwrap().kind else {
                panic!()
            };
            info(e).balloon_at(b)
        };
        let near = |p: P2, q: P2| geom::dist(p, q) < 1e-6;
        assert!(near(at(&e, a), under) && near(at(&e, b), beside));
        e.change("Scale", |d| {
            d.view_mut(v).unwrap().scale =
                cad_drawing::model::ViewScale::Custom(Scale::new(2.0, 1.0));
        });
        let now = info(&e).bounds;
        assert!(now.max[1] > was.max[1] + 5.0, "it grew");
        assert!((at(&e, a)[1] - now.max[1] - 12.0).abs() < 1e-6);
        assert!((at(&e, b)[0] - now.max[0] - 9.0).abs() < 1e-6);
        // moved, it goes from where it shows; dropped inside, held to nothing
        let from = at(&e, a);
        e.move_annotation(a, [3.0, 4.0]);
        e.relayout();
        assert!(near(at(&e, a), geom::add(from, [3.0, 4.0])));
        let middle = geom::sub(info(&e).bounds.center(), at(&e, a));
        e.move_annotation(a, middle);
        assert!(matches!(&e.drawing.annotation(a).unwrap().kind,
            AnnKind::Balloon(b) if b.beyond.is_none()));
    }

    /// Deleting an annotation never took its reference out
    /// of the part, whose holder grew for its life. A save removes the
    /// references made since the last one that the drawing no longer
    /// uses (ids are the part's own: nothing to remove); those its file
    /// has stay, for a copy of it. Undo bringing one back makes it again,
    /// and a drawing closed unsaved takes what it made with it.
    #[test]
    fn references_the_drawing_no_longer_uses_go_from_the_part() {
        let mut e = editor();
        with_front(&mut e);
        let kept = dimension_at(&mut e, [120.0, 150.2], [120.0, 165.0]);
        e.on_refs_added(kept, vec![0], vec!["D1:1".into()]);
        assert!(e.prune_refs().is_empty(), "nothing unused yet");
        // saved: D1:1 is in its file. Two more, deleted before the next save
        let right = dimension_at(&mut e, [140.0, 145.0], [155.0, 140.0]);
        e.on_refs_added(right, vec![0], vec!["D1:2".into()]);
        let top = dimension_at(&mut e, [110.0, 130.0], [110.0, 118.0]);
        e.on_refs_added(top, vec![0], vec!["id:Body/Edge3".into()]);
        e.selection = vec![Sel::Ann(right), Sel::Ann(top), Sel::Ann(kept)];
        assert!(e.delete_selection());
        e.take_requests();
        assert_eq!(e.prune_refs(), vec![DocId(1)], "the part to save along");
        let removed: Vec<(DocId, Vec<String>)> = e
            .take_requests()
            .into_iter()
            .filter_map(|r| match r {
                Request::RemoveRefs { doc, refs, .. } => Some((doc, refs)),
                _ => None,
            })
            .collect();
        assert_eq!(
            removed,
            vec![(DocId(1), vec!["D1:2".to_string()])],
            "not the id, nor D1:1 its saved file has"
        );
        assert!(e.prune_refs().is_empty(), "once");
        // undo: they come back, and D1:2 is made again
        assert!(e.undo());
        assert!(e.drawing.annotation(right).is_some());
        let reqs = e.take_requests();
        assert!(
            reqs.iter().any(|r| matches!(r,
                Request::AddRefs { ann, elements, .. }
                    if *ann == right && elements == &vec![(0, ElementName("Edge2".into()))])),
            "{reqs:?}"
        );
        assert!(
            !reqs
                .iter()
                .any(|r| matches!(r, Request::AddRefs { ann, .. } if *ann == top || *ann == kept)),
            "the others still have theirs"
        );
        e.on_refs_added(right, vec![0], vec!["D1:3".into()]);
        // closed without saving: what it made since goes, its file's stays
        let gone = e.discard_refs();
        assert_eq!(
            gone,
            vec![Request::RemoveRefs {
                configuration: None,
                doc: DocId(1),
                refs: vec!["D1:3".into()],
            }]
        );
    }

    /// With Quick views on, a view the engine could not
    /// draw kept the mesh's lines, "Projecting…", for ever, and every
    /// export was refused while it did. It says it failed instead, and
    /// exports go on without it.
    #[test]
    fn a_view_the_engine_could_not_draw_holds_no_export_up() {
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        let m = e.drawing.models[0].id;
        e.change("Model View", |d| {
            d.add_view(
                s,
                m,
                ViewKind::Model {
                    orient: Orient::Front,
                },
                [100.0, 150.0],
            );
        });
        let v = e.drawing.views[0].id;
        let reqs = e.take_requests();
        for (k, g, px) in quick_asks(&reqs) {
            e.on_quick(k, g, px, quick_plate());
        }
        assert!(e.exports_wait());
        // Automode Dimension on it meanwhile says why nothing takes
        e.start_dimension(DimMode::Smart);
        e.pointer_move([120.0, 150.2]);
        assert_eq!(e.steps().last().unwrap().0, PROJECTING_WAITS);
        e.click([120.0, 150.2], false, 1);
        assert!(
            e.take_messages()
                .iter()
                .any(|(m, _)| *m == PROJECTING_WAITS)
        );
        e.tool = None;
        for (k, _) in exact_asks(&reqs) {
            e.on_project_failed(k, cad_words::Text::verbatim("the shape is not valid"));
        }
        assert!(!e.exports_wait(), "exports go on");
        assert!(e.stale_views().is_empty(), "not Projecting…");
        assert!(!e.projecting(v));
        let (_, _, why) = e.failed_view(v).expect("it says it failed");
        assert_eq!(why, "the shape is not valid");
        assert_eq!(e.failed_view_names(), vec![e.drawing.views[0].name.clone()]);
        // its box on paper is empty: nothing of the mesh exported
        assert!(!e.layout().views[&v].ready);
    }

    #[test]
    fn a_read_only_drawing_selects_but_never_drags() {
        let mut e = editor();
        let front = with_front(&mut e);
        serve(&mut e);
        e.read_only = true;
        let steps = e.undo.len();
        let at = e.drawing.view(front).unwrap().at;
        let g = grip_of(&mut e, front);
        e.press(g, false);
        e.pointer_move(geom::add(g, [20.0, -40.0]));
        e.release(geom::add(g, [20.0, -40.0]), true, false);
        assert_eq!(e.drawing.view(front).unwrap().at, at, "nothing moved");
        assert_eq!(e.undo.len(), steps, "no step");
    }

    #[test]
    fn views_drag_with_alignment_and_undo_in_one_step() {
        let mut e = editor();
        let front = with_front(&mut e);
        let s = e.drawing.sheets[0].id;
        let m = e.drawing.models[0].id;
        e.change("Projected View", |d| {
            d.add_view(
                s,
                m,
                ViewKind::Projected {
                    parent: front,
                    dir: [1, 0],
                },
                [200.0, 150.0],
            );
        });
        serve(&mut e);
        let side = e.drawing.views[1].id;
        let front_at = e.drawing.view(front).unwrap().at;
        // a view is taken by its grip
        let g = grip_of(&mut e, side);
        e.press(g, false);
        e.pointer_move(geom::add(g, [20.0, -40.0]));
        e.release(geom::add(g, [20.0, -40.0]), true, false);
        // aligned: it goes where it is dragged, its parent up with it, in one step
        assert_eq!(e.drawing.view(side).unwrap().at, [220.0, 110.0]);
        assert_eq!(
            e.drawing.view(front).unwrap().at,
            geom::add(front_at, [0.0, -40.0])
        );
        assert_eq!(e.undo_label(), Some("Move View"));
        e.undo();
        assert_eq!(e.drawing.view(side).unwrap().at, [200.0, 150.0]);
        assert_eq!(e.drawing.view(front).unwrap().at, front_at);
    }

    #[test]
    fn notes_hand_straight_to_typing_with_variables() {
        let mut e = editor();
        with_front(&mut e);
        e.drawing.models[0]
            .properties
            .insert("material".into(), "6061".into());
        e.start(Tool::Note {
            tip: None,
            on_sheet: false,
        });
        // in empty space: placed at once, no leader
        e.click([300.0, 60.0], false, 1);
        let a = e.drawing.annotations[0].id;
        assert!(matches!(e.editing, Some(FieldEdit { target: Field::Note(x), .. }) if x == a));
        for ch in "MAT: {{ma".chars() {
            e.type_key(&ch.to_string(), Some(ch), false);
        }
        let s = e.suggestions();
        assert_eq!(s[0].name, "material");
        e.type_key("enter", None, false);
        assert_eq!(e.editing.as_ref().unwrap().text, "MAT: {{material}}");
        e.type_key("enter", None, true);
        assert!(e.editing.is_none());
        assert_eq!(
            e.layout().annotations[&a].text.as_deref(),
            Some("MAT: 6061")
        );
        // on the sheet: not in a view, so it stays when views move
        assert!(matches!(
            e.drawing.annotation(a).unwrap().placement,
            Placement::Sheet(_)
        ));
    }

    /// The middle of a view's grip, the pointer brought near it first so
    /// the grip shows.
    pub(crate) fn grip_of(e: &mut DrawingEditor, v: ViewId) -> P2 {
        let info = e.layout().views[&v].clone();
        let c = e.to_canvas(info.sheet, info.bounds.center());
        e.pointer_move(c);
        e.view_grip_box(v).expect("a grip").center()
    }

    #[test]
    fn a_view_dragged_onto_an_alignment_stays_there() {
        let mut e = editor();
        let front = with_front(&mut e);
        let (s, m) = (e.drawing.sheets[0].id, e.drawing.models[0].id);
        e.change("Model View", |d| {
            d.add_view(
                s,
                m,
                ViewKind::Model {
                    orient: Orient::Top,
                },
                [300.0, 80.0],
            );
        });
        serve(&mut e);
        let top = e.drawing.views[1].id;
        let fc = e.layout().views[&front].bounds.center();
        let tc = e.layout().views[&top].bounds.center();
        let g = grip_of(&mut e, top);
        e.press(g, false);
        // ends 1 mm off the front view's centre line, moved a little at a
        // time as a hand does: it holds the line, not flicking off and on
        let mut seen = Vec::new();
        for k in 0..6 {
            let dy = fc[1] - tc[1] + 1.0 + 0.01 * k as f64;
            e.pointer_move(geom::add(g, [0.0, dy]));
            seen.push(e.layout().views[&top].bounds.center()[1]);
        }
        for y in &seen {
            assert!((y - fc[1]).abs() < 1e-6, "{seen:?} vs {}", fc[1]);
        }
        e.release(geom::add(g, [0.0, fc[1] - tc[1] + 1.05]), true, false);
    }

    fn keys(e: &mut DrawingEditor, text: &str) {
        for ch in text.chars() {
            e.type_key(&ch.to_string(), Some(ch), false);
        }
    }

    #[test]
    fn a_scale_previews_as_typed_and_lands_as_one_undo_step() {
        let mut e = editor();
        let front = with_front(&mut e);
        let undo = e.undo.len();
        let field = Field::ViewScale(front);
        let text = field_text(&e, &field);
        e.begin_edit(field.clone(), text);
        // a scale starts selected: typing replaces it
        keys(&mut e, "1:");
        assert_eq!(e.editing.as_ref().unwrap().text, "1:");
        keys(&mut e, "5");
        // shown on the sheet before Enter, nothing in the undo list yet
        assert_eq!(e.drawing.view_scale(front).to_string(), "1:5");
        assert_eq!(e.undo.len(), undo);
        // ↑ goes to the next standard scale
        e.type_key("up", None, false);
        assert_eq!(e.editing.as_ref().unwrap().text, "1:2");
        e.type_key("enter", None, false);
        assert_eq!(e.drawing.view_scale(front).to_string(), "1:2");
        assert_eq!(e.undo.len(), undo + 1);
        // Esc puts the preview back
        let text = field_text(&e, &field);
        e.begin_edit(field, text);
        keys(&mut e, "10:1");
        e.type_key("escape", None, false);
        assert_eq!(e.drawing.view_scale(front).to_string(), "1:2");
        assert_eq!(e.undo.len(), undo + 1);
    }

    #[test]
    fn numbers_step_take_units_and_arithmetic_and_clear_to_inherit() {
        let mut e = editor();
        let name = "Visible edges".to_owned();
        let field = Field::StyleNumber(StyleKind::Line, name.clone(), "width");
        let width = |e: &DrawingEditor| {
            e.drawing
                .styles
                .lines
                .iter()
                .find(|s| s.name == name)
                .unwrap()
                .width
        };
        e.begin_edit(field.clone(), "0.5".into());
        // a width steps through ISO 128's
        e.type_key("up", None, false);
        assert_eq!(e.editing.as_ref().unwrap().text, "0.7");
        e.type_key("down", None, false);
        e.type_key("down", None, false);
        assert_eq!(e.editing.as_ref().unwrap().text, "0.35");
        e.type_key("enter", None, false);
        assert_eq!(width(&e), Some(0.35));
        e.begin_edit(field.clone(), "0.35".into());
        keys(&mut e, "2*0.25");
        e.type_key("enter", None, false);
        assert_eq!(width(&e), Some(0.5));
        e.begin_edit(field, "0.5".into());
        e.type_key("backspace", None, false);
        e.type_key("enter", None, false);
        assert_eq!(width(&e), None);
    }

    #[test]
    fn fields_select_copy_paste_and_undo_their_own_typing() {
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        let field = Field::SheetField(s, "title".into());
        e.begin_edit(field, "PLATE".into());
        let m = |shift, alt, cmd| KeyMods { shift, alt, cmd };
        // text starts with the caret at the end; Shift-Option-← takes a word
        e.type_key_mods("left", None, m(true, true, false));
        assert_eq!(e.field_copy(false).as_deref(), Some("PLATE"));
        e.field_paste("BASE\nPLATE");
        assert_eq!(e.editing.as_ref().unwrap().text, "BASE PLATE");
        // ⌘Z undoes the paste inside the field, not the document
        let undo = e.undo.len();
        e.type_key("z", Some('z'), true);
        assert_eq!(e.editing.as_ref().unwrap().text, "PLATE");
        assert_eq!(e.undo.len(), undo);
        e.type_key("a", Some('a'), true);
        assert_eq!(e.field_copy(true).as_deref(), Some("PLATE"));
        assert_eq!(e.editing.as_ref().unwrap().text, "");
    }

    #[test]
    fn esc_closes_the_variable_list_and_leaves_the_text() {
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        e.begin_edit(Field::SheetField(s, "title".into()), String::new());
        keys(&mut e, "{{");
        assert!(!e.suggestions().is_empty());
        e.type_key("escape", None, false);
        let fe = e.editing.as_ref().expect("still typing");
        assert_eq!(fe.text, "{{}}");
        assert!(fe.suggest_closed);
        // Enter now finishes rather than picking
        e.type_key("enter", None, false);
        assert!(e.editing.is_none());
    }

    #[test]
    fn a_new_note_keeps_note_when_not_typed_and_tab_puts_it_on_the_sheet() {
        let mut e = editor();
        let v = with_front(&mut e);
        e.start(Tool::Note {
            tip: None,
            on_sheet: false,
        });
        // no leader, the note over the view: in the view, until Tab
        // (a click in empty space places the note alone)
        e.pointer_move([110.0, 140.0]);
        assert!(e.preview().labels[0].2.starts_with("In "));
        e.toggle_note_placement();
        assert!(e.preview().labels[0].2.starts_with("On "));
        e.click([110.0, 140.0], false, 1);
        let a = e.drawing.annotations.last().unwrap().id;
        assert!(matches!(
            e.drawing.annotation(a).unwrap().placement,
            Placement::Sheet(_)
        ));
        // "Note" is selected: Enter keeps it (a note is never left empty)
        e.type_key("enter", None, true);
        assert!(matches!(
            &e.drawing.annotation(a).unwrap().kind,
            AnnKind::Note(n) if n.text == "Note"
        ));
        // another leader, onto the plate's bottom edge... from the sheet the
        // model is out of reach, so it is a free tip
        e.selection = vec![Sel::Ann(a)];
        e.start(Tool::Leader { ann: Some(a) });
        e.click([120.0, 150.2], false, 1);
        let AnnKind::Note(n) = &e.drawing.annotation(a).unwrap().kind else {
            panic!()
        };
        // its first: placed in empty space it had none
        assert_eq!(n.leaders.len(), 1);
        assert!(matches!(n.leaders[0], Tip::Free { .. }));
        let _ = v;
    }

    #[test]
    fn a_sketch_line_goes_into_the_sketch_of_the_view_it_starts_in() {
        use cad_drawing::sketches::SketchOf;
        let mut e = editor();
        let front = with_front(&mut e);
        e.pointer_move([110.0, 145.0]);
        e.start_sketch_tool(crate::app_state::SketchTool::Line)
            .unwrap();
        e.pointer_move([110.0, 145.0]);
        e.click([110.0, 145.0], false, 1);
        e.pointer_move([130.0, 145.0]);
        e.click([130.0, 145.0], false, 1);
        let reqs = e.take_requests();
        assert!(
            reqs.iter()
                .any(|r| matches!(r, Request::SketchSolve { of, .. }
                if *of == SketchOf::View(front))),
            "{reqs:?}"
        );
    }

    #[test]
    fn vertices_selected_first_are_a_dimensions_picks() {
        // a click by a model vertex selects it, not its
        // line; Automode Dimension started then takes it with the line
        // selected beside it
        let mut e = editor();
        let front = with_front(&mut e);
        let points = e.projections().get(front).unwrap().points.clone();
        let view = e.drawing.view(front).unwrap().clone();
        let x = cad_drawing::layout::view_xform(&e.drawing, &view);
        let o = e.drawing.sheet_origin(view.sheet);
        let at = |i: usize| {
            let s = x.to_sheet(points[i].at);
            [s[0] + o[0], s[1] + o[1]]
        };
        e.selection.clear();
        // a corner that picks as itself: off the view's grip (which keeps
        // its place), seen (a hidden one is not drawn)
        let a = (0..points.len())
            .find(|i| {
                e.pointer_move(at(*i));
                e.hover == Some(Sel::Vertex(front, *i as u32))
            })
            .expect("a corner off the grip");
        e.click(at(a), false, 1);
        // the plate's bottom edge, at y 150 on the sheet
        e.pointer_move([120.0, 150.2]);
        e.click([120.0, 150.2], true, 1);
        assert!(
            matches!(e.selection.as_slice(), [Sel::Vertex(_, i), Sel::Edge(..)] if *i as usize == a),
            "{:?}",
            e.selection
        );
        e.start_dimension(DimMode::Smart);
        let Some(Tool::Dimension { picks, .. }) = &e.tool else {
            panic!("{:?}", e.tool)
        };
        assert_eq!(picks.len(), 2, "{picks:?}");
        assert_eq!(picks[0].kind, pick::PickKind::Vertex);
        assert_eq!(picks[1].kind, pick::PickKind::Edge);
        // a vertex alone: Delete says why it stays, as for a line, and a
        // Section takes its view
        e.tool = None;
        e.selection = vec![Sel::Vertex(front, a as u32)];
        e.messages.clear();
        assert!(e.delete_selection());
        assert_eq!(e.selection, vec![Sel::Vertex(front, a as u32)], "kept");
        assert!(
            e.messages
                .iter()
                .any(|(m, error)| *error && m.contains("come from the model")),
            "{:?}",
            e.messages
        );
        e.start(Tool::Section {
            parent: None,
            a: None,
            b: None,
            flip: false,
            aligned: true,
        });
        assert!(
            matches!(e.tool, Some(Tool::Section { parent: Some(v), .. }) if v == front),
            "{:?}",
            e.tool
        );
    }

    #[test]
    fn a_relation_chosen_with_nothing_selected_picks_in_the_sketch_under_the_pointer() {
        // the relation waits for picks in the view's
        // sketch, as a sketch tool draws into it, and Esc ends it
        use cad_drawing::sketches::SketchOf;
        use cad_sketch::relations::Relation;
        let mut e = editor();
        let front = with_front(&mut e);
        e.selection.clear();
        assert!(!e.sketch_active(), "nothing at work");
        e.pointer_move([110.0, 145.0]);
        e.start_sketch_relation(Relation::Horizontal);
        assert!(e.sketch_active(), "the relation's commands and keys apply");
        let h = e.sketch.as_ref().expect("the view's sketch hosted");
        assert_eq!(h.of, SketchOf::View(front));
        assert!(matches!(
            &h.editor.mode,
            crate::sketch_edit::EditMode::Relation { relation: Relation::Horizontal, picked } if picked.is_empty()
        ));
        assert!(e.escape());
        assert!(e.sketch_relation.is_none());
        assert!(!e.sketch_active());
        // finished any way but a click (Enter, a command), it is done too,
        // the drawing's own keys and tools back
        e.start_sketch_relation(Relation::Horizontal);
        let h = e.sketch.as_mut().expect("hosted");
        h.editor.mode = crate::sketch_edit::EditMode::Select;
        e.enter();
        assert!(e.sketch_relation.is_none());
        assert!(!e.sketch_active());
    }

    #[test]
    fn a_section_takes_two_clicks_the_first_in_the_view() {
        // Nothing selected, the first click finds the view
        // and starts the cut there
        let mut e = editor();
        let front = with_front(&mut e);
        e.selection.clear();
        e.start(Tool::Section {
            parent: None,
            a: None,
            b: None,
            flip: false,
            aligned: true,
        });
        e.click([105.0, 140.0], false, 1);
        assert!(matches!(
            e.tool,
            Some(Tool::Section { parent: Some(p), a: Some(_), b: None, .. }) if p == front
        ));
        e.click([135.0, 140.0], false, 1);
        assert!(matches!(e.tool, Some(Tool::Section { b: Some(_), .. })));
        serve(&mut e);
        e.click([125.0, 60.0], false, 1);
        assert_eq!(e.drawing.views.last().unwrap().name, "Section View A-A");
    }

    #[test]
    fn a_section_cuts_where_the_line_is_and_places_aligned() {
        let mut e = editor();
        let front = with_front(&mut e);
        e.selection = vec![Sel::View(front)];
        e.start(Tool::Section {
            parent: None,
            a: None,
            b: None,
            flip: false,
            aligned: true,
        });
        // a horizontal line through the hole's middle, a little crooked
        e.click([95.0, 140.0], false, 1);
        e.click([145.0, 140.5], false, 1);
        serve(&mut e);
        e.click([125.0, 60.0], false, 1);
        let sec = e.drawing.views.last().unwrap();
        assert_eq!(sec.name, "Section View A-A");
        assert!(sec.aligned);
        // x lines up with the parent's
        assert_eq!(sec.at[0], 100.0);
        let ViewKind::Section { a, b, .. } = sec.kind else {
            panic!()
        };
        assert!((a[1] - b[1]).abs() < 1e-9, "kept straight");
        assert!(a[0] < 0.0 && b[0] > 40.0, "through the whole part");
    }

    #[test]
    fn escape_backs_out_a_step_at_a_time() {
        let mut e = editor();
        with_front(&mut e);
        e.start_dimension(DimMode::Smart);
        e.click([120.0, 150.2], false, 1);
        assert!(e.escape());
        assert!(matches!(e.tool, Some(Tool::Dimension { ref picks, .. }) if picks.is_empty()));
        assert!(e.escape());
        assert!(e.tool.is_none());
    }

    #[test]
    fn a_view_coming_is_sized_from_the_ones_in_hand() {
        let mut e = editor();
        let v = with_front(&mut e);
        // it fades in as its projection arrives
        assert!(e.fading() && e.fade(v) < 1.0);
        let m = e.drawing.models[0].id;
        // the plate is 40 wide and 20 high from the front: from the top it
        // is as wide, and as deep as guessed from the rest
        let top = e.view_extent(m, &Orient::Top.frame()).unwrap();
        assert!((top.max[0] - top.min[0] - 40.0).abs() < 1e-6);
        assert!((top.max[1] - top.min[1] - 30.0).abs() < 1e-6);
        let right = e.view_extent(m, &Orient::Right.frame()).unwrap();
        assert!((right.max[1] - right.min[1] - 20.0).abs() < 1e-6);
        assert_eq!(
            DrawingEditor::direction_name(&Orient::Right.frame()),
            "Right View"
        );
        assert_eq!(
            DrawingEditor::direction_name(&Orient::ISO.frame()),
            "Isometric View"
        );
        let odd = ViewFrame {
            toward_viewer: [0.0, -0.707, 0.707],
            right: [1.0, 0.0, 0.0],
        };
        assert_eq!(DrawingEditor::direction_name(&odd), "Projected View");
    }

    #[test]
    fn a_view_placed_before_its_projection_comes_draws_when_it_does() {
        let mut e = editor();
        with_front(&mut e);
        e.start(Tool::ModelView {
            orient: Orient::ISO,
        });
        let held = e.take_requests();
        e.pointer_move([200.0, 100.0]);
        e.click([200.0, 100.0], false, 1);
        let v = e.drawing.views.last().unwrap().id;
        assert!(e.placeholder(v).is_some());
        e.escape();
        for r in held.into_iter().chain(e.take_requests()) {
            if let Request::Project {
                key, generation, ..
            } = r
            {
                e.on_projected(key, generation, plate());
            }
        }
        assert!(e.layout().views[&v].ready);
        assert!(e.placeholder(v).is_none());
        assert!(e.appeared.contains_key(&v));
    }

    #[test]
    fn a_view_still_projecting_shows_a_placeholder_and_cancels() {
        let mut e = editor();
        with_front(&mut e);
        let (s, m) = (e.drawing.sheets[0].id, e.drawing.models[0].id);
        e.change("Model View", |d| {
            d.add_view(
                s,
                m,
                ViewKind::Model {
                    orient: Orient::Top,
                },
                [100.0, 80.0],
            );
        });
        let v = e.drawing.views[1].id;
        let (_, b) = e.placeholder(v).expect("projecting");
        assert!((b.max[0] - b.min[0] - 40.0 * e.drawing.sheets[0].scale.value()).abs() < 1e-6);
        e.cancel_projection(v);
        assert_eq!(e.drawing.views.len(), 1, "the view went");
        assert_eq!(e.undo_label(), Some("Model View"), "and its step with it");
        assert!(e.redo.is_empty());
        // a projection that failed has no placeholder
        e.change("Model View", |d| {
            d.add_view(
                s,
                m,
                ViewKind::Model {
                    orient: Orient::Top,
                },
                [100.0, 80.0],
            );
        });
        let v = e.drawing.views[1].id;
        e.take_messages();
        for r in e.take_requests() {
            if let Request::Project { key, .. } = r {
                e.on_project_failed(key, cad_words::Text::verbatim("no"));
            }
        }
        assert!(e.placeholder(v).is_none());
        // it says which view, shows as failed, and is not asked again
        // until the part changes
        let name = e.drawing.view(v).unwrap().name.clone();
        let said = e.take_messages();
        assert!(
            said.iter().any(|(m, err)| *err && m.starts_with(&name)),
            "{said:?}"
        );
        assert_eq!(
            e.view_failure(v).map(|w| w.english()),
            Some("no".to_owned())
        );
        assert!(e.failed_view(v).is_some());
        e.pump();
        let asks = |e: &mut DrawingEditor| {
            e.take_requests()
                .into_iter()
                .filter(|r| matches!(r, Request::Project { .. }))
                .count()
        };
        assert_eq!(asks(&mut e), 0, "not asked again");
        e.model_changed(DocId(1));
        assert!(e.view_failure(v).is_none());
        assert!(asks(&mut e) > 0, "asked again once the part changed");
    }

    #[test]
    fn a_model_change_reprojects_and_keeps_the_old_view_meanwhile() {
        let mut e = editor();
        let v = with_front(&mut e);
        e.model_changed(DocId(1));
        assert_eq!(e.stale_views(), vec![v]);
        let reqs = e.take_requests();
        assert!(
            reqs.iter()
                .any(|r| matches!(r, Request::Project { generation: 1, .. }))
        );
        assert!(e.layout().views[&v].ready, "the old projection still shows");
        for r in reqs {
            if let Request::Project {
                key, generation, ..
            } = r
            {
                e.on_projected(key, generation, plate());
            }
        }
        assert!(e.stale_views().is_empty());
    }

    #[test]
    fn variables_rename_through_the_text() {
        let mut d = Drawing::new("D", "D1", Standard::Iso);
        let s = d.add_sheet(Paper::A3, Orientation::Landscape, None);
        assert!(apply_field(&mut d, &Field::VariableName(0), "max_load").is_none());
        apply_field(&mut d, &Field::VariableValue(0), "1.2 kN");
        d.add_annotation(
            Placement::Sheet(s),
            AnnKind::Note(Note {
                at: [0.0, 0.0],
                text: "LOAD {{max_load}}".into(),
                leaders: vec![],
                border: false,
                style: None,
                ..Default::default()
            }),
        );
        assert_eq!(uses_of(&d, "max_load"), 1);
        assert!(apply_field(&mut d, &Field::VariableName(0), "maxLoad").is_none());
        let AnnKind::Note(n) = &d.annotations[0].kind else {
            panic!()
        };
        assert_eq!(n.text, "LOAD {{maxLoad}}");
        assert!(
            apply_field(&mut d, &Field::VariableName(0), "date").is_some(),
            "built-ins are reserved"
        );
        assert!(apply_field(&mut d, &Field::SheetScale(s), "1:x").is_some());
        assert!(apply_field(&mut d, &Field::CustomSize(s), "500 x 300").is_none());
        assert_eq!(d.sheets[0].size(), [500.0, 300.0]);
    }

    /// Serves projections from the app's engine's projection of the showcase
    /// part (the mock kernel's fixture).
    fn serve_showcase(e: &mut DrawingEditor) {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../cad-kernel/src/fixtures/showcase-drawing.json"
        ))
        .unwrap();
        let views = fixture["views"].as_array().unwrap().clone();
        for _ in 0..4 {
            let reqs = e.take_requests();
            if reqs.is_empty() {
                break;
            }
            for r in reqs {
                if let Request::Project {
                    key,
                    generation,
                    frame,
                    ..
                } = r
                {
                    let found = views.iter().find(|v| {
                        let f: ViewFrame = serde_json::from_value(v["frame"].clone()).unwrap();
                        (0..3).all(|i| {
                            (f.toward_viewer[i] - frame.toward_viewer[i]).abs() < 1e-6
                                && (f.right[i] - frame.right[i]).abs() < 1e-6
                        })
                    });
                    if let Some(v) = found {
                        e.on_projected(
                            key,
                            generation,
                            serde_json::from_value(v["result"].clone()).unwrap(),
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_showcase_hole_takes_a_diameter() {
        let mut d = Drawing::new("Showcase", "D1", Standard::Iso);
        let m = d.add_model("Showcase", "Body".into());
        d.add_sheet(Paper::A3, Orientation::Landscape, Some("iso".into()));
        let mut models = BTreeMap::new();
        models.insert(
            m,
            ModelDoc {
                doc: DocId(1),
                object: "Body".into(),
                generation: 0,
                missing: false,
            },
        );
        let mut e = DrawingEditor::new(DrawingId(1), d, models, System::default());
        let s = e.drawing.sheets[0].id;
        e.standard_3_view(s);
        serve_showcase(&mut e);
        serve_showcase(&mut e);
        assert_eq!(e.drawing.views.len(), 3);
        // the top view: below the front in first angle
        let top = e.drawing.views[1].id;
        let info = e.layout().views[&top].clone();
        // the hole's outer circle (r 11.5 about (-30, 0)) at its right
        let p = info.xform.to_sheet([-18.5, 0.0]);
        e.start_dimension(DimMode::Smart);
        e.pointer_move(p);
        let hp = e.hover_pick.clone();
        assert!(hp.is_some(), "nothing under {p:?}");
        // an edge (its number follows the showcase; the Ø23 below says
        // which)
        assert!(hp.unwrap().element.as_str().starts_with("Edge"));
        e.click(p, false, 1);
        let place = geom::add(p, [20.0, -20.0]);
        e.click(place, false, 1);
        let a = e.drawing.annotations.last().expect("a dimension").id;
        assert_eq!(e.layout().annotations[&a].text.as_deref(), Some("Ø23"));
    }

    #[test]
    fn the_showcase_round_end_dimensions_to_its_silhouette() {
        let mut d = Drawing::new("Showcase", "D1", Standard::Iso);
        let m = d.add_model("Showcase", "Body".into());
        d.add_sheet(Paper::A3, Orientation::Landscape, Some("iso".into()));
        let mut models = BTreeMap::new();
        models.insert(
            m,
            ModelDoc {
                doc: DocId(1),
                object: "Body".into(),
                generation: 0,
                missing: false,
            },
        );
        let mut e = DrawingEditor::new(DrawingId(1), d, models, System::default());
        let s = e.drawing.sheets[0].id;
        e.standard_3_view(s);
        serve_showcase(&mut e);
        serve_showcase(&mut e);
        let front = e.drawing.views[0].id;
        let info = e.layout().views[&front].clone();
        // the round end (r 25 about x = -30) seen side-on: its outline at
        // x = -55 names the face, not an edge
        let left = info.xform.to_sheet([-55.0, 6.0]);
        e.start_dimension(DimMode::Smart);
        e.pointer_move(left);
        let hp = e.hover_pick.clone().expect("the silhouette picks");
        assert_eq!(hp.at, AnchorAt::Silhouette);
        assert!(hp.element.as_str().starts_with("Face"), "{}", hp.element);
        e.click(left, false, 1);
        // the flat end at x = 40
        let right = info.xform.to_sheet([40.0, 6.0]);
        e.pointer_move(right);
        e.click(right, false, 1);
        e.click(info.xform.to_sheet([-7.5, 30.0]), false, 1);
        let a = e.drawing.annotations.last().expect("a dimension").id;
        assert_eq!(e.layout().annotations[&a].text.as_deref(), Some("95"));
        // the engine names the face; the dimension keeps its side
        let reqs = e.take_requests();
        let Some(Request::AddRefs { elements, .. }) =
            reqs.iter().find(|r| matches!(r, Request::AddRefs { .. }))
        else {
            panic!("{reqs:?}")
        };
        let indices = elements.iter().map(|x| x.0).collect();
        e.on_refs_added(a, indices, vec!["r-face".into(), "r-end".into()]);
        e.on_resolved(vec![
            Resolved {
                reference: "r-face".into(),
                state: RefState::Ok,
                element: Some(hp.element.clone()),
                geometry: Some(cad_protocol::methods::drawing::ElementGeometry::Cylinder {
                    origin: [-30.0, 0.0, 6.0],
                    axis: [0.0, 0.0, -1.0],
                    radius: 25.0,
                }),
                candidates: vec![],
                body: None,
                hole: None,
            },
            Resolved {
                // the flat end's front edge, nearer the viewer than the axis:
                // parallel on paper, measured as drawn
                reference: "r-end".into(),
                state: RefState::Ok,
                element: None,
                geometry: Some(cad_protocol::methods::drawing::ElementGeometry::Line {
                    start: [40.0, -19.0, 0.0],
                    end: [40.0, -19.0, 12.0],
                }),
                candidates: vec![],
                body: None,
                hole: None,
            },
        ]);
        assert_eq!(e.layout().annotations[&a].text.as_deref(), Some("95"));
    }

    #[test]
    fn a_view_dropped_on_another_sheet_moves_there_with_its_children() {
        let mut e = editor();
        let front = with_front(&mut e);
        let s1 = e.drawing.sheets[0].id;
        let m = e.drawing.models[0].id;
        e.change("Projected View", |d| {
            d.add_view(
                s1,
                m,
                ViewKind::Projected {
                    parent: front,
                    dir: [0, -1],
                },
                [100.0, 200.0],
            );
        });
        e.add_sheet();
        serve(&mut e);
        let s2 = e.drawing.sheets[1].id;
        let o2 = e.drawing.sheet_origin(s2);
        // drag the front view (at 100, 150 on sheet 1) onto sheet 2
        e.selection = vec![Sel::View(front)];
        let g = grip_of(&mut e, front);
        e.press(g, false);
        e.pointer_move(geom::add(g, o2));
        e.release(geom::add(g, o2), true, false);
        let v = e.drawing.view(front).unwrap();
        assert_eq!(v.sheet, s2);
        assert!((v.at[0] - 100.0).abs() < 1e-6, "{:?}", v.at);
        // its projected child came along, still in line
        let kid = e.drawing.views.iter().find(|x| x.id != front).unwrap();
        assert_eq!(kid.sheet, s2);
        assert_eq!(kid.at[0], v.at[0]);
        assert_eq!(e.undo_label(), Some("Move View"));
    }

    #[test]
    fn a_view_dragged_takes_the_views_in_line_with_it_only_along_their_line() {
        // The view beside the
        // front follows it up and down only, the one below it sideways only
        let mut e = editor();
        let front = with_front(&mut e);
        let s1 = e.drawing.sheets[0].id;
        let m = e.drawing.models[0].id;
        let (mut side, mut below) = (None, None);
        e.change("Projected View", |d| {
            side = Some(d.add_view(
                s1,
                m,
                ViewKind::Projected {
                    parent: front,
                    dir: [1, 0],
                },
                [250.0, 150.0],
            ));
            below = Some(d.add_view(
                s1,
                m,
                ViewKind::Projected {
                    parent: front,
                    dir: [0, -1],
                },
                [100.0, 250.0],
            ));
        });
        serve(&mut e);
        let (side, below) = (side.unwrap(), below.unwrap());
        let at = |e: &DrawingEditor, v| e.drawing.view(v).unwrap().at;
        let near = |a: P2, b: P2| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
        let start = at(&e, front);
        e.alt = true; // no snapping: the offsets exactly
        e.selection = vec![Sel::View(front)];
        let g = grip_of(&mut e, front);
        e.press(g, false);
        e.pointer_move(geom::add(g, [30.0, 20.0]));
        e.release(geom::add(g, [30.0, 20.0]), true, false);
        assert!(
            near(at(&e, front), geom::add(start, [30.0, 20.0])),
            "{:?}",
            at(&e, front)
        );
        assert!(
            near(at(&e, side), [250.0, 170.0]),
            "beside: {:?}",
            at(&e, side)
        );
        assert!(
            near(at(&e, below), [130.0, 250.0]),
            "below: {:?}",
            at(&e, below)
        );
        // the side view dragged: anywhere, its parent coming up and down
        // with it, the one below its parent not (every view
        // in line leads, not only the parent)
        e.selection = vec![Sel::View(side)];
        let g = grip_of(&mut e, side);
        e.press(g, false);
        e.pointer_move(geom::add(g, [15.0, -10.0]));
        e.release(geom::add(g, [15.0, -10.0]), true, false);
        assert!(near(at(&e, side), [265.0, 160.0]), "{:?}", at(&e, side));
        assert!(
            near(at(&e, front), geom::add(start, [30.0, 10.0])),
            "its parent, up: {:?}",
            at(&e, front)
        );
        assert!(
            near(at(&e, below), [130.0, 250.0]),
            "below its parent: {:?}",
            at(&e, below)
        );
        // the front and the side picked together both move the whole way
        e.selection = vec![Sel::View(side), Sel::View(front)];
        let g = grip_of(&mut e, front);
        e.press(g, false);
        e.pointer_move(geom::add(g, [-10.0, 10.0]));
        e.release(geom::add(g, [-10.0, 10.0]), true, false);
        assert!(
            near(at(&e, side), [255.0, 170.0]),
            "beside, picked: {:?}",
            at(&e, side)
        );
        assert!(
            near(at(&e, below), [120.0, 250.0]),
            "below, not picked: {:?}",
            at(&e, below)
        );
    }

    #[test]
    fn a_picked_note_in_a_view_moved_part_way_takes_the_rest_of_the_move() {
        // The side view dragged takes its parent up and down
        // only; a note in the parent, picked too, still moves the whole way
        let mut e = editor();
        let front = with_front(&mut e);
        let s1 = e.drawing.sheets[0].id;
        let m = e.drawing.models[0].id;
        let (mut side, mut note) = (None, None);
        e.change("Setup", |d| {
            side = Some(d.add_view(
                s1,
                m,
                ViewKind::Projected {
                    parent: front,
                    dir: [1, 0],
                },
                [250.0, 150.0],
            ));
            note = Some(d.add_annotation(
                Placement::View(front),
                AnnKind::Note(cad_drawing::model::Note {
                    text: "N".into(),
                    ..Default::default()
                }),
            ));
        });
        serve(&mut e);
        let (side, note) = (side.unwrap(), note.unwrap());
        let note_at = |e: &DrawingEditor| match &e.drawing.annotation(note).unwrap().kind {
            AnnKind::Note(n) => n.at,
            _ => unreachable!(),
        };
        let scale = e.drawing.view_scale(front).value();
        e.alt = true;
        e.selection = vec![Sel::View(side), Sel::Ann(note)];
        let g = grip_of(&mut e, side);
        e.press(g, false);
        e.pointer_move(geom::add(g, [15.0, -10.0]));
        e.release(geom::add(g, [15.0, -10.0]), true, false);
        // its view took the 10 up; the note the 15 across, itself (in the
        // view's frame, y up)
        let n = note_at(&e);
        assert!(
            (n[0] - 15.0 / scale).abs() < 1e-9 && n[1].abs() < 1e-9,
            "{n:?}"
        );
    }

    #[test]
    fn a_new_sheet_scale_keeps_views_centred_and_aligned() {
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        e.standard_3_view(s);
        serve(&mut e);
        let centre =
            |e: &DrawingEditor, i: usize| e.layout().views[&e.drawing.views[i].id].bounds.center();
        let before: Vec<P2> = (0..3).map(|i| centre(&e, i)).collect();
        assert!(apply_field(&mut e.drawing.clone(), &Field::SheetScale(s), "1:1").is_none());
        e.begin_edit(Field::SheetScale(s), "1:1".into());
        e.commit_editing();
        serve(&mut e);
        for (i, b) in before.iter().enumerate() {
            assert!(geom::dist(centre(&e, i), *b) < 1e-6, "view {i} moved");
        }
        // the side view is still in line with the front
        assert!((e.drawing.views[0].at[1] - e.drawing.views[2].at[1]).abs() < 1e-6);
    }

    /// The plate as a big part's view gives it: its outline cut into
    /// `n` pieces a side, each a model edge, with a vertex at each cut.
    fn fine_plate(n: usize) -> ProjectResult {
        let mut r = plate();
        r.curves.clear();
        r.points.clear();
        let corners = [
            [0.0, 0.0],
            [40.0, 0.0],
            [40.0, 20.0],
            [0.0, 20.0],
            [0.0, 0.0],
        ];
        for side in corners.windows(2) {
            let at = |k: usize| {
                let t = k as f64 / n as f64;
                [
                    side[0][0] + (side[1][0] - side[0][0]) * t,
                    side[0][1] + (side[1][1] - side[0][1]) * t,
                ]
            };
            for k in 0..n {
                r.curves.push(ProjectedCurve {
                    curve: Curve2::Line {
                        start: at(k),
                        end: at(k + 1),
                    },
                    visible: true,
                    class: EdgeClass::Sharp,
                    source: Some(ElementName(format!("Edge{}", r.curves.len() + 1))),
                    component: None,
                    edge_on: false,
                });
                r.points.push(ProjectedPoint {
                    at: at(k),
                    visible: true,
                    source: ElementName(format!("Vertex{}", r.points.len() + 1)),
                    component: None,
                });
            }
        }
        r
    }

    #[test]
    fn placing_a_dimension_or_a_note_on_big_views_is_within_the_budget() {
        // A dimension's or a note's preview copied the
        // drawing and laid all of it out, three times a frame. Three views
        // of 40,000 lines each and 300 notes on the sheet: one such
        // layout took 51 ms; a move with its preview now a quarter of the
        // click budget at most, even on a machine hard at work (2 ms
        // when idle).
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        e.standard_3_view(s);
        let big = fine_plate(10_000);
        for _ in 0..4 {
            for r in e.take_requests() {
                if let Request::Project {
                    key, generation, ..
                } = r
                {
                    e.on_projected(key, generation, big.clone());
                }
            }
        }
        e.change("Notes", |d| {
            for k in 0..300 {
                let at = [10.0 + (k % 30) as f64 * 12.0, 250.0 + (k / 30) as f64 * 4.0];
                d.add_annotation(
                    Placement::Sheet(s),
                    AnnKind::Note(Note {
                        text: format!("Note {k}"),
                        at,
                        ..Default::default()
                    }),
                );
            }
        });
        let v = e.drawing.views[0].id;
        let b = e.layout().views[&v].bounds;
        let o = e.drawing.sheet_origin(s);
        let mid = [(b.min[0] + b.max[0]) / 2.0 + o[0], b.min[1] + o[1]];
        let time = |e: &mut DrawingEditor| {
            let start = std::time::Instant::now();
            let mut drawn = 0;
            for i in 0..10 {
                e.pointer_move([mid[0] + f64::from(i), mid[1] + 15.0 + f64::from(i)]);
                drawn += e.preview().items.len();
            }
            (start.elapsed() / 10, drawn)
        };
        // a dimension between two points of the view's edge, about to be
        // placed
        e.start_dimension(DimMode::Smart);
        for at in [mid, [mid[0] + 20.0, mid[1]]] {
            e.pointer_move(at);
            e.click(at, false, 1);
        }
        let (per_move, drawn) = time(&mut e);
        assert!(drawn > 0, "the dimension is previewed");
        assert!(
            per_move < crate::perf::TEST_BUDGET / 4,
            "{per_move:?} a move"
        );
        // a note's text over the view, its tip on the edge
        e.tool = None;
        e.start(Tool::Note {
            tip: None,
            on_sheet: false,
        });
        e.click(mid, false, 1);
        let (per_move, drawn) = time(&mut e);
        assert!(drawn > 0, "the note is previewed");
        assert!(
            per_move < crate::perf::TEST_BUDGET / 4,
            "{per_move:?} a move"
        );
    }

    #[test]
    fn projections_nothing_wants_and_old_undo_steps_go() {
        // Every frame a tool ever previewed stayed in
        // the caches, and every step of Undo kept a whole drawing
        let mut e = editor();
        let v = with_front(&mut e);
        let m = e.drawing.models[0].id;
        // forty ways looked at (a tool's previews), none placed
        for k in 0..40 {
            let a = f64::from(k) * 0.05;
            let frame = ViewFrame {
                toward_viewer: [a.sin(), -a.cos(), 0.0],
                right: [a.cos(), a.sin(), 0.0],
            };
            e.on_projected(ProjKey::new(m, &frame, None), 0, plate());
        }
        e.pump();
        assert_eq!(e.cache.len(), 1 + SPARE_PROJECTIONS);
        assert!(
            e.cache.contains_key(&e.view_key(v)),
            "the view keeps its lines"
        );
        assert!(e.cached_for_view(v).is_some());
        // Undo goes back so far, the oldest steps let go
        for _ in 0..(UNDO_DEPTH + 20) {
            e.change("Move", |d| {
                if let Some(view) = d.views.first_mut() {
                    view.at[0] += 1.0;
                }
            });
        }
        assert_eq!(e.undo.len(), UNDO_DEPTH);
        for _ in 0..UNDO_DEPTH {
            assert!(e.undo());
        }
        assert!(!e.undo());
        assert!((e.drawing.views[0].at[0] - (100.0 + 20.0)).abs() < 1e-9);
    }

    #[test]
    fn a_drawing_in_the_background_projects_once_its_tab_shows() {
        // Every change of the part sent every view of
        // every open drawing to the engine, shown or not, each generation
        // run in turn after newer ones were asked for
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        e.standard_3_view(s);
        serve(&mut e);
        assert_eq!(e.drawing.views.len(), 3);
        let projects = |r: &[Request]| -> Vec<(ProjKey, u64)> {
            r.iter()
                .filter_map(|r| match r {
                    Request::Project {
                        key, generation, ..
                    } => Some((key.clone(), *generation)),
                    _ => None,
                })
                .collect()
        };
        // edited twice while another tab shows: nothing goes, and what
        // waits is each view's lines once, of the part as it is now
        e.model_changed(DocId(1));
        assert!(projects(&e.take_requests_showing(false)).is_empty());
        e.model_changed(DocId(1));
        assert!(projects(&e.take_requests_showing(false)).is_empty());
        assert!(!e.sends(false), "nothing to wait for in the background");
        assert!(e.sends(true));
        let shown = projects(&e.take_requests_showing(true));
        assert_eq!(shown.len(), 3, "{shown:?}");
        assert!(shown.iter().all(|(_, g)| *g == 2));
        assert!(e.take_requests_showing(true).is_empty());
    }

    #[test]
    fn a_pointer_move_over_big_views_is_within_the_budget() {
        // Every move finds what is under it, a vertex before its line: it copied every view's lines and points to look,
        // three times over. Three views of 40,000 lines each, within the
        // click budget even in a debug build.
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        e.standard_3_view(s);
        let big = fine_plate(10_000);
        for _ in 0..4 {
            for r in e.take_requests() {
                if let Request::Project {
                    key, generation, ..
                } = r
                {
                    e.on_projected(key, generation, big.clone());
                }
            }
        }
        assert_eq!(e.drawing.views.len(), 3);
        let v = e.drawing.views[0].id;
        let b = e.layout().views[&v].bounds;
        let o = e.drawing.sheet_origin(s);
        let start = std::time::Instant::now();
        for i in 0..10 {
            let x = b.min[0] + (b.max[0] - b.min[0]) * f64::from(i) / 10.0;
            e.pointer_move([x + o[0], b.min[1] + o[1]]);
        }
        let per_move = start.elapsed() / 10;
        assert!(per_move < crate::perf::TEST_BUDGET, "{per_move:?} a move");
        assert!(e.hover.is_some(), "the view's bottom edge is under it");
    }

    /// A title block's cell answers a click outside Edit
    /// Sheet Format: lit and its field shown in the Sheet panel, typed
    /// into on a double-click, the sheet showing it as it is typed.
    #[test]
    fn a_title_block_cell_is_filled_in_on_a_double_click() {
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        let f = e.drawing.sheet_format(s).unwrap();
        let (i, title) = f
            .fields
            .iter()
            .enumerate()
            .find(|(_, x)| x.name == "drawn_by")
            .map(|(i, x)| (i, x.cell))
            .unwrap();
        let at = e.to_canvas(s, title.center());
        e.pointer_move(at);
        assert_eq!(
            e.hover,
            Some(Sel::Field(s, i as u8)),
            "lit under the pointer"
        );
        e.click(at, false, 1);
        assert_eq!(e.selection, vec![Sel::Field(s, i as u8)]);
        assert!(e.editing.is_none(), "a click only lights it");
        e.click(at, false, 2);
        assert!(matches!(
            &e.editing,
            Some(FieldEdit { target: Field::SheetField(x, n), .. }) if *x == s && n == "drawn_by"
        ));
        for ch in "JD".chars() {
            e.type_key(&ch.to_string(), Some(ch), false);
        }
        assert!(
            e.layout().sheets[0]
                .items
                .iter()
                .any(|it| matches!(it, Item::Text(t) if t.text == "JD")),
            "the cell reads as typed"
        );
        e.type_key("enter", None, false);
        assert_eq!(
            e.drawing.sheets[0]
                .fields
                .get("drawn_by")
                .map(String::as_str),
            Some("JD")
        );
        // a locked sheet's cells do not answer
        e.toggle_locked(Node::Sheet(s));
        e.selection.clear();
        e.click(at, false, 1);
        assert!(e.selection.is_empty());
    }

    /// A drawing tool's inputs are pick boxes, the one
    /// clicks go into ringed; a pick's × takes it out with what was
    /// picked after it in its view.
    #[test]
    fn drawing_tools_show_their_picks_in_boxes_and_take_them_out() {
        let mut e = editor();
        let v = with_front(&mut e);
        e.start_dimension(DimMode::Smart);
        e.click([120.0, 150.2], false, 1);
        let boxes = e.tool_inputs();
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0].entries[0].label, "Edge of Drawing View1");
        assert!(boxes[0].active);
        e.click([100.2, 140.0], false, 1);
        let labels: Vec<String> = e.tool_inputs()[0]
            .entries
            .iter()
            .map(|x| x.label.clone())
            .collect();
        assert_eq!(
            labels,
            ["Edge 1 of Drawing View1", "Edge 2 of Drawing View1"]
        );
        e.tool_unpick("picks", Some(0));
        assert!(matches!(&e.tool, Some(Tool::Dimension { picks, .. }) if picks.len() == 1));
        e.tool = None;
        // Section: the view's box, then the cut line's
        e.start(Tool::Section {
            parent: None,
            a: None,
            b: None,
            flip: false,
            aligned: true,
        });
        let b = e.tool_inputs();
        assert_eq!((b[0].id, b[0].active, b[1].active), ("view", true, false));
        e.click([110.0, 140.0], false, 1);
        let b = e.tool_inputs();
        assert_eq!(b[0].entries[0].label, "Drawing View1");
        assert_eq!(b[1].entries[0].label, "Start");
        assert!(!b[0].active && b[1].active);
        // the view taken out: its cut line goes with it
        e.tool_unpick("view", Some(0));
        assert!(matches!(
            e.tool,
            Some(Tool::Section {
                parent: None,
                a: None,
                b: None,
                ..
            })
        ));
        let _ = v;
    }

    /// One click in empty space places a note with no
    /// leader; a click on the model starts its leader there.
    #[test]
    fn a_note_in_empty_space_has_no_leader() {
        let mut e = editor();
        let v = with_front(&mut e);
        e.start(Tool::Note {
            tip: None,
            on_sheet: false,
        });
        e.pointer_move([300.0, 60.0]);
        assert!(
            !e.preview().items.is_empty(),
            "the note follows the pointer"
        );
        e.click([300.0, 60.0], false, 1);
        let a = e.drawing.annotations.last().unwrap().id;
        assert!(matches!(
            &e.drawing.annotation(a).unwrap().kind,
            AnnKind::Note(n) if n.leaders.is_empty()
        ));
        assert!(matches!(e.editing, Some(FieldEdit { target: Field::Note(x), .. }) if x == a));
        e.type_key("enter", None, true);
        // on the bottom edge: a leader, then the text
        e.start(Tool::Note {
            tip: None,
            on_sheet: false,
        });
        e.click([120.0, 150.2], false, 1);
        assert!(matches!(
            &e.tool,
            Some(Tool::Note {
                tip: Some((_, _, Some(_))),
                ..
            })
        ));
        e.click([150.0, 175.0], false, 1);
        let b = e.drawing.annotations.last().unwrap().id;
        assert!(matches!(
            &e.drawing.annotation(b).unwrap().kind,
            AnnKind::Note(n) if n.leaders.len() == 1
        ));
        assert_eq!(
            e.drawing.annotation(b).unwrap().placement,
            Placement::View(v)
        );
    }

    /// The arrows nudge what is selected a millimetre,
    /// Shift ten; arrows held down are one undo step.
    #[test]
    fn the_arrows_nudge_what_is_selected() {
        let mut e = editor();
        let v = with_front(&mut e);
        let at = e.drawing.view(v).unwrap().at;
        assert!(!e.nudge([NUDGE_MM, 0.0]), "nothing selected");
        e.selection = vec![Sel::View(v)];
        let undo = e.undo.len();
        for _ in 0..3 {
            assert!(e.nudge([NUDGE_MM, 0.0]));
        }
        assert!(e.nudge([0.0, -NUDGE_FAR_MM]));
        let now = e.drawing.view(v).unwrap().at;
        assert!((now[0] - at[0] - 3.0).abs() < 1e-9 && (now[1] - at[1] + 10.0).abs() < 1e-9);
        assert_eq!(e.undo.len(), undo + 1, "one step");
        assert_eq!(e.undo_label(), Some("Nudge"));
        e.undo();
        assert_eq!(e.drawing.view(v).unwrap().at, at);
    }

    /// G with nothing selected moves the view whose line
    /// the pointer is on.
    #[test]
    fn g_takes_the_view_under_the_pointer() {
        let mut e = editor();
        let v = with_front(&mut e);
        e.pointer_move([120.0, 150.2]);
        assert!(matches!(e.hover, Some(Sel::Edge(..))));
        assert!(e.grab());
        assert_eq!(e.selection, vec![Sel::View(v)]);
        assert!(matches!(&e.tool, Some(Tool::Grab(c)) if c.views.len() == 1));
    }

    /// Standard 3 View lays out an empty sheet; one with
    /// views is refused, saying which view shows what.
    #[test]
    fn standard_3_view_refuses_a_sheet_laid_out_already() {
        let mut e = editor();
        let s = e.drawing.sheets[0].id;
        assert!(e.standard_3_refusal(s).is_none());
        with_front(&mut e);
        let why = e.standard_3_refusal(s).expect("refused");
        assert!(
            why.starts_with("Drawing View1 already shows Plate"),
            "{why}"
        );
        e.standard_3_view(s);
        serve(&mut e);
        assert_eq!(e.drawing.views.len(), 1, "nothing stacked on top");
    }

    /// A dimension's value is never typed over in passing:
    /// a double-click offers it in the Override value, kept as it is it
    /// overrides nothing; typed, it is an override, shown and underlined,
    /// the measured value still the panel's. Text either side is its own.
    #[test]
    fn a_dimension_override_is_explicit_and_marked() {
        let mut e = editor();
        with_front(&mut e);
        e.start_dimension(DimMode::Smart);
        e.click([120.0, 150.2], false, 1);
        e.click([120.0, 165.0], false, 1);
        e.tool = None;
        let a = e.drawing.annotations.last().unwrap().id;
        let text_at = e.layout().annotations[&a].text_box.unwrap().center();
        let p = e.to_canvas(e.drawing.sheets[0].id, text_at);
        e.click(p, false, 1);
        e.click(p, false, 2);
        assert!(matches!(
            &e.editing,
            Some(FieldEdit { target: Field::DimOverride(x), buf, .. }) if *x == a && buf.text == "40"
        ));
        e.type_key("enter", None, false);
        let dim = |e: &DrawingEditor| match &e.drawing.annotation(a).unwrap().kind {
            AnnKind::Dimension(x) => x.clone(),
            _ => panic!(),
        };
        assert_eq!(dim(&e).value_override, None, "kept as it was: no override");
        e.click(p, false, 2);
        for ch in "25".chars() {
            e.type_key(&ch.to_string(), Some(ch), false);
        }
        e.type_key("enter", None, false);
        assert_eq!(dim(&e).value_override, Some(25.0));
        assert_eq!(e.layout().annotations[&a].text.as_deref(), Some("25"));
        assert_eq!(e.layout().annotations[&a].value, Some(40.0));
        assert!(layout::overridden(&e.drawing, &dim(&e)));
        // text before and after, the value between left alone
        e.begin_edit(Field::DimBefore(a), String::new());
        for ch in "2X ".chars() {
            e.type_key(&ch.to_string(), Some(ch), false);
        }
        e.type_key("enter", None, false);
        assert_eq!(dim(&e).text, "2X {{dim}}");
        assert_eq!(field_text(&e, &Field::DimAfter(a)), "");
        // emptied, the model's value again (its field starts with the
        // override selected, as the panel opens it)
        let now = field_text(&e, &Field::DimOverride(a));
        assert_eq!(now, "25");
        e.begin_edit(Field::DimOverride(a), now);
        e.type_key("backspace", None, false);
        e.type_key("enter", None, false);
        assert_eq!(dim(&e).value_override, None);
        assert_eq!(e.layout().annotations[&a].text.as_deref(), Some("2X 40"));
    }
}
