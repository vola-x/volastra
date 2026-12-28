//! Editing inside an open sketch: the solved sketch as the kernel last
//! returned it, selection and hover, the active drawing tool, Automode
//! Dimension, adding relations in either order, typed values, dragging,
//! and undo/redo. No GPUI: [`crate::app_state::AppState`] feeds it pointer
//! positions in sketch coordinates and keys, sends what it queues in
//! [`Editor::take_requests`] to the kernel, and hands the replies back.
//!
//! Feedback never waits for the kernel. A committed tool gesture shows as a
//! ghost until the solved sketch arrives; undo shows the snapshot at once
//! and only then tells the kernel. Tool events that arrive while a commit
//! is in flight are held and replayed after it, so the tool always knows
//! the ids of what it just made (chaining lines needs them).

use crate::app_state::SketchTool;
use crate::value_field::{Typed, ValueField};
use cad_core::document::Variable;
use cad_core::ids::{ElementName, ObjectName};
use cad_core::units::{Quantity, Vars};
use cad_protocol::methods::sketch::DragPhase;
use cad_protocol::sketch::{BoxPlace, EntitySource, GeoRef, SketchEntity, SpacePlane};
use cad_sketch::clipboard::Clip;
use cad_sketch::control_points;
use cad_sketch::dimension::{self, ArcCondition, DimSpec};
use cad_sketch::dof::{self, GeometryState};
use cad_sketch::entry;
use cad_sketch::history::SketchHistory;
use cad_sketch::items::{self, SketchItem};
use cad_sketch::relations::{self, Relation};
use cad_sketch::snap::{Snap, SnapKind, SnapSettings};
use cad_sketch::space::Axis;
use cad_sketch::spline::Nurbs;
use cad_sketch::tools::{self, ToolContext, ToolEvent, ToolOutput};
use cad_sketch::{
    ConstraintId, ConstraintKind, GeoId, Geometry, Point2, PointPos, SketchModel, SketchOp,
    SketchState, SolveStatus,
};
use cad_words::StepName;
use cad_words::ui::sketch_edit as words;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;

/// Pick and snap radius, logical pixels: a curve's (a point's is
/// `SketchLook::point_reach`).
pub const PICK_PX: f64 = 8.0;

/// How a sketch's curves and points are drawn and how near a point picks
/// (Settings › Appearance › Sketch): this computer's, as the view's other
/// looks are, every sketch alike. Logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct SketchLook {
    /// A curve's width (one hovered or selected a little wider).
    pub line: f64,
    /// A point's diameter (one hovered or selected larger).
    pub point: f64,
    /// How near the pointer must be to a point for it to be picked, or
    /// snapped to, rather than a curve beside it.
    pub point_reach: f64,
}

impl SketchLook {
    /// Each one's least and most, as Settings takes it typed.
    pub const LINE: (f64, f64) = (0.5, 8.0);
    pub const POINT: (f64, f64) = (2.0, 20.0);
    pub const POINT_REACH: (f64, f64) = (2.0, 30.0);

    /// A construction line's width, of a curve's: thinner, and lighter by
    /// its colour, so it does not distract from them. Hovered, selected or in trouble it is as
    /// wide as any curve.
    pub const CONSTRUCTION: f64 = 0.6;

    /// A hovered or selected curve's width: as much wider as at the
    /// widths the app drew before (2.0, and 2.8 lit).
    pub fn line_lit(&self) -> f64 {
        self.line + 0.8
    }

    /// A point's radius, and a hovered or selected one's, as much larger
    /// as the app drew it before (3.2 and 4.5).
    pub fn point_radius(&self, lit: bool) -> f64 {
        let r = self.point / 2.0;
        if lit { r * 4.5 / 3.2 } else { r }
    }

    /// How much wider than before the sketches shown in the model are
    /// drawn (their widths are this times what they were).
    pub fn line_scale(&self) -> f64 {
        self.line / Self::default().line
    }
}

impl Default for SketchLook {
    fn default() -> Self {
        SketchLook {
            line: 2.0,
            // 6.4 before Settings had it: a half step, as it steps
            point: 6.5,
            point_reach: PICK_PX,
        }
    }
}

/// What the cursor snaps to, switched in the dock at the top of the view.
/// Held Cmd still turns all of it off for one gesture. Kept in Settings
/// as left, every sketch and every launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Snaps {
    /// Ends, midpoints, centres, circle and arc quadrants, the origin.
    pub points: bool,
    /// Anywhere on a line or curve.
    pub curves: bool,
    /// Lined up with points (the dashed guides).
    pub inference: bool,
}

impl Default for Snaps {
    fn default() -> Self {
        Self {
            points: true,
            curves: true,
            inference: true,
        }
    }
}

/// Modifier keys that change what the pointer does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    /// ⌘ (Ctrl on Windows and Linux): no snapping and no automatic
    /// relations for this gesture.
    pub cmd: bool,
    /// Shift: add to the selection, or take out (`cad_tools::gesture`).
    pub shift: bool,
    /// Alt (⌥ on a Mac): with no tool, a click takes the chain, ⌘ and Alt
    /// those alike (`cad_tools::gesture`).
    pub alt: bool,
}

impl Mods {
    /// From the platform's modifier state: `primary` is ⌘ on a Mac, Ctrl
    /// elsewhere (`shell::primary`).
    /// The keys as the selection grammar reads them
    /// (`cad_tools::gesture`).
    pub fn keys(self) -> cad_tools::gesture::Keys {
        cad_tools::gesture::Keys {
            primary: self.cmd,
            alt: self.alt,
            shift: self.shift,
        }
    }

    pub fn from_keys(primary: bool, alt: bool, shift: bool) -> Self {
        Self {
            cmd: primary,
            shift,
            alt,
        }
    }
}

/// What clicks do when no drawing tool is active.
#[derive(Clone, Debug, PartialEq)]
pub enum EditMode {
    Select,
    /// Automode Dimension: pick one or two entities, then click to place.
    Dimension {
        picked: Vec<SketchItem>,
    },
    /// A relation chosen first; picks complete it.
    Relation {
        relation: Relation,
        picked: Vec<SketchItem>,
    },
    /// Project Geometry: clicks bring the model under the sketch into it,
    /// as references linked to the model.
    Project,
    /// Intersection Curve started with nothing picked (the tool
    /// first): each body or surface clicked is crossed with the sketch
    /// plane; Enter crosses `part`, every body.
    Intersect {
        part: ObjectName,
    },
}

/// What a 3D sketch adds to its editor (`crate::sketch_space`,
/// `cad_sketch::space`): `Editor::model` is the sketch as the view sees it.
#[derive(Clone, Debug)]
pub struct SpaceEdit {
    /// How it is seen now.
    pub lens: cad_sketch::space::Lens,
    /// The sketch as the engine holds it.
    pub truth: SketchState,
    /// Where each click of the running tool came down.
    pub clicks: Vec<cad_sketch::space::Click>,
    /// The clicks a curve through them begins at (those before are made).
    pub since: usize,
    /// The model under it as the engine says, where it is, and faces picked.
    pub underlay: Vec<cad_sketch::UnderlayItem>,
    /// The underlay was last seen through another lens.
    pub underlay_stale: bool,
    /// A gizmo's drag: where the point goes in space.
    pub to3: Option<cad_protocol::sketch::Point3>,
    /// The sketch as seen square on to each plane it reads a relation on
    /// (`Space::planes`), what a dimension read there is laid out on from any
    /// other view.
    pub on_planes: Vec<SketchModel>,
    /// The plane clicked in the tree: Normal To goes to it, and what is drawn while
    /// the view is normal to it lands on it, over any other plane parallel to it.
    pub plane_picked: Option<cad_core::ids::ObjectName>,
    /// The model's face under the pointer, kept while a tool that takes faces
    /// runs (the Bridge's ends).
    pub face_under: Option<tools::OnFace>,
}

/// What a control-point edit makes of a curve (a control point deleted, the
/// degree changed): [`Nurbs`]' maths, made to the curve as it shows on a plane
/// and to each pair of its coordinates in a 3D sketch
/// (`control_points::reshape_in_space`).
type Reshape = Box<dyn Fn(&Nurbs) -> Option<Nurbs>>;

impl SpaceEdit {
    /// The sketch as a tool that works in space reads it.
    pub fn cx(&self) -> tools::SpaceCx<'_> {
        tools::SpaceCx {
            lens: &self.lens,
            truth: &self.truth,
            underlay: &self.underlay,
            face: self.face_under.as_ref(),
        }
    }

    /// The sketch as seen square on to each of its planes, after it changed.
    pub fn see_on_planes(&mut self) {
        self.on_planes = self
            .truth
            .space
            .iter()
            .flat_map(|s| s.planes.iter())
            .map(|p| SketchModel::new(cad_sketch::space::Lens::square_on(p).seen(&self.truth)))
            .collect();
    }
}

pub struct ActiveTool {
    pub kind: SketchTool,
    tool: Box<dyn tools::SketchTool>,
    pub out: ToolOutput,
    /// The field typing goes to (Tab moves it).
    pub focus: usize,
}

impl ActiveTool {
    /// The tool's points as they are seen now.
    pub fn remap(&mut self, to: &dyn Fn(Point2) -> Point2) {
        self.tool.remap(to);
    }

    pub fn busy(&self) -> bool {
        self.tool.busy()
    }

    /// Whether it may move to another sketch while busy
    /// (`SketchTool::may_move`).
    pub fn may_move(&self) -> bool {
        self.tool.may_move()
    }
}

/// A value being typed into a tool field (the shared numeric field,
/// `value_field`).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub field: usize,
    pub value: ValueField,
}

/// A dimension's value being typed in place: a value with units, or an
/// expression of the part's variables that binds it (`value_field`).
#[derive(Clone, Debug, PartialEq)]
pub struct DimEdit {
    pub constraint: ConstraintId,
    pub field: ValueField,
    /// Just placed: Esc keeps the measured value, Enter amends the same
    /// undo step.
    pub fresh: bool,
}

/// A value typed while Automode Dimension's picks follow the pointer: the
/// dimension is placed where the pointer is, as a click there would place
/// it, and what is typed before its field opens (its reply still out) goes
/// into the field as it opens (`Editor::type_ahead_dimension`). The keys
/// were dropped before, and Enter put the picks down with nothing made.
#[derive(Clone, Debug, Default, PartialEq)]
struct DimAhead {
    text: String,
    /// Enter came too: the value is applied as the field opens.
    enter: bool,
    /// Esc came too: the measured value is kept and no field opens.
    escaped: bool,
}

/// A dimension's label being dragged: where it is, and from where on it
/// it was grabbed.
#[derive(Clone, Copy, Debug)]
struct DimDrag {
    id: ConstraintId,
    grab: Point2,
    at: Point2,
    moved: bool,
}

/// A step of 1, 2 or 5 times a power of ten, at least `at_least`: what a
/// dragged radius goes in.
fn nice_step(at_least: f64) -> f64 {
    if at_least <= 0.0 || !at_least.is_finite() {
        return 0.01;
    }
    let ten = 10f64.powf(at_least.log10().floor());
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * ten)
        .find(|s| *s >= at_least)
        .unwrap_or(10.0 * ten)
}

/// A sketch entity turned by its handle: about its base
/// point, from the rotation it had and the pointer's angle when grabbed,
/// degrees; the sketch hears at the end, as a dimension's label does.
#[derive(Clone, Copy, Debug)]
struct Turn {
    id: u32,
    base: Point2,
    grab: f64,
    from: f64,
    now: f64,
    /// Its scale when it was taken, and now (the gizmo's scale circle).
    scale_from: f64,
    scale: f64,
    moved: bool,
}

/// A fillet's round dragged by its handle:
/// toward its corner smaller, away larger, the run's rounds with it, shown
/// on the editor's copy; the sketch hears the radius at the end.
#[derive(Clone, Debug)]
struct RoundDrag {
    arc: GeoId,
    radius: ConstraintId,
    diameter: bool,
    corner: Point2,
    /// From the arc's middle toward the corner, a unit.
    way: Point2,
    /// The middle's distance from the corner per unit of radius.
    k: f64,
    /// The sketch as it was, to put back.
    from: cad_protocol::sketch::SketchState,
    from_r: f64,
    /// The sketch as the radius now has it.
    shown: Option<cad_protocol::sketch::SketchState>,
    now: f64,
}

#[derive(Clone, Debug)]
struct Drag {
    item: SketchItem,
    grab: Point2,
    /// The dragged point (or a line's midpoint) when the drag began.
    start: Point2,
    began: bool,
    sending: bool,
    pending: Option<Point2>,
    last: Point2,
    /// The rest of the selection when the item dragged is among it: it all
    /// moves together.
    along: Vec<GeoRef>,
    /// A circle dragged by its rim, its centre held.
    rim: bool,
    /// The sketch's curves as the drag began, once it has: what is no
    /// longer there moves with it.
    from: Vec<cad_sketch::GeometryItem>,
}

/// Work for the kernel, sent in order by the app state.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Apply {
        name: StepName,
        ops: Vec<SketchOp>,
        then: AfterApply,
    },
    Move {
        geo: GeoId,
        pos: PointPos,
        to: Point2,
        /// A 3D sketch's: where it goes in space.
        to3: Option<cad_protocol::sketch::Point3>,
        phase: DragPhase,
        /// The rest of the selection, dragged with it.
        along: Vec<GeoRef>,
    },
    /// An item another part offers brought in, the sketch as it is: a step of
    /// its own, `item` the name it is offered under.
    BringIn { item: ObjectName, name: StepName },
    /// The curves written as a sketch entity template,
    /// and replaced by a copy of it where `replace`.
    SaveTemplate {
        curves: Vec<GeoId>,
        origin: GeoRef,
        name: String,
        to: tools::SaveTo,
        changed: String,
        replace: bool,
    },
}

/// What a reply to an apply means for the editor.
#[derive(Clone, Debug, PartialEq)]
pub enum AfterApply {
    /// A tool gesture: tell the tool the new ids.
    Tool,
    /// A dimension placed with Automode Dimension: remember where, and open
    /// its value for typing.
    Dimension { placement: Point2 },
    /// An undo or redo snapshot.
    Restore,
    /// Part of the previous step (no new undo entry).
    Amend,
    /// A relation added: kept, whatever else holds what it holds.
    Relation,
    /// Anything else that recorded an undo step.
    Step,
    /// ⌘V: the copies selected, their dimensions' labels
    /// put where the originals' were.
    Paste(Clip),
    /// What it added selected (Duplicate's copies of the model's edges).
    Select,
}

#[derive(Clone, Debug)]
enum Held {
    Tool(ToolEvent),
    BringIn(ObjectName, StepName),
    Undo,
    Redo,
}

/// What of the underlay a point the host gives the editor reaches. The underlay is the model and
/// the other sketches projected into this sketch's plane. What lies off the plane is drawn where it
/// is, its projection nowhere to be seen, so it is taken only where the view draws it, at the point
/// the host found it there; the pointer where it meets the plane takes only what lies in it
/// (hovering empty space lit the model's edges projected up to the plane, and a sketch's curve off
/// the plane, to pierce, would not pick).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Reach {
    /// All of it, where it projects: a host whose underlay lies in its
    /// plane (a drawing's sheet).
    #[default]
    All,
    /// The pointer where it meets the plane: what lies in it.
    Plane,
    /// The model's edge or vertex, or another sketch's curve or point,
    /// drawn under the pointer, as the underlay has it
    /// ([`Editor::underlay_seen`], [`Editor::underlay_item`]): that one.
    /// Never every item whose projection passes there: the nearest of
    /// those was another edge than the one drawn.
    Item(SketchItem),
}

/// What each relation says of the selection, worked out
/// once for a selection of a sketch: the dock, the context toolbar and the
/// panel ask on every render, which every pointer move brings, and a
/// selection of a whole sketch makes each answer as long as the sketch.
/// Kept with what it was worked out from: the selection, the sketch, and
/// the underlay the selection names.
struct Fits {
    selection: Vec<SketchItem>,
    state: SketchState,
    underlay: Vec<Option<cad_protocol::sketch::UnderlayItem>>,
    /// The plane a 3D sketch is seen on: two may show the same picture.
    plane: Option<SpacePlane>,
    applicable: Vec<Relation>,
    /// In `Relation::ALL`'s order.
    why_not: Vec<Option<cad_words::Text>>,
}

/// Which list a search the editor types narrows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchOf {
    /// Insert Sketch Entity's templates.
    Entity,
    /// The Text pane's fonts.
    Font,
}

/// What a running tool was given that is no sketch's own
/// ([`Editor::given`]).
#[derive(Clone, Debug, Default)]
pub struct Given {
    pub search: String,
    pub font_search: String,
    pub words: Option<String>,
    pub template: Option<cad_protocol::sketch::TemplateCopy>,
}

pub struct Editor {
    /// A 3D sketch's: `model` is then what the view sees of it.
    pub space: Option<SpaceEdit>,
    pub model: SketchModel,
    pub history: SketchHistory,
    pub selection: Vec<SketchItem>,
    /// What the last gesture took, for the same one again to widen it, and
    /// what a double-click's first click found.
    pub gestures: cad_tools::gesture::Memory<SketchItem>,
    /// While Edit Bridge runs: the curves hidden
    /// before it hid the bridge it replaces, put back as the tool ends.
    edit_hid: Option<Vec<GeoId>>,
    /// Under the cursor in the view.
    pub hover: Option<SketchItem>,
    /// What a click with the keys held would take of the hover: its run, the sketch, those alike; lit as the
    /// hover is. Empty with no key but Shift, a tool armed or a mode that
    /// picks for a relation or a dimension.
    pub hover_set: Vec<SketchItem>,
    /// The model's edges and vertices hovered or selected where the view
    /// draws them, which the view lights there (`AppState`): not drawn again
    /// at their projections (an edge lit where it is).
    pub in_view: Vec<SketchItem>,
    /// Of those, the ones selected, as the view names the element lit.
    pub seen: Vec<(SketchItem, ObjectName, ElementName)>,
    /// What of the underlay the point last given reaches (the host's).
    pub reach: Reach,
    /// What was hidden and what shown (the host's Hide and Show) when the
    /// underlay was asked for: it leaves out what was hidden then, and is
    /// asked for again when that changes.
    pub underlay_shown: Option<(BTreeSet<ObjectName>, BTreeSet<ObjectName>)>,
    /// The underlay element in play under the pointer (Pierce's curve,
    /// a snap's) is lit where the view draws it, not at its projection.
    pub underlay_in_view: bool,
    /// Under the cursor on a widget (a glyph, a dimension, a panel row);
    /// wins over `hover`.
    pub hover_widget: Option<SketchItem>,
    pub cursor: Option<Point2>,
    pub mode: EditMode,
    pub tool: Option<ActiveTool>,
    pub entry: Option<Entry>,
    /// The Text tool's words, while it runs: every key
    /// that types goes here unless a field of its is typed in
    /// (`words_typing`), and the tool is handed them as they change.
    pub words: Option<crate::text_field::TextField>,
    /// Which of the pane's rows they are: `words`, or a template's
    /// `changed`.
    pub words_of: &'static str,
    /// A copy of the part's own being saved to Imbrex, by its entity, with
    /// what changed as typed so far.
    pub sharing: Option<(u32, String)>,
    /// What narrows Insert Sketch Entity's list and the
    /// Text pane's font list, and the field while one is typed in: kept by
    /// the editor, so a part's sketch and a drawing's type them alike.
    pub entity_search: String,
    pub font_search: String,
    pub search: Option<(SearchOf, crate::text_field::TextField)>,
    /// Why a placed template's value was not kept, by
    /// the entity's id: said in its pane until a change is kept.
    pub entity_said: Option<(u32, cad_words::Text)>,
    pub dim_edit: Option<DimEdit>,
    /// What was typed for a dimension placed by typing, until its field
    /// opens.
    dim_ahead: Option<DimAhead>,
    /// Arcs and circles Automode Dimension picked with Shift: measured to
    /// their rims, not their centres (Min arc condition). Of the picks so far only.
    pub dim_rims: Vec<GeoId>,
    /// A dimension's label under the pointer while it is dragged: drawn
    /// there until the sketch has it.
    dim_drag: Option<DimDrag>,
    turn: Option<Turn>,
    round: Option<RoundDrag>,
    /// New geometry is construction geometry.
    pub construction: bool,
    /// `construction` as it was before a tool that draws construction
    /// geometry only while it runs ([`Editor::draw_construction`]).
    construction_was: Option<bool>,
    /// Committed but not solved yet: drawn as is until the reply.
    /// With whether each is construction.
    pub ghost: Vec<(Geometry, bool)>,
    /// What Check Sketch, or Exit Sketch, found wrong with the profile: marked in the view until the sketch
    /// changes or Esc.
    pub findings: Vec<cad_sketch::check::Finding>,
    /// Relations and dimensions the last step added: the likely culprits
    /// when the solver fails without naming any.
    pub last_added: Vec<ConstraintId>,
    /// The cursor's snap in the current gesture, for the status bar.
    pub snap: Option<Snap>,
    /// Sketch units per logical pixel at the current zoom.
    pub px: f64,
    pub mods: Mods,
    pub snaps: Snaps,
    /// How its curves and points are drawn and how near a point picks
    /// (Settings' `sketch_look`, set by the host as it opens and changes).
    pub look: SketchLook,
    /// Project Geometry: the underlay element under the pointer (an index
    /// into the model's underlay).
    pub project_hover: Option<usize>,
    /// The other sketches in the underlay: their curves and points hover
    /// and select (dimmed) as the sketch's own do, to project or relate to, as the model's edges and
    /// vertices do.
    pub other_sketches: BTreeSet<ObjectName>,
    /// The other sketches' construction curves in the underlay, by what
    /// they are (`GeoN` of a sketch): lit, they are drawn dashed, as they
    /// are when not lit and as the sketch's own.
    pub other_construction: BTreeSet<(ObjectName, ElementName)>,
    /// The other sketches themselves, by name: which of their curves run on
    /// from one, or are like it, is read on them, not on what this sketch sees
    /// of them.
    pub other_models: BTreeMap<ObjectName, SketchModel>,
    /// The part's variables, for `=name` in typed values (none in a
    /// drawing's sketch: its values are values).
    pub variables: Vec<Variable>,
    /// The document's units: its dimensions read and its values are
    /// typed in them (a drawing's sketch the drawing's).
    pub units: cad_core::units::Units,
    /// The part's first sketch, nothing else drawn or built yet
    /// (`Part::is_only_sketch`): its first dimension scales all of it
    /// (Scale Sketch on First Dimension).
    /// Never a drawing's sketch.
    pub scale_on_first: bool,
    /// The scale the sketch just took from its first dimension, for the
    /// view to follow ([`Self::take_rescaled`]).
    rescaled: Option<f64>,
    /// What a tool just put down at sizes typed for it, in the part's first
    /// sketch, for the view to show ([`Self::take_typed_in`]).
    typed_in: Vec<GeoId>,
    /// The gesture's tool fields typed as expressions of variables: field
    /// index to (value, expression). The dimensions they lock are bound
    /// once the kernel has made them.
    tool_bound: Vec<(usize, f64, String)>,
    /// Bound tool values of the step in flight, bound on its reply.
    bind_on_reply: Vec<(f64, String)>,
    drag: Option<Drag>,
    in_flight: usize,
    /// Tool gestures out to the solver (`AfterApply::Tool` steps), and how
    /// many of them came from a tool since put down: their
    /// replies tell no tool their ids, so a tool chosen meanwhile never
    /// takes another's curves as its own (a Line chaining to the spline
    /// that was being drawn when Line was chosen).
    tool_out: usize,
    tool_aside: usize,
    /// Since when a step has been out, while any is (`solving_since`).
    out_since: Option<std::time::Instant>,
    held: VecDeque<Held>,
    /// The sketch is one that cannot be changed here, open to look at: its curves and dimensions select and light, no tool
    /// starts, nothing drags and no value opens to type.
    pub read_only: bool,
    /// The view it is in shows the shared transform gizmo on a sketch entity
    /// selected (a part's), so it draws no turn handle of
    /// its own; a drawing's view has no gizmo.
    pub has_gizmo: bool,
    /// It is a sketch of a part, which can keep templates of its own: not a template's own tab.
    pub keeps_templates: bool,
    outbox: Vec<Request>,
    messages: Vec<(cad_words::Text, bool)>,
    /// What the engine itself said of the last failure said, beside its
    /// message: the status bar's Details.
    detail: Option<(cad_words::Text, String)>,
    /// Curves showing their curvature comb (Show Curvature
    /// Combs), drawn live as they change; and the comb's
    /// scale and density, 0 to 1 (the panel's sliders, a half the
    /// default).
    pub combs: BTreeSet<GeoId>,
    pub comb_scale: f64,
    pub comb_density: f64,
    fits: std::cell::RefCell<Option<Fits>>,
    /// The combs last drawn ([`Self::comb_teeth`]), with the curves and
    /// sliders they were drawn for: the view asks every frame.
    comb_cache: std::cell::RefCell<Option<(CombKey, Arc<Teeth>)>>,
    /// What a click, the hover and a box take while selecting, no tool
    /// armed: the part's selection filter for the
    /// Curves in Freeform, and in a sketch open what of its own the filter
    /// there takes (`select_filter::sketch_filter`).
    pub filter: cad_tools::Filter,
    /// The selection filter was set to kinds past the sketch's own while this
    /// sketch is open (the model's faces, bodies or groups):
    /// from then on a click takes what is set, and until then the sketch's
    /// usual kinds (`OpenDocument::sketch_usual`).
    pub filter_set: bool,
}

/// Per combed curve, its teeth (base, tip) in sketch units.
pub type Teeth = Vec<Vec<(Point2, Point2)>>;

/// What a comb is drawn from: the curves combed, as they are, and the two
/// sliders.
type CombKey = (Vec<Geometry>, f64, f64);

/// Whether dimension `c` measures entity `e`'s size: all it names is the
/// entity's own, so it reads a length across the entity or of one of its
/// curves, which only its scale changes. An angle no scale does.
fn sizes(e: &SketchEntity, c: &cad_protocol::sketch::Constraint) -> bool {
    let refs: Vec<GeoRef> = [Some(c.first), c.second, c.third]
        .into_iter()
        .flatten()
        .collect();
    c.kind != ConstraintKind::Angle && refs.iter().all(|r| e.owns(r.geo))
}

/// What a level of a gesture takes of curve `geo` of the sketch `model`, on a
/// plane or in space: its run to the fork, every curve joined to it, or those
/// alike, of its own kind of line; in space, never one `hidden`.
fn curves_taken(
    model: &SketchModel,
    takes: cad_tools::gesture::Takes,
    geo: GeoId,
    hidden: impl Fn(GeoId) -> bool,
) -> Vec<GeoId> {
    use cad_sketch::select;
    use cad_tools::gesture::Takes;
    if model.state.space.is_some() {
        return curves_in_space(model, &model.state, takes, geo, hidden);
    }
    match takes {
        Takes::CurvesToFork => select::run(model, geo),
        Takes::CurvesJoined => select::chain(model, geo),
        _ => select::alike(model, geo),
    }
}

/// [`curves_taken`] of a 3D sketch, `truth` saying where its curves are.
fn curves_in_space(
    model: &SketchModel,
    truth: &SketchState,
    takes: cad_tools::gesture::Takes,
    geo: GeoId,
    hidden: impl Fn(GeoId) -> bool,
) -> Vec<GeoId> {
    use cad_sketch::select::{self, SpaceRun};
    use cad_tools::gesture::Takes;
    let (Some(space), Ok(start)) = (truth.space.as_deref(), usize::try_from(geo.0)) else {
        return vec![];
    };
    let construction = |g: GeoId| model.geometry(g).map(|i| i.construction);
    let kind = construction(geo);
    let takes_curve = |i: usize| {
        let g = GeoId(i as i32);
        construction(g) == kind && !hidden(g)
    };
    let shapes = space.geometry.as_slice();
    let found = match takes {
        Takes::CurvesToFork => select::space_run(shapes, start, SpaceRun::ToFork, takes_curve),
        Takes::CurvesJoined => select::space_run(shapes, start, SpaceRun::Joined, takes_curve),
        _ => select::space_alike(shapes, start, takes_curve),
    };
    found.into_iter().map(|i| GeoId(i as i32)).collect()
}

impl Editor {
    pub fn new(state: SketchState) -> Self {
        Self {
            units: cad_core::units::Units::MM,
            space: None,
            project_hover: None,
            other_sketches: BTreeSet::new(),
            in_view: Vec::new(),
            seen: Vec::new(),
            reach: Reach::All,
            underlay_shown: None,
            underlay_in_view: false,
            other_construction: BTreeSet::new(),
            other_models: BTreeMap::new(),
            model: SketchModel::new(state),
            history: SketchHistory::default(),
            selection: vec![],
            gestures: Default::default(),
            edit_hid: None,
            hover: None,
            hover_set: Vec::new(),
            hover_widget: None,
            cursor: None,
            mode: EditMode::Select,
            tool: None,
            entry: None,
            words: None,
            words_of: "words",
            sharing: None,
            entity_search: String::new(),
            font_search: String::new(),
            search: None,
            entity_said: None,
            dim_edit: None,
            dim_ahead: None,
            dim_rims: Vec::new(),
            dim_drag: None,
            turn: None,
            round: None,
            construction: false,
            construction_was: None,
            ghost: vec![],
            findings: vec![],
            last_added: vec![],
            snap: None,
            px: 0.1,
            mods: Mods::default(),
            snaps: Snaps::default(),
            look: SketchLook::default(),
            variables: Vec::new(),
            scale_on_first: false,
            rescaled: None,
            typed_in: vec![],
            tool_bound: Vec::new(),
            bind_on_reply: Vec::new(),
            drag: None,
            in_flight: 0,
            tool_out: 0,
            tool_aside: 0,
            out_since: None,
            held: VecDeque::new(),
            read_only: false,
            has_gizmo: false,
            keeps_templates: false,
            outbox: vec![],
            messages: vec![],
            detail: None,
            combs: BTreeSet::new(),
            comb_scale: 0.5,
            comb_density: 0.5,
            fits: std::cell::RefCell::new(None),
            comb_cache: std::cell::RefCell::new(None),
            filter: cad_tools::Filter::ALL,
            filter_set: false,
        }
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        let mut out = std::mem::take(&mut self.outbox);
        // the last word on a sketch only looked at: whatever asked for a
        // change of it, the engine never hears
        if self.read_only && !(out.is_empty() && self.held.is_empty()) {
            log::error!("a change asked of a sketch only looked at, not sent");
            self.held.clear();
            self.in_flight = 0;
            self.tool_out = 0;
            return vec![];
        }
        if self.space.is_some() {
            for r in &mut out {
                if let Request::Apply { ops, .. } = r {
                    let made = std::mem::take(ops);
                    *ops = self.in_space(made);
                }
            }
        }
        out
    }

    /// A batch made on the lens, as the engine takes it (a 3D sketch's).
    fn in_space(&mut self, ops: Vec<SketchOp>) -> Vec<SketchOp> {
        use cad_protocol::sketch::{Constraint, ConstraintId, ConstraintKind};
        // Trim: worked out on the lens, as the view sees the curves, and made
        // on them where they are
        if let Some(sp) = self.space.as_ref()
            && ops.iter().any(|o| matches!(o, SketchOp::Trim { .. }))
        {
            let trims: Vec<(GeoId, Point2)> = ops
                .iter()
                .filter_map(|o| match o {
                    SketchOp::Trim { geo, at } => Some((*geo, *at)),
                    _ => None,
                })
                .collect();
            return cad_sketch::space_trim::trim_ops(&sp.truth, &self.model, &sp.lens, &trims);
        }
        let spline = self.tool_kind() == Some(SketchTool::Spline);
        let Some(sp) = self.space.as_mut() else {
            return ops;
        };
        if matches!(ops.first(), Some(SketchOp::OnPlane { .. })) {
            return ops;
        }
        let makes = ops
            .iter()
            .any(|o| matches!(o, SketchOp::AddGeometry { .. }));
        let fit = spline.then(|| &sp.clicks[sp.since.min(sp.clicks.len())..]);
        let mut out = sp.lens.lifted(ops, &sp.clicks, fit);
        if makes {
            sp.since = sp.clicks.len();
        }
        // a length or an angle in space measures what it really is, not what
        // the lens sees
        if sp.lens.plane.is_none() {
            for op in &mut out {
                if let SketchOp::AddConstraint {
                    kind: kind @ (ConstraintKind::Distance | ConstraintKind::Angle),
                    first,
                    second,
                    third,
                    value: value @ Some(_),
                    ..
                } = op
                {
                    let c = Constraint {
                        id: ConstraintId(0),
                        kind: *kind,
                        first: *first,
                        second: *second,
                        third: *third,
                        value: *value,
                        name: None,
                        driving: true,
                        active: true,
                        label: None,
                        expression: None,
                    };
                    if let Some(v) = cad_gcs::measure_space(&sp.truth, &c) {
                        *value = Some(v);
                    }
                }
            }
        }
        out
    }

    /// The sketch as `lens` sees it: what it holds of a gesture too.
    pub fn relens(&mut self, lens: cad_sketch::space::Lens) {
        let Some(sp) = self.space.as_mut() else {
            return;
        };
        if sp.lens == lens {
            return;
        }
        let to = lens.from_lens(&sp.lens, &sp.clicks);
        for c in &mut sp.clicks {
            c.at = lens.to_sketch(c.place);
        }
        self.model.set_reads_on(lens.plane.clone());
        sp.lens = lens;
        sp.underlay_stale = true;
        let seen = sp.lens.seen(&sp.truth);
        self.model.set_state(seen);
        self.ghost.clear();
        self.cursor = self.cursor.map(&to);
        if let Some(t) = self.tool.as_mut() {
            t.remap(&to);
        }
        self.snap = None;
        if let Some(c) = self.cursor {
            self.tool_event(ToolEvent::Move(c));
        }
    }

    /// Where a drag to `to` takes a point of a 3D sketch: as deep as it is, or
    /// where a gizmo sends it.
    fn space_to3(
        &self,
        geo: GeoId,
        pos: PointPos,
        to: Point2,
    ) -> Option<cad_protocol::sketch::Point3> {
        let sp = self.space.as_ref()?;
        sp.to3.or_else(|| {
            let here = cad_gcs::point_now(&sp.truth, GeoRef { geo, pos })?;
            Some(sp.lens.as_deep_as(to, here))
        })
    }

    /// The underlay as the sketch is seen now, when something is to reach it.
    pub fn refresh_underlay(&mut self) {
        if let Some(sp) = self.space.as_mut()
            && sp.underlay_stale
        {
            sp.underlay_stale = false;
            let seen = sp.lens.underlay(&sp.underlay);
            self.model.set_underlay(seen);
        }
    }

    /// A face of the model as an item of the sketch's selection, to hold to.
    pub fn face_item(
        &mut self,
        face: cad_protocol::methods::feature::ElementRef,
    ) -> Option<SketchItem> {
        let sp = self.space.as_mut()?;
        let k = match sp.underlay.iter().position(|u| u.source == face) {
            Some(k) => k,
            None => {
                sp.underlay.push(cad_sketch::UnderlayItem {
                    source: face,
                    geometry: Geometry::Point { at: [0.0, 0.0] },
                    in_plane: false,
                    crosses: false,
                    space: Some(cad_protocol::sketch::SpaceShape::Face),
                });
                sp.underlay_stale = true;
                sp.underlay.len() - 1
            }
        };
        self.refresh_underlay();
        Some(SketchItem::Point {
            geo: cad_sketch::model::underlay_id(k),
            pos: PointPos::Start,
        })
    }

    /// Of what is selected, a face of the model and what is with it.
    fn selected_face(&self) -> Option<(SketchItem, Vec<SketchItem>)> {
        let sp = self.space.as_ref()?;
        let is_face = |i: &SketchItem| match *i {
            SketchItem::Point { geo, .. } => cad_sketch::model::underlay_index(geo)
                .and_then(|k| sp.underlay.get(k))
                .is_some_and(|u| matches!(u.space, Some(cad_protocol::sketch::SpaceShape::Face))),
            _ => false,
        };
        let face = *self.selection.iter().find(|i| is_face(i))?;
        let rest = self
            .selection
            .iter()
            .filter(|i| **i != face)
            .copied()
            .collect();
        Some((face, rest))
    }

    /// Why a relation does not fit a 3D sketch as it is seen now, if it does not.
    fn space_why_not(&self, relation: Relation) -> Option<cad_words::Text> {
        let sp = self.space.as_ref()?;
        match relation {
            Relation::Pierce | Relation::Concentric => {
                return Some(words::NOT_IN_A_3D_SKETCH.into());
            }
            Relation::Horizontal | Relation::Vertical if sp.lens.plane.is_none() => {
                return Some(words::title_is_read_on_a_plane(relation.title_msg()));
            }
            _ => {}
        }
        let (_, rest) = self.selected_face()?;
        if !matches!(
            relation,
            Relation::Coincident
                | Relation::Tangent
                | Relation::Curvature
                | Relation::Perpendicular
        ) {
            return Some(words::title_does_not_hold_to_a(relation.title_msg()));
        }
        match rest[..] {
            [SketchItem::Point { .. }] if relation == Relation::Coincident => None,
            [
                SketchItem::Point {
                    pos: PointPos::Start | PointPos::End,
                    geo,
                },
            ] if !matches!(
                cad_sketch::space::shape_of(&sp.truth, geo),
                Some(cad_protocol::sketch::SpaceShape::Point { .. })
            ) =>
            {
                None
            }
            [] => Some(words::SELECT_A_CURVES_END_TO_HOLD.into()),
            _ => Some(words::TAKES_ONE_CURVES_END_AND_THE.into()),
        }
    }

    /// A relation between a curve's end and the face selected with it.
    fn relate_to_face(&mut self, relation: Relation) -> bool {
        use cad_protocol::sketch::ConstraintKind;
        let Some((SketchItem::Point { geo: face, .. }, rest)) = self.selected_face() else {
            return false;
        };
        let [SketchItem::Point { geo, pos }] = rest[..] else {
            return false;
        };
        let kind = match relation {
            Relation::Coincident => ConstraintKind::PointOnCurve,
            Relation::Tangent => ConstraintKind::Tangent,
            Relation::Curvature => ConstraintKind::Curvature,
            Relation::Perpendicular => ConstraintKind::Perpendicular,
            _ => return false,
        };
        let op = SketchOp::AddConstraint {
            kind,
            first: GeoRef { geo, pos },
            second: Some(GeoRef {
                geo: face,
                pos: PointPos::None,
            }),
            third: None,
            value: None,
            driving: true,
            // the end stays where it is: the curve turns to meet the face
            picked_first: Some(cad_protocol::sketch::RefSlot::First),
        };
        self.apply(relation.title_msg(), vec![op], AfterApply::Relation);
        self.mode = EditMode::Select;
        true
    }

    /// A request is asked, held or not yet sent: the sketch has not
    /// settled (the harness waits on it).
    pub fn unsettled(&self) -> bool {
        self.in_flight > 0 || !self.held.is_empty() || !self.outbox.is_empty()
    }

    /// Status messages (text, is_error) since the last call.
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

    pub fn busy(&self) -> bool {
        self.in_flight > 0
    }

    /// A step went to the solver.
    fn sent(&mut self) {
        if self.in_flight == 0 {
            self.out_since = Some(crate::clock::now());
        }
        self.in_flight += 1;
    }

    /// Since when the solver has had a step of it, while it has: nothing holds the app for a solve, so its dock
    /// says Solving… once it runs long enough to notice.
    pub fn solving_since(&self) -> Option<std::time::Instant> {
        self.out_since.filter(|_| self.in_flight > 0)
    }

    pub fn tool_kind(&self) -> Option<SketchTool> {
        self.tool.as_ref().map(|t| t.kind)
    }

    /// The item to highlight as pre-selected.
    pub fn hovered(&self) -> Option<SketchItem> {
        self.hover_widget.or(self.hover)
    }

    pub fn is_selected(&self, item: &SketchItem) -> bool {
        self.selection.contains(item)
    }

    pub fn classify(&self) -> HashMap<GeoId, GeometryState> {
        dof::classify(&self.model).into_iter().collect()
    }

    fn tolerance(&self) -> f64 {
        PICK_PX * self.px
    }

    /// How near the pointer picks and snaps to a point, and to a curve, in
    /// sketch units: a point within Settings' Point pick distance is taken
    /// over a curve beside it (`SketchLook::point_reach`).
    fn pick_reach(&self) -> items::Reach {
        items::Reach {
            point: self.look.point_reach * self.px,
            edge: PICK_PX * self.px,
        }
    }

    fn context(
        model: &SketchModel,
        mods: Mods,
        snaps: Snaps,
        construction: bool,
        reach: items::Reach,
    ) -> ToolContext<'_> {
        ToolContext {
            model,
            snap: if mods.cmd {
                SnapSettings::none(reach.edge)
            } else {
                SnapSettings {
                    tolerance: reach.edge,
                    points_reach: Some(reach.point),
                    points: snaps.points,
                    curves: snaps.curves,
                    alignment: snaps.inference,
                    ..SnapSettings::default()
                }
            },
            infer: !mods.cmd,
            construction,
            taken: None,
            under: None,
            space: None,
        }
    }

    fn apply(&mut self, name: impl Into<StepName>, ops: Vec<SketchOp>, then: AfterApply) {
        let name = name.into();
        self.findings.clear();
        // A change to an offset's tie is to all of them.
        let ops = cad_sketch::offset::together(&self.model.state, ops);
        // A relation to the model underneath projects it first.
        let ops = cad_sketch::underlay::resolve(&self.model, ops);
        if !matches!(then, AfterApply::Restore | AfterApply::Amend) {
            self.history.record(name.as_str(), self.model.state.clone());
        }
        if matches!(then, AfterApply::Tool) {
            self.tool_out += 1;
        }
        self.sent();
        self.outbox.push(Request::Apply { name, ops, then });
    }

    // ------------------------------------------------------------ replies

    /// Replaces the sketch with a newer solved state, dropping selection
    /// that no longer exists.
    pub fn set_state(&mut self, state: SketchState) {
        // a 3D sketch: as the engine holds it kept, as the view sees it shown
        let state = match self.space.as_mut() {
            Some(sp) if state.space.is_some() => {
                let seen = sp.lens.seen(&state);
                sp.truth = state;
                sp.see_on_planes();
                seen
            }
            _ => state,
        };
        let splines = |s: &SketchState| -> Vec<(GeoId, Geometry)> {
            s.geometry
                .iter()
                .filter(|i| matches!(i.geometry, Geometry::BSpline { .. }))
                .map(|i| (i.id, i.geometry.clone()))
                .collect()
        };
        let before = if self.combs.is_empty() {
            vec![]
        } else {
            splines(&self.model.state)
        };
        self.model.set_state(state);
        // A comb follows its curve where the engine renumbered it (a
        // control point's circle deleted before it, a curve deleted): the
        // curve as it was, else, as many curves as before, the one in its
        // place (itself reshaped).
        if !self.combs.is_empty() {
            let after = splines(&self.model.state);
            self.combs = std::mem::take(&mut self.combs)
                .into_iter()
                .filter_map(|g| {
                    let k = before.iter().position(|(id, _)| *id == g)?;
                    after
                        .iter()
                        .find(|(_, geometry)| *geometry == before[k].1)
                        .or_else(|| (before.len() == after.len()).then(|| &after[k]))
                        .map(|(id, _)| *id)
                })
                .collect();
        }
        // what a check found was of the sketch before
        self.findings.clear();
        // picks of the model a step linked are its externals now (a
        // relation that keeps its first pick goes on with it)
        if !self.model.state.external.is_empty() {
            let model = &self.model;
            for i in self.selection.iter_mut() {
                *i = items::as_linked(model, *i);
            }
            if let EditMode::Dimension { picked } | EditMode::Relation { picked, .. } =
                &mut self.mode
            {
                for i in picked.iter_mut() {
                    *i = items::as_linked(model, *i);
                }
            }
        }
        let model = &self.model;
        let exists = |item: &SketchItem| match *item {
            SketchItem::Edge { geo } => model.geometry(geo).is_some(),
            SketchItem::Point { geo, pos } => model.point(geo, pos).is_some(),
            SketchItem::Constraint { id } => model.state.constraints.iter().any(|c| c.id == id),
        };
        self.selection.retain(exists);
        // a pick of what the state has no more (an external the step
        // linked, undone) is no pick
        if let EditMode::Dimension { picked } | EditMode::Relation { picked, .. } = &mut self.mode {
            picked.retain(exists);
        }
        if self.hover.as_ref().is_some_and(|h| !exists(h)) {
            self.hover = None;
        }
        if self.hover_widget.as_ref().is_some_and(|h| !exists(h)) {
            self.hover_widget = None;
        }
        let n = self.model.state.constraints.len() as u32;
        if let Some(e) = &self.dim_edit
            && e.constraint.0 >= n
        {
            self.dim_edit = None;
        }
    }

    pub fn applied(
        &mut self,
        state: SketchState,
        new_geometry: &[GeoId],
        new_constraints: &[ConstraintId],
        then: AfterApply,
    ) {
        self.in_flight = self.in_flight.saturating_sub(1);
        let aside = self.tool_reply(&then);
        if !matches!(then, AfterApply::Restore | AfterApply::Amend)
            && let Some((name, before)) = self.history.last()
            && let Some(kind) = cad_sketch::model::collapsed(before, &state)
        {
            // Refused: the solvers would quietly comply.
            let name = name.to_owned();
            self.revert(&name, then, aside);
            self.say(words::name_not_added_it_would_shrink(&kind, &name), true);
            self.replay_held();
            return;
        }
        if !matches!(then, AfterApply::Restore | AfterApply::Amend)
            && let Some((name, before)) = self.history.last()
            && past_a_round(before, &state)
        {
            let name = name.to_owned();
            self.revert(&name, then, aside);
            self.say(words::NOT_CHANGED_THE_OFFSET_DOES_NOT, true);
            self.replay_held();
            return;
        }
        let was_ok = self.model.state.solve.status == SolveStatus::Ok;
        let was_over = over_defined(&self.model.state.solve);
        let was_failing = failing(&self.model.state.solve);
        self.set_state(state);
        match then {
            AfterApply::Restore => self.last_added.clear(),
            AfterApply::Amend => {}
            _ => self.last_added = new_constraints.to_vec(),
        }
        match then {
            AfterApply::Tool => {
                self.ghost.clear();
                if !aside && let Some(t) = &mut self.tool {
                    t.tool.committed(new_geometry);
                }
                let sized = |id: &ConstraintId| {
                    self.constraint(*id)
                        .is_some_and(|c| c.kind.is_dimensional())
                };
                if self.scale_on_first && self.space.is_none() && new_constraints.iter().any(sized)
                {
                    self.typed_in = new_geometry.to_vec();
                }
                // dimensions locked by typed expressions follow them
                let bound = std::mem::take(&mut self.bind_on_reply);
                let ops: Vec<SketchOp> = new_constraints
                    .iter()
                    .filter_map(|id| self.constraint(*id))
                    .filter(|c| c.kind.is_dimensional())
                    .filter_map(|c| {
                        let v = c.value?.abs();
                        let (_, e) = bound.iter().find(|(x, _)| (x.abs() - v).abs() < 1e-9)?;
                        Some(SketchOp::SetExpression {
                            constraint: c.id,
                            expression: Some(e.clone()),
                        })
                    })
                    .collect();
                if !ops.is_empty() {
                    self.sent();
                    self.outbox.push(Request::Apply {
                        name: words::BIND.into(),
                        ops,
                        then: AfterApply::Amend,
                    });
                }
                if !was_failing && !was_over {
                    self.leave_out_failing(new_constraints);
                }
            }
            AfterApply::Dimension { placement } => {
                // what was typed to place it, for its field
                let ahead = self.dim_ahead.take();
                let mut commit = false;
                if let Some(id) = new_constraints.first().copied() {
                    // Where it was put, kept with the sketch.
                    let label = self
                        .constraint(id)
                        .and_then(DimSpec::from_constraint)
                        .and_then(|spec| dimension::label_at(&self.model, &spec, placement));
                    let mut amend: Vec<SketchOp> = label
                        .map(|label| SketchOp::SetLabel {
                            constraint: id,
                            label,
                        })
                        .into_iter()
                        .collect();
                    // Projected and fully defined geometry dimension too,
                    // as references. The solver names a culprit, not
                    // always the newest one: any over-definition the
                    // dimension brought counts.
                    let solve = &self.model.state.solve;
                    let over = [
                        &solve.conflicting,
                        &solve.redundant,
                        &solve.partially_redundant,
                    ]
                    .iter()
                    .any(|ids| ids.contains(&id))
                        || (!was_over && over_defined(solve));
                    // across an entity whose scale is locked: what to do to
                    // make it drive
                    let locked = self.constraint(id).and_then(|c| {
                        self.model
                            .state
                            .entities
                            .iter()
                            .find(|e| !e.free_scale && sizes(e, c))
                            .map(SketchEntity::name)
                    });
                    if over {
                        // Kept, as a reference.
                        amend.push(SketchOp::SetDriving {
                            constraint: id,
                            driving: false,
                        });
                        match locked {
                            Some(name) => self.say(
                                words::name_keeps_its_size_so_that(
                                    tools::insert::RESIZE_FREELY.1,
                                    &name,
                                ),
                                false,
                            ),
                            None => self.say(words::THAT_DIMENSION_WOULD_OVER_DEFINE_THE, false),
                        }
                    } else if self.constraint(id).is_some_and(|c| !c.driving) {
                        // of the model alone (`dimension::plan`)
                        self.say(words::THAT_DIMENSION_MEASURES_ONLY_WHAT_THIS, false);
                    } else {
                        let c = self.constraint(id);
                        let value = c.and_then(|c| c.value).unwrap_or(0.0);
                        let kind = dim_kind(c.map(|c| c.kind));
                        let mut field = ValueField::open(
                            value.abs().max(0.0),
                            None,
                            kind,
                            self.units,
                            &Vars(&self.variables),
                        );
                        match ahead {
                            // Esc while it was placed: the measured value
                            // kept, and no field
                            Some(a) if a.escaped => {
                                self.say(words::KEPT_THE_MEASURED_VALUE, false);
                            }
                            ahead => {
                                if let Some(a) = ahead {
                                    for ch in a.text.chars() {
                                        field.type_char(ch);
                                    }
                                    commit = a.enter;
                                }
                                self.dim_edit = Some(DimEdit {
                                    constraint: id,
                                    field,
                                    fresh: true,
                                });
                            }
                        }
                    }
                    if !amend.is_empty() {
                        // Shown where it was put until the reply has it.
                        if let Some(c) =
                            self.model.state.constraints.iter_mut().find(|c| c.id == id)
                        {
                            c.label = label;
                        }
                        self.sent();
                        self.outbox.push(Request::Apply {
                            name: words::DIMENSION.into(),
                            ops: amend,
                            then: AfterApply::Amend,
                        });
                    }
                }
                // Enter came with what was typed: applied, as Enter in the
                // field would
                if commit {
                    self.commit_dim_edit();
                }
            }
            // a relation the others hold already stays, as any other, drawn
            // faded: a sketch is often held twice over on purpose, so that a
            // later change keeps its shape.
            // The app's solver solves with it, unlike FreeCAD's
            AfterApply::Relation => {}
            AfterApply::Paste(ref clip) => {
                // a text or a template's copy pasted is selected as one is,
                // by its base point: the last ones made
                let ents = &self.model.state.entities;
                let made = &ents[ents.len().saturating_sub(clip.entities.len())..];
                self.selection = clip
                    .picked(new_geometry)
                    .map(|geo| SketchItem::Edge { geo })
                    .chain(made.iter().map(|e| SketchItem::Point {
                        geo: e.base,
                        pos: cad_protocol::sketch::PointPos::Start,
                    }))
                    .collect();
                let labels = clip.labels(new_constraints);
                if !labels.is_empty() {
                    self.sent();
                    self.outbox.push(Request::Apply {
                        name: words::PASTE.into(),
                        ops: labels,
                        then: AfterApply::Amend,
                    });
                }
            }
            AfterApply::Select => {
                self.selection = new_geometry
                    .iter()
                    .map(|&geo| SketchItem::Edge { geo })
                    .collect();
            }
            AfterApply::Restore | AfterApply::Amend | AfterApply::Step => {}
        }
        let solve = &self.model.state.solve;
        if was_ok {
            match solve.status {
                SolveStatus::Conflicting => {
                    self.say(words::OVER_DEFINED_THE_RED_RELATIONS_AND, true)
                }
                SolveStatus::Failed => self.say(words::NO_SOLUTION_FOUND_NO_SHAPE_HOLDS, true),
                SolveStatus::Malformed => {
                    self.say(words::INVALID_RELATIONS_SOME_RELATIONS_CANNOT_APPLY, true)
                }
                _ => {}
            }
        }
        self.replay_held();
    }

    /// A drawing tool's relations (`added`, made as it snapped) that leave a
    /// sketch that held over-defined, malformed or redundant: taken back in
    /// the same step, saying which, as automatic relations must never
    /// over-define (a spline drawn from another's end took
    /// Point on Curve to the end's handle, which in space cannot be read, and
    /// nothing moved after). Its dimensions, typed, stay: they say what was
    /// asked.
    fn leave_out_failing(&mut self, added: &[ConstraintId]) {
        let solve = &self.model.state.solve;
        if !failing(solve) && !over_defined(solve) {
            return;
        }
        let named = [
            &solve.conflicting,
            &solve.malformed,
            &solve.redundant,
            &solve.partially_redundant,
        ];
        let mut gone: Vec<ConstraintId> = added
            .iter()
            .copied()
            .filter(|id| named.iter().any(|ids| ids.contains(id)))
            .filter(|id| {
                self.constraint(*id)
                    .is_some_and(|c| !c.kind.is_dimensional())
            })
            .collect();
        if gone.is_empty() {
            return;
        }
        // one the others imply holds without it: nothing to say
        let mut words: Vec<String> = gone
            .iter()
            .filter(|id| !solve.redundant.contains(id))
            .map(|id| self.describe(*id).0)
            .collect();
        words.dedup();
        // highest first: deleting renumbers what comes after
        gone.sort_by(|a, b| b.cmp(a));
        self.last_added.retain(|id| !gone.contains(id));
        self.last_added = self
            .last_added
            .iter()
            .map(|id| ConstraintId(id.0 - gone.iter().filter(|g| g.0 < id.0).count() as u32))
            .collect();
        self.sent();
        self.outbox.push(Request::Apply {
            name: words::LEAVE_OUT.into(),
            ops: gone
                .iter()
                .map(|id| SketchOp::DeleteConstraint { constraint: *id })
                .collect(),
            then: AfterApply::Amend,
        });
        if !words.is_empty() {
            self.say(
                words::left_out_what_could_not_hold(
                    &words.join(cad_words::app::LIST_SEPARATOR.text()),
                ),
                false,
            );
        }
    }

    /// An apply failed: put back what the step started from. `message`
    /// is in the app's words; `detail`, the engine's, goes behind the
    /// status bar's Details.
    pub fn apply_failed(
        &mut self,
        name: &StepName,
        message: &cad_words::Text,
        detail: Option<&str>,
        then: AfterApply,
    ) {
        self.in_flight = self.in_flight.saturating_sub(1);
        let aside = self.tool_reply(&then);
        if matches!(then, AfterApply::Dimension { .. }) {
            self.dim_ahead = None;
        }
        self.revert(name.as_str(), then, aside);
        let said = words::name_failed_message(message.clone(), name.said());
        self.detail = detail
            .map(str::trim)
            .filter(|d| !d.is_empty())
            .map(|d| (said.clone(), d.to_owned()));
        self.say(said, true);
        self.replay_held();
    }

    /// Puts back the state step `name` started from, forgets the step, and
    /// resets the tool if it was a tool's. `aside`: the step was a tool's
    /// put down since, and the tool at work now is left as it is.
    fn revert(&mut self, name: &str, then: AfterApply, aside: bool) {
        self.ghost.clear();
        if !matches!(then, AfterApply::Restore | AfterApply::Amend)
            && self.history.undo_label() == Some(name)
            && let Some((_, before)) = self.history.drop_last()
        {
            self.set_state(before.clone());
            self.sent();
            self.outbox.push(Request::Apply {
                name: words::revert_name(StepName::plain(name).said()).into(),
                ops: vec![restore_op(&before)],
                then: AfterApply::Restore,
            });
        }
        let reach = self.pick_reach();
        if !aside && let Some(t) = &mut self.tool {
            t.tool.committed(&[]);
            t.out = Self::feed_tool(
                t,
                ToolEvent::Cancel,
                &self.model,
                self.mods,
                self.snaps,
                self.construction,
                reach,
            );
        }
    }

    pub fn moved(&mut self, state: SketchState) {
        self.in_flight = self.in_flight.saturating_sub(1);
        self.set_state(state);
        let next = self.drag.as_mut().and_then(|d| {
            d.sending = false;
            d.pending.take()
        });
        if let Some(to) = next {
            self.send_drag(to, DragPhase::Update);
        }
        self.replay_held();
    }

    pub fn move_failed(&mut self, message: &cad_words::Text) {
        self.in_flight = self.in_flight.saturating_sub(1);
        // the pointer went on meanwhile: the drag goes on from there, as
        // after a step that came back (`moved`), not from its next move
        let next = self.drag.as_mut().and_then(|d| {
            d.sending = false;
            d.pending.take()
        });
        self.say(words::drag_failed_message(message.clone()), true);
        if let Some(to) = next {
            self.send_drag(to, DragPhase::Update);
        }
        // What was held behind the drag goes on (held
        // clicks were never played after a failed drag).
        self.replay_held();
    }

    fn replay_held(&mut self) {
        while self.in_flight == 0
            && let Some(h) = self.held.pop_front()
        {
            match h {
                Held::Tool(ev) => self.tool_event(ev),
                Held::BringIn(item, name) => self.bring_in(item, name),
                Held::Undo => self.undo(),
                Held::Redo => self.redo(),
            }
        }
    }

    // ------------------------------------------------------------- tools

    pub fn start_tool(&mut self, kind: SketchTool) -> Result<(), cad_words::Text> {
        if self.read_only {
            return Err(words::THIS_SKETCH_IS_OPEN_TO_LOOK.into());
        }
        // what keeps a shape of its own in space, for now
        if self.space.is_some()
            && !matches!(
                kind,
                SketchTool::Line
                    | SketchTool::Spline
                    | SketchTool::Bezier
                    | SketchTool::Point
                    | SketchTool::ArcThreePoint
                    | SketchTool::ArcCenter
                    | SketchTool::Circle
                    | SketchTool::Bridge
                    // made on the curves where they are
                    | SketchTool::Trim
                    // the knot put in where the curve is
                    | SketchTool::InsertControlPoint
            )
        {
            return Err(words::title_is_not_in_a_3d(&kind.title()));
        }
        let mut tool = match kind {
            // the drawings' font, which cad-sketch cannot reach
            SketchTool::Text => {
                // the computer's fonts listed for its Font menu
                cad_drawing::fonts::list_in_background();
                Some(Box::new(tools::text::TextTool::new(letters)) as Box<dyn tools::SketchTool>)
            }
            _ => tools::for_command(kind.command()),
        }
        .ok_or_else(|| words::title_is_not_built_yet(&kind.title()))?;
        // the tool at work keeps what it was drawing, then makes way: it dropped a spline half drawn; a dimension's
        // value typed is kept as Enter keeps it
        if self.dim_edit.is_some() {
            self.commit_dim_edit();
        }
        self.leave_tool();
        if let Some(sp) = self.space.as_mut() {
            sp.clicks.clear();
            sp.since = 0;
        }
        self.mode = EditMode::Select;
        self.entry = None;
        self.dim_edit = None;
        // an editing tool acts on what is selected (Offset, Mirror, Move...)
        if tool.takes_selection() {
            tool.begin_with(&self.selection);
        } else {
            self.selection.clear();
        }
        if kind == SketchTool::SaveTemplate && !self.keeps_templates {
            tool.option("to", tools::SaveTo::Folder.id());
        }
        self.show_edited();
        self.tool = Some(ActiveTool {
            kind,
            tool,
            out: ToolOutput::default(),
            focus: 0,
        });
        // the Text tool's words, Save as Template's name
        if matches!(kind, SketchTool::Text | SketchTool::SaveTemplate) {
            self.words = Some(crate::text_field::TextField::default());
            self.words_of = "words";
        }
        // the first event may already act: a Mirror started with its
        // centerline among the selection mirrors at once
        self.tool_event(ToolEvent::Move(self.cursor.unwrap_or([0.0, 0.0])));
        Ok(())
    }

    pub fn end_tool(&mut self) {
        self.tool = None;
        if let Some(was) = self.construction_was.take() {
            self.construction = was;
        }
        self.show_edited();
        self.entry = None;
        self.words = None;
        self.search = None;
        self.snap = None;
        // what it still has out or held is no other tool's
        self.tool_aside = self.tool_out;
        self.held.retain(|h| !matches!(h, Held::Tool(_)));
    }

    /// The tool at work makes way for something else chosen (choosing is OK on what is armed, then
    /// the switch): what its gesture holds is kept as OK keeps it, what is typed and then the
    /// gesture finished (a spline half drawn is kept, a chain of lines ends), and then it goes. It
    /// dropped the gesture.
    fn leave_tool(&mut self) {
        if self.tool.as_ref().is_some_and(|t| t.busy()) {
            let typed = self
                .entry
                .as_ref()
                .is_some_and(|e| e.value.error.is_none() && !e.value.is_blank());
            if typed && !self.refuse_entry() {
                self.entry = None;
                self.tool_event_now(ToolEvent::Confirm);
            }
            self.entry = None;
            if self.tool.as_ref().is_some_and(|t| t.busy()) {
                self.tool_event_now(ToolEvent::Finish);
            }
        }
        self.end_tool();
    }

    /// A tool gesture's step answered or failed: `true` when it was a tool's
    /// put down since, whose new ids go to no tool.
    fn tool_reply(&mut self, then: &AfterApply) -> bool {
        if !matches!(then, AfterApply::Tool) {
            return false;
        }
        self.tool_out = self.tool_out.saturating_sub(1);
        if self.tool_aside > 0 {
            self.tool_aside -= 1;
            return true;
        }
        false
    }

    /// What lies under the sketch, from the engine once it opens.
    pub fn set_underlay(&mut self, items: Vec<cad_sketch::UnderlayItem>) {
        self.model.set_underlay(items);
    }

    /// The underlay again, after a sketch was shown or hidden while this
    /// one is open, or the first, which comes once the
    /// sketch is open. Its ids count into the list, so what
    /// held one of the old list lets go: picks of it, a dimension or
    /// relation waiting on it, a tool's gesture (it starts over; the
    /// first list replaces none, and a gesture begun goes on).
    pub fn replace_underlay(
        &mut self,
        items: Vec<cad_sketch::UnderlayItem>,
        other_sketches: BTreeSet<ObjectName>,
    ) {
        let had = !self.model.underlay().is_empty();
        let old = |item: &SketchItem| match item {
            SketchItem::Edge { geo } | SketchItem::Point { geo, .. } => {
                cad_sketch::model::underlay_index(*geo).is_some()
            }
            SketchItem::Constraint { .. } => false,
        };
        self.selection.retain(|i| !old(i));
        self.hover = self.hover.take().filter(|i| !old(i));
        self.hover_widget = self.hover_widget.take().filter(|i| !old(i));
        self.project_hover = None;
        self.snap = None;
        match &mut self.mode {
            EditMode::Dimension { picked } | EditMode::Relation { picked, .. } => {
                picked.retain(|i| !old(i))
            }
            EditMode::Select | EditMode::Project | EditMode::Intersect { .. } => {}
        }
        self.other_sketches = other_sketches;
        // a 3D sketch's come where they are: seen, as it is
        let items = match self.space.as_mut() {
            Some(sp) => {
                sp.underlay_stale = false;
                let seen = sp.lens.underlay(&items);
                sp.underlay = items;
                seen
            }
            None => items,
        };
        self.model.set_underlay(items);
        if let Some(kind) = self.tool_kind()
            && had
            && self.tool.as_ref().is_some_and(|t| t.busy())
        {
            let _ = self.start_tool(kind);
        }
    }

    /// What another part offers is the part's own now, as
    /// `to`: the underlay's items of it keep their places, so a gesture under
    /// way goes on.
    pub fn underlay_is_now(&mut self, from: &ObjectName, to: &ObjectName) {
        let mut all = self.model.underlay().to_vec();
        for u in all.iter_mut().filter(|u| &u.source.object == from) {
            u.source.object = to.clone();
        }
        self.model.set_underlay(all);
        if let Some(sp) = self.space.as_mut() {
            for u in sp.underlay.iter_mut().filter(|u| &u.source.object == from) {
                u.source.object = to.clone();
            }
        }
        if self.other_sketches.remove(from) {
            self.other_sketches.insert(to.clone());
        }
        if let Some(m) = self.other_models.remove(from) {
            self.other_models.insert(to.clone(), m);
        }
        let was = std::mem::take(&mut self.other_construction);
        self.other_construction = was
            .into_iter()
            .map(|(o, e)| (if &o == from { to.clone() } else { o }, e))
            .collect();
        for (_, o, _) in self.seen.iter_mut().filter(|(_, o, _)| o == from) {
            *o = to.clone();
        }
    }

    /// Whether an underlay geometry id is a curve or point of another
    /// sketch (which hovers and selects as the sketch's own does), or an
    /// external linking one.
    pub fn is_other_sketch(&self, geo: GeoId) -> bool {
        self.beneath().theirs(geo)
    }

    /// The snap under the cursor in words ("endpoint"): another
    /// sketch's geometry said as the sketch's own, the model's as the
    /// model's.
    pub fn snap_words(&self) -> Option<&'static str> {
        let s = self.snap?;
        let sketch = s.target().is_some_and(|geo| self.is_other_sketch(geo));
        s.describe(&self.model, sketch)
    }

    /// Whether the selection is all the model's and other sketches'
    /// (clicked, or linked): theirs, to project, not the
    /// sketch's to delete; the origin and the axes are not among them.
    pub fn selection_theirs(&self) -> bool {
        !self.selection.is_empty()
            && self
                .selection
                .iter()
                .all(|i| i.geo().is_some_and(|g| g.is_external()))
    }

    /// Whether underlay element `index` is a curve or point of another
    /// sketch.
    /// Whether an underlay or external geometry id is another sketch's
    /// construction curve (`other_construction`): drawn dashed when lit.
    pub fn is_other_construction(&self, geo: GeoId) -> bool {
        self.beneath().construction(geo)
    }

    fn is_other_sketch_index(&self, index: usize) -> bool {
        self.beneath().other_index(index)
    }

    /// The selected curves and points that are not the sketch's own (the
    /// model's, clicked; other sketches'; and the model
    /// a relation or dimension links already), as the model elements they
    /// project: Project Geometry takes them.
    pub fn selected_references(&self) -> Vec<(ObjectName, ElementName)> {
        let mut out: Vec<(ObjectName, ElementName)> = Vec::new();
        for item in &self.selection {
            if let Some(source) = self.reference_of(*item)
                && !out.contains(&source)
            {
                out.push(source);
            }
        }
        out
    }

    /// The model's or another sketch's element `item` is, or links; none for
    /// the sketch's own.
    fn reference_of(&self, item: SketchItem) -> Option<(ObjectName, ElementName)> {
        let geo = item.geo()?;
        if let Some(k) = cad_sketch::model::underlay_index(geo) {
            let u = self.model.underlay().get(k)?;
            return Some((u.source.object.clone(), u.source.element.clone()));
        }
        if !geo.is_external() {
            return None;
        }
        let l = self
            .model
            .state
            .external_links
            .get(usize::try_from(-3 - geo.0).ok()?)
            .filter(|l| l.mode != cad_protocol::sketch::ExternalMode::Intersection)?;
        Some((l.object.clone(), l.element.clone()))
    }

    /// [`Self::reference_of`] where it is another sketch's.
    pub fn other_reference(&self, item: SketchItem) -> Option<(ObjectName, ElementName)> {
        self.reference_of(item)
            .filter(|(o, _)| self.other_models.contains_key(o))
    }

    /// The other sketch's curve or point `item` is: that sketch, its name, the
    /// geometry there, and whether it is the curve.
    fn other_item(&self, item: SketchItem) -> Option<(ObjectName, &SketchModel, GeoId, bool)> {
        let (object, element) = self.other_reference(item)?;
        let model = self.other_models.get(&object)?;
        let name = element.as_str();
        let id = name.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        let curve = name.starts_with("Geo") && matches!(item, SketchItem::Edge { .. });
        Some((object, model, GeoId(id.parse().ok()?), curve))
    }

    /// What a level of a gesture takes of another sketch's curve or point: its
    /// curves as this sketch has them, those it sees.
    fn other_set(&self, takes: cad_tools::gesture::Takes, item: SketchItem) -> Vec<SketchItem> {
        use cad_tools::gesture::Takes;
        let Some((object, model, geo, curve)) = self.other_item(item) else {
            return vec![item];
        };
        let ids = match takes {
            Takes::Sketch => cad_sketch::select::whole(model),
            Takes::CurvesToFork | Takes::CurvesJoined | Takes::AlikeCurves if curve => {
                curves_taken(model, takes, geo, |g| model.is_internal(g))
            }
            _ => return vec![item],
        };
        let mut here: BTreeMap<&str, usize> = BTreeMap::new();
        for (k, u) in self.model.underlay().iter().enumerate() {
            if u.source.object == object {
                here.entry(u.source.element.as_str()).or_insert(k);
            }
        }
        let mut out: Vec<SketchItem> = vec![];
        for g in ids {
            let k = [format!("Geo{}", g.0), format!("Start{}", g.0)]
                .iter()
                .find_map(|e| here.get(e.as_str()).copied());
            if let Some(i) = k.map(|k| items::as_linked(&self.model, self.underlay_as_item(k)))
                && !out.contains(&i)
            {
                out.push(i);
            }
        }
        if out.is_empty() {
            out.push(item);
        }
        out
    }

    /// Underlay element `k` as a pick of it: a vertex, or a curve seen end-on,
    /// its point.
    fn underlay_as_item(&self, k: usize) -> SketchItem {
        let geo = cad_sketch::model::underlay_id(k);
        match self.model.underlay().get(k).map(|u| &u.geometry) {
            Some(Geometry::Point { .. }) => SketchItem::Point {
                geo,
                pos: PointPos::Start,
            },
            _ => SketchItem::Edge { geo },
        }
    }

    /// What a click on underlay element `k` takes with the keys held where each
    /// click stands alone (Project Geometry): another sketch's run of curves,
    /// the whole of it, those alike; the element alone with no key, and for
    /// the model's.
    fn taken_at_once(&self, k: usize) -> Vec<SketchItem> {
        use cad_tools::gesture;
        let item = self.underlay_as_item(k);
        let press = gesture::press(self.mods.keys());
        match gesture::levels(self.gesture_thing(item), press.gesture) {
            [first, ..] => self.gesture_set(*first, item),
            [] => vec![item],
        }
    }

    /// The model and other sketches lit in the view: their curves and
    /// points hovered or selected (picked for a dimension or a relation,
    /// or selected), and what a hovered or selected relation or
    /// dimension ties of them. Each as the shape to draw (a point as a
    /// ring `ring` across), whether selected, whether another sketch's
    /// (drawn dimmed, being theirs), and whether a construction curve of
    /// it (drawn dashed, as it is).
    pub fn lit_references(&self, ring: f64) -> Vec<(Geometry, bool, bool, bool)> {
        let reference = |geo: GeoId| geo.is_external();
        let mut lit: Vec<(SketchItem, bool)> = self
            .selection
            .iter()
            .map(|i| (*i, true))
            .chain(self.hovered().map(|i| (i, false)))
            .filter(|(i, _)| !self.in_view.contains(i))
            .collect();
        let ties = |id: ConstraintId| -> Vec<GeoId> {
            self.constraint(id)
                .map(|c| {
                    [Some(c.first), c.second, c.third]
                        .into_iter()
                        .flatten()
                        .map(|r| r.geo)
                        .filter(|g| reference(*g))
                        .collect()
                })
                .unwrap_or_default()
        };
        let tied: Vec<(SketchItem, bool)> = lit
            .iter()
            .filter_map(|(i, selected)| match *i {
                SketchItem::Constraint { id } => Some((id, *selected)),
                _ => None,
            })
            .flat_map(|(id, selected)| {
                ties(id)
                    .into_iter()
                    .map(move |geo| (SketchItem::Edge { geo }, selected))
            })
            .collect();
        lit.extend(tied);
        let mut out: Vec<(Geometry, bool, bool, bool)> = Vec::new();
        for (item, selected) in lit {
            let (SketchItem::Edge { geo } | SketchItem::Point { geo, .. }) = item else {
                continue;
            };
            if !reference(geo) {
                continue;
            }
            let Some(g) = self.model.geometry(geo).map(|g| &g.geometry) else {
                continue;
            };
            let (shape, curve) = match (item, g) {
                (_, Geometry::Point { at }) => (
                    Geometry::Circle {
                        center: *at,
                        radius: ring,
                    },
                    false,
                ),
                (SketchItem::Point { pos, .. }, _) => match self.model.point(geo, pos) {
                    Some(center) => (
                        Geometry::Circle {
                            center,
                            radius: ring,
                        },
                        false,
                    ),
                    None => continue,
                },
                _ => (g.clone(), true),
            };
            // selected over hovered, each once
            if let Some(o) = out.iter_mut().find(|(s, ..)| *s == shape) {
                o.1 |= selected;
                continue;
            }
            let construction = curve && self.is_other_construction(geo);
            out.push((shape, selected, self.is_other_sketch(geo), construction));
        }
        out
    }

    // --------------------------------------------------- project geometry

    /// Project Geometry on, or off when it is on.
    pub fn toggle_project(&mut self) {
        if self.projecting() {
            self.mode = EditMode::Select;
        } else {
            self.leave_tool();
            self.dim_edit = None;
            self.selection.clear();
            self.mode = EditMode::Project;
        }
        self.hover = None;
        self.project_hover = None;
    }

    pub fn projecting(&self) -> bool {
        matches!(self.mode, EditMode::Project)
    }

    /// Intersection Curve, waiting for bodies or surfaces to be clicked.
    pub fn start_intersect(&mut self, part: ObjectName) {
        self.leave_tool();
        self.dim_edit = None;
        self.selection.clear();
        self.mode = EditMode::Intersect { part };
        self.hover = None;
        self.project_hover = None;
        self.say(crate::app_state::INTERSECT_PROMPT, false);
    }

    pub fn intersecting(&self) -> bool {
        matches!(self.mode, EditMode::Intersect { .. })
    }

    /// The underlay element at `p` that is not in the sketch yet: a vertex
    /// or an edge's end, middle or centre first, else the nearest edge.
    /// An edge of the model under the sketch that crosses its plane, near
    /// `p`: what Pierce holds a point to.
    fn crossing_at(&self, p: Point2) -> Option<usize> {
        let tol = self.tolerance();
        // what the engine says crosses the plane: Pierce is offered only where
        // it can hold the point
        let crosses = |k: usize| {
            self.model
                .underlay()
                .get(k)
                .is_some_and(|u| !u.in_plane && u.crosses)
        };
        if let Some(k) = self.item_reached() {
            return crosses(k).then_some(k);
        }
        self.model
            .underlay_geometry()
            .iter()
            .enumerate()
            .filter(|(k, _)| crosses(*k) && self.reaches(*k))
            .filter_map(|(k, g)| {
                cad_sketch::geometry::distance_within(p, &g.geometry, tol).map(|d| (k, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    }

    fn underlay_at(&self, p: Point2) -> Option<usize> {
        let tol = self.tolerance();
        let underlay = self.model.underlay();
        // not brought in yet: a link alone (a relation or a dimension to
        // it) is no copy to work with
        // and of a kind the selection filter takes: a vertex a
        // point, an edge an edge, by its ends too
        let geo = self.model.underlay_geometry();
        let takes = |k: usize| {
            let point = (geo.get(k)).is_some_and(|g| matches!(g.geometry, Geometry::Point { .. }));
            if point {
                self.filter.points
            } else {
                self.filter.edges
            }
        };
        let fresh = |k: usize| takes(k) && !self.model.projected(&underlay[k].source);
        if let Some(k) = self.item_reached() {
            return fresh(k).then_some(k);
        }
        let index = |geo| cad_sketch::model::underlay_index(geo);
        let point = self
            .model
            .underlay_points()
            .into_iter()
            .filter_map(|(geo, _, q, _)| Some((index(geo)?, cad_sketch::geometry::distance(p, q))))
            .filter(|(k, d)| *d <= tol && self.reaches(*k) && fresh(*k))
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((k, _)) = point {
            return Some(k);
        }
        self.model
            .underlay_geometry()
            .iter()
            .filter(|g| !matches!(g.geometry, Geometry::Point { .. }))
            .filter_map(|g| {
                let d = cad_sketch::geometry::distance_within(p, &g.geometry, tol)?;
                Some((index(g.id)?, d))
            })
            .filter(|(k, _)| self.reaches(*k) && fresh(*k))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| k)
    }

    /// Whether underlay element `k` is taken at the point last given
    /// ([`Reach`]).
    fn reaches(&self, k: usize) -> bool {
        self.beneath().reaches(k)
    }

    /// What lies under the sketch as the editor sees it, from its fields
    /// alone, so a tool can be handed it while the tool is borrowed
    /// (`ToolContext::under`).
    fn beneath(&self) -> Beneath<'_> {
        Beneath {
            model: &self.model,
            reach: self.reach,
            others: &self.other_sketches,
            construction: &self.other_construction,
        }
    }

    /// What of the underlay the point the host gives next reaches: the
    /// model's snaps and hit tests follow it too
    /// ([`cad_sketch::model::OffPlane`]).
    pub fn set_reach(&mut self, reach: Reach) {
        use cad_sketch::model::OffPlane;
        self.reach = reach;
        self.model.set_off_plane(match reach {
            Reach::All | Reach::Plane => OffPlane::None,
            Reach::Item(item) => item
                .geo()
                .and_then(cad_sketch::model::underlay_index)
                .map_or(OffPlane::None, OffPlane::Element),
        });
    }

    /// Whether the pointer at `p` is on the sketch's own: a curve or a
    /// point of it, the origin, a dimension's value; while a point is dragged, one
    /// it would snap to, what moves with it left out. Over the model or
    /// another sketch drawn there, the sketch's own wins.
    pub fn own_at(&self, p: Point2) -> bool {
        if let Some(d) = &self.drag {
            let (geo, pos) = match d.item {
                SketchItem::Point { geo, pos } => (geo, pos),
                SketchItem::Edge { geo } => (geo, PointPos::None),
                SketchItem::Constraint { .. } => return false,
            };
            return self.drag_snap(geo, pos, p).is_some_and(|s| {
                matches!(s.kind, SnapKind::Origin)
                    || s.target().is_some_and(|g| g.0 >= 0 || g.is_axis())
            });
        }
        self.hit(p).is_some_and(|i| match i {
            SketchItem::Constraint { .. } => true,
            // or the model's edge through the origin, a centred part's, was
            // taken in its place
            i if i == SketchItem::origin() => true,
            SketchItem::Edge { geo } | SketchItem::Point { geo, .. } => geo.0 >= 0,
        })
    }

    /// The underlay element the host found drawn under the pointer
    /// ([`Reach::Item`]).
    fn item_reached(&self) -> Option<usize> {
        match self.reach {
            Reach::Item(item) => item.geo().and_then(cad_sketch::model::underlay_index),
            _ => None,
        }
    }

    /// The underlay's item for another sketch's curve `geo`, or its point
    /// `pos`, that the host found drawn under the pointer, `at` where that
    /// projects into this sketch ([`Reach::Item`]): the curve's
    /// projection; a curve's end or a point the vertex the engine gives
    /// it (`StartN`, `EndN`), else one there (the same place once: an end
    /// two curves share), else, a construction line's, the line's own end
    /// there; a centre the curve's. `None` where the underlay has none of
    /// it (the same projection kept as another's).
    pub fn underlay_item(
        &self,
        object: &ObjectName,
        geo: GeoId,
        pos: Option<PointPos>,
        at: Point2,
    ) -> Option<SketchItem> {
        use cad_sketch::geometry::{distance, point_of};
        use cad_sketch::model::underlay_id;
        let underlay = self.model.underlay();
        let shapes = self.model.underlay_geometry();
        let of = |element: &str| {
            underlay
                .iter()
                .position(|u| &u.source.object == object && u.source.element.as_str() == element)
        };
        let curve = of(&format!("Geo{}", geo.0));
        let pos = match pos {
            // a line seen end-on as the point it is seen as:
            // a relation or a dimension takes it as a point, Pierce as the
            // line
            None => {
                return curve.map(|k| match shapes[k].geometry {
                    Geometry::Point { .. } => SketchItem::Point {
                        geo: underlay_id(k),
                        pos: PointPos::Start,
                    },
                    _ => SketchItem::Edge {
                        geo: underlay_id(k),
                    },
                });
            }
            Some(pos @ (PointPos::Start | PointPos::End)) => pos,
            Some(_) => {
                return curve.map(|k| SketchItem::Point {
                    geo: underlay_id(k),
                    pos: PointPos::Mid,
                });
            }
        };
        let vertex = |k: usize| SketchItem::Point {
            geo: underlay_id(k),
            pos: PointPos::Start,
        };
        let named = GeoRef { geo, pos }.element();
        if let Some(k) = named.and_then(|e| of(e.as_str())) {
            return Some(vertex(k));
        }
        let near = self.tolerance() * 0.05;
        let there = |g: &cad_sketch::GeometryItem| match g.geometry {
            Geometry::Point { at: q } => distance(q, at) <= near,
            _ => false,
        };
        if let Some(k) = (0..underlay.len())
            .find(|k| &underlay[*k].source.object == object && there(&shapes[*k]))
        {
            return Some(vertex(k));
        }
        let k = curve?;
        [PointPos::Start, PointPos::End]
            .into_iter()
            .filter_map(|p| Some((p, distance(point_of(&shapes[k].geometry, p)?, at))))
            .filter(|(_, d)| *d <= near)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(p, _)| SketchItem::Point {
                geo: underlay_id(k),
                pos: p,
            })
    }

    /// The underlay's item for the model's edge or vertex the host found
    /// drawn under the pointer ([`Reach::Item`]), `seen` its points as the
    /// view draws them, in this sketch: an edge's along it, a vertex its
    /// one point (`vertex`). The item whose projection is that edge's along
    /// its whole length and to its ends, never another whose projection
    /// only passes where the pointer is: an edge behind it on the same
    /// line, or another body's beside it, was taken in its place. An edge seen end-on is the point it crosses the
    /// plane at, else a vertex there. Two edges whose projections are the
    /// same are one item (the engine keeps the nearer). `None` where the
    /// underlay has none of it: nothing of the model is taken then.
    pub fn underlay_seen(&self, seen: &[Point2], vertex: bool) -> Option<SketchItem> {
        use cad_sketch::geometry::{
            closest_on_polyline, distance, distance_to_curve, distance_within, point_of,
        };
        use cad_sketch::model::underlay_id;
        let tol = self.tolerance();
        let near = tol * 0.05;
        let shapes = self.model.underlay_geometry();
        let first = *seen.first()?;
        let spread = seen.iter().map(|q| distance(*q, first)).fold(0.0, f64::max);
        if vertex || spread <= near {
            // an edge square to the plane is the point it crosses it at
            let crossing =
                |k: usize| !vertex && self.model.underlay().get(k).is_some_and(|u| u.crosses);
            let point = shapes
                .iter()
                .enumerate()
                .filter_map(|(k, g)| match g.geometry {
                    Geometry::Point { at } => Some((k, distance(at, first))),
                    _ => None,
                })
                .filter(|(_, d)| *d <= tol)
                .min_by(|a, b| crossing(b.0).cmp(&crossing(a.0)).then(a.1.total_cmp(&b.1)));
            if let Some((k, _)) = point {
                return Some(SketchItem::Point {
                    geo: underlay_id(k),
                    pos: PointPos::Start,
                });
            }
            // a vertex with no point of its own: a curve's end there
            return shapes
                .iter()
                .enumerate()
                .flat_map(|(k, g)| {
                    [PointPos::Start, PointPos::End]
                        .into_iter()
                        .filter_map(move |p| Some((k, p, point_of(&g.geometry, p)?)))
                })
                .map(|(k, p, q)| (k, p, distance(q, first)))
                .filter(|(.., d)| *d <= tol)
                .min_by(|a, b| a.2.total_cmp(&b.2))
                .map(|(k, pos, _)| SketchItem::Point {
                    geo: underlay_id(k),
                    pos,
                });
        }
        // a few points along each are enough to tell one curve from another
        let few = |points: &[Point2]| -> Vec<Point2> {
            let step = (points.len() / 16).max(1);
            points
                .iter()
                .step_by(step)
                .chain(points.last())
                .copied()
                .collect()
        };
        let along = few(seen);
        // what the view draws is the edge's mesh, off the curve by as much
        // as its deflection, and a spline's item is sampled too: neither
        // comes closer as the view zooms in, so the limit grows with the
        // edge as well as with the pixel (the nearest item is the one taken)
        let extent = cad_sketch::geometry::bounds_of(seen).map_or(0.0, |[lo, hi]| distance(lo, hi));
        let limit = tol.max(extent * 0.05);
        shapes
            .iter()
            .enumerate()
            .filter(|(_, g)| !matches!(g.geometry, Geometry::Point { .. }))
            // its first point is a vertex, on the curve
            .filter(|(_, g)| distance_within(first, &g.geometry, limit).is_some())
            .filter_map(|(k, g)| {
                let line = cad_sketch::geometry::polyline(&g.geometry);
                let spline = matches!(g.geometry, Geometry::BSpline { .. });
                let off = |q: Point2| match spline {
                    true => distance(q, closest_on_polyline(q, &line)),
                    false => distance_to_curve(q, &g.geometry),
                };
                // every point drawn on the item, and the item along what is
                // drawn, to its ends: one behind on the same line runs short
                // of it, and a circle seen edge-on is a line over its extent,
                // ending where the circle turns back (an end matched to an end
                // would refuse it)
                let apart = along.iter().map(|q| off(*q)).fold(0.0, f64::max);
                let short = few(&line)
                    .into_iter()
                    .map(|q| distance(q, closest_on_polyline(q, seen)))
                    .fold(0.0, f64::max);
                let score = apart.max(short);
                (score <= limit).then_some((k, score))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(k, _)| SketchItem::Edge {
                geo: underlay_id(k),
            })
    }

    /// Project Geometry: projects the underlay element at `p`; `false`
    /// when there is none (the app then tries a face of the model). The
    /// model's edge or another sketch's curve the view draws there
    /// ([`Reach::Item`]) projected already is said to be, and taken as
    /// done.
    pub fn project_at(&mut self, p: Point2) -> bool {
        self.cursor = Some(p);
        // with a key held, what it takes of another sketch, in one step
        if let Some(k) = self.item_reached().or_else(|| self.underlay_at(p)) {
            let set = self.taken_at_once(k);
            if set.len() > 1 {
                let picked = set.iter().filter_map(|i| self.reference_of(*i)).collect();
                self.project_elements(picked);
                self.project_hover = None;
                self.hover_set.clear();
                return true;
            }
        }
        // what the view draws there is in already: said, and never the face
        // behind it projected instead
        if let Some(u) = self
            .item_reached()
            .and_then(|k| self.model.underlay().get(k))
            && self.model.projected(&u.source)
        {
            self.say(words::PROJECTED_INTO_THIS_SKETCH_ALREADY, false);
            return true;
        }
        let Some(k) = self.underlay_at(p) else {
            return false;
        };
        let source = self.model.underlay()[k].source.clone();
        self.project_element(source.object, source.element);
        self.project_hover = None;
        true
    }

    /// Project Geometry on model elements picked before (selected in the
    /// model before the sketch opened, or edges and vertices clicked in
    /// it), in one undo step.
    pub fn project_elements(&mut self, picked: Vec<(ObjectName, ElementName)>) {
        // what the sketch has its copy of already comes in once (an edge
        // projected, then picked again), and so does one picked twice over
        // (in the model's selection and the sketch's both, each its own copy, one over the other)
        let mut there = self.model.projected_sources();
        let ops: Vec<SketchOp> = picked
            .into_iter()
            .filter(|p| there.insert(p.clone()))
            .map(|(object, element)| SketchOp::Project { object, element })
            .collect();
        if ops.is_empty() {
            self.say(words::PROJECTED_INTO_THIS_SKETCH_ALREADY, false);
            return;
        }
        self.apply(words::PROJECT_GEOMETRY, ops, AfterApply::Step);
    }

    /// Intersection Curve: where each body (or the part,
    /// every body) crosses the sketch plane, as the sketch's own geometry
    /// held to it, in one undo step.
    pub fn intersect_elements(&mut self, targets: Vec<(ObjectName, ElementName)>) {
        let ops = targets
            .into_iter()
            .map(|(object, element)| SketchOp::Intersect { object, element })
            .collect();
        self.apply(words::INTERSECTION_CURVE, ops, AfterApply::Step);
    }

    /// Project Geometry on a model element picked in the view; a face
    /// brings all its edges. They come in as construction geometry held to
    /// the model (fully defined), the sketch's own to delete or change.
    /// One undo step.
    pub fn project_element(&mut self, object: ObjectName, element: ElementName) {
        // an edge clicked again is projected already: said, no step that does
        // nothing, no second copy, as for one picked
        self.project_elements(vec![(object, element)]);
    }

    fn feed_tool(
        t: &mut ActiveTool,
        ev: ToolEvent,
        model: &SketchModel,
        mods: Mods,
        snaps: Snaps,
        construction: bool,
        reach: items::Reach,
    ) -> ToolOutput {
        let ctx = Self::context(model, mods, snaps, construction, reach);
        t.tool.handle(ev, &ctx)
    }

    /// Feeds the active tool, holding the event while a commit is in
    /// flight (moves are never held: they only redraw the preview).
    fn tool_event(&mut self, ev: ToolEvent) {
        if self.in_flight > 0 && !matches!(ev, ToolEvent::Move(_)) {
            self.held.push_back(Held::Tool(ev));
            return;
        }
        self.tool_event_now(ev);
    }

    /// `ev` to the tool at once, held behind nothing: what puts the tool
    /// down ends its gesture now (`leave_tool`, `escape`), with no event
    /// left waiting for whichever tool comes next.
    fn tool_event_now(&mut self, ev: ToolEvent) {
        let tol = self.pick_reach();
        // a click into a pane's box: what the one picker takes there for
        // it, as the sketch is now (a held click's too)
        let taken = match ev {
            ToolEvent::Click(p) if self.box_picks().is_some() => self.box_takes_at(p),
            _ => None,
        };
        let free = self
            .space
            .as_ref()
            .is_some_and(|sp| sp.lens.plane.is_none());
        // what lies under the sketch, for what the tool takes of it
        let beneath = Beneath {
            model: &self.model,
            reach: self.reach,
            others: &self.other_sketches,
            construction: &self.other_construction,
        };
        let (reaches, theirs, construction) = (
            |k: usize| beneath.reaches(k),
            |g: GeoId| beneath.theirs(g),
            |g: GeoId| beneath.construction(g),
        );
        let under = items::Underlay {
            reaches: &reaches,
            theirs: &theirs,
            construction: &construction,
        };
        let space = self.space.as_ref().map(|s| s.cx());
        let Some(t) = &mut self.tool else { return };
        let mut snaps = self.snaps;
        // lined up with what, in space? on a plane only
        if free {
            snaps.inference = false;
        }
        let mut ctx = Self::context(&self.model, self.mods, snaps, self.construction, tol);
        ctx.taken = taken;
        ctx.under = Some(&under);
        ctx.space = space.as_ref();
        let out = t.tool.handle(ev, &ctx);
        let commit = out.commit.clone();
        let name = out.commit_name;
        let done = out.done;
        // what the tool asks of the app: a template file
        if let Some(tools::ToolRequest::SaveTemplate {
            curves,
            origin,
            name,
            to,
            changed,
            replace,
        }) = out.request.clone()
        {
            self.outbox.push(Request::SaveTemplate {
                curves,
                origin,
                name,
                to,
                changed,
                replace,
            });
        }
        self.snap = out.preview.iter().find_map(|p| match p {
            tools::Preview::Snap(s) => Some(*s),
            _ => None,
        });
        if out.fields.is_empty() || !t.busy() {
            t.focus = 0;
        }
        t.out = out;
        if !commit.is_empty() {
            self.entry = None;
            self.bind_on_reply = std::mem::take(&mut self.tool_bound)
                .into_iter()
                .map(|(_, v, e)| (v, e))
                .collect();
            self.ghost = commit
                .iter()
                .flat_map(|op| match op {
                    SketchOp::AddGeometry {
                        geometry,
                        construction,
                    } => vec![(geometry.clone(), *construction)],
                    // a text put down shows where it goes until the reply
                    SketchOp::AddEntity {
                        local,
                        at,
                        rotation,
                        scale,
                        ..
                    } => {
                        let (sin, cos) = rotation.to_radians().sin_cos();
                        let (at, k) = (*at, *scale);
                        let to = move |p: Point2| {
                            [
                                at[0] + k * (cos * p[0] - sin * p[1]),
                                at[1] + k * (sin * p[0] + cos * p[1]),
                            ]
                        };
                        local
                            .iter()
                            .map(|g| (g.placed(to, *rotation, k), false))
                            .collect()
                    }
                    _ => vec![],
                })
                .collect();
            self.apply(name, commit, AfterApply::Tool);
        }
        if done {
            self.end_tool();
        }
    }

    // ----------------------------------------------------------- pointer

    pub fn pointer_move(&mut self, p: Point2, mods: Mods) {
        self.cursor = Some(p);
        let mods_changed = self.mods != mods;
        self.mods = mods;
        self.hover_set.clear();
        if self.dragging() {
            self.drag_to(p);
            return;
        }
        if self.tool.is_some() {
            self.tool_event(ToolEvent::Move(p));
            self.hover = self.tool_takes_at(p);
            return;
        }
        if self.projecting() {
            self.hover = None;
            self.project_hover = self.underlay_at(p);
            if let Some(k) = self.project_hover {
                self.hover_set = self.taken_at_once(k);
            }
            return;
        }
        let _ = mods_changed;
        self.hover = self.pick(p);
        // the model lights only where a click takes it: where a click
        // places the dimension, or a relation would refuse it, nothing
        // of the model lights (the drawings' rule)
        if let Some(h) = self
            .hover
            .filter(|h| h.geo().is_some_and(|g| g.is_external()))
        {
            let takes = match &self.mode {
                EditMode::Dimension { picked } => self.dimension_takes(picked, h, p),
                EditMode::Relation { relation, picked } => {
                    let mut next = picked.clone();
                    if !next.contains(&h) {
                        next.push(h);
                    }
                    picked.contains(&h) || self.why_not_of(*relation, &next).is_none()
                }
                _ => true,
            };
            if !takes {
                self.hover = None;
            }
        }
        // Pierce lights the model's edge it would take: one crossing the
        // plane, not any edge of the model, nor a point other than the
        // sketch's own
        self.project_hover = None;
        if matches!(
            self.mode,
            EditMode::Relation {
                relation: Relation::Pierce,
                ..
            }
        ) && !self
            .hover
            .is_some_and(|h| matches!(h, SketchItem::Point { geo, .. } if geo.0 >= 0))
        {
            self.project_hover = self.crossing_at(p);
            if self.project_hover.is_some()
                || self.hover.is_some_and(|h| h.geo().is_some_and(|g| g.0 < 0))
            {
                self.hover = None;
            }
        }
        self.refresh_hover_set();
    }

    /// What a click on the hover with the keys held now would take, lit as
    /// the hover is: the one rule the click follows
    /// (`gesture::would_take`, then [`Self::gesture_click`]), read without
    /// making it. Only where a click selects (no tool, no relation or
    /// dimension picking); nothing with no key but Shift.
    pub fn refresh_hover_set(&mut self) {
        use cad_tools::gesture::{self, Place, Walked};
        self.hover_set.clear();
        let press = gesture::press(self.mods.keys());
        if press.gesture == gesture::Gesture::One
            || self.tool.is_some()
            || !matches!(self.mode, EditMode::Select)
        {
            return;
        }
        let Some(on) = self.hover.map(|h| self.whole(h)) else {
            return;
        };
        let walked = gesture::would_take(
            &self.gestures,
            press,
            Place::Sketch,
            self.gesture_thing(on),
            &on,
            &self.selection,
            |t| Some(self.gesture_set(t, on)),
        );
        if let Walked::Took(_, set) = walked {
            self.hover_set = set;
        }
    }

    /// The pointer moved with the button held while a tool is active (a
    /// power trim's stroke; other tools take it as a move).
    pub fn pointer_drag(&mut self, p: Point2, mods: Mods) {
        let tol = self.pick_reach();
        let Some(t) = self.tool.as_mut().filter(|t| t.tool.strokes()) else {
            return self.pointer_move(p, mods);
        };
        self.cursor = Some(p);
        self.mods = mods;
        let beneath = Beneath {
            model: &self.model,
            reach: self.reach,
            others: &self.other_sketches,
            construction: &self.other_construction,
        };
        let (reaches, theirs, construction) = (
            |k: usize| beneath.reaches(k),
            |g: GeoId| beneath.theirs(g),
            |g: GeoId| beneath.construction(g),
        );
        let under = items::Underlay {
            reaches: &reaches,
            theirs: &theirs,
            construction: &construction,
        };
        let space = self.space.as_ref().map(|s| s.cx());
        let mut ctx = Self::context(&self.model, self.mods, self.snaps, self.construction, tol);
        ctx.under = Some(&under);
        ctx.space = space.as_ref();
        t.out = t.tool.press_drag(p, &ctx);
    }

    /// A dragged press let go, where the host clicks on release only (a
    /// drawing's sheet): a stroking tool (Power Trim) takes it as the
    /// stroke's end. Whether it did.
    pub fn stroke_end(&mut self, p: Point2, mods: Mods) -> bool {
        let stroking = self
            .tool
            .as_ref()
            .is_some_and(|t| t.tool.strokes() && t.busy());
        if stroking {
            self.click(p, mods);
        }
        stroking
    }

    /// What a click at `p` would take with a tool running: lit as the
    /// hover is with none, the one way for every tool.
    /// A tool that clicks on geometry says what (`SketchTool::takes_at`);
    /// one that places points takes what its snap holds to, which the
    /// click relates to.
    fn tool_takes_at(&self, p: Point2) -> Option<SketchItem> {
        if self.box_picks().is_some() {
            return self.box_takes_at(p);
        }
        let t = self.tool.as_ref()?;
        let beneath = self.beneath();
        let (reaches, theirs, construction) = (
            |k: usize| beneath.reaches(k),
            |g: GeoId| beneath.theirs(g),
            |g: GeoId| beneath.construction(g),
        );
        let under = items::Underlay {
            reaches: &reaches,
            theirs: &theirs,
            construction: &construction,
        };
        let mut ctx = Self::context(
            &self.model,
            self.mods,
            self.snaps,
            self.construction,
            self.pick_reach(),
        );
        // as its click takes it (`tool_event`)
        ctx.under = Some(&under);
        let space = self.space.as_ref().map(|s| s.cx());
        ctx.space = space.as_ref();
        t.tool.takes_at(p, &ctx).or_else(|| self.snapped())
    }

    /// The set of the box clicks go into, while a tool's pane has one
    /// taking them (what the view takes follows the box).
    pub fn box_picks(&self) -> Option<cad_tools::Picks> {
        self.tool_pane()?
            .boxes
            .into_iter()
            .find(|b| b.active)
            .map(|b| b.picks)
    }

    /// What a click at `p` puts in the box that takes clicks: the one
    /// picker every box goes through (`items::take_with`), its set and
    /// the tool's own rule (`SketchTool::admits`) deciding, over the
    /// sketch, other sketches and the model as far as the pointer reaches
    /// ([`Reach`]): another sketch's item found where the view draws it
    /// is taken as itself or not at all.
    fn box_takes_at(&self, p: Point2) -> Option<SketchItem> {
        let picks = self.box_picks()?;
        let t = self.tool.as_ref()?;
        let ctx = Self::context(
            &self.model,
            self.mods,
            self.snaps,
            self.construction,
            self.pick_reach(),
        );
        self.take_by(p, picks, |item: SketchItem| t.tool.admits(item, &ctx))
    }

    /// What a click at `p` takes of what the named set `picks` takes and
    /// `rule` admits: the editor's one picker (`items::take_with`) over the
    /// sketch, other sketches and the model as far as the pointer reaches
    /// ([`Reach`]); another sketch's item found where the view draws it is
    /// taken as itself or not at all. Every box, and Relations and Automode
    /// Dimension, pick through it.
    fn take_by(
        &self,
        p: Point2,
        picks: cad_tools::Picks,
        rule: impl Fn(SketchItem) -> bool,
    ) -> Option<SketchItem> {
        let beneath = self.beneath();
        let reaches = |k: usize| beneath.reaches(k);
        let theirs = |g: GeoId| beneath.theirs(g);
        let construction = |g: GeoId| beneath.construction(g);
        let under = items::Underlay {
            reaches: &reaches,
            theirs: &theirs,
            construction: &construction,
        };
        if let Some(k) = self.item_reached() {
            return self.reached(k).filter(|i| {
                items::element_of(&self.model, *i, &under).is_some_and(|e| picks.check(&e).is_ok())
                    && rule(*i)
            });
        }
        items::take_with(&self.model, p, self.pick_reach(), picks, &under, rule)
    }

    /// The sketch's point or curve the tool's snap holds to (another
    /// sketch's too); the model underneath lights by its own path. A
    /// point that is no dot of its own (a line's middle, an arc's centre)
    /// lights its curve.
    fn snapped(&self) -> Option<SketchItem> {
        let s = self.snap.filter(|s| !s.is_underlay())?;
        match s.kind {
            SnapKind::Point { geo, pos } => {
                // a snap hands a control point over to the end of a leg of
                // its polygon there (`snap::ring`), which is no dot of its
                // own: the control point lights
                if self.model.is_control_leg(geo)
                    && let Some(pole) = control_points::leg_end_pole(&self.model.state, geo, pos)
                {
                    return Some(SketchItem::Point {
                        geo: pole,
                        pos: PointPos::Mid,
                    });
                }
                let dot = self.is_other_sketch(geo)
                    || items::pickable_points(&self.model)
                        .iter()
                        .any(|(g, p, _)| (*g, *p) == (geo, pos));
                Some(if dot {
                    SketchItem::Point { geo, pos }
                } else {
                    SketchItem::Edge { geo }
                })
            }
            SnapKind::OnCurve { geo } | SnapKind::Quadrant { geo, .. } => {
                Some(SketchItem::Edge { geo })
            }
            _ => None,
        }
    }

    /// The item a press at `p` would grab or select.
    pub fn hit(&self, p: Point2) -> Option<SketchItem> {
        // the selected round's radius handle is the round
        if let Some((h, _)) = self.round_handle()
            && cad_sketch::geometry::distance(p, h) <= self.tolerance()
            && let [item @ SketchItem::Edge { .. }] = self.selection.as_slice()
        {
            return Some(*item);
        }
        // the selected entity's turn handle is the entity, to turn it
        if let Some(h) = self.turn_handle()
            && cad_sketch::geometry::distance(p, h) <= self.tolerance()
            && let Some(e) = self.selected_entity()
        {
            return Some(SketchItem::Point {
                geo: e.base,
                pos: PointPos::Start,
            });
        }
        // A dimension's value, to select or drag it, over what is under it.
        if self.tool.is_none()
            && matches!(self.mode, EditMode::Select)
            && let Some(id) = self.label_hit(p)
        {
            return Some(SketchItem::Constraint { id });
        }
        // a selected bridge's diamond or arrow is the point it stands on, over
        // what else lies there: another curve's end where the bridge starts
        if self.tool.is_none()
            && matches!(self.mode, EditMode::Select)
            && let Some((_, item)) =
                cad_sketch::tools::bridge::held_grips(&self.model, &self.selection)
                    .into_iter()
                    .map(|(at, item)| (cad_sketch::geometry::distance(p, at), item))
                    .filter(|(d, _)| *d <= self.tolerance())
                    .min_by(|a, b| a.0.total_cmp(&b.0))
        {
            return Some(item);
        }
        self.pick(p).map(|i| self.whole(i))
    }

    /// What a click, a box or the pointer takes of a sketch entity. A
    /// template's curves and points are each themselves, as any of the
    /// sketch's are, to relate and dimension. Any of a
    /// text's curves is the whole text, held by its base point; its base point is itself, and so is a box point
    /// while the box points show ([`Self::box_points_shown`]), else the whole.
    pub fn whole(&self, item: SketchItem) -> SketchItem {
        let geo = match item {
            SketchItem::Edge { geo } | SketchItem::Point { geo, .. } => geo,
            SketchItem::Constraint { .. } => return item,
        };
        let Some(e) = self.model.entity_of(geo) else {
            return item;
        };
        if matches!(e.source, EntitySource::Template { .. }) {
            return item;
        }
        let base = SketchItem::Point {
            geo: e.base,
            pos: PointPos::Start,
        };
        if geo == e.base || e.curves.contains(&geo) || !self.box_points_shown(e) {
            return base;
        }
        SketchItem::Point {
            geo,
            pos: PointPos::Start,
        }
    }

    /// Each item as [`Self::whole`] takes it, once; a template taken with
    /// every curve it draws is the template, held by its base point, so a box
    /// round one takes one thing.
    fn wholes(&self, items: Vec<SketchItem>) -> Vec<SketchItem> {
        let several = items.len() > 1;
        let mut seen = std::collections::HashSet::new();
        let mut out: Vec<SketchItem> = items
            .into_iter()
            .map(|i| self.whole(i))
            .filter(|i| seen.insert(*i))
            .collect();
        for e in self.model.state.entities.iter().filter(|_| several) {
            let drawn = |g: &GeoId| self.model.geometry(*g).is_some_and(|g| !g.construction);
            let all = e
                .curves
                .iter()
                .filter(|g| drawn(g))
                .all(|geo| seen.contains(&SketchItem::Edge { geo: *geo }));
            if matches!(e.source, EntitySource::Template { .. }) && all {
                let own: std::collections::HashSet<GeoId> = e.curves.iter().copied().collect();
                let its = |i: &SketchItem| i.geo().is_some_and(|g| g == e.base || own.contains(&g));
                let at = out.iter().position(its).unwrap_or(out.len());
                out.retain(|i| !its(i));
                out.insert(
                    at.min(out.len()),
                    SketchItem::Point {
                        geo: e.base,
                        pos: PointPos::Start,
                    },
                );
            }
        }
        out
    }

    /// The sketch entity all that is selected is of, its base point, a point
    /// or a curve: the one its pane edits.
    pub fn selected_entity(&self) -> Option<&SketchEntity> {
        let e = self.model.entity_of(self.selection.first()?.geo()?)?;
        self.selection
            .iter()
            .all(|i| i.geo().is_some_and(|g| e.owns(g)))
            .then_some(e)
    }

    /// Whether an entity's points show, a template's own and a text's box's,
    /// to pick and to relate: while it is selected or pointed at, or a tool,
    /// a relation or Automode Dimension waits for picks.
    pub fn box_points_shown(&self, e: &SketchEntity) -> bool {
        if self.tool.is_some() || !matches!(self.mode, EditMode::Select) {
            return true;
        }
        let its = |i: &SketchItem| i.geo().is_some_and(|g| e.owns(g));
        self.selection.iter().any(its) || self.hover_widget.or(self.hover).is_some_and(|h| its(&h))
    }

    /// The curve or point under `p`: the sketch's own, other sketches'
    /// (to relate to and project), and while selecting,
    /// Automode Dimension or a relation picks, the model's edges and vertices
    /// under the sketch; the
    /// dimension or relation made projects them first
    /// ([`cad_sketch::underlay`]). The model's faces take the model
    /// key (the app).
    fn pick(&self, p: Point2) -> Option<SketchItem> {
        // selecting under a selection filter, and a
        // relation's or a dimension's picks: only the
        // kinds it lets through, by its set, through the one picker
        if let Some(f) = self.picking_filter() {
            return self.take_by(p, cad_tools::Picks::IN_SKETCH.filtered(f), |_| true);
        }
        let model_too = matches!(
            self.mode,
            EditMode::Select | EditMode::Dimension { .. } | EditMode::Relation { .. }
        );
        if let Some(k) = self.item_reached() {
            return self
                .reached(k)
                .filter(|_| model_too || self.is_other_sketch_index(k));
        }
        // a relation or a dimension: what it relates, by its set, through
        // the one picker; why it refuses one it says on the click
        // (`why_not_of`, `dimension_takes`), its inference its own
        if matches!(
            self.mode,
            EditMode::Dimension { .. } | EditMode::Relation { .. }
        ) {
            return self.take_by(p, cad_tools::Picks::IN_SKETCH, |_| true);
        }
        if !model_too && self.other_sketches.is_empty() {
            return items::hit(&self.model, p, self.pick_reach());
        }
        items::hit_with(&self.model, p, self.pick_reach(), |k| {
            (model_too || self.is_other_sketch_index(k)) && self.reaches(k)
        })
    }

    /// The selection filter a pick goes by now, where it narrows what the
    /// sketch takes: selecting with no tool armed, by
    /// [`Self::filter`]; a relation's or Automode Dimension's picks, by it
    /// within the sketch's kinds, so the Curves' filter set to Faces alone
    /// leaves a relation its curves and points. `None` where it takes every
    /// kind, or a tool draws (it snaps to whatever is there).
    pub fn picking_filter(&self) -> Option<cad_tools::Filter> {
        let f = match self.mode {
            EditMode::Select if self.tool.is_none() => self.filter,
            EditMode::Relation { .. } | EditMode::Dimension { .. } => {
                let here = crate::app_state::select_filter::sketch_place(self.space.is_some());
                let f = self.filter.within(here);
                if f.covers(here) {
                    return None;
                }
                f
            }
            _ => return None,
        };
        (f != cad_tools::Filter::ALL).then_some(f)
    }

    /// The item [`Reach::Item`] gives, as the sketch has it now: its
    /// external where the sketch links it already (`items::as_linked`).
    fn reached(&self, k: usize) -> Option<SketchItem> {
        let Reach::Item(item) = self.reach else {
            return None;
        };
        (self.model.underlay().len() > k).then(|| items::as_linked(&self.model, item))
    }

    /// The model's edges and vertices and other sketches' curves and
    /// points under `p`, not the sketch's own: what a click reaches of
    /// theirs.
    pub fn hit_model(&self, p: Point2) -> Option<SketchItem> {
        if let Some(k) = self.item_reached() {
            return self.reached(k);
        }
        items::underlay_hit(&self.model, p, self.pick_reach(), |k| self.reaches(k))
    }

    /// Where a dimension's value sits: under the pointer while dragged,
    /// else where the user left it, else clear of the sketch.
    pub fn dim_placement(&self, id: ConstraintId, spec: &DimSpec) -> Option<Point2> {
        if let Some(d) = self.dim_drag.filter(|d| d.id == id) {
            return Some(d.at);
        }
        let label = self.constraint(id).and_then(|c| c.label);
        dimension::placed(&self.model, spec, label, self.px)
    }

    /// The dimensions it shows. Project Geometry's holds on the model are not
    /// the user's to see, nor what holds a curve hidden.
    pub fn dimensions(&self) -> impl Iterator<Item = (&cad_protocol::sketch::Constraint, DimSpec)> {
        self.model.state.constraints.iter().filter_map(|c| {
            let spec = DimSpec::from_constraint(c)
                .filter(|_| !self.model.is_lock(c) && !self.model.touches_hidden(c))?;
            Some((c, spec))
        })
    }

    /// How dimension `c` is drawn now, `px` sketch units a pixel: where it was
    /// left; one a 3D sketch reads on a plane the view is not normal to, on that
    /// plane as the view sees it.
    pub fn dim_layout(
        &self,
        c: &cad_protocol::sketch::Constraint,
        spec: &DimSpec,
        px: f64,
    ) -> Option<dimension::DimLayout> {
        if let Some(sp) = self.space.as_ref()
            && let Some(k) = sp.lens.elsewhere(&sp.truth, c.id)
        {
            let plane = sp.truth.space.as_ref()?.planes.get(k)?;
            return sp
                .lens
                .dim_elsewhere(sp.on_planes.get(k)?, &sp.truth, plane, c.id, px);
        }
        self.dim_placement(c.id, spec)
            .and_then(|at| dimension::layout(&self.model, spec, at, px))
            .or_else(|| {
                let sp = self.space.as_ref()?;
                sp.lens.radius_seen(&sp.truth, c.first.geo, px)
            })
    }

    /// Whether dimension `id` is read on a plane the view is not normal to: it
    /// is seen and its value changed from here, and moved only from there.
    fn dim_elsewhere(&self, id: ConstraintId) -> bool {
        self.space
            .as_ref()
            .is_some_and(|sp| sp.lens.elsewhere(&sp.truth, id).is_some())
    }

    /// The dimension whose value is under `p`: its label box, about as the
    /// overlay draws it (12 px monospace, 18 px tall).
    fn label_hit(&self, p: Point2) -> Option<ConstraintId> {
        self.model
            .state
            .constraints
            .iter()
            .filter(|c| !self.model.is_lock(c))
            .filter_map(|c| {
                let spec = DimSpec::from_constraint(c)?;
                let text = self.dim_layout(c, &spec, self.px)?.text_at;
                let half_w =
                    (dimension::label(&spec, self.units).kept().chars().count() as f64 * 7.2 + 8.0)
                        / 2.0;
                let (dx, dy) = ((p[0] - text[0]).abs(), (p[1] - text[1]).abs());
                (dx <= half_w * self.px && dy <= 9.0 * self.px).then_some((c.id, dx + dy))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }

    /// A click (press and release without a drag, or the release of a
    /// press-drag while a tool is active).
    pub fn click(&mut self, p: Point2, mods: Mods) {
        self.cursor = Some(p);
        self.mods = mods;
        // what is typed applies, or goes (`commit_typing`): never left
        // open while the click draws or selects under it
        self.commit_typing();
        if self.tool.is_some() {
            if let Some(e) = self.entry.take()
                && e.value.text().trim().is_empty()
            {
                let _ = e;
            }
            self.tool_event(ToolEvent::Click(p));
            // what the next click takes, the tool having moved on
            self.hover = self.tool_takes_at(p);
            return;
        }
        let mut hit = self.hit(p);
        // Pierce picks an edge of the model that crosses the plane, which
        // otherwise only ⌘ reaches, to project
        if matches!(
            self.mode,
            EditMode::Relation {
                relation: Relation::Pierce,
                ..
            }
        ) && !hit.is_some_and(|h| matches!(h, SketchItem::Point { geo, .. } if geo.0 >= 0))
            && let Some(k) = self.crossing_at(p)
        {
            hit = Some(SketchItem::Edge {
                geo: cad_sketch::model::underlay_id(k),
            });
        }
        match self.mode.clone() {
            // what the keys' gesture takes: ⌘ the sketch,
            // Alt the chain, both those alike; Shift adds
            EditMode::Select => match hit {
                Some(item) => self.gesture_click(item, cad_tools::gesture::press(mods.keys()), 1),
                None if !mods.shift => self.selection.clear(),
                None => {}
            },
            EditMode::Dimension { picked } => self.dimension_click(picked, hit, p),
            EditMode::Relation { relation, picked } => self.relation_click(relation, picked, hit),
            EditMode::Project => {
                self.project_at(p);
            }
            // the app takes these clicks: they pick the model
            EditMode::Intersect { .. } => {}
        }
    }

    /// The underlay's item for a plane, an axis or a point of the part,
    /// named `object`, `geometry` what the sketch sees of it
    /// (`cad_sketch::datum::seen`): added after the
    /// model's, so no index there moves, and found there again. Taken only
    /// from its row ([`Self::take_row`]): the view draws nothing of it in
    /// the sketch. `None` in a 3D sketch.
    pub fn datum_item(&mut self, object: ObjectName, geometry: Geometry) -> Option<SketchItem> {
        use cad_protocol::methods::feature::ElementRef;
        if self.space.is_some() {
            return None;
        }
        let source = ElementRef {
            object,
            element: ElementName(String::new()),
        };
        let mut all = self.model.underlay().to_vec();
        let k = match all.iter().position(|u| u.source == source) {
            Some(k) => {
                all[k].geometry = geometry.clone();
                k
            }
            None => {
                all.push(cad_sketch::UnderlayItem {
                    source,
                    geometry: geometry.clone(),
                    in_plane: false,
                    crosses: false,
                    space: None,
                });
                all.len() - 1
            }
        };
        self.model.set_underlay(all);
        let geo = cad_sketch::model::underlay_id(k);
        let item = match geometry {
            Geometry::Point { .. } => SketchItem::Point {
                geo,
                pos: PointPos::Start,
            },
            _ => SketchItem::Edge { geo },
        };
        Some(item)
    }

    /// A row of the Features tree or the Outliner clicked while the sketch
    /// is open: `item` taken as a click on it in the view
    /// takes it, `at` a point of it, so a plane, an axis or a point of the
    /// part is selected, dimensioned, related and projected as an edge of
    /// the model is. A tool takes it only where its click takes this item
    /// (`SketchTool::takes_at`, a curve to trim or mirror about); a tool
    /// placing points places none. `false` when nothing took it.
    pub fn take_row(&mut self, item: SketchItem, at: Point2, extend: bool) -> bool {
        self.commit_typing();
        let underlay = item
            .geo()
            .and_then(cad_sketch::model::underlay_index)
            .is_some();
        self.set_reach(if underlay {
            Reach::Item(item)
        } else {
            Reach::Plane
        });
        // the sketch's link to it where it has one, as a click in the view
        // takes the model's (`items::as_linked`)
        let linked = items::as_linked(&self.model, item);
        if self.tool.is_some() {
            if !self
                .tool_takes_at(at)
                .is_some_and(|t| t == item || t == linked)
            {
                return false;
            }
            self.tool_event(ToolEvent::Click(at));
            self.hover = None;
            return true;
        }
        let row = item;
        let item = linked;
        match self.mode.clone() {
            EditMode::Select => self.select(vec![item], extend),
            EditMode::Dimension { picked } => {
                if !self.dimension_takes(&picked, item, at) {
                    self.say(
                        if picked.len() >= 2 {
                            words::CLICK_WHERE_THE_DIMENSION_GOES
                        } else {
                            words::AUTOMODE_DIMENSION_CANNOT_MEASURE_THAT
                        },
                        false,
                    );
                    return false;
                }
                self.dimension_click(picked, Some(item), at);
            }
            EditMode::Relation { relation, picked } => {
                self.relation_click(relation, picked, Some(item))
            }
            // what the row names, linked already or not
            EditMode::Project => {
                let Some(u) = row
                    .geo()
                    .and_then(cad_sketch::model::underlay_index)
                    .and_then(|k| self.model.underlay().get(k))
                else {
                    return false;
                };
                let source = u.source.clone();
                self.project_element(source.object, source.element);
            }
            // Intersection Curve takes faces and bodies
            EditMode::Intersect { .. } => return false,
        }
        true
    }

    /// Right-click with a tool: end the chain, keep the tool. A
    /// right-click is OK, as Enter is: what is typed applies, a relation
    /// takes its picks, Intersection Curve crosses every body, a tool's
    /// chain ends. `false` when nothing was left to finish: what is
    /// armed is put down next ([`Self::put_down`]), and with nothing
    /// armed the view opens the sketch's menu.
    pub fn right_click(&mut self) -> bool {
        if (self.typing()
            || matches!(
                self.mode,
                EditMode::Relation { .. } | EditMode::Intersect { .. }
            ))
            && self.enter()
        {
            return true;
        }
        if self.tool.as_ref().is_some_and(|t| t.busy()) {
            self.finish();
            return true;
        }
        false
    }

    /// OK with no gesture left to finish (a right-click or Enter after
    /// [`Self::right_click`] or [`Self::enter`] found none): what is armed
    /// is put down, a layer at a time, so a second right-click after a
    /// polyline (a reflex) drops the tool and never leaves the
    /// sketch. A tool goes; Automode Dimension's or a
    /// relation's picks go, then it; Project Geometry and Intersection
    /// Curve stop. `false` with nothing armed: the sketch stays open.
    pub fn put_down(&mut self) -> bool {
        if self.tool.is_some() {
            self.end_tool();
            return true;
        }
        match &mut self.mode {
            EditMode::Select => false,
            EditMode::Dimension { picked } | EditMode::Relation { picked, .. }
                if !picked.is_empty() =>
            {
                picked.clear();
                self.selection.clear();
                true
            }
            _ => {
                self.mode = EditMode::Select;
                self.project_hover = None;
                true
            }
        }
    }

    /// Everything armed makes way for what was chosen next:
    /// Exit Sketch, or a start in Freeform's Curves. What can be kept is
    /// kept as OK keeps it, a dimension's value typed, a relation with
    /// what it needs picked, the tool's gesture; then nothing is armed.
    /// What cannot be kept goes as Esc would take it. `true` if anything
    /// was armed.
    pub fn leave_all(&mut self) -> bool {
        let was = self.armed() || self.dim_edit.is_some() || self.dim_ahead.is_some();
        if self.dim_edit.is_some() || self.dim_ahead.is_some() {
            self.enter();
        }
        self.dim_edit = None;
        if let EditMode::Relation { .. } = self.mode {
            self.finish_relation();
        }
        self.leave_tool();
        if !matches!(self.mode, EditMode::Select) {
            self.mode = EditMode::Select;
            self.project_hover = None;
        }
        was
    }

    /// Something is armed that OK puts down before it closes the sketch
    /// ([`Self::put_down`]): a tool, Automode Dimension, a relation, Project
    /// Geometry or Intersection Curve.
    pub fn armed(&self) -> bool {
        self.tool.is_some() || !matches!(self.mode, EditMode::Select)
    }

    pub fn finish(&mut self) {
        if self.tool.is_some() {
            self.entry = None;
            self.tool_event(ToolEvent::Finish);
        }
    }

    pub fn select(&mut self, items: Vec<SketchItem>, extend: bool) {
        // an entity's curves are the entity
        let items = self.wholes(items);
        // a curve joined to others is all of them
        if !extend {
            let mut all: Vec<SketchItem> = vec![];
            for item in items {
                for i in self.with_joins(item) {
                    if !all.contains(&i) {
                        all.push(i);
                    }
                }
            }
            self.selection = all;
            return;
        }
        // shift: a join goes out where the one clicked was in, else in
        for item in items {
            let joined = self.with_joins(item);
            if self.selection.contains(&item) {
                self.selection.retain(|s| !joined.contains(s));
            } else {
                for i in joined {
                    if !self.selection.contains(&i) {
                        self.selection.push(i);
                    }
                }
            }
        }
    }

    /// A 3D sketch's curves joined with `geo` (Freeform's Join), those shown: it alone where it is joined to
    /// nothing.
    pub fn joined_with(&self, geo: GeoId) -> Vec<GeoId> {
        let joined = self
            .space
            .as_ref()
            .and_then(|sp| sp.truth.space.as_deref())
            .map(|s| s.joined_with(geo))
            .unwrap_or_default();
        if joined.is_empty() {
            return vec![geo];
        }
        joined
            .into_iter()
            .filter(|g| *g == geo || !self.model.is_hidden(*g))
            .collect()
    }

    /// How many things are selected, curves joined together one.
    pub fn selected_count(&self) -> usize {
        let mut seen: Vec<SketchItem> = vec![];
        for item in &self.selection {
            let one = match *item {
                SketchItem::Edge { geo } if geo.0 >= 0 => SketchItem::Edge {
                    geo: self
                        .joined_with(geo)
                        .into_iter()
                        .min_by_key(|g| g.0)
                        .unwrap_or(geo),
                },
                other => other,
            };
            if !seen.contains(&one) {
                seen.push(one);
            }
        }
        seen.len()
    }

    /// An item with what is joined to it: a curve joined to others is all of
    /// them; anything else, a point among them, itself.
    pub fn with_joins(&self, item: SketchItem) -> Vec<SketchItem> {
        match item {
            SketchItem::Edge { geo } if geo.0 >= 0 => self
                .joined_with(geo)
                .into_iter()
                .map(|geo| SketchItem::Edge { geo })
                .collect(),
            item => vec![item],
        }
    }

    /// Select Chain: every curve joined end to end with
    /// `geo`, through forks, on a plane or in space; with `extend` added to
    /// what is selected.
    pub fn select_chain(&mut self, geo: GeoId, extend: bool) {
        use cad_tools::gesture::Takes;
        let chain = self.gesture_set(Takes::CurvesJoined, SketchItem::Edge { geo });
        if chain.is_empty() {
            return;
        }
        if !extend {
            self.selection.clear();
        }
        for item in chain {
            if !self.selection.contains(&item) {
                self.selection.push(item);
            }
        }
    }

    /// What `item` is to the selection grammar: a curve of the sketch's own or
    /// of another's, a point of one, or something else (the model's, a
    /// relation), which every gesture takes alone.
    pub fn gesture_thing(&self, item: SketchItem) -> cad_tools::gesture::Thing {
        use cad_tools::gesture::Thing;
        match item {
            SketchItem::Edge { geo } if geo.0 >= 0 => match self.model.geometry(geo) {
                Some(g) if matches!(g.geometry, Geometry::Point { .. }) => Thing::Point,
                Some(_) => Thing::Curve,
                None => Thing::Other,
            },
            SketchItem::Point { geo, .. } if geo.0 >= 0 => Thing::Point,
            _ => match self.other_item(item) {
                Some((.., true)) => Thing::Curve,
                Some(_) => Thing::Point,
                None => Thing::Other,
            },
        }
    }

    /// What a level of a gesture takes of `item`: a curve's
    /// run to the fork, every curve joined to it, those alike, on a plane or
    /// in space, of its own kind of line; the whole sketch. An entity's
    /// curves are the entity, a joined curve all of them, as a click takes
    /// them.
    pub fn gesture_set(
        &self,
        takes: cad_tools::gesture::Takes,
        item: SketchItem,
    ) -> Vec<SketchItem> {
        use cad_tools::gesture::{Takes, Thing};
        if item.geo().is_some_and(|g| g.0 < 0) {
            return self.other_set(takes, item);
        }
        let set: Vec<SketchItem> = match (takes, item) {
            (Takes::Itself, _) => vec![item],
            // the whole sketch: its curves, or where the selection filter
            // takes points and no curves, its points
            (Takes::Sketch, _) if !self.filter.edges && self.filter.points => {
                cad_sketch::items::pickable_points(&self.model)
                    .into_iter()
                    // its own, not the origin
                    .filter(|(geo, ..)| geo.0 >= 0)
                    .map(|(geo, pos, _)| SketchItem::Point { geo, pos })
                    .collect()
            }
            (Takes::Sketch, _) => self
                .model
                .state
                .geometry
                .iter()
                .filter(|g| !self.model.is_absorbed(g.id) && !self.model.is_hidden(g.id))
                .map(|g| SketchItem::Edge { geo: g.id })
                .collect(),
            (
                Takes::CurvesToFork | Takes::CurvesJoined | Takes::AlikeCurves,
                SketchItem::Edge { geo },
            ) if geo.0 >= 0 => {
                let ids = match self.space.as_ref() {
                    // where its curves are, not as the view sees them
                    Some(sp) => {
                        let hidden = |g| self.model.is_hidden(g);
                        curves_in_space(&self.model, &sp.truth, takes, geo, hidden)
                    }
                    None => curves_taken(&self.model, takes, geo, |g| self.model.is_hidden(g)),
                };
                ids.into_iter()
                    .filter(|g| !self.model.is_hidden(*g))
                    .map(|geo| SketchItem::Edge { geo })
                    .collect()
            }
            _ => vec![],
        };
        // a gesture never takes a kind the selection filter leaves out (the
        // Curves' in Freeform; every kind in a sketch open)
        let kept = |i: &SketchItem| match self.gesture_thing(*i) {
            Thing::Curve => self.filter.edges,
            Thing::Point => self.filter.points,
            _ => true,
        };
        let mut seen = std::collections::HashSet::new();
        let mut out = vec![];
        for whole in self.wholes(set) {
            for i in self.with_joins(whole) {
                if kept(&i) && seen.insert(i) {
                    out.push(i);
                }
            }
        }
        out
    }

    /// A click's gesture on `item`, click `clicks` of a quick run: what it
    /// takes, put into the selection as Shift says, the same gesture again
    /// widening it (`cad_tools::gesture::click`, the one table).
    pub fn gesture_click(
        &mut self,
        item: SketchItem,
        press: cad_tools::gesture::Press,
        clicks: usize,
    ) {
        use cad_tools::gesture::{self, Place};
        let thing = self.gesture_thing(item);
        let mut memory = std::mem::take(&mut self.gestures);
        let before = std::mem::take(&mut self.selection);
        let after = gesture::click(
            &mut memory,
            press,
            Place::Sketch,
            thing,
            &item,
            clicks,
            &before,
            |t| self.gesture_set(t, item),
        );
        self.selection = after;
        self.gestures = memory;
        // the keys still held: the hover lights what the same click takes now
        self.refresh_hover_set();
    }

    pub fn select_all(&mut self) {
        let all = self
            .model
            .state
            .geometry
            .iter()
            .filter(|g| !self.model.is_absorbed(g.id))
            .map(|g| SketchItem::Edge { geo: g.id })
            .collect();
        self.selection = self.wholes(all);
    }

    /// The selection changed to points or curves (Change Selection to
    /// Points or Edges, as the model's): each of the
    /// sketch's own curves becomes its points (its ends and centre, as a
    /// click takes them), each of its points the curves that end or centre
    /// there; what is of that kind already stays, and so do relations and
    /// dimensions, which are of no kind; the model's and other sketches'
    /// stay where they are of that kind and go otherwise. `false` for a kind
    /// a sketch has no change to (faces, bodies).
    pub fn selection_to(&mut self, kind: cad_tools::FilterKind) -> bool {
        use cad_sketch::geometry::{distance, point_of};
        use cad_tools::FilterKind;
        if !matches!(kind, FilterKind::Points | FilterKind::Edges) {
            return false;
        }
        let points = items::pickable_points(&self.model);
        let own = |g: GeoId| g.0 >= 0 && self.model.geometry(g).is_some();
        // where a point is: its own place, or the curve it is an end of
        let at = |geo: GeoId, pos: PointPos| -> Option<Point2> {
            points
                .iter()
                .find(|(g, p, _)| (*g, *p) == (geo, pos))
                .map(|(.., q)| *q)
                .or_else(|| point_of(&self.model.geometry(geo)?.geometry, pos))
        };
        let mut out: Vec<SketchItem> = vec![];
        for item in self.selection.clone() {
            let more: Vec<SketchItem> = match (kind, item) {
                (FilterKind::Points, SketchItem::Edge { geo }) if own(geo) => points
                    .iter()
                    .filter(|(g, ..)| *g == geo)
                    .map(|(g, p, _)| SketchItem::Point { geo: *g, pos: *p })
                    .collect(),
                (FilterKind::Edges, SketchItem::Point { geo, pos }) if own(geo) => {
                    let Some(here) = at(geo, pos) else { continue };
                    self.model
                        .state
                        .geometry
                        .iter()
                        .filter(|g| {
                            !matches!(g.geometry, Geometry::Point { .. })
                                && !self.model.is_hidden(g.id)
                                && !self.model.is_internal(g.id)
                        })
                        .filter(|g| {
                            [PointPos::Start, PointPos::End, PointPos::Mid]
                                .into_iter()
                                .filter_map(|p| point_of(&g.geometry, p))
                                .any(|q| distance(q, here) < 1e-6)
                        })
                        .map(|g| SketchItem::Edge { geo: g.id })
                        .collect()
                }
                (FilterKind::Points, SketchItem::Point { .. })
                | (FilterKind::Edges, SketchItem::Edge { .. })
                | (_, SketchItem::Constraint { .. }) => vec![item],
                _ => vec![],
            };
            for i in more {
                if !out.contains(&i) {
                    out.push(i);
                }
            }
        }
        self.selection = out;
        self.gestures.forget();
        true
    }

    pub fn box_select(&mut self, poly: &[Point2], window: bool, extend: bool) {
        let found = self.box_items(poly, window);
        if !extend {
            self.selection.clear();
        }
        // a curve boxed takes what is joined to it
        let found: Vec<SketchItem> = found.into_iter().flat_map(|i| self.with_joins(i)).collect();
        for item in found {
            if !self.selection.contains(&item) {
                self.selection.push(item);
            }
        }
    }

    /// What a box takes (`box_select`), selecting nothing.
    pub fn box_items(&self, poly: &[Point2], window: bool) -> Vec<SketchItem> {
        // as the selection filter lets them through: a
        // curve taken whole covers its points, which come back where curves
        // are not taken; groups alone take what they are over, for the
        // app to stand for its group
        let f = self.filter.looking();
        let points = items::pickable_points(&self.model);
        let found = items::in_box(&self.model, poly, window)
            .into_iter()
            .flat_map(|i| match i {
                SketchItem::Edge { .. } if f.edges => vec![i],
                SketchItem::Edge { geo } if f.points => points
                    .iter()
                    .filter(|(g, _, p)| {
                        *g == geo && cad_sketch::geometry::point_in_polygon(*p, poly)
                    })
                    .map(|(geo, pos, _)| SketchItem::Point {
                        geo: *geo,
                        pos: *pos,
                    })
                    .collect(),
                SketchItem::Point { .. } if f.points => vec![i],
                // a relation or a dimension is of no kind: with the sketch's own
                // picked, not with the model's faces or bodies alone
                SketchItem::Constraint { .. } if f.points || f.edges => vec![i],
                _ => vec![],
            })
            .collect();
        // an entity boxed is the entity
        self.wholes(found)
    }

    // -------------------------------------------------------------- drag

    /// Where the selected entity's turn handle is: over the middle of
    /// its box's top, square to its baseline, a handle's size away on
    /// screen. None while a tool, a relation or Automode Dimension
    /// waits for picks.
    pub fn turn_handle(&self) -> Option<Point2> {
        if self.has_gizmo || self.tool.is_some() || !matches!(self.mode, EditMode::Select) {
            return None;
        }
        let e = self.selected_entity()?;
        let base = self.model.point(e.base, PointPos::Start)?;
        let top = e.to_sketch(base, e.at(BoxPlace::Top));
        let (sin, cos) = e.rotation.to_radians().sin_cos();
        let d = 26.0 * self.px;
        Some([top[0] - sin * d, top[1] + cos * d])
    }

    /// The entity the shared gizmo is on and where its base point is: the one selected, while no tool, relation or
    /// Automode Dimension waits for picks, as the gizmo would cover what is
    /// to be picked.
    pub fn gizmo_entity(&self) -> Option<(&SketchEntity, Point2)> {
        if !self.has_gizmo
            || self.read_only
            || self.tool.is_some()
            || !matches!(self.mode, EditMode::Select)
        {
            return None;
        }
        let e = self.selected_entity()?;
        Some((e, self.model.point(e.base, PointPos::Start)?))
    }

    /// The gizmo's ring or scale circle taken on that entity.
    pub fn begin_reshape(&mut self) -> bool {
        let Some((id, base, from, scale)) = self
            .gizmo_entity()
            .map(|(e, base)| (e.id, base, e.rotation, e.scale))
        else {
            return false;
        };
        self.turn = Some(Turn {
            id,
            base,
            grab: 0.0,
            from,
            now: from,
            scale_from: scale,
            scale,
            moved: false,
        });
        true
    }

    /// It turned by `turn` degrees and scaled by `factor` since it was
    /// taken, shown at once on the editor's copy; the engine hears when it is
    /// let go ([`Self::end_drag`]).
    pub fn reshape(&mut self, turn: f64, factor: f64) {
        let Some(t) = &mut self.turn else { return };
        t.now = (t.from + turn + 180.0).rem_euclid(360.0) - 180.0;
        t.scale = (t.scale_from * factor).max(1e-3);
        t.moved = true;
        let (id, now, scale) = (t.id, t.now, t.scale);
        self.show_turned(id, now, scale);
    }

    /// Its turn and its scale while the gizmo reshapes it.
    pub fn reshaped(&self) -> Option<(f64, f64)> {
        self.turn.as_ref().map(|t| (t.now, t.scale))
    }

    /// Whether the turn handle is being dragged.
    pub fn turning(&self) -> bool {
        self.turn.is_some()
    }

    /// The selected fillet round's radius handle: at the middle of the arc, with its centre, while the round
    /// alone is selected and its radius is a dimension no variable sets.
    /// None while a tool, a relation or Automode Dimension waits for picks.
    pub fn round_handle(&self) -> Option<(Point2, Point2)> {
        if self.tool.is_some() || !matches!(self.mode, EditMode::Select) || self.read_only {
            return None;
        }
        if let Some(r) = &self.round {
            return self.round_at(r.arc);
        }
        let [SketchItem::Edge { geo }] = self.selection.as_slice() else {
            return None;
        };
        cad_sketch::ops::round_radius(&self.model.state, *geo)?;
        cad_sketch::ops::round_corner(&self.model.state, *geo)?;
        self.round_at(*geo)
    }

    /// Where round `arc`'s handle sits, and its centre.
    fn round_at(&self, arc: GeoId) -> Option<(Point2, Point2)> {
        let Some(Geometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        }) = self.model.geometry(arc).map(|g| &g.geometry)
        else {
            return None;
        };
        let t = 0.5 * (start_angle + end_angle);
        Some((
            [center[0] + radius * t.cos(), center[1] + radius * t.sin()],
            *center,
        ))
    }

    /// Whether a round's radius handle is being dragged.
    pub fn rounding(&self) -> bool {
        self.round.is_some()
    }

    /// Starts dragging the selected round's radius handle.
    fn begin_round(&mut self) -> bool {
        let Some((mid, _)) = self.round_handle() else {
            return false;
        };
        let [SketchItem::Edge { geo: arc }] = self.selection.as_slice() else {
            return false;
        };
        let arc = *arc;
        let state = &*self.model.state;
        let (Some((radius, diameter)), Some(corner)) = (
            cad_sketch::ops::round_radius(state, arc),
            cad_sketch::ops::round_corner(state, arc),
        ) else {
            return false;
        };
        let Some(Geometry::Arc { radius: r, .. }) = self.model.geometry(arc).map(|g| &g.geometry)
        else {
            return false;
        };
        let to = cad_sketch::geometry::sub(corner, mid);
        let d = cad_sketch::geometry::length(to);
        if d < 1e-9 || *r < 1e-9 {
            return false;
        }
        self.round = Some(RoundDrag {
            arc,
            radius,
            diameter,
            corner,
            way: cad_sketch::geometry::scale(to, 1.0 / d),
            k: d / r,
            from: state.clone(),
            from_r: *r,
            shown: None,
            now: *r,
        });
        true
    }

    /// The round's radius where the pointer has its handle: in whole steps
    /// of what a few pixels come to, never past the corner.
    fn round_to(&mut self, p: Point2) {
        let Some(d) = &self.round else { return };
        let along = cad_sketch::geometry::dot(cad_sketch::geometry::sub(d.corner, p), d.way);
        let step = nice_step(4.0 * self.px);
        let r = (along / d.k / step).round() * step;
        if r <= 0.0 || (r - d.now).abs() < 1e-12 {
            return;
        }
        let mut state = d.from.clone();
        if !cad_sketch::ops::set_round(&mut state, d.arc, r) {
            return;
        }
        self.model.set_state(state.clone());
        if let Some(d) = &mut self.round {
            d.now = r;
            d.shown = Some(state);
        }
    }

    /// The entity's rotation shown as `rotation` and its scale as `scale`,
    /// the editor's own copy alone: the engine hears when the turn ends.
    fn show_turned(&mut self, id: u32, rotation: f64, scale: f64) {
        let Some(e) = self.model.state.entities.iter_mut().find(|e| e.id == id) else {
            return;
        };
        e.rotation = rotation;
        e.scale = scale;
        let e = e.clone();
        e.place(&mut self.model.state.geometry);
    }

    /// Starts dragging `item` grabbed at `p`. Nothing is sent until it moves.
    pub fn begin_drag(&mut self, item: SketchItem, p: Point2) -> bool {
        if self.read_only {
            return false;
        }
        // a fillet round's radius handle
        if let Some((h, _)) = self.round_handle()
            && cad_sketch::geometry::distance(p, h) <= self.tolerance()
            && self.begin_round()
        {
            return true;
        }
        // the turn handle: the entity turns about its base point
        if let Some(h) = self.turn_handle()
            && cad_sketch::geometry::distance(p, h) <= self.tolerance()
            && let Some(e) = self.selected_entity()
            && let Some(base) = self.model.point(e.base, PointPos::Start)
        {
            self.turn = Some(Turn {
                id: e.id,
                base,
                grab: (p[1] - base[1]).atan2(p[0] - base[0]).to_degrees(),
                from: e.rotation,
                now: e.rotation,
                scale_from: e.scale,
                scale: e.scale,
                moved: false,
            });
            return true;
        }
        // A dimension's value moves on screen; the sketch hears at the end.
        if let SketchItem::Constraint { id } = item {
            if self.dim_elsewhere(id) {
                return false;
            }
            let Some(at) = self
                .constraint(id)
                .and_then(DimSpec::from_constraint)
                .and_then(|spec| self.dim_placement(id, &spec))
            else {
                return false;
            };
            self.dim_drag = Some(DimDrag {
                id,
                grab: cad_sketch::geometry::sub(at, p),
                at,
                moved: false,
            });
            return true;
        }
        // Projected geometry follows the model, not the pointer.
        if let SketchItem::Point { geo, .. } | SketchItem::Edge { geo } = item
            && geo.is_external()
        {
            return false;
        }
        let along = self.dragged_along(item);
        // a template moves whole, by its base point, whichever of its curves
        // is dragged; a point of it is where the pointer takes it
        let item = match item {
            SketchItem::Edge { geo } => {
                self.model
                    .entity_of(geo)
                    .map_or(item, |e| SketchItem::Point {
                        geo: e.base,
                        pos: PointPos::Start,
                    })
            }
            _ => item,
        };
        let start = match item {
            SketchItem::Point { geo, pos } if !geo.is_axis() => self.model.point(geo, pos),
            SketchItem::Edge { geo } => match self.model.geometry(geo).map(|g| &g.geometry) {
                Some(Geometry::Line { start, end }) => {
                    Some(cad_sketch::geometry::midpoint(*start, *end))
                }
                Some(
                    Geometry::Circle { center, .. }
                    | Geometry::Arc { center, .. }
                    | Geometry::Ellipse { center, .. }
                    | Geometry::EllipticalArc { center, .. },
                ) => Some(*center),
                // whole, by the middle of its control points, as the solver
                // moves it: a press on a spline's or an ellipse's curve
                // dragged nothing
                Some(Geometry::BSpline { poles, .. }) if !poles.is_empty() => {
                    let n = poles.len() as f64;
                    Some([
                        poles.iter().map(|p| p[0]).sum::<f64>() / n,
                        poles.iter().map(|p| p[1]).sum::<f64>() / n,
                    ])
                }
                _ => None,
            },
            _ => None,
        };
        let Some(start) = start else { return false };
        // a circle whose centre is held grows and shrinks by its rim: moved
        // whole it stayed put under the pointer
        let rim = along.is_empty() && self.only_radius_free(item);
        let start = if rim { p } else { start };
        self.drag = Some(Drag {
            item,
            grab: p,
            start,
            began: false,
            sending: false,
            pending: None,
            last: start,
            along,
            rim,
            from: vec![],
        });
        true
    }

    /// Whether `item` is a circle's edge, of its circle the radius alone free.
    /// A 3D sketch's circle is dragged by the points it keeps.
    fn only_radius_free(&self, item: SketchItem) -> bool {
        let SketchItem::Edge { geo } = item else {
            return false;
        };
        let free = |pos| self.model.state.solve.free.contains(&GeoRef { geo, pos });
        self.space.is_none()
            && !self.model.is_internal(geo)
            && matches!(
                self.model.geometry(geo).map(|g| &g.geometry),
                Some(Geometry::Circle { .. })
            )
            && free(PointPos::None)
            && !free(PointPos::Mid)
    }

    /// What moves with `item` when it is dragged: the rest of the
    /// selection if it is among it (a selection drags together), points by their place, curves whole. Nothing of the
    /// model's, nothing on an axis.
    fn dragged_along(&self, item: SketchItem) -> Vec<GeoRef> {
        let picked = |i: &SketchItem| match (i, item) {
            (a, b) if *a == b => true,
            // a curve's point dragged while the curve is selected
            (SketchItem::Edge { geo }, SketchItem::Point { geo: g, .. }) => *geo == g,
            _ => false,
        };
        if !self.selection.iter().any(picked) {
            // a curve joined to others goes whole, one curve
            return match item {
                SketchItem::Edge { geo } if geo.0 >= 0 => self
                    .joined_with(geo)
                    .into_iter()
                    .filter(|g| *g != geo)
                    .map(|geo| GeoRef {
                        geo,
                        pos: PointPos::None,
                    })
                    .collect(),
                _ => vec![],
            };
        }
        let own = match item {
            SketchItem::Point { geo, .. } | SketchItem::Edge { geo } => Some(geo),
            SketchItem::Constraint { .. } => None,
        };
        // a part of an entity takes it whole, by its base point, once
        let base = |g: GeoId| self.model.entity_of(g).map(|e| e.base);
        let own = own.map(|g| base(g).unwrap_or(g));
        let mut along: Vec<GeoRef> = Vec::new();
        for i in &self.selection {
            let r = match *i {
                SketchItem::Edge { geo } => GeoRef {
                    geo,
                    pos: PointPos::None,
                },
                SketchItem::Point { geo, pos } => GeoRef { geo, pos },
                SketchItem::Constraint { .. } => continue,
            };
            let r = base(r.geo).map_or(r, |geo| GeoRef {
                geo,
                pos: PointPos::Start,
            });
            if r.geo.is_external() || r.geo.is_axis() || Some(r.geo) == own {
                continue;
            }
            // a point of a curve that goes whole goes with it
            let whole = |g| along.iter().any(|a| a.geo == g && a.pos == PointPos::None);
            if r.pos != PointPos::None && whole(r.geo) {
                continue;
            }
            if r.pos == PointPos::None {
                along.retain(|a| a.geo != r.geo);
            }
            if !along.contains(&r) {
                along.push(r);
            }
        }
        along
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
            || self.dim_drag.is_some()
            || self.turn.is_some()
            || self.round.is_some()
    }

    /// The point dragged and where the pointer has it now, a step ahead of
    /// the model: what the view draws it at, so it never lags a build
    /// (a held curve's point in Freeform).
    pub fn dragged_to(&self) -> Option<(SketchItem, Point2)> {
        self.drag
            .as_ref()
            .filter(|d| d.began)
            .map(|d| (d.item, d.pending.unwrap_or(d.last)))
    }

    /// A drag dropped with nothing more sent (Esc mid-drag of the Curves in
    /// Freeform, whose transaction the host aborts): whether one was held.
    pub fn abandon_drag(&mut self) -> bool {
        self.snap = None;
        if let Some(r) = self.round.take() {
            self.model.set_state(r.from);
            return true;
        }
        if let Some(t) = self.turn.take() {
            self.show_turned(t.id, t.from, t.scale_from);
            return true;
        }
        self.dim_drag.take().is_some() | self.drag.take().is_some()
    }

    /// The dimension whose value is being dragged and the label it would
    /// keep if dropped now: a drawing draws it moving in its own style,
    /// where a part's overlay draws `dim_placement`.
    pub fn dim_dragged(&self) -> Option<(ConstraintId, cad_protocol::sketch::DimLabel)> {
        let d = self.dim_drag.filter(|d| d.moved)?;
        let spec = self.constraint(d.id).and_then(DimSpec::from_constraint)?;
        dimension::label_at(&self.model, &spec, d.at).map(|l| (d.id, l))
    }

    fn drag_to(&mut self, p: Point2) {
        if self.round.is_some() {
            self.round_to(p);
            return;
        }
        // the turn handle: whole degrees, shown at once on the editor's copy
        if let Some(t) = &mut self.turn {
            let a = (p[1] - t.base[1]).atan2(p[0] - t.base[0]).to_degrees();
            let now = ((t.from + a - t.grab + 180.0).rem_euclid(360.0) - 180.0).round();
            t.now = now;
            t.moved = true;
            let (id, scale) = (t.id, t.scale);
            self.show_turned(id, now, scale);
            return;
        }
        if let Some(d) = &mut self.dim_drag {
            d.at = cad_sketch::geometry::add(p, d.grab);
            d.moved = true;
            return;
        }
        let Some(d) = &self.drag else { return };
        let mut to = cad_sketch::geometry::add(d.start, cad_sketch::geometry::sub(p, d.grab));
        // a dragged point snaps as a placed one would: ends, middles,
        // centres, quadrants, curves
        if let SketchItem::Point { geo, pos } = d.item {
            self.snap = self.drag_snap(geo, pos, to);
            if let Some(s) = self.snap {
                to = s.point;
            }
        }
        let Some(d) = &mut self.drag else { return };
        d.last = to;
        if !d.began {
            d.began = true;
            d.from = self.model.state.geometry.clone();
            self.history
                .record(words::DRAG.text(), self.model.state.clone());
            self.send_drag(to, DragPhase::Begin);
        } else if d.sending {
            d.pending = Some(to);
        } else {
            self.send_drag(to, DragPhase::Update);
        }
    }

    /// Where a dragged point snaps near `to`, if anywhere: what moves with
    /// it is left out (`autoconstrain::moving_with`: its own geometry,
    /// what is tied to it, a CV curve's handles; the model here is a step
    /// behind the drag, so they sit a pixel from the pointer), and whatever
    /// else has moved since the drag began: snapped to, a neighbour that
    /// follows went on as the point came to it, and the point after it, back
    /// and forth under a still pointer. Cmd holds snapping
    /// off.
    fn drag_snap(&self, geo: GeoId, pos: PointPos, to: Point2) -> Option<Snap> {
        if self.mods.cmd || geo.is_axis() {
            return None;
        }
        let me = cad_sketch::autoconstrain::at(geo, pos);
        let mut exclude = cad_sketch::autoconstrain::with_entities(
            &self.model.state,
            cad_sketch::autoconstrain::moving_with(&self.model.state, me),
        );
        // less than shows is the solver settling, not a move
        let shows = 0.25 * self.px;
        if let Some(d) = &self.drag {
            exclude.extend(
                d.from
                    .iter()
                    .zip(&self.model.state.geometry)
                    .filter(|(was, now)| {
                        was.id == now.id
                            && cad_sketch::geometry::moved(&was.geometry, &now.geometry) > shows
                    })
                    .map(|(_, now)| now.id),
            );
        }
        let settings = SnapSettings {
            tolerance: self.tolerance(),
            points_reach: Some(self.pick_reach().point),
            grid: None,
            points: self.snaps.points,
            curves: self.snaps.curves,
            alignment: false,
        };
        let snap = cad_sketch::snap::Snapper::new(&self.model, settings).snap(to, &[], &exclude);
        snap.is_relational().then_some(snap)
    }

    fn send_drag(&mut self, to: Point2, phase: DragPhase) {
        let Some(d) = &mut self.drag else {
            return;
        };
        let (geo, pos) = match d.item {
            SketchItem::Point { geo, pos } => (geo, pos),
            SketchItem::Edge { geo } if d.rim => (geo, PointPos::Start),
            SketchItem::Edge { geo } => (geo, PointPos::None),
            SketchItem::Constraint { .. } => return,
        };
        d.sending = true;
        let along = d.along.clone();
        let to3 = self.space_to3(geo, pos, to);
        self.sent();
        self.outbox.push(Request::Move {
            geo,
            pos,
            to,
            to3,
            phase,
            along,
        });
    }

    pub fn end_drag(&mut self) {
        // a round's radius kept: one step, recorded as it was before, shown
        // at its new radius until the reply
        if let Some(r) = self.round.take() {
            if let Some(shown) = r.shown.filter(|_| (r.now - r.from_r).abs() > 1e-9) {
                self.model.set_state(r.from);
                let op = SketchOp::SetDatum {
                    constraint: r.radius,
                    value: if r.diameter { 2.0 * r.now } else { r.now },
                };
                self.apply(words::FILLET_RADIUS, vec![op], AfterApply::Step);
                self.model.set_state(shown);
            }
            return;
        }
        // a turn kept: one step, recorded as it was before the turn, shown
        // turned until the reply
        if let Some(t) = self.turn.take() {
            let turned = (t.now - t.from).abs() > 1e-9;
            let scaled = (t.scale / t.scale_from - 1.0).abs() > 1e-9;
            if t.moved && (turned || scaled) {
                self.show_turned(t.id, t.from, t.scale_from);
                let was = self.model.state.entities.iter().find(|e| e.id == t.id);
                let name = was.map(|e| e.name()).unwrap_or_default();
                // a text's height is its capitals' as shown: scaled with it
                let source = was.filter(|_| scaled).and_then(|e| {
                    cad_sketch::clipboard::text_scaled(&e.source, t.scale / t.scale_from)
                });
                let op = SketchOp::SetEntity {
                    id: t.id,
                    source,
                    local: None,
                    bounds: None,
                    rotation: turned.then_some(t.now),
                    scale: scaled.then_some(t.scale),
                    free_scale: None,
                    copy: None,
                    construction: vec![],
                    was: None,
                };
                let step = if scaled {
                    words::scale_name(&name)
                } else {
                    words::turn_name(&name)
                };
                self.apply(step, vec![op], AfterApply::Step);
                self.show_turned(t.id, t.now, t.scale);
            }
            return;
        }
        if let Some(d) = self.dim_drag.take() {
            let label = self
                .constraint(d.id)
                .and_then(DimSpec::from_constraint)
                .and_then(|spec| dimension::label_at(&self.model, &spec, d.at));
            if let (true, Some(label)) = (d.moved, label) {
                let op = SketchOp::SetLabel {
                    constraint: d.id,
                    label,
                };
                self.apply(words::MOVE_DIMENSION, vec![op], AfterApply::Step);
                // Where it was dropped until the reply has it.
                if let Some(c) = self
                    .model
                    .state
                    .constraints
                    .iter_mut()
                    .find(|c| c.id == d.id)
                {
                    c.label = Some(label);
                }
            }
            return;
        }
        let Some(d) = self.drag.take() else { return };
        let snap = self.snap.take();
        if !d.began {
            return;
        }
        let (geo, pos) = match d.item {
            SketchItem::Point { geo, pos } => (geo, pos),
            SketchItem::Edge { geo } => (geo, PointPos::None),
            SketchItem::Constraint { .. } => return,
        };
        self.sent();
        let to = d.pending.unwrap_or(d.last);
        let to3 = self.space_to3(geo, pos, to);
        self.outbox.push(Request::Move {
            geo,
            pos,
            to,
            to3,
            phase: DragPhase::End,
            along: d.along.clone(),
        });
        // dropped on a snap: the relation it stands for, in the drag's
        // own undo step
        if let (SketchItem::Point { .. }, Some(snap)) = (d.item, snap) {
            let me = cad_sketch::autoconstrain::at(geo, pos);
            let ops = cad_sketch::autoconstrain::for_point(&self.model, me, &snap);
            // a projected end freed by the drag: what the snap says of the
            // edge it slides along stands in for its hold
            let ops = cad_sketch::held::on_drop(&self.model, me, ops);
            if !ops.is_empty() {
                self.apply(words::DRAG, ops, AfterApply::Amend);
            }
        }
    }

    // --------------------------------------------------------- relations

    pub fn relation(&mut self, relation: Relation) {
        if self.read_only {
            return;
        }
        self.leave_tool();
        self.dim_edit = None;
        // what does not fit the selection is refused, saying why (the dock
        // shows it dimmed)
        if let Some(why) = self.why_not(relation) {
            self.say(why, true);
            return;
        }
        if self.relate_to_face(relation) {
            return;
        }
        match relations::fresh_ops(&self.model, relation, &self.selection) {
            Ok(ops) => {
                self.apply(self.relation_msg(relation), ops, AfterApply::Relation);
                self.mode = EditMode::Select;
            }
            Err(_) => {
                let picked: Vec<SketchItem> =
                    if relations::accepts(&self.model, relation, &self.selection) {
                        self.selection.clone()
                    } else {
                        vec![]
                    };
                self.selection = picked.clone();
                self.mode = EditMode::Relation { relation, picked };
            }
        }
    }

    /// Why `relation` does not fit what is selected, in words naming it
    /// ("Line1 is already horizontal"); `None` when it fits, now or with
    /// more picked.
    pub fn why_not(&self, relation: Relation) -> Option<cad_words::Text> {
        if let Some(why) = self.space_why_not(relation) {
            return Some(why);
        }
        if self.selected_face().is_some() {
            return None;
        }
        let i = Relation::ALL.iter().position(|r| *r == relation)?;
        self.fits(|f| f.why_not[i].clone())
    }

    /// What the selection offers, as the bar over the view and the
    /// right-click menu both show it (one list for both).
    /// Only the model's and other sketches' items selected: Project, as
    /// they are theirs. Else the relations that would add something, then
    /// Automode Dimension, what a dimension can be made, Break Pattern Link,
    /// Construction, and Delete last.
    pub fn selection_actions(&self) -> SelectionActions {
        let act = |icon: &'static str, command: &'static str, title: &str| SelectionAction {
            icon,
            command,
            title: title.to_owned(),
        };
        // Only the model's (clicked) and other sketches'
        // curves and points: they are theirs, to project (or relate to and
        // dimension, with this sketch's own picked too).
        if self.selection_theirs() {
            let others = self
                .selection
                .iter()
                .filter(|i| i.geo().is_some_and(|g| self.is_other_sketch(g)))
                .count();
            let whose = if others == self.selection.len() {
                words::OF_ANOTHER_SKETCH.text()
            } else if others == 0 {
                words::OF_THE_MODEL.text()
            } else {
                words::OF_THE_MODEL_AND_OTHER_SKETCHES.text()
            };
            return SelectionActions {
                relations: vec![],
                rest: vec![act(
                    "project",
                    "sketch.project",
                    words::PROJECT_INTO_THIS_SKETCH.text(),
                )],
                count: format!("{} {whose}", self.selection.len()),
            };
        }
        let relations = self
            .applicable()
            .into_iter()
            .map(|r| act(self.relation_icon(r), r.command(), self.relation_title(r)))
            .collect();
        let only_constraints = self
            .selection
            .iter()
            .all(|i| matches!(i, SketchItem::Constraint { .. }));
        let dims: Vec<_> = self
            .selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Constraint { id } => {
                    self.constraint(*id).filter(|c| c.kind.is_dimensional())
                }
                _ => None,
            })
            .collect();
        let can_dimension = self.selection.len() <= 2
            && !only_constraints
            && dimension::plan(
                &self.model,
                &self.selection,
                self.cursor.unwrap_or([0.0, 0.0]),
            )
            .is_ok();
        let mut rest = vec![];
        // a bridge kept, opened in its tool again
        if self.bridge_selected().is_some() {
            rest.push(act(
                "sketch-bridge",
                "sketch.edit_bridge",
                words::EDIT_BRIDGE.text(),
            ));
        }
        if can_dimension {
            rest.push(act(
                "dimension",
                "constraint.dimension",
                words::AUTOMODE_DIMENSION.text(),
            ));
        }
        if !dims.is_empty() {
            let title = match dims.iter().all(|c| c.driving) {
                true => words::MAKE_DRIVEN_REFERENCE.text(),
                false => words::MAKE_DRIVING.text(),
            };
            rest.push(act("dimension", "constraint.toggle_driving", title));
        }
        // A radius as a diameter and back; a distance to an
        // arc or circle from its centre or its rim
        use cad_protocol::sketch::ConstraintKind as K;
        if let Some(first) = dims.first()
            && dims
                .iter()
                .all(|c| matches!(c.kind, K::Radius | K::Diameter) && c.second.is_none())
        {
            let (icon, title) = match first.kind == K::Radius {
                true => ("d-ddim", words::SHOW_AS_DIAMETER.text()),
                false => ("d-rdim", words::SHOW_AS_RADIUS.text()),
            };
            rest.push(act(icon, "constraint.diameter_radius", title));
        }
        if let Some(now) = dims
            .iter()
            .find_map(|c| dimension::arc_condition(&self.model, c))
        {
            let (icon, title) = match now {
                ArcCondition::Centre => ("rel-tangent", words::MEASURE_TO_THE_RIM_MIN.text()),
                ArcCondition::Min => ("d-centre", words::MEASURE_FROM_THE_CENTRE.text()),
            };
            rest.push(act(icon, "constraint.arc_condition", title));
        }
        // a pattern's copies, original or step
        if self.pattern_selected() {
            rest.push(act(
                "sketch-linear-pattern",
                "sketch.break_pattern",
                words::BREAK_PATTERN_LINK.text(),
            ));
        }
        // a text or a template: its curves the sketch's own;
        // its points are always construction
        let entity = self
            .selection
            .iter()
            .any(|i| i.geo().is_some_and(|g| self.model.entity_of(g).is_some()));
        if entity {
            rest.push(act(
                "sketch-explode",
                "sketch.explode_entities",
                words::EXPLODE_ENTITIES.text(),
            ));
        } else if !only_constraints {
            rest.push(act(
                "construction",
                "sketch.construction",
                words::TOGGLE_CONSTRUCTION.text(),
            ));
            // the curves saved to be put into other sketches
            if self.space.is_none()
                && self
                    .selection
                    .iter()
                    .any(|i| matches!(i, SketchItem::Edge { geo } if geo.0 >= 0))
            {
                rest.push(act(
                    "sketch-entity",
                    "sketch.save_template",
                    words::SAVE_AS_SKETCH_ENTITY_TEMPLATE.text(),
                ));
            }
        }
        rest.push(act("trash", "edit.delete", words::DELETE.text()));
        SelectionActions {
            relations,
            rest,
            count: words::selected_count_selected(&self.selected_count()).to_string(),
        }
    }

    /// What `relation` is called as the sketch is seen now: in a 3D sketch
    /// normal to a plane, Horizontal and Vertical by the axis they run along
    /// there.
    pub fn relation_title(&self, relation: Relation) -> &'static str {
        self.relation_msg(relation).text()
    }

    /// [`Self::relation_title`] as a message: a step is named by it.
    fn relation_msg(&self, relation: Relation) -> cad_words::Msg {
        level_kind(relation)
            .and_then(|k| axis_title(self.model.reads_on()?, k))
            .unwrap_or_else(|| relation.title_msg())
    }

    /// Its icon, as [`Self::relation_title`]'s name.
    pub fn relation_icon(&self, relation: Relation) -> &'static str {
        level_kind(relation).map_or_else(|| relation_command_icon(relation), |k| self.kind_icon(k))
    }

    /// The icon of a relation of `kind` made as the sketch is seen now.
    pub fn kind_icon(&self, kind: ConstraintKind) -> &'static str {
        self.model
            .reads_on()
            .and_then(|p| axis_icon(p, kind))
            .unwrap_or_else(|| relation_icon(kind))
    }

    /// The icon of relation `id`, of `kind`, by the plane it is read on.
    pub fn constraint_icon(&self, id: ConstraintId, kind: ConstraintKind) -> &'static str {
        level(kind)
            .then(|| cad_sketch::space::plane_read_on(&self.model.state, id))
            .flatten()
            .and_then(|p| axis_icon(p, kind))
            .unwrap_or_else(|| relation_icon(kind))
    }

    /// The relations that would add something to what is selected, in
    /// toolbar order (`relations::applicable`).
    pub fn applicable(&self) -> Vec<Relation> {
        if self.space.is_some() {
            if self.selected_face().is_some() {
                return [
                    Relation::Coincident,
                    Relation::Tangent,
                    Relation::Curvature,
                    Relation::Perpendicular,
                ]
                .into_iter()
                .filter(|r| self.space_why_not(*r).is_none())
                .collect();
            }
            let mut all = self.fits(|f| f.applicable.clone());
            all.retain(|r| self.space_why_not(*r).is_none());
            return all;
        }
        self.fits(|f| f.applicable.clone())
    }

    /// `read` of [`Fits`], worked out anew only when the selection, the
    /// sketch or the underlay it names has changed since.
    fn fits<T>(&self, read: impl FnOnce(&Fits) -> T) -> T {
        let underlay = || -> Vec<_> {
            self.selection
                .iter()
                .filter_map(|i| match *i {
                    SketchItem::Edge { geo } | SketchItem::Point { geo, .. } => {
                        cad_sketch::model::underlay_index(geo)
                    }
                    SketchItem::Constraint { .. } => None,
                })
                .map(|k| self.model.underlay().get(k).cloned())
                .collect()
        };
        let mut fits = self.fits.borrow_mut();
        let fresh = fits.as_ref().is_some_and(|f| {
            f.selection == self.selection
                && f.state == *self.model.state
                && f.plane.as_ref() == self.model.reads_on()
                && f.underlay == underlay()
        });
        if !fresh {
            *fits = Some(Fits {
                selection: self.selection.clone(),
                state: self.model.state.clone(),
                underlay: underlay(),
                plane: self.model.reads_on().cloned(),
                applicable: relations::applicable(&self.model, &self.selection),
                why_not: Relation::ALL
                    .into_iter()
                    .map(|r| self.why_not_of(r, &self.selection))
                    .collect(),
            });
        }
        read(fits.as_ref().expect("filled above"))
    }

    /// [`Self::why_not`] for `items`, selected or picked.
    fn why_not_of(&self, relation: Relation, items: &[SketchItem]) -> Option<cad_words::Text> {
        let why = relations::why_not(&self.model, relation, items)?;
        // not this sketch's: those of them that are not, by name
        let theirs: Vec<SketchItem>;
        let items = if why == relations::WhyNot::Theirs {
            theirs = items
                .iter()
                .filter(|i| i.geo().is_some_and(|g| g.0 < 0))
                .copied()
                .collect();
            &theirs[..]
        } else {
            items
        };
        // more than two are counted, not named (a name looks through the
        // sketch's relations)
        let named = if items.len() > 2 { &[][..] } else { items };
        let names: Vec<String> = named
            .iter()
            .map(|i| match *i {
                SketchItem::Edge { geo } => geo_name(&self.model, geo),
                SketchItem::Point { geo, .. } if self.model.is_control_point(geo) => {
                    geo_name(&self.model, geo)
                }
                SketchItem::Point { geo, pos } if !geo.is_axis() => {
                    point_name(&self.model, geo, pos)
                }
                SketchItem::Point { .. } => words::THE_ORIGIN.text().into(),
                SketchItem::Constraint { id } => self.describe(id).0,
            })
            .collect();
        // how many are named: the sentence chooses "is" or "are" by it
        let (who, count): (cad_words::Text, usize) = match names.as_slice() {
            [one] => (cad_words::Text::verbatim(one.clone()), 1),
            [a, b] => (words::a_and_b(&a, &b), 2),
            _ => (words::these_count(&items.len()), items.len()),
        };
        let adjective = |kind: ConstraintKind| relation_state(kind);
        let kind = |r: Relation| match r {
            Relation::Coincident => ConstraintKind::Coincident,
            Relation::Horizontal => ConstraintKind::Horizontal,
            Relation::Vertical => ConstraintKind::Vertical,
            Relation::Parallel => ConstraintKind::Parallel,
            Relation::Perpendicular => ConstraintKind::Perpendicular,
            Relation::Tangent => ConstraintKind::Tangent,
            Relation::Equal => ConstraintKind::Equal,
            Relation::Collinear => ConstraintKind::Collinear,
            Relation::Concentric => ConstraintKind::Concentric,
            Relation::Midpoint => ConstraintKind::Midpoint,
            Relation::Symmetric => ConstraintKind::Symmetric,
            Relation::Fix => ConstraintKind::Fix,
            Relation::Pierce => ConstraintKind::Other,
            Relation::Curvature => ConstraintKind::Curvature,
            Relation::Flow => ConstraintKind::Flow,
        };
        // on a plane of a 3D sketch: what its points have the same already
        let same = level_kind(relation)
            .zip(self.model.reads_on())
            .and_then(|(k, p)| cad_sketch::space::same_in(p, k));
        let lines = items.iter().all(|i| matches!(i, SketchItem::Edge { .. }));
        Some(match why {
            relations::WhyNot::Already if let Some(axis) = same => {
                let axis = axis_letter(axis);
                match lines {
                    true => words::the_ends_already_have_the_same(axis, who),
                    false => words::who_already_have_the_same(axis, who),
                }
            }
            relations::WhyNot::OnePoint => match lines {
                true => words::who_would_shrink_to_a_point(who),
                false => words::who_would_come_to_one_point(who),
            },
            relations::WhyNot::Already => {
                words::who_verb_already_relation(count, adjective(kind(relation)), who)
            }
            relations::WhyNot::Contradicts(k) => words::who_verb_k_not_relation_too(
                count,
                adjective(k),
                adjective(kind(relation)),
                who,
            ),
            relations::WhyNot::Needs => {
                words::title_needs_wants(relation.title_msg(), relation.wants_msg())
            }
            relations::WhyNot::Theirs => match relation {
                // these take only the sketch's own
                Relation::Fix => words::who_verb_not_this_sketchs_to(count, who),
                Relation::Horizontal | Relation::Vertical => {
                    words::who_verb_not_this_sketchs_to_2(count, adjective(kind(relation)), who)
                }
                _ => words::who_verb_not_this_sketchs_title(count, relation.title_msg(), who),
            },
        })
    }

    fn relation_click(
        &mut self,
        relation: Relation,
        mut picked: Vec<SketchItem>,
        hit: Option<SketchItem>,
    ) {
        let Some(item) = hit else {
            self.say(
                words::title_pick_wants(&self.relation_title(relation), &relation.wants()),
                false,
            );
            return;
        };
        if let Some(i) = picked.iter().position(|p| *p == item) {
            picked.remove(i);
        } else {
            let mut next = picked.clone();
            next.push(item);
            // refused as it would be selected first, saying why: what it
            // does not take, or what holds already or says otherwise
            if let Some(why) = self.why_not_of(relation, &next) {
                self.say(why, true);
                return;
            }
            picked = next;
        }
        if let Ok(ops) = relations::fresh_ops(&self.model, relation, &picked) {
            self.apply(self.relation_msg(relation), ops, AfterApply::Relation);
            // a relation that takes any number goes on until Esc, as it
            // would on all of them selected first
            match relation.repeats() {
                Some(keep_first) => {
                    let kept: Vec<SketchItem> = if keep_first {
                        picked.first().copied().into_iter().collect()
                    } else {
                        vec![]
                    };
                    self.selection = kept.clone();
                    self.mode = EditMode::Relation {
                        relation,
                        picked: kept,
                    };
                }
                None => {
                    self.selection.clear();
                    self.mode = EditMode::Select;
                }
            }
            return;
        }
        self.selection = picked.clone();
        self.mode = EditMode::Relation { relation, picked };
    }

    /// The pending relation applied as picked, if it
    /// takes them; what holds already or says otherwise is refused, saying
    /// why. Whether Enter did something.
    pub fn finish_relation(&mut self) -> bool {
        let EditMode::Relation { relation, picked } = self.mode.clone() else {
            return false;
        };
        match relations::fresh_ops(&self.model, relation, &picked) {
            Ok(ops) => {
                self.apply(self.relation_msg(relation), ops, AfterApply::Relation);
                self.selection.clear();
                self.mode = EditMode::Select;
                true
            }
            Err(relations::WhyNot::Needs) => false,
            Err(_) => {
                if let Some(why) = self.why_not_of(relation, &picked) {
                    self.say(why, true);
                }
                true
            }
        }
    }

    // -------------------------------------------------------- dimensions

    pub fn start_dimension(&mut self) {
        if self.read_only {
            return;
        }
        self.leave_tool();
        self.dim_edit = None;
        let picked: Vec<SketchItem> = self
            .selection
            .iter()
            .filter(|i| !matches!(i, SketchItem::Constraint { .. }))
            .copied()
            .collect();
        let picked = if picked.len() <= 2 {
            picked
        } else {
            self.say(words::AUTOMODE_DIMENSION_MEASURES_ONE_OR_TWO, false);
            vec![]
        };
        self.selection = picked.clone();
        self.dim_rims.clear();
        self.mode = EditMode::Dimension { picked };
    }

    /// The dimension Automode Dimension would place now, with the cursor where
    /// it is (and the hovered entity added, if it would be picked).
    pub fn dimension_preview(&self) -> Option<DimSpec> {
        let EditMode::Dimension { picked } = &self.mode else {
            return None;
        };
        let cursor = self.cursor?;
        if !placeable(&self.model, picked) {
            return None;
        }
        dimension::plan_to(&self.model, picked, cursor, &self.dim_rims).ok()
    }

    /// Whether Automode Dimension takes `item` as its next pick, picked as
    /// it is, rather than placing the dimension.
    fn dimension_takes(&self, picked: &[SketchItem], item: SketchItem, p: Point2) -> bool {
        if picked.contains(&item) || picked.len() >= 2 {
            return false;
        }
        let mut next = picked.to_vec();
        next.push(item);
        dimension::plan(&self.model, &next, p).is_ok() || dimension::wants_more(&self.model, &next)
    }

    fn dimension_click(&mut self, mut picked: Vec<SketchItem>, hit: Option<SketchItem>, p: Point2) {
        if picked.is_empty() {
            self.dim_rims.clear();
        }
        if let Some(item) = hit
            && self.dimension_takes(&picked, item, p)
        {
            // Shift on an arc or circle: to its rim
            if let SketchItem::Edge { geo } = item
                && self.mods.shift
                && matches!(
                    self.model.geometry(geo).map(|g| &g.geometry),
                    Some(Geometry::Arc { .. } | Geometry::Circle { .. })
                )
            {
                self.dim_rims.push(geo);
            }
            picked.push(item);
            self.selection = picked.clone();
            self.mode = EditMode::Dimension { picked };
            return;
        }
        if picked.is_empty() {
            self.say(words::AUTOMODE_DIMENSION_PICK_A_LINE_AN, false);
            return;
        }
        if !placeable(&self.model, &picked) {
            self.say(words::PICK_A_SECOND_POINT_OR_A, false);
            return;
        }
        match dimension::plan_to(&self.model, &picked, p, &self.dim_rims) {
            Ok(spec) => {
                self.dim_rims.clear();
                self.apply(
                    words::DIMENSION,
                    vec![spec.op(spec.value)],
                    AfterApply::Dimension { placement: p },
                );
                self.selection.clear();
                self.mode = EditMode::Dimension { picked: vec![] };
            }
            Err(why) => self.say(why.text(), true),
        }
    }

    /// A linear dimension made to measure another way (Direction in a
    /// drawing's panel): replaced by one of `kind` holding
    /// what it measures now, in its place, driving as it was. It comes
    /// last in the list (ids are positions). `false`
    /// when it cannot (a point to a line has no horizontal distance).
    pub fn set_dimension_kind(&mut self, id: ConstraintId, kind: ConstraintKind) -> bool {
        use ConstraintKind as K;
        let linear = |k: K| matches!(k, K::Distance | K::DistanceX | K::DistanceY);
        if self.dim_elsewhere(id) {
            return false;
        }
        let Some(c) = self.constraint(id).cloned() else {
            return false;
        };
        if c.kind == kind || !linear(c.kind) || !linear(kind) {
            return false;
        }
        let Some(mut spec) = DimSpec::from_constraint(&c) else {
            return false;
        };
        spec.kind = kind;
        let Some(v) = dimension::measure(&self.model, &spec) else {
            return false;
        };
        // a horizontal or vertical distance is signed, first to second
        let value = match (kind, dimension::linear_ends(&self.model, &spec)) {
            (K::DistanceX, Some((a, b, _))) if b[0] < a[0] => -v,
            (K::DistanceY, Some((a, b, _))) if b[1] < a[1] => -v,
            _ => v,
        };
        let last = ConstraintId(self.model.state.constraints.len() as u32 - 1);
        let mut ops = vec![
            SketchOp::DeleteConstraint { constraint: id },
            spec.op(value),
        ];
        if let Some(label) = c.label {
            ops.push(SketchOp::SetLabel {
                constraint: last,
                label,
            });
        }
        self.apply(words::DIMENSION_DIRECTION, ops, AfterApply::Amend);
        self.selection = vec![SketchItem::Constraint { id: last }];
        true
    }

    /// The selected dimensions of arcs and circles measured from their
    /// centres or their rims (the arc condition),
    /// `to`, or each the other way when `None`: in their place, one step,
    /// nothing moved (each reads what it measures now; one bound to a
    /// variable keeps it).
    pub fn set_arc_condition(&mut self, to: Option<ArcCondition>) -> Result<(), cad_words::Text> {
        self.replace_dimensions(words::ARC_CONDITION, |model, c| {
            let now = dimension::arc_condition(model, c)?;
            let to = to.unwrap_or(now.other());
            Some(if to == now {
                Ok(None)
            } else {
                dimension::with_arc_condition(model, c, to)
                    .map(Some)
                    .map_err(|e| e.text())
            })
        })
        .map_err(|e| e.unwrap_or_else(|| words::SELECT_A_DIMENSION_TO_AN_ARC.into()))
    }

    /// The selected radius and diameter dimensions shown as `to`, or
    /// each as the other when `None` (Display as Radius): in their place, one step, the curves held the same.
    pub fn set_round_kind(&mut self, to: Option<ConstraintKind>) -> Result<(), cad_words::Text> {
        use ConstraintKind as K;
        self.replace_dimensions(words::DIAMETER_RADIUS, |_, c| {
            let other = match c.kind {
                K::Radius => K::Diameter,
                K::Diameter => K::Radius,
                _ => return None,
            };
            Some(Ok(dimension::as_round(c, to.unwrap_or(other))))
        })
        .map_err(|e| e.unwrap_or_else(|| words::SELECT_A_RADIUS_OR_DIAMETER.into()))
    }

    /// Each selected dimension `swap` has a say on (`None`: not of it)
    /// replaced by what it gives (`Ok(None)`: as it is), in its place:
    /// the sketch restored with them, one undo step; ids, names and
    /// labels stay. `Err(None)` when none is of it, `Err(Some(why))` when
    /// none could be.
    fn replace_dimensions(
        &mut self,
        name: impl Into<StepName>,
        swap: impl Fn(
            &SketchModel,
            &cad_sketch::Constraint,
        ) -> Option<Result<Option<cad_sketch::Constraint>, cad_words::Text>>,
    ) -> Result<(), Option<cad_words::Text>> {
        let ids: Vec<ConstraintId> = self
            .selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Constraint { id } => Some(*id),
                _ => None,
            })
            .collect();
        let mut state = self.model.state.clone();
        let (mut any, mut changed, mut why) = (false, false, None);
        for c in state.constraints.iter_mut().filter(|c| ids.contains(&c.id)) {
            match swap(&self.model, c) {
                None => {}
                Some(Ok(new)) => {
                    any = true;
                    if let Some(new) = new {
                        *c = new;
                        changed = true;
                    }
                }
                Some(Err(e)) => why = Some(e),
            }
        }
        if !any {
            return Err(why);
        }
        if changed {
            self.end_tool();
            self.dim_edit = None;
            let op = restore_op(&state);
            self.apply(name, vec![op], AfterApply::Step);
        }
        Ok(())
    }

    pub fn constraint(&self, id: ConstraintId) -> Option<&cad_sketch::Constraint> {
        self.model.constraint(id)
    }

    /// Double-click on a dimension: type its value in place. A reference
    /// (driven) dimension reads the geometry and has nothing to set: no
    /// field opens.
    pub fn edit_dimension(&mut self, id: ConstraintId) {
        // only looked at: its label is selected, its value not opened
        if self.read_only {
            self.selection = vec![SketchItem::Constraint { id }];
            return;
        }
        let Some(c) = self.constraint(id) else { return };
        if !c.kind.is_dimensional() {
            return;
        }
        if !c.driving {
            self.selection = vec![SketchItem::Constraint { id }];
            self.say(words::A_REFERENCE_DIMENSION_READS_THE_GEOMETRY, false);
            return;
        }
        // one that follows a variable that varies by configuration is not
        // typed over: its values are the Configuration
        // table's. Any other opens on its expression, to edit it. Its panel offers Show Variable and Unlink.
        if let Some(e) = c
            .expression
            .as_deref()
            .filter(|e| crate::value_field::locked(e, &self.variables))
        {
            let note = crate::value_field::refused_note(e, &self.variables);
            self.selection = vec![SketchItem::Constraint { id }];
            self.say(note, false);
            return;
        }
        let field = ValueField::open(
            c.value.unwrap_or(0.0).abs(),
            c.expression.as_deref(),
            dim_kind(Some(c.kind)),
            self.units,
            &Vars(&self.variables),
        );
        self.leave_tool();
        // the field stands where its label was: nothing says the pointer left
        // a label that goes, and it stayed lit
        self.hover_widget = None;
        self.dim_edit = Some(DimEdit {
            constraint: id,
            field,
            fresh: false,
        });
        self.selection = vec![SketchItem::Constraint { id }];
    }

    /// Unlink: dimension `id` keeps its value and follows no variable,
    /// so it is typed in again. One undo step of the sketch.
    pub fn unlink_dimension(&mut self, id: ConstraintId) {
        if self.constraint(id).is_none_or(|c| c.expression.is_none()) {
            return;
        }
        self.leave_tool();
        self.dim_edit = None;
        self.apply(
            words::UNLINK_DIMENSION,
            vec![SketchOp::SetExpression {
                constraint: id,
                expression: None,
            }],
            AfterApply::Step,
        );
    }

    /// The step just applied taken back, as a step that failed is
    /// (a feature's pane, a value the sketch solves no more
    /// with is refused in its field).
    pub(crate) fn take_back(&mut self) {
        if let Some(name) = self.history.undo_label().map(str::to_owned) {
            self.revert(&name, AfterApply::Step, false);
        }
    }

    /// Dimension `id`'s field open again as it was typed, its error said.
    pub(crate) fn reopen_dimension(&mut self, id: ConstraintId, field: ValueField) {
        self.dim_edit = Some(DimEdit {
            constraint: id,
            field,
            fresh: false,
        });
        self.selection = vec![SketchItem::Constraint { id }];
    }

    /// The sketch itself: a 3D one's in space, not as the view sees it.
    pub(crate) fn truth(&self) -> &SketchState {
        self.space.as_ref().map_or(&*self.model.state, |s| &s.truth)
    }

    fn commit_dim_edit(&mut self) {
        let Some(mut e) = self.dim_edit.clone() else {
            return;
        };
        let Some(c) = self.constraint(e.constraint).cloned() else {
            self.dim_edit = None;
            return;
        };
        if e.field.untouched() && !e.fresh {
            // opened and left as it was
            self.dim_edit = None;
            return;
        }
        let read = e.field.read(&Vars(&self.variables));
        let typed = match read {
            Ok(t) => match entry::refused(e.field.kind, t.value()) {
                Some(why) => {
                    e.field.error = Some(why.into());
                    self.dim_edit = Some(e);
                    return;
                }
                None => t,
            },
            Err(_) => {
                self.dim_edit = Some(e);
                return;
            }
        };
        self.dim_edit = None;
        let current = c.value.unwrap_or(0.0).abs();
        let ops = match &typed {
            Typed::Value(v) => {
                if (current - v).abs() < 1e-9 && c.expression.is_none() {
                    return;
                }
                let mut ops = vec![];
                if c.expression.is_some() {
                    ops.push(SketchOp::SetExpression {
                        constraint: c.id,
                        expression: None,
                    });
                }
                ops.push(SketchOp::SetDatum {
                    constraint: c.id,
                    value: dimension::datum_for(&c, *v),
                });
                ops
            }
            Typed::Bound { expression, .. } => {
                if c.expression.as_deref() == Some(expression.as_str()) {
                    return;
                }
                vec![SketchOp::SetExpression {
                    constraint: c.id,
                    expression: Some(expression.clone()),
                }]
            }
        };
        if e.fresh {
            let ops = match self.scale_to_first(&c, &typed) {
                Some(restore) => vec![restore],
                None => ops,
            };
            self.sent();
            self.outbox.push(Request::Apply {
                name: words::DIMENSION.into(),
                ops,
                then: AfterApply::Amend,
            });
        } else {
            self.apply(words::EDIT_DIMENSION, ops, AfterApply::Step);
        }
    }

    /// The first dimension of the part's first sketch, just placed and
    /// set to `typed`, scales all of the sketch to it
    /// (`dimension::scaled_to_first`), in the same undo step: shown at
    /// once, the view told to follow; the op that makes it so.
    fn scale_to_first(&mut self, c: &cad_sketch::Constraint, typed: &Typed) -> Option<SketchOp> {
        if !self.scale_on_first {
            return None;
        }
        let (mut state, factor) = dimension::scaled_to_first(&self.model, c.id, typed.value())?;
        if let Some(k) = state.constraints.iter_mut().find(|k| k.id == c.id) {
            k.expression = typed.expression().map(str::to_owned);
        }
        let op = restore_op(&state);
        self.set_state(state);
        self.rescaled = Some(factor);
        self.say(words::SKETCH_SCALED_TO_ITS_FIRST_DIMENSION, false);
        Some(op)
    }

    /// The scale the sketch just took from its first dimension, once:
    /// the view scales with it, so the sketch holds still on screen.
    pub fn take_rescaled(&mut self) -> Option<f64> {
        self.rescaled.take()
    }

    /// What was just put down at typed sizes in the part's first sketch, once:
    /// it may have run out of the view, or be too small to see in it.
    pub fn take_typed_in(&mut self) -> Vec<GeoId> {
        std::mem::take(&mut self.typed_in)
    }

    pub fn toggle_driving(&mut self) -> Result<(), cad_words::Text> {
        let ids: Vec<ConstraintId> = self
            .selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Constraint { id } => Some(*id),
                _ => None,
            })
            .filter(|id| {
                self.constraint(*id)
                    .is_some_and(|c| c.kind.is_dimensional())
            })
            .collect();
        if ids.is_empty() {
            return Err(words::TOGGLE_DRIVEN_WORKS_ON_SELECTED_DIMENSIONS.into());
        }
        // a dimension of what the sketch does not hold (the model, another
        // sketch) can drive nothing: it stays a reference
        let holds_own = |c: &cad_sketch::Constraint| {
            [Some(c.first), c.second, c.third]
                .into_iter()
                .flatten()
                .any(|r| r.geo.0 >= 0)
        };
        let ops: Vec<SketchOp> = ids
            .iter()
            .filter_map(|id| self.constraint(*id))
            .filter(|c| c.driving || holds_own(c))
            .map(|c| SketchOp::SetDriving {
                constraint: c.id,
                driving: !c.driving,
            })
            .collect();
        if ops.is_empty() {
            return Err(words::THAT_DIMENSION_MEASURES_ONLY_WHAT_THIS_2.into());
        }
        self.apply(words::TOGGLE_DRIVEN, ops, AfterApply::Step);
        Ok(())
    }

    // ------------------------------------------------------------ editing

    pub fn delete_selection(&mut self) -> Result<(), cad_words::Text> {
        // Control points alone go from their curves, which keep their shape
        // as far as they can.
        if !self.selection.is_empty()
            && self.selection.iter().all(|i| {
                matches!(i, SketchItem::Point { geo, pos: PointPos::Mid } if self.model.is_control_point(*geo))
            })
        {
            return self.delete_control_points();
        }
        let selection = self.selection.clone();
        let ops = self.deletion(&selection)?;
        self.selection.clear();
        self.hover = None;
        self.hover_widget = None;
        self.apply(words::DELETE, ops, AfterApply::Step);
        Ok(())
    }

    /// The curves a template was saved from replaced by a copy of it put
    /// down by its origin where that point is (Save as Template's Replace
    /// the curves with it): one undo step. What held the
    /// curves to the rest of the sketch goes with them, as Delete takes it.
    pub fn replace_with_template(
        &mut self,
        curves: &[GeoId],
        origin: GeoRef,
        copy: cad_protocol::sketch::TemplateCopy,
    ) -> Result<(), cad_words::Text> {
        let at = if origin.geo == GeoId::H_AXIS {
            [0.0, 0.0]
        } else {
            self.model
                .point(origin.geo, origin.pos)
                .ok_or_else(|| cad_words::Text::from(words::ITS_ORIGIN_IS_NO_LONGER_IN))?
        };
        let placed = cad_sketch::template::place(&copy, &std::collections::BTreeMap::new())?;
        let items: Vec<SketchItem> = curves
            .iter()
            .map(|geo| SketchItem::Edge { geo: *geo })
            .collect();
        let mut ops = self.deletion(&items)?;
        let name = copy.name.clone();
        ops.push(SketchOp::AddEntity {
            source: EntitySource::Template {
                name: name.clone(),
                key: copy.key(),
                values: Default::default(),
            },
            local: placed.local,
            bounds: placed.bounds,
            at,
            rotation: 0.0,
            scale: 1.0,
            free_scale: false,
            copy: Some(Box::new(copy)),
            construction: placed.construction,
        });
        self.selection.clear();
        self.hover = None;
        self.hover_widget = None;
        self.apply(words::replace_with_name(&name), ops, AfterApply::Step);
        Ok(())
    }

    /// The copy `entity` of one of the organisation's templates changed to
    /// the version `copy` is: its values kept where that
    /// version has their variables, its curves worked out again, one undo
    /// step. A version whose sketch does not solve with them is refused, the
    /// copy keeping the version it had.
    pub fn set_template_version(
        &mut self,
        entity: u32,
        copy: cad_protocol::sketch::TemplateCopy,
    ) -> Result<(), cad_words::Text> {
        // the copy deleted before its new version arrived: nothing to say,
        // the reader deleted it and sees it gone
        let Some(e) = self
            .model
            .state
            .entities
            .iter()
            .find(|e| e.id == entity)
            .cloned()
        else {
            return Ok(());
        };
        let version = copy.shared.as_ref().map_or(String::new(), |s| {
            words::to_version_revision(&s.revision).to_string()
        });
        let op = self.made_copy_of(&e, &copy)?;
        self.entity_said = None;
        self.apply(
            words::change_name_version(&e.name(), &version),
            vec![op],
            AfterApply::Step,
        );
        Ok(())
    }

    /// The step that makes `e` a copy of `to`, what is related to its curves
    /// kept (`cad_sketch::template::update_op`); where `to` cannot be
    /// drawn with its values, why, said in its pane too.
    fn made_copy_of(
        &mut self,
        e: &SketchEntity,
        to: &cad_protocol::sketch::TemplateCopy,
    ) -> Result<SketchOp, cad_words::Text> {
        let EntitySource::Template { key, .. } = &e.source else {
            return Err(words::THAT_IS_NOT_A_COPY_OF.into());
        };
        let old = self
            .model
            .state
            .templates
            .get(key)
            .cloned()
            .unwrap_or_default();
        cad_sketch::template::update_op(e, &old, to).map_err(|why| {
            let why = words::name_keeps_the_version_it_had(&to.name, why);
            self.entity_said = Some((e.id, why.clone()));
            why
        })
    }

    /// Make Local Copy's end: the copy `entity` made one of
    /// `copy`, the part's own of the same curves.
    pub fn set_local_copy(
        &mut self,
        entity: u32,
        copy: cad_protocol::sketch::TemplateCopy,
    ) -> Result<(), cad_words::Text> {
        let found = self.model.state.entities.iter().find(|e| e.id == entity);
        // deleted before the part's copy arrived: nothing to say
        let Some(e) = found.cloned() else {
            return Ok(());
        };
        let op = self.made_copy_of(&e, &copy)?;
        self.entity_said = None;
        let step = words::make_local_copy_of_name(&copy.name);
        self.apply(step, vec![op], AfterApply::Step);
        Ok(())
    }

    /// Whether `geo` is a curve of a template's copy that its template no
    /// longer has (`SketchEntity::lost`), kept for the relation that names it.
    pub fn curve_lost(&self, geo: GeoId) -> bool {
        self.model.state.entities.iter().any(|e| {
            e.lost
                .iter()
                .any(|k| e.curves.get(*k as usize) == Some(&geo))
        })
    }

    /// The copies here of what `copy` is a later save or version of, but
    /// those that are it already.
    pub fn older_copies(&self, copy: &cad_protocol::sketch::TemplateCopy) -> Vec<u32> {
        let key = copy.key();
        let old = |e: &&SketchEntity| match &e.source {
            EntitySource::Template { key: k, .. } => self
                .model
                .state
                .templates
                .get(k)
                .is_some_and(|c| *k != key && same_template(c, copy)),
            EntitySource::Text { .. } => false,
        };
        let entities = self.model.state.entities.iter();
        entities.filter(old).map(|e| e.id).collect()
    }

    /// Every copy here of what `copy` is a later save or version of made
    /// that one, one step.
    pub fn update_copies(
        &mut self,
        copy: &cad_protocol::sketch::TemplateCopy,
    ) -> Result<(), cad_words::Text> {
        let mut ops = vec![];
        for id in self.older_copies(copy) {
            let found = self.model.state.entities.iter().find(|e| e.id == id);
            if let Some(e) = found.cloned() {
                ops.push(self.made_copy_of(&e, copy)?);
            }
        }
        self.entity_said = None;
        if !ops.is_empty() {
            let step = words::update_name(&copy.name);
            self.apply(step, ops, AfterApply::Step);
        }
        Ok(())
    }

    /// The part's template `uid` is called `name` now: its copies here too.
    pub fn template_named(&mut self, uid: &str, name: &str) {
        let same = |c: &cad_protocol::sketch::TemplateCopy| c.in_part && c.uid == uid;
        let stale: Vec<String> = self
            .model
            .state
            .templates
            .iter()
            .filter(|(_, c)| same(c) && c.name != name)
            .map(|(k, _)| k.clone())
            .collect();
        for k in stale {
            for e in &mut self.model.state.entities {
                if let EntitySource::Template { key, name: n, .. } = &mut e.source
                    && *key == k
                {
                    *n = name.to_owned();
                }
            }
            if let Some(c) = self.model.state.templates.get_mut(&k) {
                c.name = name.to_owned();
            }
        }
    }

    /// What deleting `selection` sends (Delete's too): its
    /// relations and dimensions, its curves with what is held to them, an
    /// entity whole, and the model's references only what goes used.
    fn deletion(&self, selection: &[SketchItem]) -> Result<Vec<SketchOp>, cad_words::Text> {
        let mut constraints: Vec<ConstraintId> = selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Constraint { id } => Some(*id),
                _ => None,
            })
            .collect();
        // an On Intersection or On Edge relation is every lock holding its
        // curve: they go together, the curve left free where it was
        let holds: Vec<(GeoId, Vec<ConstraintId>)> = constraints
            .iter()
            .filter_map(|id| self.model.hold_of(*id).cloned())
            .collect();
        let freed: Vec<GeoId> = holds.iter().map(|(g, _)| *g).collect();
        constraints.extend(holds.into_iter().flat_map(|(_, locks)| locks));
        // an entity's geometry is deleted by its base point, once: the op
        // takes it all, and ids after it change
        let entity_base = |g: GeoId| self.model.entity_of(g).map_or(g, |e| e.base);
        let mut geos: Vec<GeoId> = selection
            .iter()
            .filter_map(|i| match *i {
                SketchItem::Edge { geo } => Some(entity_base(geo)),
                SketchItem::Point { geo, .. }
                    if matches!(
                        self.model.geometry(geo).map(|g| &g.geometry),
                        Some(Geometry::Point { .. })
                    ) || self.model.entity_of(geo).is_some() =>
                {
                    Some(entity_base(geo))
                }
                _ => None,
            })
            // The axes, the model's and other sketches' geometry are not
            // this sketch's.
            .filter(|g| g.0 >= 0)
            // A curve's control points and knots go with the curve, or as
            // control points (above), never on their own; an ellipse's
            // axes go with it too, and its control polygon's legs.
            .filter(|g| !self.model.is_curve_part(*g))
            .collect();
        // the legs along a curve's control points go with it: the engine takes the control points, not lines
        // held to them
        let legs: Vec<GeoId> = self
            .model
            .control_legs()
            .iter()
            .filter(|(_, (curve, _))| geos.contains(curve))
            .map(|(leg, _)| *leg)
            .collect();
        geos.extend(legs);
        if constraints.is_empty() && geos.is_empty() {
            return Err(if self.selection_theirs() {
                words::THAT_IS_NOT_THIS_SKETCHS_TO.into()
            } else {
                words::SELECT_LINES_RELATIONS_OR_DIMENSIONS_TO.into()
            });
        }
        // Highest ids first: deleting renumbers what comes after.
        constraints.sort_by(|a, b| b.cmp(a));
        constraints.dedup();
        geos.sort_by(|a, b| b.cmp(a));
        geos.dedup();
        // References that only what goes held to the model go too (deleting
        // projected geometry unlinks it, so it can be projected again).
        let gone = |c: &cad_sketch::Constraint| {
            constraints.contains(&c.id)
                || [Some(c.first), c.second, c.third]
                    .into_iter()
                    .flatten()
                    .any(|r| geos.contains(&r.geo))
        };
        let refs = |c: &cad_sketch::Constraint| {
            [Some(c.first), c.second, c.third]
                .into_iter()
                .flatten()
                .map(|r| r.geo)
                .filter(|g| g.is_external())
                .collect::<Vec<_>>()
        };
        let (going, staying): (Vec<_>, Vec<_>) =
            self.model.state.constraints.iter().partition(|c| gone(c));
        let kept: Vec<GeoId> = staying.iter().flat_map(|c| refs(c)).collect();
        let mut unlinked: Vec<GeoId> = going
            .iter()
            .flat_map(|c| refs(c))
            .filter(|g| !kept.contains(g))
            .collect();
        // Most negative first: -3 is the first external, and deleting one
        // renumbers those after it.
        unlinked.sort();
        unlinked.dedup();
        let mut ops: Vec<SketchOp> = constraints
            .into_iter()
            .map(|constraint| SketchOp::DeleteConstraint { constraint })
            .collect();
        // a spline freed from the model shows its control points, to be
        // changed as its source was; its id after the
        // geometry deleted before it
        let shown = |g: GeoId| {
            self.model.state.constraints.iter().any(|c| {
                c.kind == ConstraintKind::InternalAlignment && c.second.is_some_and(|r| r.geo == g)
            })
        };
        let splines: Vec<GeoId> = freed
            .into_iter()
            .filter(|g| !geos.contains(g) && !shown(*g))
            .filter(|g| {
                matches!(
                    self.model.geometry(*g).map(|i| &i.geometry),
                    Some(Geometry::BSpline { .. })
                )
            })
            .map(|g| GeoId(g.0 - geos.iter().filter(|d| d.0 < g.0).count() as i32))
            .collect();
        ops.extend(geos.into_iter().map(|geo| SketchOp::DeleteGeometry { geo }));
        ops.extend(
            unlinked
                .into_iter()
                .map(|geo| SketchOp::DeleteExternal { geo }),
        );
        ops.extend(
            splines
                .into_iter()
                .map(|geo| SketchOp::ShowControlPoints { geo }),
        );
        Ok(ops)
    }

    /// What cannot hold, gone in one step (a sketch that will not solve gave
    /// no way out): the relations the solver cannot read (they hold nothing,
    /// so nothing jumps), else the newest of what conflicts (the details'
    /// first suggestion), a relation deleted, a dimension made driven; where
    /// the solver named nothing, the last change's. What it did, in words.
    pub fn delete_failing(&mut self) -> Result<cad_words::Text, cad_words::Text> {
        let solve = &self.model.state.solve;
        let mut gone: Vec<ConstraintId> = solve.malformed.clone();
        if gone.is_empty() {
            let newest = solve
                .conflicting
                .iter()
                .max()
                .or_else(|| {
                    (solve.status == SolveStatus::Failed)
                        .then(|| self.last_added.iter().max())
                        .flatten()
                })
                .copied();
            gone.extend(newest);
        }
        if gone.is_empty() {
            return Err(words::NOTHING_HERE_FAILS_EVERY_RELATION_AND.into());
        }
        gone.sort_by(|a, b| b.cmp(a));
        gone.dedup();
        let mut words: Vec<String> = gone.iter().map(|id| self.describe(*id).0).collect();
        words.dedup();
        let driven: Vec<ConstraintId> = gone
            .iter()
            .copied()
            .filter(|id| {
                solve.malformed.is_empty()
                    && self
                        .constraint(*id)
                        .is_some_and(|c| c.kind.is_dimensional() && c.driving)
            })
            .collect();
        let ops: Vec<SketchOp> = driven
            .iter()
            .map(|id| SketchOp::SetDriving {
                constraint: *id,
                driving: false,
            })
            .chain(
                gone.iter()
                    .filter(|id| !driven.contains(id))
                    .map(|id| SketchOp::DeleteConstraint { constraint: *id }),
            )
            .collect();
        self.selection.clear();
        self.hover = None;
        self.hover_widget = None;
        let n = gone.len();
        self.apply(words::DELETE_WHAT_CANNOT_HOLD, ops, AfterApply::Step);
        Ok(match (driven.is_empty(), n) {
            (false, _) => words::made_join_driven_it_conflicted(
                &words.join(cad_words::app::LIST_SEPARATOR.text()),
            ),
            (true, 1) => words::deleted_join_it_could_not_hold(
                &words.join(cad_words::app::LIST_SEPARATOR.text()),
            ),
            (true, n) => words::deleted_n_relations_that_could_not(
                &words.join(cad_words::app::LIST_SEPARATOR.text()),
                &n,
            ),
        })
    }

    /// A batch made outside the editor (Freeform's Move, Rotate, Scale and
    /// Duplicate of the Curves), sent as one step; with
    /// `clip`, the copies it adds are selected once made, as a paste's are.
    pub fn send_batch(
        &mut self,
        name: impl Into<StepName>,
        ops: Vec<SketchOp>,
        clip: Option<Clip>,
    ) {
        let then = match clip {
            Some(clip) => AfterApply::Paste(clip),
            None => AfterApply::Step,
        };
        self.apply(name, ops, then);
    }

    /// `ops` as one step of the sketch's Undo, what they add selected once
    /// made (Duplicate's).
    pub fn send_selecting(&mut self, name: impl Into<StepName>, ops: Vec<SketchOp>) {
        self.selection.clear();
        self.hover = None;
        self.hover_widget = None;
        self.apply(name, ops, AfterApply::Select);
    }

    // ---------------------------------------------------------- clipboard

    /// ⌘C: the curves and points selected, with what goes
    /// with them and the relations and dimensions among them
    /// (`cad_sketch::clipboard`), to paste here or in another sketch.
    pub fn copy_selection(&self) -> Result<Clip, cad_words::Text> {
        let picked: Vec<GeoId> = self
            .selection
            .iter()
            .filter_map(|i| match *i {
                SketchItem::Edge { geo } => Some(geo),
                // a point of its own, not a curve's end
                SketchItem::Point { geo, .. }
                    if matches!(
                        self.model.geometry(geo).map(|g| &g.geometry),
                        Some(Geometry::Point { .. })
                    ) =>
                {
                    Some(geo)
                }
                _ => None,
            })
            .collect();
        Clip::of(&self.model, &picked).ok_or_else(|| {
            if self.selection_theirs() {
                words::THAT_IS_NOT_THIS_SKETCHS_TO_2.into()
            } else {
                words::SELECT_CURVES_OR_POINTS_TO_COPY.into()
            }
        })
    }

    /// ⌘V: `clip` added to the sketch where it was copied from (in place,
    /// in this sketch's coordinates), one undo step; once the engine has
    /// made them, the copies are selected, to drag or move away. A tool
    /// at work ends first, as selecting ends it.
    pub fn paste(&mut self, clip: &Clip) {
        self.leave_tool();
        self.selection.clear();
        self.hover = None;
        self.hover_widget = None;
        self.apply(
            words::PASTE,
            clip.paste_ops(),
            AfterApply::Paste(clip.clone()),
        );
    }

    /// Unlinks what the model lost: `geo`, or every
    /// missing external. The relations to it go with it; its copies stay
    /// where they are, free, to be held to the model again.
    pub fn unlink_missing(&mut self, geo: Option<GeoId>) -> Result<(), cad_words::Text> {
        let link = |g: GeoId| {
            self.model
                .link_of(g)
                .map(|l| (l.object.clone(), l.element.clone()))
        };
        let mut gone: Vec<_> = self
            .model
            .missing_externals()
            .into_iter()
            .filter(|g| geo.is_none_or(|geo| geo == *g))
            .filter_map(link)
            .collect();
        gone.dedup();
        if gone.is_empty() {
            return Err(words::NOTHING_IN_THIS_SKETCH_HAS_LOST.into());
        }
        // One op takes a whole link: the engine unlinks every external of
        // its Ref at once (FreeCAD's delExternal), and those after it
        // renumber; so each op names its link as the ops before leave it,
        // the last link first.
        let mut externals: Vec<_> = self
            .model
            .state
            .external
            .iter()
            .map(|g| link(g.id))
            .collect();
        let mut ops = Vec::new();
        while let Some(last) = externals
            .iter()
            .rposition(|l| l.as_ref().is_some_and(|l| gone.contains(l)))
        {
            ops.push(SketchOp::DeleteExternal {
                geo: GeoId(-3 - last as i32),
            });
            let unlinked = externals[last].clone();
            externals.retain(|l| *l != unlinked);
        }
        // A tool's or a pick's external names another once they renumber.
        self.end_tool();
        if let EditMode::Dimension { picked } | EditMode::Relation { picked, .. } = &mut self.mode {
            picked.retain(|i| {
                !i.geo().is_some_and(|g| {
                    g.is_external() && cad_sketch::model::underlay_index(g).is_none()
                })
            });
        }
        self.selection.clear();
        self.hover = None;
        self.hover_widget = None;
        self.apply(words::UNLINK, ops, AfterApply::Step);
        Ok(())
    }

    /// The sketch's own geometry kept on a lost reference hovered (its row
    /// in the details): lit with it.
    pub fn hovered_missing_copies(&self) -> Vec<GeoId> {
        match self.hovered() {
            Some(SketchItem::Edge { geo })
                if self.model.link_of(geo).is_some_and(|l| l.missing) =>
            {
                self.model.held_to(geo).0
            }
            _ => vec![],
        }
    }

    /// Selects what holds to external `geo`: its copies
    /// and the relations and dimensions to it, to delete or hold to the
    /// model anew.
    pub fn select_held_to(&mut self, geo: GeoId) {
        let (geos, constraints) = self.model.held_to(geo);
        // a point (a vertex's copy) is picked as its point
        let item = |geo| match self.model.geometry(geo).map(|g| &g.geometry) {
            Some(Geometry::Point { .. }) => SketchItem::Point {
                geo,
                pos: PointPos::Start,
            },
            _ => SketchItem::Edge { geo },
        };
        let items = geos
            .into_iter()
            .map(item)
            .chain(
                constraints
                    .into_iter()
                    .map(|id| SketchItem::Constraint { id }),
            )
            .collect();
        self.leave_tool();
        self.select(items, false);
    }

    /// What `kind`, just started, draws is construction geometry until it
    /// ends; Toggle Construction is then as it was.
    pub fn draw_construction(&mut self, kind: SketchTool) {
        if self.tool.as_ref().is_some_and(|t| t.kind == kind) && self.construction_was.is_none() {
            self.construction_was = Some(self.construction);
            self.construction = true;
        }
    }

    /// Construction on what is selected, or for what the tool draws next.
    pub fn toggle_construction(&mut self) {
        let geos: Vec<GeoId> = self
            .selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Edge { geo } => Some(*geo),
                _ => None,
            })
            // The model's and another sketch's curves are theirs.
            .filter(|g| g.0 >= 0)
            .collect();
        if geos.is_empty() {
            self.construction = !self.construction;
            let tol = self.pick_reach();
            if let Some(t) = &mut self.tool {
                let ev = ToolEvent::Move(self.cursor.unwrap_or([0.0, 0.0]));
                t.out = Self::feed_tool(
                    t,
                    ev,
                    &self.model,
                    self.mods,
                    self.snaps,
                    self.construction,
                    tol,
                );
            }
            self.say(
                if self.construction {
                    words::CONSTRUCTION_ON_NEW_GEOMETRY_IS_FOR
                } else {
                    words::CONSTRUCTION_OFF
                },
                false,
            );
            return;
        }
        let all = geos
            .iter()
            .all(|g| self.model.geometry(*g).is_some_and(|g| g.construction));
        let ops = geos
            .into_iter()
            .map(|geo| SketchOp::SetConstruction {
                geo,
                construction: !all,
            })
            .collect();
        self.apply(words::CONSTRUCTION, ops, AfterApply::Step);
    }

    /// Break Pattern Link: the selected copies, the
    /// copies of a selected original and those a selected step holds let
    /// go, each a copy of its own with its original's relations and
    /// dimensions (`pattern::break_ops`).
    pub fn break_pattern(&mut self) -> Result<(), cad_words::Text> {
        let picked: Vec<GeoId> = self
            .selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Edge { geo } => Some(*geo),
                _ => None,
            })
            .collect();
        let ops = cad_sketch::tools::pattern::break_ops(&self.model, &picked);
        if ops.is_empty() {
            return Err(words::SELECT_A_PATTERNS_COPY_ITS_ORIGINAL.into());
        }
        // a step that goes renumbers the curves after it
        self.selection.clear();
        self.apply(words::BREAK_PATTERN_LINK, ops, AfterApply::Step);
        Ok(())
    }

    /// The running tool's pane, where it has one (a sketch pattern's).
    pub fn tool_pane(&self) -> Option<tools::Pane> {
        self.tool.as_ref()?.tool.pane()
    }

    /// The pane bottom left: the running tool's, else the sketch entity
    /// selected's (the pane it was made with, each change kept at once,
    /// no OK).
    pub fn pane(&self) -> Option<tools::Pane> {
        if self.tool.is_some() {
            return self.tool_pane();
        }
        let e = self.selected_entity()?;
        // a template's copy: its name, its values among the fields
        if let EntitySource::Template { name, key, .. } = &e.source {
            let said = self
                .entity_said
                .as_ref()
                .filter(|(id, _)| *id == e.id)
                .map(|(_, w)| w.clone());
            let lost = (!self.model.state.templates.contains_key(key))
                .then(|| words::this_sketch_keeps_no_copy_of(&name));
            // where its template is kept, which the app says with what can be
            // done to it; the organisation's: the version
            // it is, a select of the others
            let copy = self.model.state.templates.get(key);
            let kept = copy.map(|c| tools::PaneChoice {
                id: "template",
                label: words::TEMPLATE.text(),
                value: match (&c.shared, c.in_part) {
                    (Some(_), _) => "imbrex",
                    (None, true) => "part",
                    (None, false) => "folder",
                }
                .into(),
                why_not: None,
            });
            let version = copy
                .and_then(|c| c.shared.as_ref())
                .map(|s| tools::PaneChoice {
                    id: "version",
                    label: words::VERSION.text(),
                    value: s.revision.to_string(),
                    why_not: None,
                });
            // its scale the solver's: dragged and dimensioned by its box
            // points
            let (id, label) = tools::insert::RESIZE_FREELY;
            return Some(tools::Pane {
                title: tools::label_of(name).text(),
                icon: "sketch-entity",
                editing: true,
                boxes: vec![],
                switches: vec![tools::PaneSwitch {
                    id,
                    label: label.text(),
                    on: e.free_scale,
                }],
                text: None,
                changed: self.sharing_changed().map(|value| tools::PaneText {
                    id: "changed",
                    label: words::WHAT_CHANGED.text(),
                    value,
                    waiting: words::WHAT_IS_NEW_IN_IT.text(),
                    why_not: None,
                }),
                choices: kept.into_iter().chain(version).collect(),
                warning: said.or(lost),
                note: e.free_scale.then(|| tools::insert::RESIZE_NOTE.into()),
                list: None,
                groups: vec![],
                click: None,
                tab: None,
            });
        }
        let EntitySource::Text {
            words, font, style, ..
        } = &e.source
        else {
            return None;
        };
        cad_drawing::fonts::list_in_background();
        // its font not here: the letters it keeps stand, Height, Rotation
        // and another font still work
        let missing = font_missing(font, style);
        let why = missing
            .as_ref()
            .map(|_| words::install_font_on_this_computer_to(&font).to_string());
        Some(tools::Pane {
            title: words::TEXT.text(),
            icon: "sketch-text",
            editing: true,
            boxes: vec![],
            switches: vec![],
            text: Some(tools::PaneText {
                id: "words",
                label: words::TEXT.text(),
                value: words.clone(),
                waiting: words::TYPE_THE_TEXT.text(),
                why_not: why.clone(),
            }),
            changed: None,
            choices: vec![
                tools::PaneChoice {
                    id: "font",
                    label: words::FONT.text(),
                    value: font.clone(),
                    why_not: None,
                },
                tools::PaneChoice {
                    id: "style",
                    label: words::STYLE.text(),
                    value: style.clone(),
                    why_not: why,
                },
            ],
            warning: missing.map(|m| words::m_install_it_to_change_the(&m)),
            note: None,
            list: None,
            groups: vec![],
            click: None,
            tab: None,
        })
    }

    /// The selected entity's values, as its pane shows them: a text's
    /// capitals' height and its rotation.
    fn entity_fields(&self) -> Vec<tools::Field> {
        let Some(e) = self.selected_entity() else {
            return vec![];
        };
        let at = self
            .model
            .point(e.base, PointPos::Start)
            .unwrap_or([0.0, 0.0]);
        // a template's copy: Rotation, Scale, then its variables, each its
        // value here or the template's
        if let EntitySource::Template { key, values, .. } = &e.source {
            let mut out = vec![
                tools::Field {
                    label: words::ROTATION,
                    kind: tools::FieldKind::Angle,
                    value: e.rotation,
                    locked: false,
                    at,
                },
                tools::Field {
                    label: words::SCALE,
                    kind: tools::FieldKind::Factor,
                    value: e.scale,
                    locked: false,
                    at,
                },
            ];
            if let Some(copy) = self.model.state.templates.get(key) {
                let text_of = |n: &str| -> Option<String> {
                    values.get(n).cloned().or_else(|| {
                        copy.variables
                            .iter()
                            .find(|v| v.name == n)
                            .map(|v| v.text.clone())
                    })
                };
                for v in &copy.variables {
                    out.push(tools::Field {
                        label: tools::label_of(&v.name),
                        kind: if v.text.contains('°') || v.text.contains("deg") {
                            tools::FieldKind::Angle
                        } else {
                            tools::FieldKind::Length
                        },
                        value: cad_core::expr::eval_variable(&v.name, &text_of).unwrap_or(0.0),
                        locked: false,
                        at,
                    });
                }
            }
            return out;
        }
        let EntitySource::Text { height, .. } = &e.source else {
            return vec![];
        };
        vec![
            tools::Field {
                label: words::HEIGHT,
                kind: tools::FieldKind::Length,
                value: *height,
                locked: false,
                at,
            },
            tools::Field {
                label: words::ROTATION,
                kind: tools::FieldKind::Angle,
                value: e.rotation,
                locked: false,
                at,
            },
        ]
    }

    /// The selected entity's value typed, kept: one
    /// `SetEntity`, one undo step. `false` when none of its values is typed.
    fn keep_entity_entry(&mut self) -> bool {
        if self.tool.is_some() || self.entry.is_none() {
            return false;
        }
        let Some(e) = self.selected_entity().cloned() else {
            return false;
        };
        if self.entry.as_ref().is_some_and(|en| en.value.is_blank()) {
            self.entry = None;
            return true;
        }
        if self
            .entry
            .as_ref()
            .is_some_and(|en| en.value.error.is_some())
            || self.refuse_entry()
        {
            return true;
        }
        let Some(mut en) = self.entry.take() else {
            return false;
        };
        let Ok(typed) = en.value.read(&Vars(&self.variables)) else {
            return true;
        };
        let v = typed.value();
        let op = match (en.field, &e.source) {
            // a template's copy: Rotation, Scale, then a value of its own
            // for a variable, its curves worked out again
            (0, EntitySource::Template { .. }) => SketchOp::SetEntity {
                id: e.id,
                source: None,
                local: None,
                bounds: None,
                rotation: Some(v),
                scale: None,
                free_scale: None,
                copy: None,
                construction: vec![],
                was: None,
            },
            (1, EntitySource::Template { .. }) => {
                if !(v.is_finite() && v > 0.0) {
                    self.entity_said = Some((e.id, words::ITS_SCALE_MUST_BE_MORE_THAN.into()));
                    return true;
                }
                SketchOp::SetEntity {
                    id: e.id,
                    source: None,
                    local: None,
                    bounds: None,
                    rotation: None,
                    scale: Some(v),
                    free_scale: None,
                    copy: None,
                    construction: vec![],
                    was: None,
                }
            }
            (n, EntitySource::Template { name, key, values }) => {
                let Some(copy) = self.model.state.templates.get(key) else {
                    return true;
                };
                let Some(var) = copy.variables.get(n - 2) else {
                    return true;
                };
                let mut values = values.clone();
                values.insert(var.name.clone(), format!("{v}"));
                match cad_sketch::template::place(copy, &values) {
                    Ok(p) => SketchOp::SetEntity {
                        id: e.id,
                        source: Some(EntitySource::Template {
                            name: name.clone(),
                            key: key.clone(),
                            values,
                        }),
                        local: Some(p.local),
                        bounds: Some(p.bounds),
                        rotation: None,
                        scale: None,
                        free_scale: None,
                        copy: None,
                        construction: p.construction,
                        was: None,
                    },
                    // it keeps the curves it had, and says why where the
                    // user is looking
                    Err(why) => {
                        self.say(why.clone(), true);
                        self.entity_said = Some((e.id, why.into()));
                        return true;
                    }
                }
            }
            (
                0,
                EntitySource::Text {
                    words,
                    font,
                    style,
                    height,
                },
            ) => {
                // its curves stay as lettered, scaled: no font is needed
                let made = height / e.scale;
                SketchOp::SetEntity {
                    id: e.id,
                    source: Some(EntitySource::Text {
                        words: words.clone(),
                        font: font.clone(),
                        style: style.clone(),
                        height: v,
                    }),
                    local: None,
                    bounds: None,
                    rotation: None,
                    scale: Some(v / made),
                    free_scale: None,
                    copy: None,
                    construction: vec![],
                    was: None,
                }
            }
            (1, _) => SketchOp::SetEntity {
                id: e.id,
                source: None,
                local: None,
                bounds: None,
                rotation: Some(v),
                scale: None,
                free_scale: None,
                copy: None,
                construction: vec![],
                was: None,
            },
            _ => return true,
        };
        self.entity_said = None;
        self.apply(words::edit_name(&e.name()), vec![op], AfterApply::Step);
        true
    }

    /// The selected text's words typed, kept: lettered
    /// anew at its height, one undo step. `false` when they are not typed.
    fn keep_entity_words(&mut self) -> bool {
        if self.tool.is_some() || self.words.is_none() {
            return false;
        }
        let Some(w) = self.words.take() else {
            return false;
        };
        let Some(e) = self.selected_entity().cloned() else {
            return true;
        };
        let EntitySource::Text {
            words,
            font,
            style,
            height,
        } = &e.source
        else {
            return true;
        };
        if w.text == *words {
            return true;
        }
        let (local, bounds) = match tools::text::lettered(letters, font, style, &w.text, *height) {
            Ok(Some(made)) => made,
            Ok(None) => {
                self.say(words::A_TEXT_HAS_WORDS_DELETE_TAKES, true);
                return true;
            }
            Err(why) => {
                self.say(why, true);
                return true;
            }
        };
        let op = SketchOp::SetEntity {
            id: e.id,
            source: Some(EntitySource::Text {
                words: w.text.clone(),
                font: font.clone(),
                style: style.clone(),
                height: *height,
            }),
            local: Some(local),
            bounds: Some(bounds),
            rotation: None,
            scale: Some(1.0),
            free_scale: None,
            copy: None,
            construction: vec![],
            was: None,
        };
        self.apply(words::edit_name(&e.name()), vec![op], AfterApply::Step);
        true
    }

    /// The selected text's font (its Regular) or style picked: lettered anew at its height, one undo step.
    fn set_entity_font(&mut self, name: &str, value: &str) -> Result<(), cad_words::Text> {
        let e = self
            .selected_entity()
            .cloned()
            .ok_or(cad_words::Text::from(words::SELECT_A_TEXT_FIRST))?;
        let EntitySource::Text {
            words,
            font,
            style,
            height,
        } = &e.source
        else {
            return Err(words::ONLY_A_TEXT_HAS_A_FONT.into());
        };
        let (new_font, new_style) = match name {
            "font" => (value.to_owned(), String::new()),
            _ => (font.clone(), value.to_owned()),
        };
        if new_font == *font && new_style == *style {
            return Ok(());
        }
        self.words = None;
        let (local, bounds) =
            tools::text::lettered(letters, &new_font, &new_style, words, *height)?
                .ok_or(cad_words::Text::from(words::A_TEXT_HAS_WORDS_DELETE_TAKES))?;
        let op = SketchOp::SetEntity {
            id: e.id,
            source: Some(EntitySource::Text {
                words: words.clone(),
                font: new_font,
                style: new_style,
                height: *height,
            }),
            local: Some(local),
            bounds: Some(bounds),
            rotation: None,
            scale: Some(1.0),
            free_scale: None,
            copy: None,
            construction: vec![],
            was: None,
        };
        self.apply(words::edit_name(&e.name()), vec![op], AfterApply::Step);
        Ok(())
    }

    /// The selected template's Resize freely switched: on, the solver finds its scale, so a box point dragged
    /// resizes it and a dimension between its box points drives it; off, its
    /// scale stays as it is now, and its dimensions that drove it measure
    /// instead, in the same undo step, as they could only over-define it.
    fn set_entity_free_scale(&mut self, value: &str) -> Result<(), cad_words::Text> {
        let e = self
            .selected_entity()
            .cloned()
            .ok_or(cad_words::Text::from(words::SELECT_A_SKETCH_ENTITY_FIRST))?;
        let on = tools::insert::switched(e.free_scale, value);
        if on == e.free_scale {
            return Ok(());
        }
        let mut ops = vec![SketchOp::SetEntity {
            id: e.id,
            source: None,
            local: None,
            bounds: None,
            rotation: None,
            scale: None,
            free_scale: Some(on),
            copy: None,
            construction: vec![],
            was: None,
        }];
        if !on {
            ops.extend(
                self.model
                    .state
                    .constraints
                    .iter()
                    .filter(|c| c.driving && c.kind.is_dimensional() && sizes(&e, c))
                    .map(|c| SketchOp::SetDriving {
                        constraint: c.id,
                        driving: false,
                    }),
            );
        }
        let what = if on {
            words::RESIZE_FREELY
        } else {
            words::LOCK_SCALE
        };
        let step = StepName::plain(format!("{}: {}", what.english(), e.name()));
        self.apply(step, ops, AfterApply::Step);
        Ok(())
    }

    /// Sketch ops applied as they are, one undo step (`debug.sketch_apply`).
    pub fn debug_apply(&mut self, ops: Vec<SketchOp>) {
        self.apply(words::DEBUG, ops, AfterApply::Step);
    }

    /// Explode Entities: each entity selected made plain
    /// curves of the sketch's own, joined where they meet, one undo step.
    pub fn explode_entities(&mut self) -> Result<(), cad_words::Text> {
        let mut ids: Vec<u32> = self
            .selection
            .iter()
            .filter_map(|i| i.geo())
            .filter_map(|g| self.model.entity_of(g).map(|e| e.id))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return Err(words::SELECT_A_TEXT_TO_EXPLODE.into());
        }
        self.entry = None;
        self.words = None;
        self.selection.clear();
        self.hover = None;
        let ops = ids
            .into_iter()
            .map(|id| SketchOp::ExplodeEntity { id })
            .collect();
        self.apply(words::EXPLODE_ENTITIES, ops, AfterApply::Step);
        Ok(())
    }

    /// What the running tool was given that is no sketch's own: Insert
    /// Sketch Entity's template and search, the Text tool's words. A
    /// drawing's sketch tool takes it along to the view it moves to
    /// ([`Self::take_given`]).
    pub fn given(&self) -> Given {
        Given {
            search: self.entity_search.clone(),
            font_search: self.font_search.clone(),
            words: self.words.as_ref().map(|w| w.text.clone()),
            template: self.tool.as_ref().and_then(|t| t.tool.template()).cloned(),
        }
    }

    /// What another sketch's tool was given, handed to this one's.
    pub fn take_given(&mut self, given: Given) {
        self.entity_search = given.search;
        self.font_search = given.font_search;
        if let (Some(words), Some(_)) = (given.words, &self.words) {
            self.words = Some(crate::text_field::TextField::new(words.clone(), false));
            let _ = self.tool_option("words", &words);
        }
        if let Some(t) = given.template {
            self.give_template(t);
        }
    }

    /// A template's copy read for the running tool (Insert Sketch Entity): whether it took it.
    pub fn give_template(&mut self, copy: cad_protocol::sketch::TemplateCopy) -> bool {
        let Some(t) = &mut self.tool else {
            return false;
        };
        if !t.tool.take_template(copy) {
            return false;
        }
        self.tool_event(ToolEvent::Move(self.cursor.unwrap_or([0.0, 0.0])));
        true
    }

    /// A choice made in the running tool's pane (`SketchTool::option`):
    /// the box clicks go into, an entry's ×, a switch.
    pub fn tool_option(&mut self, name: &str, value: &str) -> Result<(), cad_words::Text> {
        // a placed text's font or style picked: kept at once, one command for the tool and the text
        if self.tool.is_none() && matches!(name, "font" | "style") {
            return self.set_entity_font(name, value);
        }
        // a placed template's Resize freely
        if self.tool.is_none() && name == tools::insert::RESIZE_FREELY.0 {
            return self.set_entity_free_scale(value);
        }
        if self.tool.is_none()
            && name == "changed"
            && let Some((_, text)) = &mut self.sharing
        {
            *text = value.to_owned();
            return Ok(());
        }
        let Some(t) = &mut self.tool else {
            return Err(words::NO_TOOL_IS_RUNNING.into());
        };
        if !t.tool.option(name, value) {
            return Err(words::the_tool_takes_no_name_value(&name, &value));
        }
        self.tool_event(ToolEvent::Move(self.cursor.unwrap_or([0.0, 0.0])));
        Ok(())
    }

    /// The app could not do what the running tool asked of it (Save as
    /// Template's file not written): the tool says `why` in its pane. False:
    /// no tool is running, or it asks nothing of the app.
    pub fn tool_refused(&mut self, why: cad_words::Text) -> bool {
        let Some(t) = &mut self.tool else {
            return false;
        };
        if !t.tool.app_refused(why) {
            return false;
        }
        self.tool_event(ToolEvent::Move(self.cursor.unwrap_or([0.0, 0.0])));
        true
    }

    /// A click on a field in the running tool's pane: it is typed next,
    /// as Tab brings it.
    pub fn type_field(&mut self, field: usize) -> Result<(), cad_words::Text> {
        // a text's words typed are kept before a value is
        self.keep_entity_words();
        if self.entry.as_ref().is_some_and(|e| e.field != field) && self.keep_entity_entry() {
            if self.entry.is_some() {
                return Ok(());
            }
        }
        let Some(kind) = self.fields().get(field).map(|f| entry::kind_of(f.kind)) else {
            return Err(words::THE_TOOL_HAS_NO_SUCH_FIELD.into());
        };
        if self.entry.as_ref().is_some_and(|e| e.field == field) {
            return Ok(());
        }
        if self.entry.as_ref().is_some_and(|e| e.value.error.is_some()) || self.refuse_entry() {
            return Ok(());
        }
        if let Some(t) = &mut self.tool {
            t.focus = field;
        }
        self.entry = Some(Entry {
            field,
            value: ValueField::empty(kind, self.units),
        });
        Ok(())
    }

    /// The Text tool's words clicked in its pane: typed
    /// next, a field typed in kept as Tab keeps it.
    pub fn type_words(&mut self) -> Result<(), cad_words::Text> {
        if self.tool.is_some() && self.words_of != "words" {
            return self.type_row("words");
        }
        // a text selected: its words typed, all of them selected, what was typed in a value kept first
        if self.tool.is_none()
            && let Some(EntitySource::Text {
                words, font, style, ..
            }) = self.selected_entity().map(|e| e.source.clone())
        {
            if self.words.is_some() {
                return Ok(());
            }
            // its font not here: its words stand as lettered
            if font_missing(&font, &style).is_some() {
                return Err(words::install_font_on_this_computer_to_2(&font));
            }
            if self.entry.is_some() && !self.keep_entity_entry() {
                self.entry = None;
            }
            if self.entry.is_some() {
                return Ok(());
            }
            self.words = Some(crate::text_field::TextField::new(words, true));
            return Ok(());
        }
        if self.words.is_none() {
            return Err(words::THE_TOOL_TAKES_NO_WORDS.into());
        }
        if self.entry.as_ref().is_some_and(|e| e.value.error.is_some()) || self.refuse_entry() {
            return Ok(());
        }
        self.entry = None;
        Ok(())
    }

    /// A pattern made, opened in its pane again (its glyph
    /// double-clicked): `step` is its step, or a tie of it
    /// names it.
    pub fn edit_pattern(&mut self, step: GeoId) -> Result<(), cad_words::Text> {
        let tool = tools::pattern::PatternTool::editing(&self.model, step)
            .ok_or(cad_words::Text::from(words::THAT_IS_NO_SKETCH_PATTERN))?;
        let kind = match tool.kind() {
            tools::pattern::Kind::Linear => SketchTool::LinearPattern,
            tools::pattern::Kind::Circular => SketchTool::CircularPattern,
        };
        self.mode = EditMode::Select;
        self.entry = None;
        self.dim_edit = None;
        self.selection.clear();
        self.show_edited();
        self.tool = Some(ActiveTool {
            kind,
            tool: Box::new(tool),
            out: ToolOutput::default(),
            focus: 0,
        });
        self.tool_event(ToolEvent::Move(self.cursor.unwrap_or([0.0, 0.0])));
        Ok(())
    }

    /// A bridge kept, opened in the Bridge tool again (Edit Bridge): its ends, how they meet and its tensions read
    /// from it, OK putting the bridge made in its place.
    pub fn edit_bridge(&mut self, geo: GeoId) -> Result<(), cad_words::Text> {
        if self.read_only {
            return Err(words::THIS_SKETCH_IS_OPEN_TO_LOOK.into());
        }
        let state = self.space.as_ref().map_or(&*self.model.state, |s| &s.truth);
        tools::bridge::kept(state, geo)?;
        // the bridge it replaces out of the view while it runs, its control
        // points too, so the one being made is the one seen
        self.show_edited();
        let before = self.model.hidden_curves().to_vec();
        self.model
            .set_hidden(before.iter().copied().chain(std::iter::once(geo)));
        self.edit_hid = Some(before);
        // put back if the bridge cannot be read as it is (below)
        let mode = std::mem::replace(&mut self.mode, EditMode::Select);
        let selection = std::mem::take(&mut self.selection);
        self.entry = None;
        self.dim_edit = None;
        self.hover = None;
        self.tool = Some(ActiveTool {
            kind: SketchTool::Bridge,
            tool: Box::new(tools::bridge::BridgeTool::editing(geo)),
            out: ToolOutput::default(),
            focus: 0,
        });
        // it reads the bridge on its first event, and ends there if the
        // bridge it reads would not be this curve
        self.tool_event_now(ToolEvent::Move(self.cursor.unwrap_or([0.0, 0.0])));
        if self.tool.is_none() {
            (self.mode, self.selection) = (mode, selection);
            return Err(cad_words::sketch::tools_bridge::THIS_BRIDGE_WAS_RESHAPED.into());
        }
        Ok(())
    }

    /// What Edit Bridge hid, shown again: the tool is ending or making way.
    fn show_edited(&mut self) {
        if let Some(before) = self.edit_hid.take() {
            self.model.set_hidden(before);
        }
    }

    /// The bridge selected, alone, that Edit Bridge would open: none where
    /// the selection is not one curve that [`tools::bridge::kept`] takes.
    pub fn bridge_selected(&self) -> Option<GeoId> {
        let [SketchItem::Edge { geo }] = self.selection[..] else {
            return None;
        };
        let state = self.space.as_ref().map_or(&*self.model.state, |s| &s.truth);
        tools::bridge::kept(state, geo).is_ok().then_some(geo)
    }

    /// Whether any of the selection is a pattern's: a copy, an original
    /// or a step.
    pub fn pattern_selected(&self) -> bool {
        self.selection.iter().any(|i| match i {
            SketchItem::Edge { geo } => self.model.state.constraints.iter().any(|c| {
                c.kind == ConstraintKind::Pattern
                    && [Some(c.first), c.second, c.third]
                        .into_iter()
                        .flatten()
                        .any(|r| r.geo == *geo)
            }),
            _ => false,
        })
    }

    /// Brings in an item another part offers, by the name it is offered under,
    /// as a step called `name`: Undo takes it out again.
    pub fn bring_in(&mut self, item: ObjectName, name: impl Into<StepName>) {
        let name = name.into();
        if self.in_flight > 0 {
            self.held.push_back(Held::BringIn(item, name));
            return;
        }
        self.history.record(name.as_str(), self.model.state.clone());
        self.sent();
        self.outbox.push(Request::BringIn { item, name });
    }

    // -------------------------------------------------------------- undo

    pub fn undo(&mut self) {
        if self.in_flight > 0 {
            self.held.push_back(Held::Undo);
            return;
        }
        self.cancel_gesture();
        match self.history.undo(self.model.state.clone()) {
            Some((label, before)) => {
                self.set_state(before.clone());
                self.sent();
                self.outbox.push(Request::Apply {
                    name: words::undo_label(StepName::plain(&*label).said()).into(),
                    ops: vec![restore_op(&before)],
                    then: AfterApply::Restore,
                });
                self.say(words::undid_label(StepName::plain(label).said()), false);
            }
            None => self.say(words::NOTHING_TO_UNDO_IN_THIS_SKETCH, false),
        }
    }

    pub fn redo(&mut self) {
        if self.in_flight > 0 {
            self.held.push_back(Held::Redo);
            return;
        }
        self.cancel_gesture();
        match self.history.redo(self.model.state.clone()) {
            Some((label, after)) => {
                self.set_state(after.clone());
                self.sent();
                self.outbox.push(Request::Apply {
                    name: words::redo_label(StepName::plain(&*label).said()).into(),
                    ops: vec![restore_op(&after)],
                    then: AfterApply::Restore,
                });
                self.say(words::redid_label(StepName::plain(label).said()), false);
            }
            None => self.say(words::NOTHING_TO_REDO, false),
        }
    }

    /// Drops a gesture in progress without committing it (undo during a
    /// gesture undoes the last step and restarts the gesture).
    fn cancel_gesture(&mut self) {
        // an edit (Edit Bridge) goes whole, as Esc takes it: the curve it
        // replaces may go or move with the step
        if self.edit_hid.is_some() {
            self.end_tool();
        }
        self.entry = None;
        self.dim_edit = None;
        self.drag = None;
        let tol = self.pick_reach();
        if let Some(t) = &mut self.tool
            && t.busy()
        {
            t.out = Self::feed_tool(
                t,
                ToolEvent::Finish,
                &self.model,
                self.mods,
                self.snaps,
                self.construction,
                tol,
            );
        }
    }

    /// Escape, one layer at a time: the typed value, the gesture, the tool
    /// or mode, the selection. `false` when there was nothing to cancel.
    pub fn escape(&mut self) -> bool {
        // the search typed: left, what it narrows to staying
        if self.search_typing() {
            self.search = None;
            return true;
        }
        // a sketch entity's words typed: put back
        if self.tool.is_none() && self.words.take().is_some() {
            return true;
        }
        if let Some(e) = self.dim_edit.take() {
            if e.fresh {
                self.say(words::KEPT_THE_MEASURED_VALUE, false);
            }
            return true;
        }
        if let Some(a) = &mut self.dim_ahead {
            a.escaped = true;
            return true;
        }
        if let Some(e) = self.entry.take() {
            let field = e.field;
            self.tool_bound.retain(|(i, ..)| *i != field);
            self.tool_event(ToolEvent::SetField {
                index: field,
                value: None,
            });
            return true;
        }
        // one Esc puts the tool down, its gesture ended as Esc ends it: a chain of lines took
        // two, the first ending the chain alone
        if self.tool.is_some() {
            if self.tool.as_ref().is_some_and(|t| t.busy()) {
                self.tool_event_now(ToolEvent::Cancel);
            }
            self.end_tool();
            return true;
        }
        match &self.mode {
            EditMode::Dimension { picked } | EditMode::Relation { picked, .. }
                if !picked.is_empty() =>
            {
                let mode = match self.mode.clone() {
                    EditMode::Dimension { .. } => EditMode::Dimension { picked: vec![] },
                    EditMode::Relation { relation, .. } => EditMode::Relation {
                        relation,
                        picked: vec![],
                    },
                    m => m,
                };
                self.mode = mode;
                self.selection.clear();
                return true;
            }
            EditMode::Dimension { .. }
            | EditMode::Relation { .. }
            | EditMode::Project
            | EditMode::Intersect { .. } => {
                self.mode = EditMode::Select;
                self.project_hover = None;
                return true;
            }
            EditMode::Select => {}
        }
        if !self.selection.is_empty() {
            self.selection.clear();
            return true;
        }
        if !self.findings.is_empty() {
            self.findings.clear();
            return true;
        }
        false
    }

    /// Show Control Points (Show Spline Control Polygon): the
    /// selected splines' poles as handles, to drag.
    pub fn show_control_points(&mut self) -> Result<(), cad_words::Text> {
        // shown, with every leg of its control polygon a line: one shown before it had them takes this again
        // for its legs
        let legs = self.model.control_legs();
        let shown: Vec<GeoId> = self
            .model
            .control_points()
            .into_iter()
            .filter(|(g, poles)| legs.values().filter(|(c, _)| c == g).count() + 1 >= poles.len())
            .map(|(g, _)| g)
            .collect();
        let ops: Vec<SketchOp> = self
            .selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Edge { geo } => Some(*geo),
                _ => None,
            })
            .filter(|geo| {
                geo.0 >= 0
                    && !shown.contains(geo)
                    && matches!(
                        self.model.geometry(*geo).map(|g| &g.geometry),
                        Some(Geometry::BSpline { .. })
                    )
            })
            .map(|geo| SketchOp::ShowControlPoints { geo })
            .collect();
        if ops.is_empty() {
            return Err(words::SELECT_A_SPLINE_WHOSE_CONTROL_POINTS.into());
        }
        self.leave_tool();
        self.apply(words::SHOW_CONTROL_POINTS, ops, AfterApply::Step);
        Ok(())
    }

    /// The selected control points, by curve, the curves last first (a
    /// reshape renumbers what follows the curve's handles).
    fn selected_control_points(&self) -> Vec<(GeoId, Vec<usize>)> {
        let mut out: Vec<(GeoId, Vec<usize>)> = Vec::new();
        for item in &self.selection {
            let SketchItem::Point {
                geo,
                pos: PointPos::Mid,
            } = *item
            else {
                continue;
            };
            let Some((curve, pole)) = control_points::pole_of(&self.model.state, geo) else {
                continue;
            };
            match out.iter_mut().find(|(c, _)| *c == curve) {
                Some((_, poles)) => poles.push(pole),
                None => out.push((curve, vec![pole])),
            }
        }
        out.sort_by_key(|c| std::cmp::Reverse(c.0));
        out
    }

    /// The curves selected (or whose control points are) that are
    /// B-splines of the sketch.
    fn selected_curves(&self) -> Vec<GeoId> {
        let mut out: Vec<GeoId> = self
            .selection
            .iter()
            .filter_map(|i| match *i {
                SketchItem::Edge { geo } => Some(geo),
                // a 3D sketch's curve, by its end, as its control points
                SketchItem::Point { geo, .. } if self.space.is_some() => {
                    Some(control_points::pole_of(&self.model.state, geo).map_or(geo, |(c, _)| c))
                }
                SketchItem::Point { geo, .. } => {
                    control_points::pole_of(&self.model.state, geo).map(|(c, _)| c)
                }
                SketchItem::Constraint { .. } => None,
            })
            .filter(|g| {
                g.0 >= 0
                    && self
                        .model
                        .geometry(*g)
                        .is_some_and(|i| Nurbs::of(&i.geometry).is_some())
            })
            .collect();
        out.sort_by(|a, b| b.cmp(a));
        out.dedup();
        out
    }

    /// Sends a reshape of curves (each with what changes it, made to the
    /// curve as it shows) as one step, saying how far the shape moved when it
    /// did. In a 3D sketch each changes where the curve is in space
    /// (`control_points::reshape_in_space`): made to the
    /// view's flat copy, a curve and its control points came out another
    /// shape.
    fn reshape_curves(
        &mut self,
        name: impl Into<StepName>,
        curves: Vec<(GeoId, Reshape)>,
    ) -> Result<(), cad_words::Text> {
        let name = name.into();
        let refused = || words::name_the_curve_is_not_a(name.said());
        let mut moved: f64 = 0.0;
        // each curve where the ones before it left it
        let now = |remap: &[Option<GeoId>], g: GeoId| {
            usize::try_from(g.0)
                .ok()
                .and_then(|i| remap.get(i).copied().flatten())
        };
        let op = if let Some(sp) = &self.space {
            let mut state = sp.truth.clone();
            let mut at: Vec<Option<GeoId>> = (0..state.geometry.len())
                .map(|i| Some(GeoId(i as i32)))
                .collect();
            for (curve, change) in &curves {
                let here = now(&at, *curve).ok_or_else(refused)?;
                let (next, remap, by) =
                    control_points::reshape_in_space(&state, here, change).ok_or_else(refused)?;
                at = at.iter().map(|g| g.and_then(|g| now(&remap, g))).collect();
                state = next;
                moved = moved.max(by);
            }
            control_points::restore_in_space(state)
        } else {
            let mut state = self.model.state.clone();
            let mut at: Vec<Option<GeoId>> = (0..state.geometry.len())
                .map(|i| Some(GeoId(i as i32)))
                .collect();
            for (curve, change) in &curves {
                let here = now(&at, *curve).ok_or_else(refused)?;
                let new = state
                    .geometry
                    .get(here.0 as usize)
                    .and_then(|g| Nurbs::of(&g.geometry))
                    .and_then(|c| change(&c))
                    .ok_or_else(refused)?;
                moved = moved.max(control_points::moved_by(&self.model, *curve, &new));
                let (next, remap) =
                    control_points::reshape_mapped(&state, here, &new).ok_or_else(refused)?;
                at = at.iter().map(|g| g.and_then(|g| now(&remap, g))).collect();
                state = next;
            }
            control_points::restore(state)
        };
        self.end_tool();
        self.selection.clear();
        self.hover = None;
        let said = name.said();
        self.apply(name, vec![op], AfterApply::Step);
        if moved > 1e-6 {
            self.say(
                words::name_the_curve_moved_by_up(self.units.show(moved, Quantity::Length), said),
                false,
            );
        }
        Ok(())
    }

    /// Delete on control points: each goes, its curve
    /// keeping its shape as far as it can ([`Nurbs::without_pole`]).
    pub fn delete_control_points(&mut self) -> Result<(), cad_words::Text> {
        let picked = self.selected_control_points();
        if picked.is_empty() {
            return Err(words::SELECT_THE_CONTROL_POINTS_TO_DELETE.into());
        }
        let mut curves: Vec<(GeoId, Reshape)> = Vec::new();
        for (curve, mut poles) in picked {
            let Some(old) = self
                .model
                .geometry(curve)
                .and_then(|g| Nurbs::of(&g.geometry))
            else {
                continue;
            };
            poles.sort_unstable();
            poles.dedup();
            let change = move |c: &Nurbs| {
                poles
                    .iter()
                    .rev()
                    .try_fold(c.clone(), |c, i| c.without_pole(*i))
            };
            change(&old).ok_or(cad_words::Text::from(words::A_CURVE_KEEPS_ITS_ENDS_AND))?;
            curves.push((curve, Box::new(change)));
        }
        self.reshape_curves(words::DELETE_CONTROL_POINT, curves)
    }

    /// The degree of the selected curves: raised exactly,
    /// lowered approximately (saying how far it moved), a step at a time.
    pub fn set_curve_degree(&mut self, degree: usize) -> Result<(), cad_words::Text> {
        if !cad_sketch::spline::DEGREES.contains(&degree) {
            return Err(words::a_curves_degree_is_start_to(
                &(cad_sketch::spline::DEGREES.end()),
                &(cad_sketch::spline::DEGREES.start()),
            ));
        }
        let selected = self.selected_curves();
        if selected.is_empty() {
            return Err(words::SELECT_A_CURVE_TO_CHANGE_ITS.into());
        }
        let mut curves: Vec<(GeoId, Reshape)> = Vec::new();
        for curve in selected {
            let Some(old) = self
                .model
                .geometry(curve)
                .and_then(|g| Nurbs::of(&g.geometry))
            else {
                continue;
            };
            let change = move |c: &Nurbs| {
                let mut c = c.clone();
                while c.degree != degree {
                    c = if c.degree < degree {
                        c.elevated()
                    } else {
                        c.lowered()
                    }?;
                }
                Some(c)
            };
            change(&old).ok_or(cad_words::Text::from(
                words::THAT_CURVE_CANNOT_TAKE_THAT_DEGREE,
            ))?;
            curves.push((curve, Box::new(change)));
        }
        self.reshape_curves(words::degree_degree(&degree), curves)
    }

    /// One degree more or less on the selected curves.
    pub fn step_curve_degree(&mut self, up: bool) -> Result<(), cad_words::Text> {
        let curves = self.selected_curves();
        let Some(degree) = curves
            .first()
            .and_then(|g| self.model.geometry(*g))
            .and_then(|g| Nurbs::of(&g.geometry))
            .map(|n| n.degree)
        else {
            return Err(words::SELECT_A_CURVE_TO_CHANGE_ITS.into());
        };
        let next = if up {
            degree + 1
        } else {
            degree.saturating_sub(1)
        };
        self.set_curve_degree(next)
    }

    /// Shows the curvature comb of the selected curves, or hides it when
    /// they all show it.
    pub fn toggle_combs(&mut self) -> Result<(), cad_words::Text> {
        let curves = self.selected_curves();
        if curves.is_empty() {
            return Err(words::SELECT_A_SPLINE_OR_CURVE_TO.into());
        }
        if curves.iter().all(|g| self.combs.contains(g)) {
            for g in curves {
                self.combs.remove(&g);
            }
        } else {
            self.combs.extend(curves);
        }
        Ok(())
    }

    /// The combs to draw: per curve, its teeth (base, tip) in sketch
    /// units. One scale for them all, so that two combs meeting at a joint
    /// say whether the curvature carries on (G2): the longest tooth a
    /// quarter of the size of the curves combed at the middle of the scale
    /// slider, eight times that at its end; the density slider gives 4 to
    /// 64 teeth a span. Worked out again only when a combed curve or a
    /// slider changes.
    pub fn comb_teeth(&self) -> Arc<Teeth> {
        if let Some(sp) = &self.space {
            return Arc::new(space_comb_teeth(
                sp,
                &self.combs,
                self.comb_scale,
                self.comb_density,
            ));
        }
        let key: CombKey = (
            self.combs
                .iter()
                .filter_map(|g| self.model.geometry(*g))
                .map(|g| g.geometry.clone())
                .collect(),
            self.comb_scale,
            self.comb_density,
        );
        let mut cache = self.comb_cache.borrow_mut();
        if let Some((k, teeth)) = cache.as_ref()
            && *k == key
        {
            return teeth.clone();
        }
        let teeth = Arc::new(comb_teeth(&key));
        *cache = Some((key, teeth.clone()));
        teeth
    }

    /// The degree of the one curve selected, for the panel.
    pub fn selected_curve_degree(&self) -> Option<usize> {
        match self.selected_curves().as_slice() {
            [g] => self
                .model
                .geometry(*g)
                .and_then(|i| Nurbs::of(&i.geometry))
                .map(|n| n.degree),
            _ => None,
        }
    }

    // ------------------------------------------------------------ checks

    /// What to draw for the findings: each curve concerned, and a ring
    /// `ring` sketch units round each place (the views draw them in the
    /// warning colour).
    pub fn finding_shapes(&self, ring: f64) -> Vec<Geometry> {
        let mut out: Vec<Geometry> = vec![];
        let mut lit: Vec<GeoId> = vec![];
        for f in &self.findings {
            for geo in &f.curves {
                if lit.contains(geo) {
                    continue;
                }
                lit.push(*geo);
                if let Some(item) = self.model.geometry(*geo) {
                    out.push(item.geometry.clone());
                }
            }
            out.push(Geometry::Circle {
                center: f.at,
                radius: ring,
            });
        }
        out
    }

    /// Check Sketch: what in the profile a feature would
    /// trip on, marked in the view and said in the status bar.
    pub fn check_sketch(&mut self) {
        self.leave_tool();
        self.findings = cad_sketch::check::check(&self.model, self.tolerance());
        if self.findings.is_empty() {
            self.say(words::CHECK_SKETCH_NO_PROBLEMS_FOUND, false);
        } else {
            let summary = cad_sketch::check::summary(&self.findings);
            self.say(words::check_sketch_summary_marked_in_the(summary), true);
        }
    }

    /// Whether Exit Sketch may leave: it stops once for
    /// what it finds (marked, said), and leaves the next time if nothing
    /// changed: the user has seen them.
    pub fn exit_check(&mut self) -> bool {
        if self.read_only {
            return true;
        }
        if !self.findings.is_empty() {
            return true;
        }
        let found = cad_sketch::check::on_exit(&self.model, self.tolerance());
        if found.is_empty() {
            return true;
        }
        let summary = cad_sketch::check::summary(&found);
        self.findings = found;
        self.leave_tool();
        self.say(words::the_sketch_has_summary_marked_exit(summary), true);
        false
    }

    /// Find Intersections: a point where curves cross,
    /// held on both, among the curves selected (and what they cross) or
    /// all of them, the model's the sketch holds included. One undo step;
    /// Trim and the relations take the points from there.
    pub fn find_intersections(&mut self) {
        self.leave_tool();
        let among: Vec<GeoId> = self
            .selection
            .iter()
            .filter_map(|i| match i {
                SketchItem::Edge { geo } => Some(*geo),
                _ => None,
            })
            .collect();
        let found = cad_sketch::check::intersections(&self.model, &among);
        if found.is_empty() {
            self.say(words::FIND_INTERSECTIONS_NO_CURVES_CROSS, false);
            return;
        }
        let mut ops = vec![];
        let mut holds = vec![];
        for (i, c) in found.iter().enumerate() {
            ops.push(SketchOp::AddGeometry {
                geometry: Geometry::Point { at: c.at },
                construction: false,
            });
            let point = cad_sketch::autoconstrain::at(
                cad_protocol::sketch::pending_geo(i),
                PointPos::Start,
            );
            for curve in [c.a, c.b] {
                holds.push(cad_sketch::autoconstrain::constraint(
                    ConstraintKind::PointOnCurve,
                    &[point, cad_sketch::autoconstrain::edge(curve)],
                    None,
                ));
            }
        }
        ops.extend(holds);
        let n = found.len();
        self.apply(words::FIND_INTERSECTIONS, ops, AfterApply::Step);
        self.say(words::find_intersections_n_points_where_curves(&n), false);
    }

    // -------------------------------------------------------------- keys

    /// A click anywhere confirms what is being typed (for every input):
    /// a dimension's new value is applied. One it cannot take (not a
    /// value, a length of none) goes, the dimension keeping its value
    /// and the status bar saying why: the field never stays open while
    /// the click selects or draws under it. A tool's typed field
    /// already holds as it is typed. `true` if something changed.
    pub fn commit_typing(&mut self) -> bool {
        // the search typed: what it narrows to stays
        if self.search.take().is_some() {
            return true;
        }
        // a sketch entity's value or words typed, kept as Enter keeps them
        if self.keep_entity_words() {
            return true;
        }
        if self.keep_entity_entry() {
            return true;
        }
        if self.dim_edit.is_some() {
            self.commit_dim_edit();
            if let Some(e) = self.dim_edit.take() {
                // why alone: that the dimension kept its value is in view
                let why = e.field.error.unwrap_or_else(|| words::NOT_A_VALUE.into());
                self.say(why, true);
            }
            return true;
        }
        false
    }

    /// Whether typing goes to a field now (keys that would otherwise run
    /// commands, like `L`, stay out of the keymap).
    /// A value typed while Automode Dimension's picks follow the pointer
    /// (`DimAhead`): the dimension placed where the pointer is, as a click
    /// there places it, `c` the first of its value. `false` when nothing
    /// waits to be placed.
    fn type_ahead_dimension(&mut self, c: char) -> bool {
        let EditMode::Dimension { picked } = &self.mode else {
            return false;
        };
        let Some(cursor) = self.cursor else {
            return false;
        };
        if self.dim_edit.is_some()
            || !placeable(&self.model, picked)
            || dimension::plan_to(&self.model, picked, cursor, &self.dim_rims).is_err()
        {
            return false;
        }
        let picked = picked.clone();
        self.dim_ahead = Some(DimAhead {
            text: cad_words::kept_number(&c.to_string()).into_owned(),
            ..Default::default()
        });
        self.dimension_click(picked, None, cursor);
        true
    }

    pub fn typing(&self) -> bool {
        self.dim_edit.is_some()
            || self.entry.is_some()
            || self.dim_ahead.is_some()
            || self.words_typing()
            || self.search_typing()
    }

    /// Keys go to Insert Sketch Entity's search: clicked into, and none of
    /// the tool's fields typed in.
    pub fn search_typing(&self) -> bool {
        self.entry.is_none()
            && self.dim_edit.is_none()
            && match &self.search {
                Some((SearchOf::Entity, _)) => self.tool_kind() == Some(SketchTool::InsertEntity),
                // the font list is open while its search is
                Some((SearchOf::Font, _)) => true,
                None => false,
            }
    }

    /// Whether `of`'s search takes the keys.
    pub fn searching(&self, of: SearchOf) -> bool {
        self.search_typing() && self.search.as_ref().is_some_and(|(w, _)| *w == of)
    }

    /// A search's text as it stands.
    fn search_text(&mut self, of: SearchOf) -> &mut String {
        match of {
            SearchOf::Entity => &mut self.entity_search,
            SearchOf::Font => &mut self.font_search,
        }
    }

    /// `of`'s search clicked into: it goes on from what it holds, a value
    /// being typed kept first.
    pub fn begin_search(&mut self, of: SearchOf) {
        self.commit_typing();
        self.entry = None;
        let text = self.search_text(of).clone();
        self.search = Some((of, crate::text_field::TextField::new(text, false)));
    }

    /// A key the search takes while it is typed in (`TextField::key`),
    /// the list narrowed as it changes: `false` for any other.
    fn search_key(&mut self, key: &str, m: crate::text_field::KeyMods) -> bool {
        if !self.search_typing() {
            return false;
        }
        let Some((of, f)) = self.search.as_mut() else {
            return false;
        };
        if !f.key(key, None, m) {
            return false;
        }
        let (of, text) = (*of, f.text.clone());
        *self.search_text(of) = text;
        true
    }

    /// Keys go to the Text tool's words: it runs and none of its fields is
    /// typed in.
    pub fn words_typing(&self) -> bool {
        self.words.is_some()
            && self.search.is_none()
            && self.entry.is_none()
            && self.dim_edit.is_none()
            && (self.tool.is_some() || self.selected_entity().is_some())
    }

    /// Keys go to the pane's row of words `id`.
    pub fn typing_row(&self, id: &str) -> bool {
        self.words_typing() && self.words_of == id
    }

    /// The selected copy's What changed, while it is saved to Imbrex.
    fn sharing_changed(&self) -> Option<String> {
        let (of, text) = self.sharing.as_ref()?;
        (self.selected_entity()?.id == *of).then(|| text.clone())
    }

    /// The pane's row of words `id` typed next, what it says selected.
    pub fn type_row(&mut self, id: &'static str) -> Result<(), cad_words::Text> {
        let row = self.pane().and_then(|p| match id {
            "changed" => p.changed,
            _ => p.text,
        });
        let row = row.ok_or(words::THE_TOOL_TAKES_NO_WORDS)?;
        if self.typing_row(id) {
            return Ok(());
        }
        self.entry = None;
        self.words = Some(crate::text_field::TextField::new(row.value, true));
        self.words_of = id;
        Ok(())
    }

    /// Save as Template's name made `name`, as if it was typed.
    pub fn name_template(&mut self, name: &str) -> Result<(), cad_words::Text> {
        self.tool_option("words", name)?;
        if self.words_of == "words" {
            self.words = Some(crate::text_field::TextField::new(name.to_owned(), false));
        }
        Ok(())
    }

    /// The selected copy's template saved to Imbrex next: what changed is
    /// typed first.
    pub fn begin_sharing(&mut self) -> Result<(), cad_words::Text> {
        let id = self
            .selected_entity()
            .map(|e| e.id)
            .ok_or(words::THAT_IS_NOT_A_COPY_OF)?;
        self.sharing = Some((id, String::new()));
        self.type_row("changed")
    }

    pub fn end_sharing(&mut self) {
        if self.sharing.take().is_some() && self.words_of == "changed" {
            self.words = None;
            self.words_of = "words";
        }
    }

    /// The words changed: the tool is handed them and shows them anew.
    fn words_changed(&mut self) {
        let words = self
            .words
            .as_ref()
            .map(|w| w.text.clone())
            .unwrap_or_default();
        let _ = self.tool_option(self.words_of, &words);
    }

    /// A key the Text tool's words take (`TextField::key`), while they are
    /// typed in: `false` for any other.
    fn words_key(&mut self, key: &str, m: crate::text_field::KeyMods) -> bool {
        if !self.words_typing() {
            return false;
        }
        let Some(w) = self.words.as_mut() else {
            return false;
        };
        let was = w.text.clone();
        if !w.key(key, None, m) {
            return false;
        }
        if self.words.as_ref().is_some_and(|w| w.text != was) {
            self.words_changed();
        }
        true
    }

    /// The fields the active tool offers right now, else the selected
    /// sketch entity's.
    pub fn fields(&self) -> Cow<'_, [tools::Field]> {
        // a typed length or angle is read on a plane: none to read it on
        // here; a number or a share is read anywhere (the Bridge's tensions)
        let measured =
            |f: &tools::Field| matches!(f.kind, tools::FieldKind::Length | tools::FieldKind::Angle);
        if self
            .space
            .as_ref()
            .is_some_and(|sp| sp.lens.plane.is_none())
            && self
                .tool
                .as_ref()
                .is_none_or(|t| t.out.fields.iter().any(measured))
        {
            return Cow::Borrowed(&[]);
        }
        match &self.tool {
            Some(t) if t.busy() || t.tool.fields_idle() => Cow::Borrowed(&t.out.fields),
            Some(_) => Cow::Borrowed(&[]),
            None => Cow::Owned(self.entity_fields()),
        }
    }

    /// A typed character. Returns whether it was used.
    pub fn type_char(&mut self, c: char) -> bool {
        if self.read_only && !self.typing() {
            return false;
        }
        if let Some(e) = &mut self.dim_edit {
            e.field.type_char(c);
            return true;
        }
        if let Some(a) = &mut self.dim_ahead {
            a.text.push_str(&cad_words::kept_number(&c.to_string()));
            return true;
        }
        // the search takes every character, digits too
        if self.search_typing() {
            if let Some((of, f)) = self.search.as_mut() {
                f.insert(&c.to_string());
                let (of, text) = (*of, f.text.clone());
                *self.search_text(of) = text;
            }
            return true;
        }
        // the Text tool's words take every character, digits too
        if self.words_typing() {
            if let Some(w) = self.words.as_mut() {
                w.insert(&c.to_string());
            }
            self.words_changed();
            return true;
        }
        if entry::starts_value(c) && self.type_ahead_dimension(c) {
            return true;
        }
        if self.fields().is_empty() {
            return false;
        }
        match &mut self.entry {
            Some(e) => e.value.type_char(c),
            None if entry::starts_value(c) => {
                let field = self.tool.as_ref().map(|t| t.focus).unwrap_or(0);
                let kind = self
                    .fields()
                    .get(field)
                    .map(|f| entry::kind_of(f.kind))
                    .unwrap_or_default();
                self.entry = Some(Entry {
                    field,
                    value: ValueField::starting(c, kind, self.units),
                });
            }
            None => return false,
        }
        self.preview_entry();
        true
    }

    pub fn backspace(&mut self) -> bool {
        if let Some(e) = &mut self.dim_edit {
            e.field.backspace();
            return true;
        }
        if self.words_key("backspace", Default::default())
            || self.search_key("backspace", Default::default())
        {
            return true;
        }
        if let Some(a) = &mut self.dim_ahead {
            a.text.pop();
            return true;
        }
        let Some(e) = &mut self.entry else {
            return false;
        };
        e.value.backspace();
        self.preview_entry();
        true
    }

    /// Tab: keep the typed value and move to the next field.
    pub fn tab(&mut self) -> bool {
        self.tab_to(true)
    }

    /// Tab, or Shift-Tab back: keep the typed value and
    /// move to the next field, or to the one before.
    pub fn tab_to(&mut self, forward: bool) -> bool {
        if self.dim_edit.is_some() {
            return true;
        }
        // the search left for the tool's values
        if self.search_typing() {
            self.search = None;
        }
        // a sketch entity's words kept, then its values typed in turn, a
        // value kept as it is left
        if self.tool.is_none() && self.selected_entity().is_some() {
            let n = self.fields().len();
            if n == 0 {
                return false;
            }
            let next = match &self.entry {
                None => {
                    self.keep_entity_words();
                    if forward { 0 } else { n - 1 }
                }
                Some(e) => {
                    let current = e.field;
                    if !self.keep_entity_entry() || self.entry.is_some() {
                        return true;
                    }
                    if forward {
                        (current + 1) % n
                    } else {
                        (current + n - 1) % n
                    }
                }
            };
            let kind = self
                .fields()
                .get(next)
                .map(|f| entry::kind_of(f.kind))
                .unwrap_or_default();
            self.entry = Some(Entry {
                field: next,
                value: ValueField::empty(kind, self.units),
            });
            return true;
        }
        let n = self.fields().len();
        // the Text tool's words, then its fields, then the words again
        if self.words.is_some() && n > 0 {
            let back = match &self.entry {
                None => None,
                Some(e) => Some(if forward {
                    e.field + 1 == n
                } else {
                    e.field == 0
                }),
            };
            match back {
                None => {
                    let next = if forward { 0 } else { n - 1 };
                    if let Some(t) = &mut self.tool {
                        t.focus = next;
                    }
                    let kind = self
                        .fields()
                        .get(next)
                        .map(|f| entry::kind_of(f.kind))
                        .unwrap_or_default();
                    self.entry = Some(Entry {
                        field: next,
                        value: ValueField::empty(kind, self.units),
                    });
                    return true;
                }
                Some(true) => {
                    if self.entry.as_ref().is_some_and(|e| e.value.error.is_some())
                        || self.refuse_entry()
                    {
                        return true;
                    }
                    self.entry = None;
                    return true;
                }
                Some(false) => {}
            }
        }
        if n == 0 || self.entry.is_none() {
            // a tool that Tab turns something of while nothing is typed: the
            // Bridge, how the end to be placed, else the end nearest the
            // pointer, meets; its values are typed from
            // its pane, Tab then going through them
            if self
                .tool
                .as_mut()
                .is_some_and(|t| t.tool.option("meet", "next"))
            {
                self.tool_event(ToolEvent::Move(self.cursor.unwrap_or([0.0, 0.0])));
                return true;
            }
            if n == 0 {
                return false;
            }
        }
        let current = self
            .entry
            .as_ref()
            .map(|e| e.field)
            .or(self.tool.as_ref().map(|t| t.focus))
            .unwrap_or(0);
        if self.entry.as_ref().is_some_and(|e| e.value.error.is_some()) || self.refuse_entry() {
            return true;
        }
        let next = if forward {
            (current + 1) % n
        } else {
            (current + n - 1) % n
        };
        if let Some(t) = &mut self.tool {
            t.focus = next;
        }
        let kind = self
            .fields()
            .get(next)
            .map(|f| entry::kind_of(f.kind))
            .unwrap_or_default();
        self.entry = Some(Entry {
            field: next,
            value: ValueField::empty(kind, self.units),
        });
        true
    }

    /// Forward delete (⌦) while a value is typed: the field's, never
    /// the sketch's Delete. `false` when nothing is typed.
    pub fn delete_forward(&mut self) -> bool {
        if let Some(e) = &mut self.dim_edit {
            e.field.delete_forward();
            return true;
        }
        if self.words_key("delete", Default::default())
            || self.search_key("delete", Default::default())
        {
            return true;
        }
        let Some(e) = &mut self.entry else {
            return false;
        };
        e.value.delete_forward();
        self.preview_entry();
        true
    }

    /// The ⌘ keys a value being typed takes from the sketch
    /// (`ValueField::cmd_key`): ⌘A selects its text, ⌘Z
    /// and ⌘⇧Z undo and redo the typing, never the sketch's last step.
    /// `false` when nothing is typed, or for a key the keymap's.
    pub fn typing_cmd_key(&mut self, key: &str, shift: bool) -> bool {
        if let Some(e) = &mut self.dim_edit {
            return e.field.cmd_key(key, shift);
        }
        if self.words_typing() {
            let m = crate::text_field::KeyMods {
                cmd: true,
                shift,
                ..Default::default()
            };
            return self.words_key(key, m);
        }
        if self.search_typing() {
            let m = crate::text_field::KeyMods {
                cmd: true,
                shift,
                ..Default::default()
            };
            return self.search_key(key, m);
        }
        let Some(e) = &mut self.entry else {
            return false;
        };
        if !e.value.cmd_key(key, shift) {
            return false;
        }
        self.preview_entry();
        true
    }

    /// The caret's keys in the value being typed, a dimension's or a
    /// tool's field (`ValueField::caret_key`); a tool's
    /// previews what it comes to once its text changed. `false` with
    /// nothing typed or another key.
    pub fn caret_key(&mut self, key: &str, m: crate::text_field::KeyMods) -> bool {
        if self.words_key(key, m) || self.search_key(key, m) {
            return true;
        }
        let dimension = self.dim_edit.is_some();
        let Some(f) = self.typed_field() else {
            return false;
        };
        let was = f.text().to_owned();
        if !f.caret_key(key, m) {
            return false;
        }
        if !dimension && f.text() != was {
            self.preview_entry();
        }
        true
    }

    /// The field being typed, a dimension's or a tool's, for a press in
    /// its box to put the caret where it lands (`field_mouse`).
    pub fn typed_text_mut(&mut self) -> Option<&mut crate::text_field::TextField> {
        self.typed_field().map(|f| &mut f.edit)
    }

    /// The value being typed, a dimension's or a tool's field, to read.
    pub fn typed_value(&self) -> Option<&ValueField> {
        match (&self.dim_edit, &self.entry) {
            (Some(d), _) => Some(&d.field),
            (None, Some(e)) => Some(&e.value),
            (None, None) => None,
        }
    }

    /// A variable picked from the list under the value being typed
    /// (`variable_list`): its name in place of what was typed of it
    /// (`word`, bytes); a tool's field previews it as typing does.
    pub fn complete_typed(&mut self, word: std::ops::Range<usize>, name: &str) -> bool {
        let Some(f) = self.typed_field() else {
            return false;
        };
        f.complete(word, name);
        if self.dim_edit.is_none() {
            self.preview_entry();
        }
        true
    }

    /// The value being typed, a dimension's or a tool's field.
    fn typed_field(&mut self) -> Option<&mut ValueField> {
        match (&mut self.dim_edit, &mut self.entry) {
            (Some(d), _) => Some(&mut d.field),
            (None, Some(e)) => Some(&mut e.value),
            (None, None) => None,
        }
    }

    /// ⌘C, or ⌘X with `cut`, while a value is typed: its selected text
    /// (cut from it). `None` with nothing typed or selected.
    pub fn field_copy(&mut self, cut: bool) -> Option<String> {
        let f = self.typed_field()?;
        let text = if cut { f.cut() } else { f.copied() };
        if cut && text.is_some() {
            self.preview_entry();
        }
        text
    }

    /// ⌘V while a value is typed: `text` typed into it. `false` with
    /// nothing typed.
    pub fn field_paste(&mut self, text: &str) -> bool {
        let Some(f) = self.typed_field() else {
            return false;
        };
        f.paste(text);
        self.preview_entry();
        true
    }

    /// Enter: apply the typed value (a dimension's, or place the point).
    pub fn enter(&mut self) -> bool {
        if self.dim_edit.is_some() {
            self.commit_dim_edit();
            return true;
        }
        // the search typed: left, the list narrowed
        if self.search_typing() {
            self.search = None;
            return true;
        }
        // a sketch entity's words or value typed: kept
        if self.keep_entity_words() || self.keep_entity_entry() {
            return true;
        }
        if let Some(a) = &mut self.dim_ahead {
            a.enter = true;
            return true;
        }
        // Intersection Curve waiting for picks: Enter crosses every body
        if let EditMode::Intersect { part } = self.mode.clone() {
            self.mode = EditMode::Select;
            self.intersect_elements(vec![(part, ElementName(String::new()))]);
            return true;
        }
        if let EditMode::Relation { .. } = self.mode
            && self.finish_relation()
        {
            return true;
        }
        if self.tool.as_ref().is_some_and(|t| t.busy()) {
            if self.entry.as_ref().is_some_and(|e| e.value.error.is_some()) || self.refuse_entry() {
                return true;
            }
            self.entry = None;
            self.tool_event(ToolEvent::Confirm);
            return true;
        }
        // the Text tool's words, typed: put down where the pointer is, as
        // they follow it (OK keeps what is armed); none typed, OK puts the
        // tool down
        if self.words_typing()
            && self
                .words
                .as_ref()
                .is_some_and(|w| !w.text.trim().is_empty())
            && self.cursor.is_some()
        {
            self.tool_event(ToolEvent::Confirm);
            return true;
        }
        // A value typed before the tool's gesture (a Bezier's degree, a
        // fillet's radius: `fields_idle`) is what is typed, OK's first: it is kept, as its field says (↵ applies), and
        // the tool stays for the gesture; it took the value as it was
        // typed. Put down, the tool went with it. A field left blank is
        // nothing typed.
        if self.tool.is_some() && self.entry.as_ref().is_some_and(|e| !e.value.is_blank()) {
            if self.entry.as_ref().is_some_and(|e| e.value.error.is_some()) || self.refuse_entry() {
                return true;
            }
            self.entry = None;
            return true;
        }
        false
    }

    /// The tool's typed value, refused where its field cannot take it
    /// (`entry::refused`: a length of none or less), saying why under the
    /// field as a dimension's does; it stays to be put right, and Enter
    /// and Tab do no more (the tool took it as nothing
    /// typed, and Enter ended the chain with nothing said). `false` when
    /// it is taken, or nothing is typed.
    fn refuse_entry(&mut self) -> bool {
        let Some(field) = self.entry.as_ref().map(|e| e.field) else {
            return false;
        };
        let kind = self
            .fields()
            .get(field)
            .map(|f| entry::kind_of(f.kind))
            .unwrap_or_default();
        let vars = Vars(&self.variables);
        let Some(e) = self.entry.as_mut().filter(|e| !e.value.is_blank()) else {
            return false;
        };
        let why = match e.value.read(&vars) {
            Ok(t) => entry::refused(kind, t.value()),
            Err(_) => return true,
        };
        match why {
            Some(why) => {
                e.value.error = Some(why.into());
                true
            }
            None => false,
        }
    }

    fn preview_entry(&mut self) {
        let Some(e) = &mut self.entry else { return };
        let field = e.field;
        let value = if e.value.is_blank() {
            e.value.error = None;
            None
        } else {
            match e.value.read(&Vars(&self.variables)) {
                Ok(t) => Some(t),
                Err(_) => return,
            }
        };
        self.tool_bound.retain(|(i, ..)| *i != field);
        if let Some(Typed::Bound { expression, value }) = &value {
            self.tool_bound.push((field, *value, expression.clone()));
        }
        self.tool_event(ToolEvent::SetField {
            index: field,
            value: value.map(|t| t.value()),
        });
    }

    // ------------------------------------------------------------- facts

    pub fn dimension_count(&self) -> usize {
        self.model
            .state
            .constraints
            .iter()
            .filter(|c| c.is_dimension() && !self.model.is_lock(c))
            .count()
    }

    /// The user's relations: not the ones holding projected geometry.
    /// The relations, a pattern's ties counted once, as its glyph shows
    /// them.
    pub fn relation_count(&self) -> usize {
        let patterns = cad_sketch::tools::pattern::steps(&self.model).len();
        self.model
            .state
            .constraints
            .iter()
            .filter(|c| {
                !c.kind.is_dimensional()
                    && c.kind != ConstraintKind::Pattern
                    && !self.model.is_lock(c)
                    && !self.model.is_internal_constraint(c)
            })
            .count()
            + patterns
            // an On Intersection or On Edge relation a curve held on the
            // model, whatever locks hold it
            + self.model.holds().len()
    }

    /// `D2`: dimensions numbered in order among dimensions.
    pub fn dimension_name(&self, id: ConstraintId) -> String {
        let n = self
            .model
            .state
            .constraints
            .iter()
            .filter(|c| c.is_dimension() && c.id <= id && !self.model.is_lock(c))
            .count();
        format!("D{n}")
    }

    /// Words for a constraint: `D3 = 40 mm`, `Horizontal`.
    pub fn describe(&self, id: ConstraintId) -> (String, String) {
        let Some(c) = self.constraint(id) else {
            return (String::new(), String::new());
        };
        // held on the model: one relation for its locks
        if let Some((geo, _)) = self.model.hold_of(id) {
            let held = if self.model.is_crossing_lock(id) {
                words::HELD_WHERE_THE_MODEL_CROSSES_THE.text()
            } else {
                words::PROJECTED_FROM_THE_MODEL.text()
            };
            return (
                hold_title(&self.model, id).to_owned(),
                words::geo_held_it_follows_the_model(&geo_name(&self.model, *geo), &held)
                    .to_string(),
            );
        }
        let names: Vec<String> = [Some(c.first), c.second, c.third]
            .into_iter()
            .flatten()
            .map(|r| geo_name(&self.model, r.geo))
            .collect::<Vec<_>>();
        let mut names = names;
        names.dedup();
        let on = cad_words::and_list(&names);
        match DimSpec::from_constraint(c) {
            Some(spec) => (
                format!(
                    "{} = {}",
                    self.dimension_name(id),
                    dimension::label(&spec, self.units)
                ),
                words::model_of_on(&spec.describe(&self.model), &on).to_string(),
            ),
            // read on a plane of a 3D sketch: the axis it runs along there,
            // and the plane
            None => match level(c.kind)
                .then(|| cad_sketch::space::plane_read_on(&self.model.state, id))
                .flatten()
            {
                Some(p) => {
                    let title =
                        axis_title(p, c.kind).map_or_else(|| relation_title(c.kind), |t| t.text());
                    (
                        words::title_on_plane(&crate::sketch_space::plane_shown(p), &title)
                            .to_string(),
                        on,
                    )
                }
                None => (relation_title(c.kind).to_owned(), on),
            },
        }
    }
}

/// Whether a dimension can be placed from `picked` as it is (a single
/// point waits for a second pick).
/// More constraints than the geometry has freedoms, in any form.
/// Whether the solver solves nothing for a relation of it: one malformed,
/// or no solution found.
fn failing(solve: &cad_protocol::sketch::SolveReport) -> bool {
    matches!(solve.status, SolveStatus::Malformed | SolveStatus::Failed)
}

/// Whether a value typed leaves an offset's round nowhere to go: the distance uses the round up and the curves either side
/// of it do not meet, or it is a circle alone, so the solver names the rounds'
/// ties alone and leaves every curve where it was. The value is refused, the
/// sketch not left in conflict with itself.
fn past_a_round(before: &SketchState, after: &SketchState) -> bool {
    let named = &after.solve.conflicting;
    after.solve.status == SolveStatus::Conflicting
        && before.solve.status != SolveStatus::Conflicting
        && !failing(&before.solve)
        && !named.is_empty()
        && named.iter().all(|id| {
            after
                .constraints
                .iter()
                .any(|c| c.id == *id && c.kind == ConstraintKind::Offset)
        })
        && before.constraints.len() == after.constraints.len()
        && before.geometry == after.geometry
}

fn over_defined(solve: &cad_protocol::sketch::SolveReport) -> bool {
    matches!(
        solve.status,
        SolveStatus::Conflicting | SolveStatus::Redundant | SolveStatus::PartiallyRedundant
    )
}

/// The kind of value a dimension takes: an angle's degrees, else a length.
fn dim_kind(kind: Option<ConstraintKind>) -> cad_core::expr::Kind {
    match kind {
        Some(ConstraintKind::Angle) => cad_core::expr::Kind::Angle,
        _ => cad_core::expr::Kind::Length,
    }
}

fn placeable(model: &SketchModel, picked: &[SketchItem]) -> bool {
    match picked {
        [SketchItem::Edge { geo }] => {
            matches!(
                model.geometry(*geo).map(|g| &g.geometry),
                Some(Geometry::Line { .. } | Geometry::Arc { .. } | Geometry::Circle { .. })
            ) && !of_datum(model, *geo)
        }
        // a circle's or an arc's centre is the circle
        [
            SketchItem::Point {
                geo,
                pos: PointPos::Mid,
            },
        ] => matches!(
            model.geometry(*geo).map(|g| &g.geometry),
            Some(Geometry::Arc { .. } | Geometry::Circle { .. })
        ),
        [_, _] => true,
        _ => false,
    }
}

/// Whether `geo` is a plane or an axis of the part as the sketch sees it
/// (projected, naming no element; a body crossed whole by
/// Intersection Curve names none either, and its curves are its own), a
/// line as long as the sketch draws it: its length alone measures nothing.
fn of_datum(model: &SketchModel, geo: GeoId) -> bool {
    if let Some(link) = model.link_of(geo) {
        return link.element.0.is_empty()
            && link.mode == cad_protocol::sketch::ExternalMode::Projection;
    }
    cad_sketch::model::underlay_index(geo)
        .and_then(|k| model.underlay().get(k))
        .is_some_and(|u| u.source.element.0.is_empty())
}

pub fn restore_op(state: &SketchState) -> SketchOp {
    if let Some(op) = cad_sketch::space::restore_of(state) {
        return op;
    }
    SketchOp::Restore {
        geometry: state.geometry.clone(),
        constraints: state.constraints.clone(),
        // References projected in a step go with it (and come back on redo).
        external: Some(state.external_links.clone()),
        space: None,
        entities: Some(state.entities.clone()),
        templates: Some(state.templates.clone()),
    }
}

/// [`Editor::comb_teeth`] of a 3D sketch: how much each curve bends where it
/// really is, the teeth then seen as the rest is. What a curve looks like from
/// here says nothing of that.
fn space_comb_teeth(sp: &SpaceEdit, combs: &BTreeSet<GeoId>, scale: f64, density: f64) -> Teeth {
    let per_span = (4.0 + 60.0 * density.clamp(0.0, 1.0)).round() as usize;
    let factor = 8f64.powf(2.0 * scale.clamp(0.0, 1.0) - 1.0);
    let curves: Vec<Vec<([f64; 3], [f64; 3])>> = combs
        .iter()
        .filter_map(|g| cad_sketch::space::shape_of(&sp.truth, *g))
        .map(|shape| cad_gcs::comb_of(shape, per_span))
        .collect();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut peak = 0.0f64;
    for (at, k) in curves.iter().flatten() {
        for x in 0..3 {
            lo[x] = lo[x].min(at[x]);
            hi[x] = hi[x].max(at[x]);
        }
        peak = peak.max((k[0] * k[0] + k[1] * k[1] + k[2] * k[2]).sqrt());
    }
    let size = (0..3).map(|x| (hi[x] - lo[x]).powi(2)).sum::<f64>().sqrt();
    let scale = if peak > 1e-12 {
        0.25 * size / peak * factor
    } else {
        0.0
    };
    curves
        .iter()
        .map(|c| {
            c.iter()
                .map(|(at, k)| {
                    // out of the bend, as a comb on a plane stands
                    let tip = [
                        at[0] - k[0] * scale,
                        at[1] - k[1] * scale,
                        at[2] - k[2] * scale,
                    ];
                    (sp.lens.to_sketch(*at), sp.lens.to_sketch(tip))
                })
                .collect()
        })
        .collect()
}

/// [`Editor::comb_teeth`] worked out.
fn comb_teeth((curves, comb_scale, comb_density): &CombKey) -> Teeth {
    let per_span = (4.0 + 60.0 * comb_density.clamp(0.0, 1.0)).round() as usize;
    let factor = 8f64.powf(2.0 * comb_scale.clamp(0.0, 1.0) - 1.0);
    let curves: Vec<Nurbs> = curves.iter().filter_map(Nurbs::of).collect();
    let poles: Vec<Point2> = curves.iter().flat_map(|n| n.poles.clone()).collect();
    let size = match cad_sketch::geometry::bounds_of(&poles) {
        Some([lo, hi]) => (hi[0] - lo[0]).hypot(hi[1] - lo[1]),
        None => return vec![],
    };
    let peak = curves.iter().map(Nurbs::max_curvature).fold(0.0, f64::max);
    let scale = if peak > 1e-12 {
        0.25 * size / peak * factor
    } else {
        0.0
    };
    curves.iter().map(|n| n.comb(per_span, scale)).collect()
}

/// `Line3`, `Point2`, `Origin`, by geometry index.
pub fn geo_name(model: &SketchModel, geo: GeoId) -> String {
    if geo.is_axis() {
        return if geo == GeoId::H_AXIS {
            words::ORIGIN.text().into()
        } else {
            words::THE_VERTICAL_AXIS.text().into()
        };
    }
    if geo.is_external() {
        return match model.geometry(geo).map(|g| &g.geometry) {
            Some(Geometry::Point { .. }) => words::A_MODEL_VERTEX.text().into(),
            _ => words::A_MODEL_EDGE.text().into(),
        };
    }
    if model.is_control_point(geo)
        && let Some((curve, pole)) = control_points::pole_of(&model.state, geo)
    {
        return words::curve_control_point_pole(&geo_name(model, curve), &(pole + 1)).to_string();
    }
    // a 3D sketch's arc or whole circle by what it is, not what the view sees
    // of it aslant (a spline)
    let shape = model
        .state
        .space
        .as_deref()
        .and_then(|s| s.geometry.get(usize::try_from(geo.0).ok()?));
    match shape {
        Some(cad_protocol::sketch::SpaceShape::WholeCircle { .. }) => {
            return format!("Circle{}", geo.0 + 1);
        }
        Some(cad_protocol::sketch::SpaceShape::Arc { .. }) => {
            return format!("Arc{}", geo.0 + 1);
        }
        _ => {}
    }
    match model.geometry(geo).map(|g| &g.geometry) {
        Some(Geometry::Line { .. }) => format!("Line{}", geo.0 + 1),
        Some(Geometry::Point { .. }) => format!("Point{}", geo.0 + 1),
        Some(Geometry::Circle { .. }) => format!("Circle{}", geo.0 + 1),
        Some(Geometry::Arc { .. }) => format!("Arc{}", geo.0 + 1),
        Some(Geometry::Ellipse { .. }) => format!("Ellipse{}", geo.0 + 1),
        Some(Geometry::EllipticalArc { .. }) => {
            words::partial_ellipse_geo(&(geo.0 + 1)).to_string()
        }
        Some(Geometry::BSpline { .. }) => format!("Spline{}", geo.0 + 1),
        None => format!("Entity{}", geo.0 + 1),
    }
}

/// A point of `geo` by name: "Line2 start", "Arc1 centre"; the model's
/// "a model vertex", "a model edge's end".
pub fn point_name(model: &SketchModel, geo: GeoId, pos: PointPos) -> String {
    let centre = !matches!(pos, PointPos::Start | PointPos::End);
    if !geo.is_external() {
        let name = geo_name(model, geo);
        return match pos {
            PointPos::Start => words::name_start(&name),
            PointPos::End => words::name_end(&name),
            _ => words::name_centre(&name),
        }
        .to_string();
    }
    match model.geometry(geo).map(|g| &g.geometry) {
        Some(Geometry::Point { .. }) => geo_name(model, geo),
        _ if centre => words::A_MODEL_EDGES_CENTRE.text().into(),
        _ => words::A_MODEL_EDGES_END.text().into(),
    }
}

/// What a relation makes its geometry, said after "is" or "are": "Line1 is
/// already parallel", "Line1 and Line2 are fixed: not horizontal too".
fn relation_state(kind: ConstraintKind) -> cad_words::Msg {
    match kind {
        ConstraintKind::Coincident => words::STATE_COINCIDENT,
        ConstraintKind::Horizontal => words::STATE_HORIZONTAL,
        ConstraintKind::Vertical => words::STATE_VERTICAL,
        ConstraintKind::Parallel => words::STATE_PARALLEL,
        ConstraintKind::Perpendicular => words::STATE_PERPENDICULAR,
        ConstraintKind::Tangent => words::STATE_TANGENT,
        ConstraintKind::Collinear => words::STATE_COLLINEAR,
        ConstraintKind::Concentric => words::STATE_CONCENTRIC,
        ConstraintKind::Equal => words::STATE_EQUAL,
        ConstraintKind::Midpoint => words::HELD_AT_THE_MIDPOINT,
        ConstraintKind::Symmetric => words::STATE_SYMMETRIC,
        ConstraintKind::PointOnCurve => words::ON_IT,
        ConstraintKind::Fix => words::STATE_FIXED,
        ConstraintKind::Curvature => words::OF_EQUAL_CURVATURE,
        ConstraintKind::Flow => words::IN_FLOW,
        ConstraintKind::OnPlane => words::ON_THE_PLANE,
        ConstraintKind::Pattern => words::STATE_PATTERN,
        ConstraintKind::Offset => words::STATE_OFFSET,
        _ => words::STATE_RELATION,
    }
}

pub fn relation_title(kind: ConstraintKind) -> &'static str {
    match kind {
        ConstraintKind::Coincident => words::COINCIDENT.text(),
        ConstraintKind::Horizontal => words::HORIZONTAL.text(),
        ConstraintKind::Vertical => words::VERTICAL.text(),
        ConstraintKind::Parallel => words::PARALLEL.text(),
        ConstraintKind::Perpendicular => words::PERPENDICULAR.text(),
        ConstraintKind::Tangent => words::TANGENT.text(),
        ConstraintKind::Collinear => words::COLLINEAR.text(),
        ConstraintKind::Concentric => words::CONCENTRIC.text(),
        ConstraintKind::Equal => words::EQUAL.text(),
        ConstraintKind::Midpoint => words::MIDPOINT.text(),
        ConstraintKind::Symmetric => words::SYMMETRIC.text(),
        ConstraintKind::PointOnCurve => words::ON_ENTITY.text(),
        ConstraintKind::Fix => words::FIX.text(),
        ConstraintKind::Curvature => words::EQUAL_CURVATURE.text(),
        ConstraintKind::Flow => words::FLOW.text(),
        ConstraintKind::OnPlane => words::ON_PLANE.text(),
        ConstraintKind::Pattern => words::PATTERN.text(),
        ConstraintKind::Offset => words::OFFSET.text(),
        _ => words::RELATION.text(),
    }
}

/// What a hold on the model is called ([`SketchModel::holds`]): where the
/// model crosses the plane On Intersection on a curve (Intersection
/// Curve's), Pierce on a point; projected, On Edge on a curve (Convert
/// Entities'), Coincident on a point.
pub fn hold_title(model: &SketchModel, id: ConstraintId) -> &'static str {
    model
        .hold_kind_of(id)
        .map_or(words::RELATION.text(), cad_sketch::model::Hold::title)
}

/// Its glyph's icon: Intersection Curve's, Pierce's on a point; Project
/// Geometry's, a coincident's on a point.
pub fn hold_icon(hold: cad_sketch::model::Hold) -> &'static str {
    use cad_sketch::model::Hold;
    match hold {
        Hold::Pierce => "rel-pierce",
        Hold::OnIntersection => "intersection-curve",
        Hold::Coincident => "rel-coincident",
        Hold::OnEdge => "project",
    }
}

/// Horizontal or Vertical, which a 3D sketch reads on a plane.
fn level(kind: ConstraintKind) -> bool {
    matches!(kind, ConstraintKind::Horizontal | ConstraintKind::Vertical)
}

fn level_kind(relation: Relation) -> Option<ConstraintKind> {
    match relation {
        Relation::Horizontal => Some(ConstraintKind::Horizontal),
        Relation::Vertical => Some(ConstraintKind::Vertical),
        _ => None,
    }
}

/// An axis as a sentence has it, the same in every language.
fn axis_letter(axis: Axis) -> cad_words::Text {
    // the axis's own letter, not a word
    cad_words::Text::verbatim(match axis {
        Axis::X => "X",
        Axis::Y => "Y",
        Axis::Z => "Z",
    })
}

/// What a Horizontal or a Vertical read on `plane` is called: by the axis it
/// runs along there; none on a plane at an angle to the axes.
fn axis_title(plane: &SpacePlane, kind: ConstraintKind) -> Option<cad_words::Msg> {
    Some(match cad_sketch::space::runs_along(plane, kind)? {
        Axis::X => words::ALONG_X,
        Axis::Y => words::ALONG_Y,
        Axis::Z => words::ALONG_Z,
    })
}

/// Its icon: the axis's letter, a bar under it where it is horizontal on its
/// plane, beside it where it is vertical.
fn axis_icon(plane: &SpacePlane, kind: ConstraintKind) -> Option<&'static str> {
    let axis = cad_sketch::space::runs_along(plane, kind)?;
    Some(match (axis, kind == ConstraintKind::Vertical) {
        (Axis::X, false) => "rel-x-horizontal",
        (Axis::X, true) => "rel-x-vertical",
        (Axis::Y, false) => "rel-y-horizontal",
        (Axis::Y, true) => "rel-y-vertical",
        (Axis::Z, false) => "rel-z-horizontal",
        (Axis::Z, true) => "rel-z-vertical",
    })
}

/// The icon for a relation's glyph.
pub fn relation_icon(kind: ConstraintKind) -> &'static str {
    match kind {
        ConstraintKind::Coincident => "rel-coincident",
        ConstraintKind::Horizontal => "rel-horizontal",
        ConstraintKind::Vertical => "rel-vertical",
        ConstraintKind::Parallel => "rel-parallel",
        ConstraintKind::Perpendicular => "rel-perpendicular",
        ConstraintKind::Collinear => "rel-collinear",
        ConstraintKind::Concentric => "rel-concentric",
        ConstraintKind::Tangent => "rel-tangent",
        ConstraintKind::Equal => "rel-equal",
        ConstraintKind::Midpoint => "rel-midpoint",
        ConstraintKind::Symmetric => "rel-symmetric",
        ConstraintKind::PointOnCurve => "rel-on-curve",
        ConstraintKind::Fix => "rel-fix",
        ConstraintKind::Curvature => "rel-curvature",
        ConstraintKind::Flow => "rel-flow",
        ConstraintKind::OnPlane => "rel-on-plane",
        ConstraintKind::Pattern => "sketch-linear-pattern",
        ConstraintKind::Offset => "offset",
        _ => "relation",
    }
}

/// One thing a sketch's selection offers: its icon, the command it runs
/// on the selection, and its title.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionAction {
    pub icon: &'static str,
    pub command: &'static str,
    pub title: String,
}

/// What a sketch's selection offers ([`Editor::selection_actions`]): the
/// bar over the view and the right-click menu are both drawn from it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SelectionActions {
    /// The relations that would add something, in the dock's order.
    pub relations: Vec<SelectionAction>,
    /// Then the rest, Delete last where there is one.
    pub rest: Vec<SelectionAction>,
    /// How many are selected, and whose: "2 selected", "1 of the model".
    pub count: String,
}

pub fn relation_command_icon(r: Relation) -> &'static str {
    match r {
        Relation::Coincident => "rel-coincident",
        Relation::Horizontal => "rel-horizontal",
        Relation::Vertical => "rel-vertical",
        Relation::Parallel => "rel-parallel",
        Relation::Perpendicular => "rel-perpendicular",
        Relation::Equal => "rel-equal",
        Relation::Collinear => "rel-collinear",
        Relation::Tangent => "rel-tangent",
        Relation::Concentric => "rel-concentric",
        Relation::Midpoint => "rel-midpoint",
        Relation::Symmetric => "rel-symmetric",
        Relation::Fix => "rel-fix",
        Relation::Pierce => "rel-pierce",
        Relation::Curvature => "rel-curvature",
        Relation::Flow => "rel-flow",
    }
}

/// What lies under the sketch as the editor sees it (another sketch's
/// curves and points, the model's edges and vertices): how far the pointer
/// reaches, which are another sketch's and which of those construction.
/// Made of the editor's fields alone, so the tool running can be handed it
/// (`ToolContext::under`) while the editor lends the tool out.
struct Beneath<'a> {
    model: &'a SketchModel,
    reach: Reach,
    others: &'a BTreeSet<ObjectName>,
    construction: &'a BTreeSet<(ObjectName, ElementName)>,
}

impl Beneath<'_> {
    /// The object and element an underlay or external geometry id is of.
    fn source(&self, geo: GeoId) -> Option<(&ObjectName, &ElementName)> {
        if let Some(k) = cad_sketch::model::underlay_index(geo) {
            self.model
                .underlay()
                .get(k)
                .map(|u| (&u.source.object, &u.source.element))
        } else if geo.is_external() {
            usize::try_from(-3 - geo.0)
                .ok()
                .and_then(|i| self.model.state.external_links.get(i))
                .map(|l| (&l.object, &l.element))
        } else {
            None
        }
    }

    /// Whether an underlay geometry id is a curve or point of another
    /// sketch (which hovers and selects as the sketch's own does), or an
    /// external linking one.
    fn theirs(&self, geo: GeoId) -> bool {
        self.source(geo)
            .is_some_and(|(o, _)| self.others.contains(o))
    }

    /// Whether an underlay or external geometry id is another sketch's
    /// construction curve: drawn dashed when lit.
    fn construction(&self, geo: GeoId) -> bool {
        !self.construction.is_empty()
            && self
                .source(geo)
                .is_some_and(|(o, e)| self.construction.iter().any(|(co, ce)| co == o && ce == e))
    }

    /// Whether underlay element `index` is a curve or point of another
    /// sketch.
    fn other_index(&self, index: usize) -> bool {
        !self.others.is_empty()
            && self
                .model
                .underlay()
                .get(index)
                .is_some_and(|u| self.others.contains(&u.source.object))
    }

    /// Whether underlay element `k` is taken at the point last given
    /// ([`Reach`]).
    fn reaches(&self, k: usize) -> bool {
        let Some(u) = self.model.underlay().get(k) else {
            return false;
        };
        // a plane, an axis or a point selected in the tree: only itself, as
        // the view draws nothing of it in the sketch
        if cad_sketch::datum::added(u) {
            return matches!(self.reach, Reach::Item(item)
                if item.geo().and_then(cad_sketch::model::underlay_index) == Some(k));
        }
        match self.reach {
            Reach::All => true,
            Reach::Plane => u.in_plane,
            Reach::Item(item) => item
                .geo()
                .and_then(cad_sketch::model::underlay_index)
                .is_some_and(|i| i == k),
        }
    }
}

/// The drawings' font as the Text tool takes it: words'
/// outlines, capitals `height` tall, each piece as the font has it.
fn letters(
    font: &str,
    style: &str,
    words: &str,
    height: f64,
) -> Result<Vec<Vec<tools::text::Stroke>>, cad_words::Text> {
    use cad_drawing::text::Piece;
    use tools::text::Stroke;
    // a font on this computer, read once; a letter it
    // lacks refuses the words rather than lettering another glyph
    let f = cad_drawing::fonts::font_of(font, style)?;
    if let Some(c) = f.missing_letter(words) {
        return Err(words::font_has_no_c_pick_another(&c, &font));
    }
    Ok(f.lettering(words, height)
        .into_iter()
        .map(|outline| {
            outline
                .into_iter()
                .map(|p| match p {
                    Piece::Line(a) => Stroke::Line(a),
                    Piece::Quad(a) => Stroke::Quad(a),
                    Piece::Cubic(a) => Stroke::Cubic(a),
                })
                .collect()
        })
        .collect())
}

/// Why a text's font cannot letter it on this computer,
/// asked of the fonts listed so far and never waiting for them: none while
/// they are being listed.
fn font_missing(font: &str, style: &str) -> Option<String> {
    if font == tools::text::FONT && (style.is_empty() || style == "Regular") {
        return None;
    }
    let faces = cad_drawing::fonts::listed()?;
    if !faces.iter().any(|f| f.family == font) {
        return Some(words::font_is_not_on_this_computer(&font).to_string());
    }
    (!style.is_empty() && !faces.iter().any(|f| f.family == font && f.style == style))
        .then(|| words::font_has_no_style_on_this(&font, &style).to_string())
}

/// Whether two copies are of one template kept outside the part, whatever
/// save or version each is.
pub fn same_template(
    a: &cad_protocol::sketch::TemplateCopy,
    b: &cad_protocol::sketch::TemplateCopy,
) -> bool {
    match (&a.shared, &b.shared) {
        (Some(a), Some(b)) => a.entry == b.entry,
        (None, None) => !a.in_part && !b.in_part && a.uid == b.uid,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect_state() -> SketchState {
        SketchState::default()
    }

    /// Two lines and the relations `kinds` on the first, each a relation of
    /// its own (ids 0, 1, ...); the solver's verdict `solve`.
    fn with_relations(
        kinds: &[ConstraintKind],
        solve: cad_protocol::sketch::SolveReport,
    ) -> SketchState {
        let line = |id, a, b| cad_sketch::GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start: a, end: b },
            construction: false,
        };
        SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                line(1, [20.0, 0.0], [20.0, 5.0]),
            ],
            constraints: kinds
                .iter()
                .enumerate()
                .map(|(i, kind)| cad_sketch::Constraint {
                    id: ConstraintId(i as u32),
                    kind: *kind,
                    first: whole(GeoId(0)),
                    second: None,
                    third: None,
                    value: kind.is_dimensional().then_some(10.0),
                    name: None,
                    driving: true,
                    active: true,
                    label: None,
                    expression: None,
                })
                .collect(),
            solve,
            ..Default::default()
        }
    }

    fn sent_ops(e: &mut Editor) -> Vec<(String, Vec<SketchOp>)> {
        e.take_requests()
            .into_iter()
            .filter_map(|r| match r {
                Request::Apply { name, ops, .. } => Some((name.into(), ops)),
                _ => None,
            })
            .collect()
    }

    /// A drawing tool's relation that leaves a sketch
    /// that held malformed goes in the same step; one that was failing
    /// before is left to the user.
    #[test]
    fn a_tools_relation_that_cannot_hold_is_left_out() {
        use cad_protocol::sketch::SolveReport;
        let mut e = Editor::new(with_relations(
            &[ConstraintKind::Horizontal],
            SolveReport::default(),
        ));
        let after = with_relations(
            &[ConstraintKind::Horizontal, ConstraintKind::PointOnCurve],
            SolveReport {
                status: SolveStatus::Malformed,
                malformed: vec![ConstraintId(1)],
                ..Default::default()
            },
        );
        e.applied(after.clone(), &[], &[ConstraintId(1)], AfterApply::Tool);
        let sent = sent_ops(&mut e);
        assert_eq!(
            sent,
            vec![(
                "Leave Out".to_owned(),
                vec![SketchOp::DeleteConstraint {
                    constraint: ConstraintId(1)
                }]
            )]
        );
        assert!(
            e.messages
                .iter()
                .any(|(m, _)| m.starts_with("Not added, because they could not be satisfied"))
        );
        // already failing: what the user did stays theirs
        let mut e = Editor::new(after.clone());
        e.applied(after, &[], &[ConstraintId(1)], AfterApply::Tool);
        assert!(sent_ops(&mut e).is_empty());
    }

    /// Delete What Cannot Hold takes the relations the
    /// solver cannot read, else the newest that conflicts, a dimension made
    /// driven; with nothing failing it says so.
    #[test]
    fn delete_what_cannot_hold_takes_the_step_out_of_a_failing_sketch() {
        use cad_protocol::sketch::SolveReport;
        let mut e = Editor::new(with_relations(
            &[
                ConstraintKind::Horizontal,
                ConstraintKind::PointOnCurve,
                ConstraintKind::Parallel,
            ],
            SolveReport {
                status: SolveStatus::Malformed,
                malformed: vec![ConstraintId(1), ConstraintId(2)],
                ..Default::default()
            },
        ));
        e.delete_failing().unwrap();
        let sent = sent_ops(&mut e);
        assert_eq!(
            sent[0].1,
            vec![
                SketchOp::DeleteConstraint {
                    constraint: ConstraintId(2)
                },
                SketchOp::DeleteConstraint {
                    constraint: ConstraintId(1)
                },
            ]
        );
        let mut e = Editor::new(with_relations(
            &[ConstraintKind::Distance, ConstraintKind::Distance],
            SolveReport {
                status: SolveStatus::Conflicting,
                conflicting: vec![ConstraintId(0), ConstraintId(1)],
                ..Default::default()
            },
        ));
        let said = e.delete_failing().unwrap();
        assert!(said.ends_with("caused a conflict"), "{said}");
        assert_eq!(
            sent_ops(&mut e)[0].1,
            vec![SketchOp::SetDriving {
                constraint: ConstraintId(1),
                driving: false
            }]
        );
        let mut e = Editor::new(with_relations(
            &[ConstraintKind::Horizontal],
            SolveReport::default(),
        ));
        assert!(e.delete_failing().is_err());
    }

    fn element(kind: cad_core::ids::ElementKind, i: u32) -> ElementName {
        ElementName::new(kind, i)
    }

    /// A model under the sketch: a circle's edge (centre at 20, 20) and a
    /// vertex at (-10, 0).
    fn over_the_model() -> Editor {
        use cad_core::ids::ElementKind;
        use cad_protocol::methods::feature::ElementRef;
        let mut e = Editor::new(rect_state());
        e.px = 0.1;
        let item = |kind, i, geometry| cad_sketch::UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: element(kind, i),
            },
            geometry,
            in_plane: true,
            crosses: false,
            space: None,
        };
        e.set_underlay(vec![
            item(
                ElementKind::Edge,
                7,
                Geometry::Circle {
                    center: [20.0, 20.0],
                    radius: 5.0,
                },
            ),
            item(ElementKind::Vertex, 2, Geometry::Point { at: [-10.0, 0.0] }),
        ]);
        e
    }

    /// Another sketch's geometry hovers and selects in a sketch as its own
    /// does, is never this sketch's to delete, and Project brings it in;
    /// the model's own edges too.
    #[test]
    fn another_sketchs_geometry_hovers_selects_and_projects() {
        use cad_core::ids::ElementKind;
        use cad_protocol::methods::feature::ElementRef;
        let mut e = over_the_model();
        let mut items = e.model.underlay().to_vec();
        items.push(cad_sketch::UnderlayItem {
            source: ElementRef {
                object: "Sketch1".into(),
                element: element(ElementKind::Edge, 1),
            },
            geometry: Geometry::Line {
                start: [0.0, 10.0],
                end: [30.0, 10.0],
            },
            in_plane: true,
            crosses: false,
            space: None,
        });
        e.set_underlay(items);
        e.other_sketches = ["Sketch1".into()].into_iter().collect();
        // the model's circle hovers without a key held
        e.pointer_move([25.0, 20.0], Mods::default());
        assert_eq!(
            e.hover,
            Some(SketchItem::Edge {
                geo: cad_sketch::model::underlay_id(0)
            })
        );
        // the other sketch's line does
        e.pointer_move([8.0, 10.05], Mods::default());
        let line = cad_sketch::model::underlay_id(2);
        assert_eq!(e.hover, Some(SketchItem::Edge { geo: line }));
        // and its end, before the line
        e.pointer_move([30.0, 10.0], Mods::default());
        assert!(matches!(e.hover, Some(SketchItem::Point { geo, .. }) if geo == line));
        e.click([8.0, 10.05], Mods::default());
        assert_eq!(e.selection, vec![SketchItem::Edge { geo: line }]);
        assert!(e.delete_selection().is_err(), "cannot be deleted here");
        assert_eq!(
            e.selected_references(),
            vec![("Sketch1".into(), element(ElementKind::Edge, 1))]
        );
    }

    /// Another sketch's construction line hovers, selects and projects as
    /// its other lines do, and lit it is drawn dashed, as it is; a curve
    /// of the model is not.
    #[test]
    fn another_sketchs_construction_line_is_taken_and_lit_dashed() {
        use cad_protocol::methods::feature::ElementRef;
        let mut e = over_the_model();
        let mut items = e.model.underlay().to_vec();
        let geo1 = ElementName("Geo1".into());
        items.push(cad_sketch::UnderlayItem {
            source: ElementRef {
                object: "Sketch1".into(),
                element: geo1.clone(),
            },
            geometry: Geometry::Line {
                start: [0.0, 10.0],
                end: [30.0, 10.0],
            },
            in_plane: true,
            crosses: false,
            space: None,
        });
        e.set_underlay(items);
        e.other_sketches = ["Sketch1".into()].into_iter().collect();
        e.other_construction = [("Sketch1".into(), geo1.clone())].into_iter().collect();
        let line = cad_sketch::model::underlay_id(2);
        e.pointer_move([8.0, 10.05], Mods::default());
        assert_eq!(e.hover, Some(SketchItem::Edge { geo: line }));
        e.click([8.0, 10.05], Mods::default());
        assert_eq!(e.selected_references(), vec![("Sketch1".into(), geo1)]);
        let lit = e.lit_references(0.4);
        assert!(
            lit.iter().any(|(g, selected, theirs, dashed)| {
                matches!(g, Geometry::Line { .. }) && *selected && *theirs && *dashed
            }),
            "{lit:?}"
        );
        // the model's circle is no construction
        assert!(!e.is_other_construction(cad_sketch::model::underlay_id(0)));
    }

    /// A line of the sketch's own along y = 0 from 0 to 10, over a model
    /// whose edge (Edge3) runs along y = 5 from 0 to 30, its ends the
    /// model's vertices, with an arc about (40, 20) beside it.
    fn line_over_the_model() -> Editor {
        use cad_core::ids::ElementKind;
        use cad_protocol::methods::feature::ElementRef;
        let mut e = Editor::new(SketchState {
            geometry: vec![cad_protocol::sketch::GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [10.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        });
        e.px = 0.1;
        let item = |kind, i, geometry| cad_sketch::UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: element(kind, i),
            },
            geometry,
            in_plane: false,
            crosses: false,
            space: None,
        };
        e.set_underlay(vec![
            item(ElementKind::Vertex, 1, Geometry::Point { at: [0.0, 5.0] }),
            item(ElementKind::Vertex, 2, Geometry::Point { at: [30.0, 5.0] }),
            item(
                ElementKind::Edge,
                3,
                Geometry::Line {
                    start: [0.0, 5.0],
                    end: [30.0, 5.0],
                },
            ),
            item(
                ElementKind::Edge,
                9,
                Geometry::Arc {
                    center: [40.0, 20.0],
                    radius: 5.0,
                    start_angle: 0.0,
                    end_angle: std::f64::consts::FRAC_PI_2,
                },
            ),
        ]);
        e
    }

    fn applied_ops(e: &mut Editor) -> Vec<SketchOp> {
        e.take_requests()
            .into_iter()
            .filter_map(|r| match r {
                Request::Apply { ops, .. } => Some(ops),
                _ => None,
            })
            .flatten()
            .collect()
    }

    fn pad(kind: cad_core::ids::ElementKind, i: u32) -> SketchOp {
        SketchOp::AddExternal {
            object: "Pad".into(),
            element: element(kind, i),
        }
    }

    fn whole(geo: GeoId) -> GeoRef {
        GeoRef {
            geo,
            pos: PointPos::None,
        }
    }

    /// Automode Dimension takes the model's
    /// edges and vertices behind the sketch without a key held; the
    /// dimension projects the edge first and refers
    /// to it, so it follows the model. Selecting takes them too.
    #[test]
    fn smart_dimension_takes_the_models_edges_behind_the_sketch() {
        use cad_core::ids::ElementKind;
        let model_edge = cad_sketch::model::underlay_id(2);
        let mut e = line_over_the_model();
        e.pointer_move([20.0, 5.05], Mods::default());
        assert_eq!(e.hover, Some(SketchItem::Edge { geo: model_edge }));
        assert_eq!(
            e.hit_model([20.0, 5.05]),
            Some(SketchItem::Edge { geo: model_edge })
        );
        e.start_dimension();
        e.pointer_move([20.0, 5.05], Mods::default());
        assert_eq!(e.hover, Some(SketchItem::Edge { geo: model_edge }));
        // its corner is the model's vertex, not its edge's end
        e.pointer_move([0.05, 5.05], Mods::default());
        assert_eq!(
            e.hover,
            Some(SketchItem::Point {
                geo: cad_sketch::model::underlay_id(0),
                pos: PointPos::Start
            })
        );
        // an arc's centre, not its ends
        e.pointer_move([45.0, 0.1 + 20.0], Mods::default());
        assert!(
            matches!(e.hover, Some(SketchItem::Edge { .. })),
            "its end: the arc"
        );
        e.pointer_move([40.05, 20.0], Mods::default());
        assert!(matches!(
            e.hover,
            Some(SketchItem::Point {
                pos: PointPos::Mid,
                ..
            })
        ));
        // the model's edge, the sketch's line, then where it goes
        e.click([20.0, 5.05], Mods::default());
        e.click([5.0, 0.05], Mods::default());
        assert_eq!(
            e.selection,
            vec![
                SketchItem::Edge { geo: model_edge },
                SketchItem::Edge { geo: GeoId(0) }
            ]
        );
        e.click([5.0, 12.0], Mods::default());
        assert_eq!(
            applied_ops(&mut e),
            vec![
                pad(ElementKind::Edge, 3),
                SketchOp::AddConstraint {
                    kind: ConstraintKind::Distance,
                    first: GeoRef {
                        geo: GeoId(0),
                        pos: PointPos::Start
                    },
                    second: Some(whole(cad_protocol::sketch::pending_external(0))),
                    third: None,
                    value: Some(5.0),
                    driving: true,
                    picked_first: None,
                }
            ]
        );
    }

    /// A dimension of the model alone holds nothing of the sketch's: it
    /// goes in as a reference at once, with no value to type.
    #[test]
    fn a_dimension_of_the_model_alone_is_a_reference() {
        use cad_core::ids::ElementKind;
        let mut e = line_over_the_model();
        e.start_dimension();
        e.click([20.0, 5.05], Mods::default());
        e.click([15.0, 12.0], Mods::default());
        let ops = applied_ops(&mut e);
        assert_eq!(ops[0], pad(ElementKind::Edge, 3));
        assert!(
            matches!(&ops[1], SketchOp::AddConstraint { kind: ConstraintKind::Distance, driving: false, value: Some(v), .. } if (*v - 30.0).abs() < 1e-9),
            "{ops:?}"
        );
        // the engine has it: no field opens, and it says why
        let mut state = e.model.state.clone();
        state.external = vec![cad_protocol::sketch::GeometryItem {
            id: GeoId(-3),
            geometry: Geometry::Line {
                start: [0.0, 5.0],
                end: [30.0, 5.0],
            },
            construction: true,
        }];
        state.external_links = vec![cad_protocol::sketch::ExternalLink {
            object: "Pad".into(),
            element: element(ElementKind::Edge, 3),
            mode: Default::default(),
            missing: false,
        }];
        state.constraints = vec![cad_sketch::Constraint {
            id: ConstraintId(0),
            kind: ConstraintKind::Distance,
            first: whole(GeoId(-3)),
            second: None,
            third: None,
            value: Some(30.0),
            name: None,
            driving: false,
            active: true,
            label: None,
            expression: None,
        }];
        let _ = e.take_messages();
        e.applied(
            state,
            &[],
            &[ConstraintId(0)],
            AfterApply::Dimension {
                placement: [15.0, 12.0],
            },
        );
        assert!(e.dim_edit.is_none());
        assert!(
            e.take_messages()
                .iter()
                .any(|(m, _)| m.contains("reference")),
        );
    }

    /// The relations take the model too, picked after the relation; what
    /// would hold only the model is refused, saying why.
    #[test]
    fn relations_take_the_models_edges_behind_the_sketch() {
        use cad_core::ids::ElementKind;
        let model_edge = cad_sketch::model::underlay_id(2);
        let mut e = line_over_the_model();
        e.relation(Relation::Collinear);
        e.pointer_move([20.0, 5.05], Mods::default());
        assert_eq!(e.hover, Some(SketchItem::Edge { geo: model_edge }));
        e.click([20.0, 5.05], Mods::default());
        e.click([5.0, 0.05], Mods::default());
        assert_eq!(
            applied_ops(&mut e),
            vec![
                pad(ElementKind::Edge, 3),
                SketchOp::AddConstraint {
                    kind: ConstraintKind::Collinear,
                    first: whole(cad_protocol::sketch::pending_external(0)),
                    second: Some(whole(GeoId(0))),
                    third: None,
                    value: None,
                    driving: true,
                    // the model's edge, picked first, stays put
                    picked_first: Some(cad_protocol::sketch::RefSlot::First),
                }
            ]
        );
        e.escape();
        e.escape();
        // the model's line is where the model puts it
        e.relation(Relation::Horizontal);
        let _ = e.take_messages();
        e.click([20.0, 5.05], Mods::default());
        assert!(applied_ops(&mut e).is_empty());
        let said = e.take_messages();
        assert!(
            said.iter()
                .any(|(m, error)| *error && m.contains("does not belong to this sketch")),
            "{said:?}"
        );
        // and Coincident with the model's vertex holds the sketch's end
        e.escape();
        e.relation(Relation::Coincident);
        e.click([0.05, 5.05], Mods::default());
        e.click([10.0, 0.05], Mods::default());
        assert_eq!(
            applied_ops(&mut e),
            vec![
                pad(ElementKind::Vertex, 1),
                SketchOp::AddConstraint {
                    kind: ConstraintKind::Coincident,
                    first: GeoRef {
                        geo: cad_protocol::sketch::pending_external(0),
                        pos: PointPos::Start
                    },
                    second: Some(GeoRef {
                        geo: GeoId(0),
                        pos: PointPos::End
                    }),
                    third: None,
                    value: None,
                    driving: true,
                    picked_first: Some(cad_protocol::sketch::RefSlot::First),
                }
            ]
        );
    }

    /// Collinear goes on with its first pick, the model's edge: once the
    /// step has linked it, the pick is that external, so the next line
    /// is held to it without linking it again.
    #[test]
    fn a_kept_pick_of_the_model_is_its_external_once_linked() {
        use cad_core::ids::ElementKind;
        let mut e = line_over_the_model();
        e.relation(Relation::Collinear);
        e.click([20.0, 5.05], Mods::default());
        e.click([5.0, 0.05], Mods::default());
        let _ = applied_ops(&mut e);
        let mut state = e.model.state.clone();
        state.external = vec![cad_protocol::sketch::GeometryItem {
            id: GeoId(-3),
            geometry: Geometry::Line {
                start: [0.0, 5.0],
                end: [30.0, 5.0],
            },
            construction: true,
        }];
        state.external_links = vec![cad_protocol::sketch::ExternalLink {
            object: "Pad".into(),
            element: element(ElementKind::Edge, 3),
            mode: Default::default(),
            missing: false,
        }];
        e.applied(state, &[], &[], AfterApply::Step);
        assert!(
            matches!(&e.mode, EditMode::Relation { picked, .. } if picked == &vec![SketchItem::Edge { geo: GeoId(-3) }]),
            "{:?}",
            e.mode
        );
    }

    /// A model edge the sketch links already (a relation or a dimension
    /// to it) picks as that external: nothing is linked twice, and
    /// Project Geometry can still bring it in (a link is no copy).
    #[test]
    fn a_model_edge_linked_already_picks_as_its_external() {
        use cad_core::ids::ElementKind;
        let mut e = line_over_the_model();
        let mut state = e.model.state.clone();
        state.external = vec![cad_protocol::sketch::GeometryItem {
            id: GeoId(-3),
            geometry: Geometry::Line {
                start: [0.0, 5.0],
                end: [30.0, 5.0],
            },
            construction: true,
        }];
        state.external_links = vec![cad_protocol::sketch::ExternalLink {
            object: "Pad".into(),
            element: element(ElementKind::Edge, 3),
            mode: Default::default(),
            missing: false,
        }];
        e.set_state(state);
        e.start_dimension();
        e.pointer_move([20.0, 5.05], Mods::default());
        assert_eq!(e.hover, Some(SketchItem::Edge { geo: GeoId(-3) }));
        e.click([20.0, 5.05], Mods::default());
        e.click([5.0, 0.05], Mods::default());
        e.click([5.0, 12.0], Mods::default());
        let ops = applied_ops(&mut e);
        assert!(
            matches!(ops.as_slice(), [SketchOp::AddConstraint { second: Some(r), .. }] if r.geo == GeoId(-3)),
            "{ops:?}"
        );
        e.escape();
        e.escape();
        e.toggle_project();
        e.pointer_move([20.0, 5.05], Mods::default());
        assert_eq!(e.project_hover, Some(2), "linked, not projected");
    }

    /// The origin is the sketch's own as its points are, so the model's edge
    /// through it is not taken in its place; its axes give
    /// way to the model's edges along them.
    #[test]
    fn the_origin_is_the_sketchs_own() {
        let mut e = line_over_the_model();
        e.set_state(SketchState::default());
        assert!(e.own_at([0.0, 0.0]));
        assert!(!e.own_at([20.0, 0.0]));
    }

    /// Clicked (a plain click reaches them), the model's
    /// edges are the
    /// sketch's selection: lit, refused by Delete and Construction,
    /// projected by Project Geometry.
    #[test]
    fn model_picks_are_selected_lit_and_projected_not_deleted() {
        use cad_core::ids::ElementKind;
        let mut e = line_over_the_model();
        let hit = e.hit_model([20.0, 5.05]).unwrap();
        e.select(vec![hit], true);
        let lit = e.lit_references(0.4);
        assert_eq!(
            lit,
            vec![(
                Geometry::Line {
                    start: [0.0, 5.0],
                    end: [30.0, 5.0]
                },
                true,
                false,
                false
            )]
        );
        let err = e.delete_selection().unwrap_err();
        assert!(
            err.contains("belongs to the model or another sketch"),
            "{err}"
        );
        e.toggle_construction();
        assert!(applied_ops(&mut e).is_empty());
        assert_eq!(
            e.selected_references(),
            vec![("Pad".into(), element(ElementKind::Edge, 3))]
        );
    }

    /// In a part's sketch the pointer where it meets the plane takes of
    /// the underlay only what lies in it; what lies off it only at the
    /// point of it the view draws under the pointer, which the host finds
    /// (hovering empty space lit the model's edges
    /// projected up to the plane, and so did a drag's snap).
    #[test]
    fn off_the_plane_the_underlay_is_taken_only_where_it_is_drawn() {
        use cad_sketch::model::underlay_id;
        let mut e = line_over_the_model();
        e.model.set_seen_only(true);
        e.set_reach(Reach::Plane);
        e.pointer_move([20.0, 5.05], Mods::default());
        assert_eq!(e.hover, None, "its projection shows nothing");
        assert_eq!(e.hit_model([20.0, 5.05]), None);
        let snap = |e: &Editor| {
            cad_sketch::snap::Snapper::new(&e.model, SnapSettings::default())
                .snap([20.0, 5.05], &[], &[])
                .kind
        };
        assert!(!matches!(snap(&e), SnapKind::OnCurve { .. }), "nor snaps");
        // the model's edge drawn under the pointer, at its projection
        e.set_reach(Reach::Item(SketchItem::Edge {
            geo: underlay_id(2),
        }));
        e.pointer_move([20.0, 5.05], Mods::default());
        assert_eq!(
            e.hover,
            Some(SketchItem::Edge {
                geo: underlay_id(2)
            })
        );
        assert_eq!(
            snap(&e),
            SnapKind::OnCurve {
                geo: underlay_id(2)
            }
        );
        // a drawing's sketch: its underlay lies in its sheet
        e.model.set_seen_only(false);
        e.set_reach(Reach::All);
        e.pointer_move([20.0, 5.05], Mods::default());
        assert!(e.hover.is_some());
    }

    /// Another sketch's curve off the plane, found where the view draws
    /// it, is the one taken, wherever its projection falls, and Pierce
    /// takes it as the curve that crosses the plane (a
    /// curve of a sketch on the Front Plane, to pierce one on the Top
    /// Plane).
    #[test]
    fn another_sketchs_curve_found_where_it_is_drawn_is_taken() {
        use cad_protocol::methods::feature::ElementRef;
        use cad_sketch::model::underlay_id;
        let mut e = over_the_model();
        let mut items = e.model.underlay().to_vec();
        items.push(cad_sketch::UnderlayItem {
            source: ElementRef {
                object: "Sketch1".into(),
                element: ElementName("Geo1".into()),
            },
            geometry: Geometry::Line {
                start: [0.0, 10.0],
                end: [30.0, 10.0],
            },
            in_plane: false,
            // the engine says it crosses the plane, so Pierce takes it
            crosses: true,
            space: None,
        });
        e.set_underlay(items);
        e.other_sketches = ["Sketch1".into()].into_iter().collect();
        e.model.set_seen_only(true);
        let at = [8.0, 10.0];
        let item = e
            .underlay_item(&"Sketch1".into(), GeoId(1), None, at)
            .unwrap();
        assert_eq!(
            item,
            SketchItem::Edge {
                geo: underlay_id(2)
            }
        );
        e.set_reach(Reach::Plane);
        e.pointer_move(at, Mods::default());
        assert_eq!(e.hover, None, "at its projection");
        e.set_reach(Reach::Item(item));
        e.pointer_move(at, Mods::default());
        assert_eq!(e.hover, Some(item), "where the view draws it");
        e.relation(Relation::Pierce);
        e.set_reach(Reach::Item(item));
        e.pointer_move(at, Mods::default());
        assert_eq!(e.project_hover, Some(2), "the curve Pierce takes");
    }

    /// The model's edge the view draws under the pointer is the one the
    /// sketch takes, found by its points as drawn, wherever other edges'
    /// projections pass (on a real part, a body's front
    /// edge clicked projected the edge behind it on the same line, and a
    /// click there could take another body's edge crossing it). Here three
    /// edges' projections pass through one point: one in the plane, a
    /// shorter one behind it on its line, another body's across both.
    #[test]
    fn the_models_edge_drawn_under_the_pointer_is_the_one_taken() {
        use cad_core::ids::ElementKind;
        use cad_protocol::methods::feature::ElementRef;
        use cad_sketch::model::underlay_id;
        let mut e = Editor::new(rect_state());
        e.px = 0.1;
        let item = |object: &str, kind, i, geometry, in_plane| cad_sketch::UnderlayItem {
            source: ElementRef {
                object: object.into(),
                element: element(kind, i),
            },
            geometry,
            in_plane,
            crosses: false,
            space: None,
        };
        let line = |a: [f64; 2], b: [f64; 2]| Geometry::Line { start: a, end: b };
        let spline =
            cad_sketch::spline::by_poles(&[[0.0, 60.0], [10.0, 80.0], [30.0, 40.0], [40.0, 60.0]])
                .unwrap();
        e.set_underlay(vec![
            // behind first: of the projections through the point clicked,
            // the nearest was taken, here the first
            item(
                "Pad",
                ElementKind::Edge,
                2,
                line([10.0, 0.0], [30.0, 0.0]),
                false,
            ),
            item(
                "Pad",
                ElementKind::Edge,
                1,
                line([0.0, 0.0], [30.0, 0.0]),
                true,
            ),
            item(
                "Boss",
                ElementKind::Edge,
                5,
                line([20.0, -10.0], [20.0, 10.0]),
                false,
            ),
            item(
                "Pad",
                ElementKind::Vertex,
                1,
                Geometry::Point { at: [0.0, 0.0] },
                true,
            ),
            // a circle on a face square to the plane, seen edge-on: the line
            // over its extent, and a half of one beside it, shorter
            item(
                "Pad",
                ElementKind::Edge,
                8,
                line([-5.0, 40.0], [5.0, 40.0]),
                false,
            ),
            item(
                "Pad",
                ElementKind::Edge,
                9,
                line([-5.0, 40.0], [0.0, 40.0]),
                false,
            ),
            item("Pad", ElementKind::Edge, 10, spline.clone(), false),
        ]);
        e.model.set_seen_only(true);
        let edge = |k: usize| {
            Some(SketchItem::Edge {
                geo: underlay_id(k),
            })
        };
        // its points as the view draws them, end to end, either way round
        let along = |a: [f64; 2], b: [f64; 2]| -> Vec<Point2> {
            (0..=8)
                .map(|i| {
                    let t = i as f64 / 8.0;
                    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
                })
                .collect()
        };
        assert_eq!(
            e.underlay_seen(&along([0.0, 0.0], [30.0, 0.0]), false),
            edge(1)
        );
        assert_eq!(
            e.underlay_seen(&along([30.0, 0.0], [10.0, 0.0]), false),
            edge(0)
        );
        assert_eq!(
            e.underlay_seen(&along([20.0, -10.0], [20.0, 10.0]), false),
            edge(2)
        );
        // drawn as a closed curve, out along the line and back
        let folded: Vec<Point2> = (0..=24)
            .map(|i| {
                let t = std::f64::consts::TAU * i as f64 / 24.0;
                [5.0 * t.cos(), 40.0]
            })
            .collect();
        assert_eq!(e.underlay_seen(&folded, false), edge(4));
        // drawn as the view's mesh has it, at other points than the item is
        // sampled at, with the view zoomed in far
        let drawn = cad_sketch::spline::sample(&spline, 7).unwrap();
        e.px = 1e-4;
        assert_eq!(e.underlay_seen(&drawn, false), edge(6));
        e.px = 0.1;
        assert_eq!(
            e.underlay_seen(&[[0.0, 0.0]], true),
            Some(SketchItem::Point {
                geo: underlay_id(3),
                pos: PointPos::Start
            })
        );
        assert_eq!(
            e.underlay_seen(&along([0.0, 5.0], [30.0, 5.0]), false),
            None,
            "an edge the underlay has none of takes nothing"
        );
        // each taken alone where all three pass, the one behind projected
        let at = [20.0, 0.0];
        for k in [0, 1, 2] {
            let item = edge(k).unwrap();
            e.set_reach(Reach::Item(item));
            assert_eq!(e.hit_model(at), Some(item));
        }
        e.toggle_project();
        e.set_reach(Reach::Item(edge(0).unwrap()));
        assert!(e.project_at(at));
        assert_eq!(
            applied_ops(&mut e),
            vec![SketchOp::Project {
                object: "Pad".into(),
                element: element(ElementKind::Edge, 2)
            }]
        );
    }

    /// Automode Dimension finds the model under the pointer on every move:
    /// over a big part's underlay (100,000 edges and as many vertices,
    /// some linked already) within the click budget, even in a debug
    /// build; and selecting, which takes the model too.
    #[test]
    fn a_pointer_move_over_a_big_model_is_within_the_budget() {
        use cad_core::ids::ElementKind;
        use cad_protocol::methods::feature::ElementRef;
        let n = 100_000;
        let mut items = Vec::with_capacity(2 * n);
        for i in 0..n {
            let x = (i % 1000) as f64;
            let y = (i / 1000) as f64;
            let source = |kind, j: usize| ElementRef {
                object: "Pad".into(),
                element: element(kind, j as u32 + 1),
            };
            items.push(cad_sketch::UnderlayItem {
                source: source(ElementKind::Vertex, i),
                geometry: Geometry::Point { at: [x, y] },
                in_plane: false,
                crosses: false,
                space: None,
            });
            items.push(cad_sketch::UnderlayItem {
                source: source(ElementKind::Edge, i),
                geometry: Geometry::Line {
                    start: [x, y],
                    end: [x + 0.5, y + 0.5],
                },
                in_plane: false,
                crosses: false,
                space: None,
            });
        }
        let mut e = Editor::new(SketchState::default());
        e.px = 0.01;
        e.set_underlay(items);
        let mut state = e.model.state.clone();
        state.external = (0..200)
            .map(|i| cad_protocol::sketch::GeometryItem {
                id: GeoId(-3 - i),
                geometry: Geometry::Point {
                    at: [i as f64, 50.0],
                },
                construction: true,
            })
            .collect();
        e.set_state(state);
        e.start_dimension();
        let start = std::time::Instant::now();
        for i in 0..10 {
            e.pointer_move([500.25 + f64::from(i), 40.25], Mods::default());
        }
        let per_move = start.elapsed() / 10;
        assert!(per_move < crate::perf::TEST_BUDGET, "{per_move:?} a move");
        assert!(
            matches!(e.hover, Some(SketchItem::Edge { .. })),
            "{:?}",
            e.hover
        );
        e.escape();
        e.escape();
        let start = std::time::Instant::now();
        e.pointer_move([500.25, 40.25], Mods::default());
        let selecting = start.elapsed();
        assert!(
            selecting < crate::perf::TEST_BUDGET,
            "{selecting:?} selecting"
        );
        assert!(
            matches!(e.hover, Some(SketchItem::Edge { .. })),
            "{:?}",
            e.hover
        );
    }

    /// A sketch shown or hidden while this one is open: the underlay
    /// comes again, and what pointed into the old one lets go, the
    /// sketch's own picks stay.
    #[test]
    fn a_new_underlay_drops_picks_of_the_old() {
        use cad_core::ids::ElementKind;
        use cad_protocol::methods::feature::ElementRef;
        let mut e = over_the_model();
        let line = |object: &str| cad_sketch::UnderlayItem {
            source: ElementRef {
                object: object.into(),
                element: element(ElementKind::Edge, 1),
            },
            geometry: Geometry::Line {
                start: [0.0, 10.0],
                end: [30.0, 10.0],
            },
            in_plane: true,
            crosses: false,
            space: None,
        };
        let mut items = e.model.underlay().to_vec();
        items.push(line("Sketch1"));
        e.set_underlay(items.clone());
        e.other_sketches = ["Sketch1".into()].into_iter().collect();
        e.click([8.0, 10.05], Mods::default());
        assert_eq!(e.selection.len(), 1);
        let own = SketchItem::origin();
        e.selection.push(own);
        e.mode = EditMode::Relation {
            relation: Relation::Coincident,
            picked: vec![SketchItem::Edge {
                geo: cad_sketch::model::underlay_id(2),
            }],
        };
        items.pop();
        items.insert(0, line("Sketch2"));
        e.replace_underlay(items, ["Sketch2".into()].into_iter().collect());
        assert_eq!(e.selection, vec![own], "the sketch's own pick stays");
        assert!(matches!(&e.mode, EditMode::Relation { picked, .. } if picked.is_empty()));
        assert!(e.is_other_sketch(cad_sketch::model::underlay_id(0)));
        assert!(!e.is_other_sketch(cad_sketch::model::underlay_id(2)));
    }

    #[test]
    fn the_snap_switches_reach_the_tool() {
        use cad_sketch::snap::SnapKind;
        let mut e = over_the_model();
        e.start_tool(SketchTool::Line).unwrap();
        let kind = |e: &mut Editor, p: Point2| {
            e.pointer_move(p, Mods::default());
            e.snap.map(|s| s.kind)
        };
        assert!(matches!(
            kind(&mut e, [-10.2, 0.1]),
            Some(SnapKind::Point { .. })
        ));
        assert!(matches!(
            kind(&mut e, [23.7, 23.7]),
            Some(SnapKind::OnCurve { .. })
        ));
        e.snaps.points = false;
        assert!(!matches!(
            kind(&mut e, [-10.2, 0.1]),
            Some(SnapKind::Point { .. })
        ));
        e.snaps.curves = false;
        assert!(!matches!(
            kind(&mut e, [23.7, 23.7]),
            Some(SnapKind::OnCurve { .. })
        ));
        e.snaps.inference = false;
        assert!(
            kind(&mut e, [-10.2, 0.1]).is_none_or(|k| k == SnapKind::Free || k == SnapKind::Grid),
            "nothing left to snap to"
        );
    }

    #[test]
    fn a_line_from_a_model_circles_quadrant_holds_there() {
        let mut e = over_the_model();
        e.start_tool(SketchTool::Line).unwrap();
        // The circle (centre 20, 20, radius 5): its top quadrant.
        e.click([20.2, 25.1], Mods::default());
        e.click([40.0, 40.0], Mods::default());
        let reqs = e.take_requests();
        let [Request::Apply { ops, .. }] = &reqs[..] else {
            panic!("one batch: {reqs:?}");
        };
        let externals = ops
            .iter()
            .filter(|op| matches!(op, SketchOp::AddExternal { .. }))
            .count();
        assert_eq!(externals, 1, "the circle comes in once: {ops:?}");
        let kinds: Vec<_> = ops
            .iter()
            .filter_map(|op| match op {
                SketchOp::AddConstraint {
                    kind,
                    first,
                    second: Some(r),
                    ..
                } if r.geo.is_external() => Some((*kind, first.pos, r.pos)),
                _ => None,
            })
            .collect();
        assert!(
            kinds.contains(&(
                ConstraintKind::PointOnCurve,
                PointPos::Start,
                PointPos::None
            )) && kinds.contains(&(ConstraintKind::Vertical, PointPos::Start, PointPos::Mid)),
            "on the circle and plumb over its centre: {kinds:?}"
        );
    }

    #[test]
    fn a_line_snapped_to_the_model_projects_it_and_relates_to_it() {
        use cad_core::ids::ElementKind;
        let mut e = over_the_model();
        e.start_tool(SketchTool::Line).unwrap();
        e.pointer_move([20.3, 19.8], Mods::default());
        assert_eq!(e.snap.map(|s| s.is_underlay()), Some(true));
        e.click([20.3, 19.8], Mods::default());
        e.click([-10.2, 0.1], Mods::default());
        let reqs = e.take_requests();
        let [Request::Apply { ops, .. }] = &reqs[..] else {
            panic!("one batch: {reqs:?}");
        };
        let projected: Vec<_> = ops
            .iter()
            .filter_map(|op| match op {
                SketchOp::AddExternal { element, .. } => Some(element.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            projected,
            [
                element(ElementKind::Edge, 7),
                element(ElementKind::Vertex, 2)
            ]
        );
        let related: Vec<_> = ops
            .iter()
            .filter_map(|op| match op {
                SketchOp::AddConstraint {
                    kind: ConstraintKind::Coincident,
                    second: Some(r),
                    ..
                } => Some(r.geo),
                _ => None,
            })
            .collect();
        assert_eq!(
            related,
            [
                cad_sketch::pending_external(0),
                cad_sketch::pending_external(1)
            ]
        );
    }

    #[test]
    fn project_geometry_picks_the_model_and_undo_takes_it_back() {
        use cad_core::ids::ElementKind;
        use cad_protocol::methods::feature::ElementRef;
        let mut e = over_the_model();
        e.toggle_project();
        assert!(e.projecting());
        e.pointer_move([25.2, 20.0], Mods::default());
        assert_eq!(e.project_hover, Some(0));
        e.pointer_move([0.0, 40.0], Mods::default());
        assert_eq!(e.project_hover, None);
        assert!(
            !e.project_at([0.0, 40.0]),
            "nothing there: the app tries a face"
        );
        assert!(e.project_at([25.2, 20.0]));
        let reqs = e.take_requests();
        assert!(
            matches!(&reqs[..], [Request::Apply { name, ops, then: AfterApply::Step }]
            if name == "Project Geometry"
                && ops == &[SketchOp::Project { object: "Pad".into(), element: element(ElementKind::Edge, 7) }])
        );
        // The kernel's answer: the edge is in (its copy held to it), so it
        // is no longer offered.
        let mut state = rect_state();
        state.geometry.push(cad_sketch::GeometryItem {
            id: GeoId(0),
            geometry: Geometry::Circle {
                center: [20.0, 20.0],
                radius: 5.0,
            },
            construction: true,
        });
        let held = |id, kind, first: GeoRef, second: GeoRef| cad_sketch::Constraint {
            id: ConstraintId(id),
            kind,
            first,
            second: Some(second),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        let centre = |geo| GeoRef {
            geo,
            pos: PointPos::Mid,
        };
        let whole = |geo| GeoRef {
            geo,
            pos: PointPos::None,
        };
        state.constraints = vec![
            held(
                0,
                ConstraintKind::Coincident,
                centre(GeoId(0)),
                centre(GeoId(-3)),
            ),
            held(1, ConstraintKind::Equal, whole(GeoId(0)), whole(GeoId(-3))),
        ];
        state.external.push(cad_sketch::GeometryItem {
            id: GeoId(-3),
            geometry: Geometry::Circle {
                center: [20.0, 20.0],
                radius: 5.0,
            },
            construction: true,
        });
        state
            .external_links
            .push(cad_sketch::ExternalLink::projected(&ElementRef {
                object: "Pad".into(),
                element: element(ElementKind::Edge, 7),
            }));
        e.applied(state, &[], &[], AfterApply::Step);
        e.pointer_move([25.2, 20.0], Mods::default());
        assert_eq!(e.project_hover, None);
        // Undo sends the links back as they were: none.
        e.undo();
        let reqs = e.take_requests();
        assert!(matches!(&reqs[..], [Request::Apply { ops, .. }]
            if matches!(&ops[..], [SketchOp::Restore { external: Some(links), .. }] if links.is_empty())));
        assert!(e.escape());
        assert!(!e.projecting());
    }

    #[test]
    fn deleting_projected_geometry_unlinks_its_reference() {
        use cad_sketch::{Constraint, GeoRef, GeometryItem};
        let line = Geometry::Line {
            start: [0.0, 0.0],
            end: [10.0, 0.0],
        };
        let mut state = rect_state();
        state.geometry.push(GeometryItem {
            id: GeoId(0),
            geometry: line.clone(),
            construction: true,
        });
        state.external.push(GeometryItem {
            id: GeoId(-3),
            geometry: line,
            construction: true,
        });
        let lock = |id, pos| Constraint {
            id: ConstraintId(id),
            kind: ConstraintKind::Coincident,
            first: GeoRef { geo: GeoId(0), pos },
            second: Some(GeoRef {
                geo: GeoId(-3),
                pos,
            }),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        state.constraints = vec![lock(0, PointPos::Start), lock(1, PointPos::End)];
        let mut e = Editor::new(state);
        // its hold on the model, one On Edge relation to delete to free it
        assert_eq!(e.relation_count(), 1, "the projection's hold");
        e.select(vec![SketchItem::Edge { geo: GeoId(0) }], false);
        e.delete_selection().unwrap();
        let reqs = e.take_requests();
        assert!(matches!(&reqs[..], [Request::Apply { ops, .. }]
            if ops == &[SketchOp::DeleteGeometry { geo: GeoId(0) }, SketchOp::DeleteExternal { geo: GeoId(-3) }]));
    }

    /// What the model lost: selecting what holds to it
    /// takes its copy (a point as its point) and the user's relations to
    /// it; unlinking names each link once, the last first, as the ops
    /// before leave it (the engine takes a link's every external at once).
    #[test]
    fn missing_references_select_what_holds_and_unlink() {
        use cad_core::ids::ElementKind;
        use cad_sketch::{Constraint, GeoRef, GeometryItem};
        let line = |y| Geometry::Line {
            start: [0.0, y],
            end: [10.0, y],
        };
        let mut state = rect_state();
        state.geometry.push(GeometryItem {
            id: GeoId(0),
            geometry: line(0.0),
            construction: true,
        });
        state.geometry.push(GeometryItem {
            id: GeoId(1),
            geometry: Geometry::Point { at: [20.0, 0.0] },
            construction: true,
        });
        // Edge1 lost; Edge2 there; Edge3 lost, crossing twice; Vertex4 lost
        let externals = [
            (line(0.0), ElementKind::Edge, 1, true),
            (line(5.0), ElementKind::Edge, 2, false),
            (line(9.0), ElementKind::Edge, 3, true),
            (line(12.0), ElementKind::Edge, 3, true),
            (
                Geometry::Point { at: [20.0, 0.0] },
                ElementKind::Vertex,
                4,
                true,
            ),
        ];
        for (k, (geometry, kind, n, missing)) in externals.into_iter().enumerate() {
            state.external.push(GeometryItem {
                id: GeoId(-3 - k as i32),
                geometry,
                construction: true,
            });
            state.external_links.push(cad_sketch::ExternalLink {
                object: "Pad".into(),
                element: element(kind, n),
                mode: Default::default(),
                missing,
            });
        }
        let lock = |id, geo, ext, pos| Constraint {
            id: ConstraintId(id),
            kind: ConstraintKind::Coincident,
            first: GeoRef {
                geo: GeoId(geo),
                pos,
            },
            second: Some(GeoRef {
                geo: GeoId(ext),
                pos,
            }),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        let mut distance = lock(2, 0, -5, PointPos::None);
        distance.kind = ConstraintKind::Distance;
        distance.value = Some(9.0);
        state.constraints = vec![
            lock(0, 0, -3, PointPos::Start),
            lock(1, 0, -3, PointPos::End),
            distance,
            lock(3, 1, -7, PointPos::Start),
        ];
        let mut e = Editor::new(state);
        assert_eq!(
            e.model.missing_externals(),
            vec![GeoId(-3), GeoId(-5), GeoId(-6), GeoId(-7)]
        );
        e.select_held_to(GeoId(-3));
        assert_eq!(e.selection, vec![SketchItem::Edge { geo: GeoId(0) }]);
        e.select_held_to(GeoId(-5));
        assert_eq!(
            e.selection,
            vec![SketchItem::Constraint {
                id: ConstraintId(2)
            }]
        );
        e.select_held_to(GeoId(-7));
        assert_eq!(
            e.selection,
            vec![SketchItem::Point {
                geo: GeoId(1),
                pos: PointPos::Start
            }]
        );
        assert!(e.unlink_missing(Some(GeoId(-4))).is_err(), "not missing");
        e.unlink_missing(Some(GeoId(-5))).unwrap();
        let reqs = e.take_requests();
        assert!(
            matches!(&reqs[..], [Request::Apply { ops, .. }]
                if ops == &[SketchOp::DeleteExternal { geo: GeoId(-6) }]),
            "one op for the link's two externals: {reqs:?}"
        );
        e.unlink_missing(None).unwrap();
        assert!(e.selection.is_empty());
        let reqs = e.take_requests();
        assert!(
            matches!(&reqs[..], [Request::Apply { ops, .. }]
            if ops == &[
                SketchOp::DeleteExternal { geo: GeoId(-7) },
                SketchOp::DeleteExternal { geo: GeoId(-6) },
                SketchOp::DeleteExternal { geo: GeoId(-3) },
            ]),
            "{reqs:?}"
        );
    }

    /// Scale Sketch on First Dimension: in
    /// a part's first sketch, the first dimension typed scales all of it,
    /// in the dimension's undo step, shown at once and the view told;
    /// elsewhere it moves what it measures alone.
    #[test]
    fn the_first_dimension_of_the_first_sketch_scales_it() {
        let line = |id, start, end| cad_sketch::GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        let drawn = SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [40.0, 0.0]),
                line(1, [40.0, 0.0], [40.0, 20.0]),
            ],
            ..Default::default()
        };
        let mut placed = drawn.clone();
        let id = ConstraintId(0);
        placed.constraints.push(cad_sketch::Constraint {
            id,
            kind: ConstraintKind::Distance,
            first: GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: Some(40.0),
            driving: true,
            active: true,
            name: None,
            label: None,
            expression: None,
        });
        let typed = |scale_on_first| {
            let mut e = Editor::new(drawn.clone());
            e.scale_on_first = scale_on_first;
            e.history.record("Dimension", drawn.clone());
            e.in_flight = 1;
            e.applied(
                placed.clone(),
                &[],
                &[id],
                AfterApply::Dimension {
                    placement: [20.0, -5.0],
                },
            );
            e.take_requests();
            for c in "100".chars() {
                assert!(e.type_char(c));
            }
            assert!(e.enter());
            e
        };
        let mut e = typed(true);
        let reqs = e.take_requests();
        let [
            Request::Apply {
                name,
                ops,
                then: AfterApply::Amend,
            },
        ] = &reqs[..]
        else {
            panic!("{reqs:?}")
        };
        assert_eq!(name, "Dimension");
        let [SketchOp::Restore { geometry, .. }] = &ops[..] else {
            panic!("{ops:?}")
        };
        assert_eq!(
            geometry[1].geometry,
            Geometry::Line {
                start: [100.0, 0.0],
                end: [100.0, 50.0],
            }
        );
        assert_eq!(&e.model.state.geometry, geometry, "shown at once");
        assert_eq!(e.take_rescaled(), Some(2.5));
        assert_eq!(e.history.undo_label(), Some("Dimension"));
        let mut e = typed(false);
        let reqs = e.take_requests();
        assert!(
            matches!(&reqs[..], [Request::Apply { ops, .. }]
                if ops == &[SketchOp::SetDatum { constraint: id, value: 100.0 }]),
            "{reqs:?}"
        );
        assert_eq!(e.take_rescaled(), None);
    }

    /// A value typed while Automode Dimension's pick follows the pointer
    /// places the dimension there, as a click would, and is its value; Enter
    /// typed before its field opened applies it as the field opens, Esc
    /// keeps the measured value (the keys were dropped and
    /// Enter put the pick down with nothing made).
    #[test]
    fn typing_before_a_dimension_is_placed_places_it_and_is_its_value() {
        let drawn = SketchState {
            geometry: vec![cad_sketch::GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [40.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        };
        let id = ConstraintId(0);
        let mut placed = drawn.clone();
        placed.constraints.push(cad_sketch::Constraint {
            id,
            kind: ConstraintKind::Distance,
            first: whole(GeoId(0)),
            second: None,
            third: None,
            value: Some(40.0),
            driving: true,
            active: true,
            name: None,
            label: None,
            expression: None,
        });
        let picked = |keys: &str| {
            let mut e = Editor::new(drawn.clone());
            e.px = 0.1;
            e.scale_on_first = false;
            e.start_dimension();
            e.click([20.0, 0.0], Mods::default());
            e.pointer_move([20.0, -6.0], Mods::default());
            assert!(e.dimension_preview().is_some(), "it follows the pointer");
            for c in keys.chars() {
                match c {
                    '\n' => assert!(e.enter()),
                    '\u{1b}' => assert!(e.escape()),
                    c => assert!(e.type_char(c), "{c} is taken"),
                }
            }
            e
        };
        // placed where the pointer is at the first key
        let mut e = picked("1");
        let reqs = e.take_requests();
        assert!(
            matches!(&reqs[..], [Request::Apply { name, then: AfterApply::Dimension { placement }, .. }]
                if name == "Dimension" && *placement == [20.0, -6.0]),
            "{reqs:?}"
        );
        // the rest typed while it is made, then Enter: applied as it opens
        for c in "00".chars() {
            assert!(e.type_char(c));
        }
        assert!(e.enter());
        e.applied(
            placed.clone(),
            &[],
            &[id],
            AfterApply::Dimension {
                placement: [20.0, -6.0],
            },
        );
        assert!(e.dim_edit.is_none(), "applied");
        let ops: Vec<SketchOp> = e
            .take_requests()
            .into_iter()
            .flat_map(|r| match r {
                Request::Apply { ops, .. } => ops,
                _ => vec![],
            })
            .collect();
        assert!(
            ops.contains(&SketchOp::SetDatum {
                constraint: id,
                value: 100.0
            }),
            "{ops:?}"
        );
        // without Enter its field opens with what was typed
        let mut e = picked("25");
        e.take_requests();
        e.applied(
            placed.clone(),
            &[],
            &[id],
            AfterApply::Dimension {
                placement: [20.0, -6.0],
            },
        );
        assert_eq!(e.dim_edit.as_ref().map(|d| d.field.text()), Some("25"));
        // Esc: the measured value, no field
        let mut e = picked("3\u{1b}");
        e.take_requests();
        e.applied(
            placed.clone(),
            &[],
            &[id],
            AfterApply::Dimension {
                placement: [20.0, -6.0],
            },
        );
        assert!(e.dim_edit.is_none());
        assert!(!e.typing());
    }

    #[test]
    fn a_dimension_that_over_defines_becomes_a_reference_whoever_is_blamed() {
        let mut e = Editor::new(rect_state());
        let mut after = rect_state();
        let id = ConstraintId(after.constraints.len() as u32);
        after.constraints.push(cad_sketch::Constraint {
            id,
            kind: ConstraintKind::Distance,
            first: cad_protocol::sketch::GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: Some(10.0),
            driving: true,
            active: true,
            name: None,
            label: None,
            expression: None,
        });
        // The solver names a projection's lock, not the new dimension.
        after.solve.status = SolveStatus::Redundant;
        after.solve.redundant = vec![ConstraintId(0)];
        e.in_flight = 1;
        e.applied(
            after,
            &[],
            &[id],
            AfterApply::Dimension {
                placement: [5.0, -3.0],
            },
        );
        let reqs = e.take_requests();
        assert!(
            matches!(&reqs[..], [Request::Apply { ops, .. }]
                if ops.contains(&SketchOp::SetDriving { constraint: id, driving: false })),
            "{reqs:?}"
        );
        assert!(e.dim_edit.is_none(), "a reference has no value to type");
    }

    /// Horizontal or Equal started with nothing selected take one line
    /// after another until Esc, as they would every line selected first.
    #[test]
    fn a_relation_picked_after_it_starts_goes_on_until_esc() {
        let mut state = rect_state();
        for (i, (a, b)) in [
            ([0.0, 0.0], [40.0, 1.0]),
            ([0.0, 10.0], [30.0, 12.0]),
            ([0.0, 20.0], [20.0, 23.0]),
        ]
        .into_iter()
        .enumerate()
        {
            state.geometry.push(cad_sketch::GeometryItem {
                id: GeoId(i as i32),
                geometry: Geometry::Line { start: a, end: b },
                construction: false,
            });
        }
        let line = |i: i32| SketchItem::Edge { geo: GeoId(i) };
        let mut e = Editor::new(state);
        e.px = 0.1;
        e.relation(Relation::Horizontal);
        for i in 0..3 {
            e.relation_click(Relation::Horizontal, vec![], Some(line(i)));
            assert!(matches!(e.mode, EditMode::Relation { .. }), "still picking");
        }
        let reqs = e.take_requests();
        assert_eq!(reqs.len(), 3, "each line made horizontal: {reqs:?}");
        assert!(e.escape());
        assert!(matches!(e.mode, EditMode::Select));
        // Equal: each next line to the first
        e.relation(Relation::Equal);
        e.relation_click(Relation::Equal, vec![], Some(line(0)));
        let EditMode::Relation { picked, .. } = e.mode.clone() else {
            panic!("picking")
        };
        e.relation_click(Relation::Equal, picked, Some(line(1)));
        let EditMode::Relation { picked, .. } = e.mode.clone() else {
            panic!("still picking")
        };
        assert_eq!(picked, vec![line(0)], "the first stays");
        e.relation_click(Relation::Equal, picked, Some(line(2)));
        let reqs = e.take_requests();
        assert_eq!(reqs.len(), 2, "1 = 0, then 2 = 0: {reqs:?}");
        // Perpendicular is done once its pair is
        e.escape();
        e.relation(Relation::Perpendicular);
        e.relation_click(Relation::Perpendicular, vec![], Some(line(0)));
        let EditMode::Relation { picked, .. } = e.mode.clone() else {
            panic!("picking")
        };
        e.relation_click(Relation::Perpendicular, picked, Some(line(1)));
        assert!(matches!(e.mode, EditMode::Select));
    }

    #[test]
    fn a_relation_chosen_first_refuses_what_holds_or_says_otherwise() {
        // as the dock refuses it selected first
        let mut state = rect_state();
        state.geometry.push(cad_sketch::GeometryItem {
            id: GeoId(0),
            geometry: Geometry::Line {
                start: [0.0, 0.0],
                end: [40.0, 0.0],
            },
            construction: false,
        });
        state.constraints.push(cad_sketch::Constraint {
            id: cad_sketch::ConstraintId(0),
            kind: ConstraintKind::Horizontal,
            first: GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
        let line = SketchItem::Edge { geo: GeoId(0) };
        let mut e = Editor::new(state);
        e.px = 0.1;
        for (relation, said) in [
            (Relation::Horizontal, "already horizontal"),
            (Relation::Vertical, "so it cannot also be vertical"),
        ] {
            e.relation(relation);
            e.relation_click(relation, vec![], Some(line));
            assert!(
                e.take_requests().is_empty(),
                "nothing sent for {relation:?}"
            );
            assert!(
                e.messages
                    .iter()
                    .any(|(m, error)| *error && m.contains(said)),
                "{:?}",
                e.messages
            );
            assert!(
                matches!(&e.mode, EditMode::Relation { picked, .. } if picked.is_empty()),
                "still picking"
            );
            e.escape();
        }
    }

    #[test]
    fn a_dimension_value_drags_and_the_sketch_keeps_where_it_went() {
        let mut state = rect_state();
        state.geometry.push(cad_sketch::GeometryItem {
            id: GeoId(0),
            geometry: Geometry::Line {
                start: [0.0, 0.0],
                end: [40.0, 0.0],
            },
            construction: false,
        });
        let id = ConstraintId(0);
        state.constraints.push(cad_sketch::Constraint {
            id,
            kind: ConstraintKind::Distance,
            first: cad_protocol::sketch::GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: Some(40.0),
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
        let mut e = Editor::new(state);
        e.px = 0.1;
        let spec = DimSpec::from_constraint(e.constraint(id).unwrap()).unwrap();
        let at = e.dim_placement(id, &spec).unwrap();
        let text = dimension::layout(&e.model, &spec, at, e.px)
            .unwrap()
            .text_at;
        // The value picks over the line; a drag moves it, not the line.
        assert_eq!(e.hit(text), Some(SketchItem::Constraint { id }));
        assert!(e.begin_drag(SketchItem::Constraint { id }, text));
        let to = cad_sketch::geometry::add(text, [3.0, 12.0]);
        e.pointer_move(to, Mods::default());
        let dragged = e.dim_placement(id, &spec).unwrap();
        assert!(cad_sketch::geometry::distance(dragged, [at[0] + 3.0, at[1] + 12.0]) < 1e-9);
        assert!(
            e.take_requests().is_empty(),
            "nothing to the kernel mid-drag"
        );
        e.end_drag();
        let reqs = e.take_requests();
        let [Request::Apply { name, ops, .. }] = &reqs[..] else {
            panic!("{reqs:?}");
        };
        assert_eq!(name, "Move Dimension");
        let [SketchOp::SetLabel { constraint, label }] = ops.as_slice() else {
            panic!("{ops:?}");
        };
        assert_eq!(*constraint, id);
        let back = dimension::placement_of(&e.model, &spec, *label).unwrap();
        assert!(cad_sketch::geometry::distance(back, dragged) < 1e-9);
        assert!(
            cad_sketch::geometry::distance(e.dim_placement(id, &spec).unwrap(), dragged) < 1e-9,
            "stays where it was dropped"
        );
        assert_eq!(e.history.undo_label(), Some("Move Dimension"));
    }

    #[test]
    fn reference_dimensions_do_not_open_for_typing() {
        let mut state = rect_state();
        let id = ConstraintId(state.constraints.len() as u32);
        state.constraints.push(cad_sketch::Constraint {
            id,
            kind: ConstraintKind::Distance,
            first: cad_protocol::sketch::GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: Some(10.0),
            driving: false,
            active: true,
            name: None,
            label: None,
            expression: None,
        });
        let mut e = Editor::new(state);
        e.edit_dimension(id);
        assert!(e.dim_edit.is_none());
        assert_eq!(e.selection, vec![SketchItem::Constraint { id }]);
    }

    #[test]
    fn projected_geometry_does_not_drag() {
        let mut state = rect_state();
        state.external.push(cad_sketch::GeometryItem {
            id: GeoId(-3),
            geometry: Geometry::Line {
                start: [0.0, 0.0],
                end: [10.0, 0.0],
            },
            construction: true,
        });
        let mut e = Editor::new(state);
        assert!(!e.begin_drag(SketchItem::Edge { geo: GeoId(-3) }, [5.0, 0.0]));
    }

    #[test]
    fn typing_locks_a_field_and_enter_commits_with_a_dimension() {
        let mut e = Editor::new(rect_state());
        e.px = 0.1;
        e.start_tool(SketchTool::Line).unwrap();
        e.click([5.0, 5.0], Mods::default());
        e.pointer_move([25.0, 5.2], Mods::default());
        assert!(e.type_char('4'));
        assert!(e.type_char('0'));
        assert_eq!(e.fields()[0].value, 40.0);
        assert!(e.fields()[0].locked);
        assert!(e.enter());
        let reqs = e.take_requests();
        match &reqs[..] {
            [
                Request::Apply {
                    name,
                    ops,
                    then: AfterApply::Tool,
                },
            ] => {
                assert_eq!(name, "Line");
                assert!(ops.iter().any(|op| matches!(
                    op,
                    SketchOp::AddConstraint {
                        kind: ConstraintKind::Distance,
                        value: Some(v),
                        ..
                    } if (*v - 40.0).abs() < 1e-9
                )));
                assert!(ops.iter().any(|op| matches!(
                    op,
                    SketchOp::AddConstraint {
                        kind: ConstraintKind::Horizontal,
                        ..
                    }
                )));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(e.history.undo_label(), Some("Line"));
        assert!(e.busy());
        // A click while the commit is in flight waits for it.
        e.click([45.0, 30.0], Mods::default());
        assert!(e.take_requests().is_empty());
    }

    /// The one apply the editor queued: its name and ops.
    fn one_apply(e: &mut Editor) -> (String, Vec<SketchOp>) {
        match e.take_requests().as_slice() {
            [
                Request::Apply {
                    name,
                    ops,
                    then: AfterApply::Tool,
                },
            ] => (name.clone().into(), ops.clone()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_splines_control_points_show_on_command() {
        use cad_protocol::sketch::{GeoId, GeometryItem};
        let spline = cad_sketch::spline::interpolate(&[[0.0, 0.0], [10.0, 8.0], [20.0, 0.0]])
            .expect("a spline");
        let mut e = Editor::new(SketchState {
            geometry: vec![GeometryItem {
                id: GeoId(0),
                geometry: spline,
                construction: false,
            }],
            ..Default::default()
        });
        assert!(e.show_control_points().is_err(), "nothing selected");
        e.selection = vec![SketchItem::Edge { geo: GeoId(0) }];
        e.show_control_points().unwrap();
        let (name, ops) = match e.take_requests().as_slice() {
            [Request::Apply { name, ops, .. }] => (name.as_str().to_owned(), ops.clone()),
            other => panic!("{other:?}"),
        };
        assert_eq!(name, "Show Control Points");
        assert_eq!(ops, [SketchOp::ShowControlPoints { geo: GeoId(0) }]);
    }

    #[test]
    fn checks_mark_slips_and_exit_stops_once() {
        use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        let state = SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [10.0, 0.0]),
                // a gap of 0.01 at (10, 0)
                line(1, [10.01, 0.0], [10.0, 10.0]),
                // across the first
                line(2, [5.0, -5.0], [5.0, 5.0]),
            ],
            ..Default::default()
        };
        let mut e = Editor::new(state.clone());
        assert!(!e.exit_check(), "the gap stops Exit");
        assert_eq!(e.findings.len(), 1);
        assert_eq!(e.findings[0].problem, cad_sketch::check::Problem::Gap);
        assert!(
            e.messages.iter().any(|(m, _)| m.contains("1 gap")),
            "{:?}",
            e.messages
        );
        assert!(e.exit_check(), "seen: the next Exit leaves");
        // a change and the marks go
        e.set_state(state.clone());
        assert!(e.findings.is_empty());
        // Check Sketch reports the rest too
        e.check_sketch();
        let p: Vec<_> = e.findings.iter().map(|f| f.problem).collect();
        use cad_sketch::check::Problem as P;
        assert!(
            p.contains(&P::Gap) && p.contains(&P::Crossing) && p.contains(&P::OpenEnd),
            "{p:?}"
        );
        assert!(!e.finding_shapes(1.0).is_empty());
        assert!(e.escape(), "Esc clears the marks");
        assert!(e.findings.is_empty());
        // Find Intersections: a point where 2 crosses 0, held on both
        e.find_intersections();
        let (name, ops) = match e.take_requests().as_slice() {
            [Request::Apply { name, ops, .. }] => (name.as_str().to_owned(), ops.clone()),
            other => panic!("{other:?}"),
        };
        assert_eq!(name, "Find Intersections");
        assert!(matches!(
            ops[0],
            SketchOp::AddGeometry { geometry: Geometry::Point { at }, .. } if at == [5.0, 0.0]
        ));
        assert_eq!(ops.len(), 3, "the point and two holds: {ops:?}");
    }

    #[test]
    fn a_trim_stroke_from_a_host_that_clicks_on_release() {
        use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        let mut e = Editor::new(SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [30.0, 0.0]),
                line(1, [10.0, -5.0], [10.0, 5.0]),
                line(2, [20.0, -5.0], [20.0, 5.0]),
            ],
            ..Default::default()
        });
        e.start_tool(SketchTool::Trim).unwrap();
        // a drawing's sheet: hovers, then only held moves and the release
        e.pointer_move([5.0, 3.0], Mods::default());
        e.pointer_drag([15.0, 3.0], Mods::default());
        e.pointer_drag([25.0, 3.0], Mods::default());
        assert!(e.stroke_end([25.0, 3.0], Mods::default()));
        let (name, ops) = one_apply(&mut e);
        assert_eq!(name, "Trim");
        assert_eq!(ops.len(), 2, "both uprights' tops: {ops:?}");
        assert!(e.tool.is_some(), "Trim stays for the next");
        // a line tool's dragged release is not a click here
        e.start_tool(SketchTool::Line).unwrap();
        e.pointer_drag([1.0, 1.0], Mods::default());
        assert!(!e.stroke_end([1.0, 1.0], Mods::default()));
    }

    #[test]
    fn a_selection_drags_together() {
        use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
        let circle = |id, center| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Circle {
                center,
                radius: 2.0,
            },
            construction: false,
        };
        let mut e = Editor::new(SketchState {
            geometry: vec![
                circle(0, [0.0, 0.0]),
                circle(1, [10.0, 0.0]),
                circle(2, [20.0, 0.0]),
            ],
            ..Default::default()
        });
        // the first two selected, and a point of the second (it goes whole)
        e.selection = vec![
            SketchItem::Edge { geo: GeoId(0) },
            SketchItem::Edge { geo: GeoId(1) },
            SketchItem::Point {
                geo: GeoId(1),
                pos: PointPos::Mid,
            },
        ];
        assert!(e.begin_drag(SketchItem::Edge { geo: GeoId(0) }, [2.0, 0.0]));
        e.pointer_move([3.0, 1.0], Mods::default());
        match e.take_requests().as_slice() {
            [Request::Move { geo, along, .. }] => {
                assert_eq!(*geo, GeoId(0));
                assert_eq!(
                    along,
                    &[GeoRef {
                        geo: GeoId(1),
                        pos: PointPos::None
                    }]
                );
            }
            other => panic!("{other:?}"),
        }
        e.end_drag();
        // one not selected drags alone
        assert!(e.begin_drag(SketchItem::Edge { geo: GeoId(2) }, [22.0, 0.0]));
        e.pointer_move([23.0, 1.0], Mods::default());
        assert!(matches!(
            e.take_requests().as_slice(),
            [_, Request::Move { along, .. }] if along.is_empty()
        ));
    }

    /// A CV curve shown by its control points as the Bezier tool leaves
    /// it (FreeCAD's internal geometry, the legs): the curve,
    /// a circle on each control point and a point on each end, each held
    /// by an internal alignment, and a construction line along each leg
    /// held by coincidents to the circles' centres.
    fn shown_curve(poles: &[[f64; 2]]) -> SketchState {
        use cad_protocol::sketch::{
            Constraint, ConstraintId, ConstraintKind, GeoId, GeoRef, Geometry, GeometryItem,
            PointPos,
        };
        let mut s = SketchState::default();
        let add = |s: &mut SketchState, geometry, construction| {
            let id = GeoId(s.geometry.len() as i32);
            s.geometry.push(GeometryItem {
                id,
                geometry,
                construction,
            });
            id
        };
        let curve = add(&mut s, cad_sketch::spline::by_poles(poles).unwrap(), false);
        let circles: Vec<GeoId> = poles
            .iter()
            .map(|p| {
                let circle = Geometry::Circle {
                    center: *p,
                    radius: 2.0,
                };
                add(&mut s, circle, true)
            })
            .collect();
        let ends = [poles[0], poles[poles.len() - 1]];
        let knots: Vec<GeoId> = ends
            .iter()
            .map(|p| add(&mut s, Geometry::Point { at: *p }, true))
            .collect();
        let legs: Vec<GeoId> = poles
            .windows(2)
            .map(|w| {
                let leg = Geometry::Line {
                    start: w[0],
                    end: w[1],
                };
                add(&mut s, leg, true)
            })
            .collect();
        let rel = |kind, first, second| Constraint {
            id: ConstraintId(0),
            kind,
            first,
            second: Some(second),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        let at = |geo, pos| GeoRef { geo, pos };
        let on = at(curve, PointPos::None);
        for c in &circles {
            let r = rel(ConstraintKind::InternalAlignment, at(*c, PointPos::Mid), on);
            s.constraints.push(r);
        }
        for k in &knots {
            let r = rel(
                ConstraintKind::InternalAlignment,
                at(*k, PointPos::Start),
                on,
            );
            s.constraints.push(r);
        }
        for (i, leg) in legs.iter().enumerate() {
            for (pos, circle) in [
                (PointPos::Start, circles[i]),
                (PointPos::End, circles[i + 1]),
            ] {
                let r = rel(
                    ConstraintKind::Coincident,
                    at(*leg, pos),
                    at(circle, PointPos::Mid),
                );
                s.constraints.push(r);
            }
        }
        for (i, c) in s.constraints.iter_mut().enumerate() {
            c.id = ConstraintId(i as u32);
        }
        s
    }

    /// A CV curve's end dragged into open space, as a hand drags it (small
    /// steps, each before the engine has answered the last, so the model
    /// here is a step behind), never snaps to its own knot's point,
    /// control point or leg a pixel behind it, and the drop adds no
    /// relation. It added a redundant coincident at every drop.
    #[test]
    fn a_cv_curves_end_drags_without_snapping_to_its_own_handles() {
        use cad_protocol::sketch::{GeoId, PointPos};
        // away from the origin and the axes: nothing else to snap to
        let poles = [[30.0, 15.0], [40.0, 35.0], [55.0, 35.0], [65.0, 15.0]];
        for pos in [PointPos::Start, PointPos::End] {
            let mut e = Editor::new(shown_curve(&poles));
            e.px = 0.1;
            let from = if pos == PointPos::Start {
                poles[0]
            } else {
                poles[3]
            };
            assert!(e.begin_drag(SketchItem::Point { geo: GeoId(0), pos }, from));
            // within the pick tolerance of where it was, step by step
            for i in 1..=6 {
                let d = 0.1 * i as f64;
                e.pointer_move([from[0] - d, from[1] - d], Mods::default());
                assert!(e.snap.is_none(), "{pos:?}, step {i}: {:?}", e.snap);
            }
            e.end_drag();
            let added = applied_ops(&mut e);
            assert!(
                added.is_empty(),
                "{pos:?}: a drop in open space adds {added:?}"
            );
        }
    }

    /// A spline or an ellipse taken by its curve goes whole; the press
    /// dragged nothing.
    #[test]
    fn a_spline_and_an_ellipse_drag_by_their_curve() {
        use cad_protocol::sketch::{GeoId, Geometry, GeometryItem, PointPos};
        let poles = [[30.0, 15.0], [40.0, 35.0], [55.0, 35.0], [65.0, 15.0]];
        let mut state = shown_curve(&poles);
        let ellipse = GeoId(state.geometry.iter().map(|g| g.id.0).max().unwrap_or(-1) + 1);
        state.geometry.push(GeometryItem {
            id: ellipse,
            geometry: Geometry::Ellipse {
                center: [100.0, 50.0],
                major_radius: 10.0,
                minor_radius: 5.0,
                angle: 0.0,
            },
            construction: false,
        });
        // the middle of what each is moved by
        for (geo, on, middle) in [
            (GeoId(0), [47.5, 30.0], [47.5, 25.0]),
            (ellipse, [110.0, 50.0], [100.0, 50.0]),
        ] {
            let mut e = Editor::new(state.clone());
            assert!(e.begin_drag(SketchItem::Edge { geo }, on), "{geo:?}");
            e.pointer_move([on[0] + 3.0, on[1] - 2.0], Mods::default());
            match e.take_requests().as_slice() {
                [
                    Request::Move {
                        geo: g, pos, to, ..
                    },
                ] => {
                    assert_eq!((*g, *pos), (geo, PointPos::None));
                    let want = [middle[0] + 3.0, middle[1] - 2.0];
                    assert!(
                        (to[0] - want[0]).hypot(to[1] - want[1]) < 1e-9,
                        "{geo:?}: {to:?} for {want:?}"
                    );
                }
                other => panic!("{other:?}"),
            }
        }
    }

    /// A circle with its centre held is dragged by its rim, which its radius
    /// is free to follow; one free to move goes whole.
    #[test]
    fn a_circle_whose_centre_is_held_drags_by_its_rim() {
        use cad_protocol::sketch::{GeoId, GeoRef, Geometry, GeometryItem, PointPos};
        let geo = GeoId(0);
        let whole = GeoRef {
            geo,
            pos: PointPos::None,
        };
        let centre = GeoRef {
            geo,
            pos: PointPos::Mid,
        };
        for (free, pos, to) in [
            (vec![whole], PointPos::Start, [14.0, 1.0]),
            (vec![centre, whole], PointPos::None, [4.0, 1.0]),
            (vec![centre], PointPos::None, [4.0, 1.0]),
        ] {
            let mut state = SketchState {
                geometry: vec![GeometryItem {
                    id: geo,
                    geometry: Geometry::Circle {
                        center: [0.0, 0.0],
                        radius: 10.0,
                    },
                    construction: false,
                }],
                ..Default::default()
            };
            state.solve.free = free.clone();
            let mut e = Editor::new(state);
            assert!(e.begin_drag(SketchItem::Edge { geo }, [10.0, 0.0]));
            e.pointer_move([14.0, 1.0], Mods::default());
            match e.take_requests().as_slice() {
                [Request::Move { pos: p, to: t, .. }] => {
                    assert_eq!((*p, *t), (pos, to), "{free:?}");
                }
                other => panic!("{other:?}"),
            }
        }
    }

    /// What has moved since the drag began is not snapped to: it moves with
    /// the point, and the two chased each other. What stands
    /// still is.
    #[test]
    fn a_dragged_point_does_not_snap_to_what_follows_it() {
        use cad_protocol::sketch::{GeoId, Geometry, GeometryItem, PointPos};
        let line = |id, start, end| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        let state = |at: f64, by: f64| SketchState {
            geometry: vec![
                line(0, [30.0, 15.0], [at, 15.0]),
                line(1, [60.0 + by, 40.0], [60.0 + by, 15.0]),
            ],
            ..Default::default()
        };
        for (by, snaps) in [(0.0, true), (2.0, false)] {
            let mut e = Editor::new(state(50.0, 0.0));
            e.px = 0.1;
            let end = SketchItem::Point {
                geo: GeoId(0),
                pos: PointPos::End,
            };
            assert!(e.begin_drag(end, [50.0, 15.0]));
            e.pointer_move([55.0, 15.0], Mods::default());
            e.moved(state(55.0, by));
            e.pointer_move([60.0 + by + 0.2, 15.1], Mods::default());
            assert_eq!(e.snap.is_some(), snaps, "moved by {by}: {:?}", e.snap);
        }
    }

    /// A step that failed: the pointer's last place still goes to the engine,
    /// not only when it moves again.
    #[test]
    fn a_drag_goes_on_from_the_pointer_after_a_step_that_failed() {
        use cad_protocol::sketch::{GeoId, PointPos};
        let poles = [[30.0, 15.0], [40.0, 35.0], [55.0, 35.0], [65.0, 15.0]];
        let mut e = Editor::new(shown_curve(&poles));
        let end = SketchItem::Point {
            geo: GeoId(0),
            pos: PointPos::End,
        };
        assert!(e.begin_drag(end, poles[3]));
        e.pointer_move([66.0, 12.0], Mods::default());
        e.pointer_move([70.0, 5.0], Mods::default());
        assert_eq!(e.take_requests().len(), 1, "one step at a time");
        e.move_failed(&cad_words::Text::verbatim("no"));
        match e.take_requests().as_slice() {
            [Request::Move { to, phase, .. }] => {
                assert_eq!((*to, *phase), ([70.0, 5.0], DragPhase::Update));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn mirror_started_with_its_centerline_selected_mirrors_at_once() {
        use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
        let item = |id, start, end, construction| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction,
        };
        let mut e = Editor::new(SketchState {
            geometry: vec![
                item(0, [5.0, 0.0], [10.0, 5.0], false),
                item(1, [0.0, -10.0], [0.0, 10.0], true),
            ],
            ..Default::default()
        });
        e.selection = vec![
            SketchItem::Edge { geo: GeoId(0) },
            SketchItem::Edge { geo: GeoId(1) },
        ];
        e.start_tool(SketchTool::Mirror).unwrap();
        let (name, ops) = one_apply(&mut e);
        assert_eq!(name, "Mirror");
        assert!(matches!(
            ops.first(),
            Some(SketchOp::AddGeometry { geometry: Geometry::Line { start, .. }, .. })
                if *start == [-5.0, 0.0]
        ));
        assert!(e.tool.is_none(), "the tool ends with the copies");
    }

    /// A line selected, Mirror; the centerline to mirror about lights
    /// under the pointer, as with no tool. A drawing tool lights the
    /// curve its snap holds to.
    #[test]
    fn a_tool_lights_what_a_click_would_take() {
        use cad_protocol::sketch::{GeoId, Geometry, GeometryItem};
        let item = |id, start, end, construction| GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction,
        };
        let mut e = Editor::new(SketchState {
            geometry: vec![
                item(0, [5.0, 0.0], [10.0, 5.0], false),
                item(1, [0.0, -10.0], [0.0, 10.0], true),
            ],
            ..Default::default()
        });
        e.px = 0.1;
        e.selection = vec![SketchItem::Edge { geo: GeoId(0) }];
        e.start_tool(SketchTool::Mirror).unwrap();
        e.pointer_move([0.05, 4.0], Mods::default());
        assert_eq!(e.hovered(), Some(SketchItem::Edge { geo: GeoId(1) }));
        e.pointer_move([30.0, 30.0], Mods::default());
        assert_eq!(e.hovered(), None);
        e.end_tool();
        e.start_tool(SketchTool::Line).unwrap();
        e.pointer_move([6.0, 1.04], Mods::default());
        assert_eq!(e.hovered(), Some(SketchItem::Edge { geo: GeoId(0) }));
        // its middle, no dot of its own: the line
        e.pointer_move([7.5, 2.55], Mods::default());
        assert_eq!(e.hovered(), Some(SketchItem::Edge { geo: GeoId(0) }));
        e.pointer_move([10.0, 5.0], Mods::default());
        assert_eq!(
            e.hovered(),
            Some(SketchItem::Point {
                geo: GeoId(0),
                pos: cad_protocol::sketch::PointPos::End
            })
        );
    }

    #[test]
    fn a_circle_with_a_typed_radius_and_a_three_point_arc() {
        let mut e = Editor::new(rect_state());
        e.px = 0.1;
        e.start_tool(SketchTool::Circle).unwrap();
        e.click([10.0, 10.0], Mods::default());
        e.pointer_move([14.0, 10.0], Mods::default());
        assert_eq!(e.fields()[0].label, "Radius");
        assert!(e.type_char('8'));
        assert!(e.enter());
        let (name, ops) = one_apply(&mut e);
        assert_eq!(name, "Circle");
        assert!(matches!(
            ops[0],
            SketchOp::AddGeometry {
                geometry: Geometry::Circle { radius, .. },
                ..
            } if radius == 8.0
        ));
        assert!(ops.iter().any(|op| matches!(
            op,
            SketchOp::AddConstraint {
                kind: ConstraintKind::Radius,
                value: Some(v),
                ..
            } if *v == 8.0
        )));

        let mut e = Editor::new(rect_state());
        e.px = 0.1;
        e.start_tool(SketchTool::ArcThreePoint).unwrap();
        for p in [[10.0, 0.0], [-10.0, 0.0], [0.0, 10.0]] {
            e.click(p, Mods::default());
        }
        let (name, ops) = one_apply(&mut e);
        assert_eq!(name, "Arc");
        assert!(matches!(
            ops[0],
            SketchOp::AddGeometry {
                geometry: Geometry::Arc { .. },
                ..
            }
        ));
        assert_eq!(e.history.undo_label(), Some("Arc"));
        assert_eq!(e.tool_kind(), Some(SketchTool::ArcThreePoint), "stays");
    }

    #[test]
    #[ignore = "draft: one Esc puts a sketch tool down; this changes at its hardening"]
    fn a_spline_ends_on_a_double_click_a_right_click_or_escape() {
        let spline = |e: &mut Editor| {
            let (name, ops) = one_apply(e);
            assert_eq!(name, "Spline");
            assert!(matches!(
                ops[0],
                SketchOp::AddGeometry {
                    geometry: Geometry::BSpline { .. },
                    ..
                }
            ));
        };
        let start = || {
            let mut e = Editor::new(rect_state());
            e.px = 0.1;
            e.start_tool(SketchTool::Spline).unwrap();
            for p in [[10.0, 10.0], [20.0, 16.0], [30.0, 8.0]] {
                e.click(p, Mods::default());
            }
            assert!(e.take_requests().is_empty(), "nothing until it ends");
            e
        };
        // the second click of a double-click
        let mut e = start();
        e.click([30.0, 8.0], Mods::default());
        spline(&mut e);
        let mut e = start();
        e.finish();
        spline(&mut e);
        assert_eq!(e.tool_kind(), Some(SketchTool::Spline));
        let mut e = start();
        assert!(e.escape());
        spline(&mut e);
        assert!(e.tool.is_some(), "the first Escape ends the spline");
    }

    #[test]
    fn points_place_one_per_click_and_escape_leaves() {
        let mut e = Editor::new(rect_state());
        e.px = 0.1;
        e.start_tool(SketchTool::Point).unwrap();
        e.click([0.2, 0.1], Mods::default());
        let (name, ops) = one_apply(&mut e);
        assert_eq!(name, "Point");
        assert!(ops.iter().any(|op| matches!(
            op,
            SketchOp::AddConstraint {
                kind: ConstraintKind::Coincident,
                ..
            }
        )));
        // The point comes back solved; then Escape leaves.
        let state = SketchState {
            geometry: vec![cad_protocol::sketch::GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Point { at: [0.0, 0.0] },
                construction: false,
            }],
            ..Default::default()
        };
        e.applied(state, &[GeoId(0)], &[ConstraintId(0)], AfterApply::Tool);
        assert!(e.escape());
        assert!(e.tool.is_none(), "nothing in progress: Escape leaves");
    }

    #[test]
    #[ignore = "draft: one Esc puts a sketch tool down; this changes at its hardening"]
    fn escape_peels_one_layer_at_a_time() {
        let mut e = Editor::new(rect_state());
        e.start_tool(SketchTool::Rectangle).unwrap();
        e.click([0.0, 0.0], Mods::default());
        e.type_char('1');
        assert!(e.escape(), "typed value");
        assert!(e.entry.is_none());
        assert!(e.tool.as_ref().unwrap().busy());
        assert!(e.escape(), "gesture");
        assert!(!e.tool.as_ref().unwrap().busy());
        assert!(e.escape(), "tool");
        assert!(e.tool.is_none());
        assert!(!e.escape(), "nothing left");
        assert!(
            e.start_tool(SketchTool::Slot).is_ok(),
            "every tool is built"
        );
    }

    /// OK with no gesture left puts down what is armed, a
    /// layer at a time, and with nothing armed leaves the sketch open.
    #[test]
    fn ok_puts_down_what_is_armed_a_layer_at_a_time() {
        let mut e = Editor::new(rect_state());
        e.px = 0.1;
        assert!(!e.armed() && !e.put_down(), "nothing armed");
        e.start_tool(SketchTool::Line).unwrap();
        e.click([0.0, 0.0], Mods::default());
        e.click([20.0, 0.0], Mods::default());
        let _ = e.take_requests();
        let line = SketchState {
            geometry: vec![cad_protocol::sketch::GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [20.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        };
        e.applied(line, &[GeoId(0)], &[], AfterApply::Tool);
        assert!(e.tool.as_ref().is_some_and(|t| t.busy()));
        assert!(e.right_click(), "the chain ends");
        assert!(e.tool.as_ref().is_some_and(|t| !t.busy()));
        assert!(!e.right_click(), "no gesture left");
        assert!(e.put_down() && e.tool.is_none(), "the tool goes");
        e.start_dimension();
        e.mode = EditMode::Dimension {
            picked: vec![SketchItem::Edge { geo: GeoId(0) }],
        };
        e.selection = vec![SketchItem::Edge { geo: GeoId(0) }];
        assert!(e.put_down(), "Automode Dimension's pick goes");
        assert_eq!(e.mode, EditMode::Dimension { picked: vec![] });
        assert!(e.selection.is_empty());
        assert!(e.put_down() && e.mode == EditMode::Select, "then it");
        e.relation(Relation::Tangent);
        assert!(e.armed());
        assert!(
            !e.right_click(),
            "a relation short of picks finishes nothing"
        );
        assert!(e.put_down() && !e.armed());
        assert!(!e.put_down(), "nothing armed, the sketch stays open");
    }

    /// A typed length of none or less is refused under its
    /// field, the chain going on; put right, Enter places it.
    #[test]
    fn a_typed_length_of_none_is_refused_under_its_field() {
        let mut e = Editor::new(rect_state());
        e.px = 0.1;
        e.start_tool(SketchTool::Line).unwrap();
        e.click([5.0, 5.0], Mods::default());
        e.pointer_move([25.0, 5.2], Mods::default());
        assert!(e.type_char('0'));
        assert!(e.enter(), "Enter is the field's");
        assert_eq!(
            e.entry
                .as_ref()
                .and_then(|x| x.value.error.as_ref())
                .map(|e| e.english()),
            Some(cad_sketch::entry::NOT_A_LENGTH.english().to_owned())
        );
        assert!(
            e.tool.as_ref().is_some_and(|t| t.busy()),
            "the chain goes on"
        );
        assert!(e.take_requests().is_empty(), "nothing drawn");
        assert!(e.tab(), "Tab stays too");
        assert_eq!(e.entry.as_ref().map(|x| x.field), Some(0));
        // a negative one the same
        assert!(e.backspace());
        assert!(e.type_char('-'));
        assert!(e.type_char('5'));
        assert!(e.enter());
        assert!(e.entry.as_ref().is_some_and(|x| x.value.error.is_some()));
        // put right: placed
        assert!(e.backspace() && e.backspace());
        assert!(e.type_char('8'));
        assert!(e.entry.as_ref().is_some_and(|x| x.value.error.is_none()));
        assert!(e.enter());
        assert_eq!(one_apply(&mut e).0, "Line");
    }

    /// A value typed before the gesture (a
    /// Bezier's degree) is what is typed, OK's first: Enter keeps it and
    /// the tool, and the curve drawn next has it; with nothing typed, the
    /// tool is put down.
    #[test]
    fn enter_keeps_a_value_typed_before_the_gesture_and_the_tool() {
        let mut e = Editor::new(SketchState::default());
        e.px = 0.1;
        e.start_tool(SketchTool::Bezier).unwrap();
        assert!(e.type_char('4'));
        assert!(e.enter(), "Enter is the field's");
        assert!(!e.typing(), "the field closes");
        assert!(e.tool.is_some(), "the tool stays");
        for p in [
            [0.0, 0.0],
            [10.0, 20.0],
            [20.0, 25.0],
            [30.0, 0.0],
            [40.0, 10.0],
        ] {
            e.click(p, Mods::default());
        }
        assert!(e.enter(), "the curve ends");
        let (_, ops) = one_apply(&mut e);
        assert!(
            ops.iter().any(|op| matches!(
                op,
                SketchOp::AddGeometry {
                    geometry: Geometry::BSpline { degree: 4, .. },
                    ..
                }
            )),
            "{ops:?}"
        );
        // typed, then emptied: nothing typed, the tool goes
        assert!(e.type_char('5'));
        assert!(e.backspace());
        assert!(!e.enter() && e.put_down() && e.tool.is_none());
    }

    /// A dimension's value it cannot take never stays open
    /// under a click: it goes, saying why, and the click does its own.
    #[test]
    fn an_invalid_dimension_value_goes_on_a_click_saying_why() {
        let mut e = Editor::new(SketchState {
            geometry: vec![cad_protocol::sketch::GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [20.0, 0.0],
                },
                construction: false,
            }],
            constraints: vec![cad_sketch::Constraint {
                id: ConstraintId(0),
                kind: ConstraintKind::Distance,
                first: whole(GeoId(0)),
                second: None,
                third: None,
                value: Some(20.0),
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            }],
            ..Default::default()
        });
        e.px = 0.1;
        // the pointer on its label, which goes for the field: it would stay
        // lit, nobody saying the pointer left it
        e.hover_widget = Some(SketchItem::Constraint {
            id: ConstraintId(0),
        });
        e.edit_dimension(ConstraintId(0));
        assert_eq!(e.hover_widget, None);
        assert!(e.type_char('0'));
        assert!(e.enter(), "Enter keeps it open, saying why");
        assert!(e.dim_edit.as_ref().is_some_and(|d| d.field.error.is_some()));
        e.take_messages();
        // a click on the line: the value goes, the line is selected
        e.click([3.0, 0.0], Mods::default());
        assert!(e.dim_edit.is_none());
        assert!(e.take_requests().is_empty(), "the dimension kept as it was");
        assert_eq!(e.selection, [SketchItem::Edge { geo: GeoId(0) }]);
        let said = e.take_messages();
        // why alone: the dimension kept its value in view
        assert!(
            said.iter()
                .any(|(m, error)| *error && m == cad_sketch::entry::NOT_A_LENGTH.text()),
            "{said:?}"
        );
    }

    #[test]
    fn pierce_picks_an_edge_of_the_model_that_crosses_the_plane() {
        use cad_core::ids::ElementKind;
        use cad_protocol::methods::feature::ElementRef;
        let mut e = Editor::new(SketchState {
            geometry: vec![cad_protocol::sketch::GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Point { at: [3.0, 3.0] },
                construction: false,
            }],
            ..Default::default()
        });
        // an edge of the model seen end-on: it crosses the plane
        e.set_underlay(vec![cad_sketch::UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: element(ElementKind::Edge, 7),
            },
            geometry: Geometry::Line {
                start: [10.0, -5.0],
                end: [10.0, 5.0],
            },
            in_plane: false,
            crosses: true,
            space: None,
        }]);
        e.px = 0.1;
        e.selection = vec![SketchItem::Point {
            geo: GeoId(0),
            pos: PointPos::Start,
        }];
        e.relation(Relation::Pierce);
        assert!(matches!(
            e.mode,
            EditMode::Relation {
                relation: Relation::Pierce,
                ..
            }
        ));
        e.pointer_move([10.0, 1.0], Mods::default());
        assert_eq!(e.project_hover, Some(0), "the edge lights");
        e.click([10.0, 1.0], Mods::default());
        match &e.take_requests()[..] {
            [Request::Apply { ops, .. }] => assert!(
                matches!(&ops[..], [SketchOp::Pierce { object, .. }] if object.as_str() == "Pad"),
                "{ops:?}"
            ),
            other => panic!("{other:?}"),
        }
    }

    /// An arc's two ends selected were never made level, Horizontal lit in the
    /// dock but waiting for a pick, so a line was drawn between them to make it
    /// horizontal. Every pick with every pick and relation: `make
    /// sketch-matrix`.
    #[test]
    fn an_arcs_two_ends_are_made_horizontal() {
        let state = SketchState {
            geometry: vec![cad_protocol::sketch::GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Arc {
                    center: [10.0, 5.0],
                    radius: 8.0,
                    start_angle: 0.3,
                    end_angle: 2.5,
                },
                construction: false,
            }],
            ..Default::default()
        };
        let mut e = Editor::new(state);
        let end = |pos| SketchItem::Point { geo: GeoId(0), pos };
        e.selection = vec![end(PointPos::Start), end(PointPos::End)];
        assert!(e.applicable().contains(&Relation::Horizontal));
        assert!(e.applicable().contains(&Relation::Vertical));
        assert_eq!(e.why_not(Relation::Horizontal), None);
        e.relation(Relation::Horizontal);
        let ends = |r: &Option<GeoRef>| r.is_some_and(|r| r.geo == GeoId(0));
        assert!(
            matches!(
                &applied_ops(&mut e)[..],
                [SketchOp::AddConstraint {
                    kind: ConstraintKind::Horizontal,
                    first,
                    second,
                    ..
                }] if first.geo == GeoId(0) && ends(second) && first.pos != second.unwrap().pos
            ),
            "the two ends made level"
        );
    }

    /// Two ends joined are level already: Horizontal says so, rather than
    /// asking for a line or two points.
    #[test]
    fn two_ends_joined_are_already_horizontal() {
        let line = |id, start, end| cad_protocol::sketch::GeometryItem {
            id: GeoId(id),
            geometry: Geometry::Line { start, end },
            construction: false,
        };
        let mut state = SketchState {
            geometry: vec![
                line(0, [0.0, 0.0], [20.0, 10.0]),
                line(1, [20.0, 10.0], [35.0, -4.0]),
            ],
            ..Default::default()
        };
        let end = |geo, pos| GeoRef {
            geo: GeoId(geo),
            pos,
        };
        state.constraints.push(cad_protocol::sketch::Constraint {
            id: ConstraintId(0),
            kind: ConstraintKind::Coincident,
            first: end(0, PointPos::End),
            second: Some(end(1, PointPos::Start)),
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
        let mut e = Editor::new(state);
        let pick = |geo, pos| SketchItem::Point {
            geo: GeoId(geo),
            pos,
        };
        e.selection = vec![pick(0, PointPos::End), pick(1, PointPos::Start)];
        assert!(!e.applicable().contains(&Relation::Horizontal));
        let said = e
            .why_not(Relation::Horizontal)
            .map(|w| w.english())
            .unwrap_or_default();
        assert!(said.contains("already horizontal"), "{said}");
    }

    #[test]
    fn a_relation_that_does_not_fit_is_refused_saying_why() {
        let mut state = SketchState {
            geometry: vec![cad_protocol::sketch::GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line {
                    start: [0.0, 0.0],
                    end: [40.0, 0.0],
                },
                construction: false,
            }],
            ..Default::default()
        };
        state.constraints.push(cad_protocol::sketch::Constraint {
            id: ConstraintId(0),
            kind: ConstraintKind::Horizontal,
            first: GeoRef {
                geo: GeoId(0),
                pos: PointPos::None,
            },
            second: None,
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        });
        let mut e = Editor::new(state);
        e.selection = vec![SketchItem::Edge { geo: GeoId(0) }];
        assert_eq!(
            e.why_not(Relation::Horizontal)
                .map(|w| w.english())
                .as_deref(),
            Some("Line1 is already horizontal")
        );
        e.relation(Relation::Vertical);
        assert!(e.take_requests().is_empty(), "nothing sent");
        assert_eq!(
            e.take_messages(),
            vec![(
                cad_words::Text::verbatim("Line1 is horizontal, so it cannot also be vertical"),
                true
            )]
        );
        assert_eq!(e.selection.len(), 1, "the selection stays");
        assert!(
            e.why_not(Relation::Parallel).is_none(),
            "fits with another line"
        );
    }

    #[test]
    fn a_relation_that_shrinks_a_line_to_a_point_is_taken_back() {
        let line = |start: Point2, end: Point2| SketchState {
            geometry: vec![cad_protocol::sketch::GeometryItem {
                id: GeoId(0),
                geometry: Geometry::Line { start, end },
                construction: false,
            }],
            ..Default::default()
        };
        let before = line([0.0, 0.0], [40.0, 0.0]);
        let mut e = Editor::new(before.clone());
        e.selection = vec![SketchItem::Edge { geo: GeoId(0) }];
        e.relation(Relation::Vertical);
        assert!(
            matches!(&e.take_requests()[..], [Request::Apply { name, .. }] if name == "Vertical")
        );
        // What both solvers do with Horizontal + Vertical: a point.
        e.applied(
            line([20.0, 0.0], [20.0, 1e-12]),
            &[],
            &[ConstraintId(1)],
            AfterApply::Step,
        );
        assert_eq!(*e.model.state, before, "shown as before at once");
        assert!(e.history.is_empty(), "nothing to undo");
        match &e.take_requests()[..] {
            [
                Request::Apply {
                    name,
                    ops,
                    then: AfterApply::Restore,
                },
            ] => {
                assert_eq!(name, "Revert Vertical");
                assert_eq!(ops, &vec![restore_op(&before)]);
            }
            other => panic!("{other:?}"),
        }
        let messages = e.take_messages();
        assert_eq!(
            messages,
            vec![(
                cad_words::Text::verbatim(
                    "Vertical was not added, because it would shrink the line to a point"
                ),
                true
            )]
        );
    }

    /// A generated sketch of `n` lines end to end, each joined to the
    /// next, every other one held horizontal: a relation and a half a
    /// line.
    fn chain(n: i32) -> SketchState {
        use cad_protocol::sketch::{Constraint, GeoRef, GeometryItem};
        let at = |geo, pos| GeoRef {
            geo: GeoId(geo),
            pos,
        };
        let held = |id: usize, kind, first, second| Constraint {
            id: ConstraintId(id as u32),
            kind,
            first,
            second,
            third: None,
            value: None,
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        let mut constraints = vec![];
        for i in 0..n {
            if i + 1 < n {
                let (end, start) = (at(i, PointPos::End), at(i + 1, PointPos::Start));
                constraints.push((ConstraintKind::Coincident, end, Some(start)));
            }
            if i % 2 == 0 {
                constraints.push((ConstraintKind::Horizontal, at(i, PointPos::None), None));
            }
        }
        SketchState {
            geometry: (0..n)
                .map(|i| GeometryItem {
                    id: GeoId(i),
                    geometry: Geometry::Line {
                        start: [f64::from(i), f64::from(i % 2)],
                        end: [f64::from(i + 1), f64::from((i + 1) % 2)],
                    },
                    construction: false,
                })
                .collect(),
            constraints: constraints
                .into_iter()
                .enumerate()
                .map(|(id, (kind, a, b))| held(id, kind, a, b))
                .collect(),
            ..Default::default()
        }
    }

    /// ⌘A, ⌘C and ⌘V on a sketch of thousands of curves
    /// answer within the click budget: the clip is made in passes over
    /// the sketch, never a pass per curve.
    #[test]
    fn copying_and_pasting_a_whole_big_sketch_is_within_the_budget() {
        let n = 5000;
        let mut e = Editor::new(chain(n));
        let start = std::time::Instant::now();
        e.select_all();
        let clip = e.copy_selection().unwrap();
        e.paste(&clip);
        let took = start.elapsed();
        assert!(
            took < crate::perf::TEST_BUDGET,
            "copied and pasted in {took:?}"
        );
        assert_eq!(clip.len(), n as usize);
        assert_eq!(clip.constraints.len(), e.model.state.constraints.len());
        let Some(Request::Apply { name, ops, .. }) = e.take_requests().pop() else {
            panic!("a paste goes to the engine");
        };
        assert_eq!(name, "Paste");
        assert_eq!(ops.len(), n as usize + clip.constraints.len());
    }

    #[test]
    fn what_fits_a_whole_big_sketch_selected_is_found_once_within_the_budget() {
        // The dock, the context toolbar and the panel ask every relation
        // on every render, which every pointer move brings: with every curve of a sketch of 500 lines
        // selected, each answer took the sketch's square.
        let n = 500;
        let mut e = Editor::new(chain(n));
        e.selection = (0..n).map(|i| SketchItem::Edge { geo: GeoId(i) }).collect();
        let render = |e: &Editor| {
            let start = std::time::Instant::now();
            for r in Relation::ALL {
                let _ = e.why_not(r);
            }
            let _ = e.applicable();
            start.elapsed()
        };
        let first = render(&e);
        assert!(first < crate::perf::TEST_BUDGET, "worked out in {first:?}");
        let again = render(&e);
        assert!(
            again < crate::perf::TEST_BUDGET / 10,
            "asked again in {again:?}"
        );
        assert!(e.applicable().contains(&Relation::Horizontal));
        assert_eq!(
            e.why_not(Relation::Vertical)
                .map(|w| w.english())
                .as_deref(),
            Some("these 500 are horizontal, so they cannot also be vertical")
        );
        // worked out again for another selection, and another sketch
        e.selection = vec![SketchItem::Edge { geo: GeoId(0) }];
        assert_eq!(
            e.why_not(Relation::Horizontal)
                .map(|w| w.english())
                .as_deref(),
            Some("Line1 is already horizontal")
        );
        e.model.state.constraints.clear();
        assert_eq!(e.why_not(Relation::Horizontal), None);
    }

    #[test]
    fn a_comb_of_a_long_spline_is_built_within_the_budget_and_kept() {
        // drawn every frame: each tooth evaluated the
        // whole curve, and every frame built them all again. Built anew
        // on each frame of a control point's drag: within a frame at 30 a
        // second, even in a debug build.
        let poles: Vec<Point2> = (0..300)
            .map(|i| [f64::from(i), (f64::from(i) / 7.0).sin() * 5.0])
            .collect();
        let spline = cad_sketch::spline::by_poles(&poles).expect("a spline");
        let mut e = Editor::new(SketchState {
            geometry: vec![cad_protocol::sketch::GeometryItem {
                id: GeoId(0),
                geometry: spline,
                construction: false,
            }],
            ..Default::default()
        });
        e.combs.insert(GeoId(0));
        let start = std::time::Instant::now();
        let teeth = e.comb_teeth();
        let took = start.elapsed();
        assert!(
            took < std::time::Duration::from_millis(33),
            "built in {took:?}"
        );
        assert!(teeth[0].len() > 1000, "{} teeth", teeth[0].len());
        assert!(
            Arc::ptr_eq(&teeth, &e.comb_teeth()),
            "kept for the next frame"
        );
        e.comb_scale = 0.8;
        assert!(!Arc::ptr_eq(&teeth, &e.comb_teeth()), "built again");
    }

    #[test]
    fn a_comb_follows_its_curve_when_the_engine_renumbers_it() {
        let curve = |dy: f64| cad_protocol::sketch::GeometryItem {
            id: GeoId(0),
            geometry: cad_sketch::spline::by_poles(&[
                [0.0, dy],
                [5.0, dy + 5.0],
                [10.0, dy],
                [15.0, dy + 5.0],
            ])
            .expect("a spline"),
            construction: false,
        };
        let circle = |x: f64| cad_protocol::sketch::GeometryItem {
            id: GeoId(0),
            geometry: Geometry::Circle {
                center: [x, 0.0],
                radius: 1.0,
            },
            construction: true,
        };
        let numbered = |items: Vec<cad_protocol::sketch::GeometryItem>| SketchState {
            geometry: items
                .into_iter()
                .enumerate()
                .map(|(i, g)| cad_protocol::sketch::GeometryItem {
                    id: GeoId(i as i32),
                    ..g
                })
                .collect(),
            ..Default::default()
        };
        // A, two of its circles, then B, combed
        let mut e = Editor::new(numbered(vec![
            curve(0.0),
            circle(0.0),
            circle(5.0),
            curve(20.0),
        ]));
        e.combs.insert(GeoId(3));
        // a circle of A's goes: B is 2 now
        e.set_state(numbered(vec![curve(0.0), circle(0.0), curve(20.0)]));
        assert_eq!(e.combs, BTreeSet::from([GeoId(2)]));
        // B reshaped in place
        e.set_state(numbered(vec![curve(0.0), circle(0.0), curve(25.0)]));
        assert_eq!(e.combs, BTreeSet::from([GeoId(2)]));
        // A deleted: B is the curve it was, at 0
        e.set_state(numbered(vec![curve(25.0)]));
        assert_eq!(e.combs, BTreeSet::from([GeoId(0)]));
        // B deleted: its comb goes with it
        e.set_state(numbered(vec![circle(0.0)]));
        assert!(e.combs.is_empty());
    }

    /// Automode Dimension takes a circle with a line, from
    /// its centre or (Shift) its rim; a placed one switches between them,
    /// and a radius shows as a diameter, each in its place in one step.
    #[test]
    fn round_curves_dimension_from_the_centre_or_the_rim_and_switch() {
        use cad_protocol::sketch::{GeoRef, GeometryItem};
        let item = |id, geometry| GeometryItem {
            id: GeoId(id),
            geometry,
            construction: false,
        };
        let state = SketchState {
            geometry: vec![
                item(
                    0,
                    Geometry::Line {
                        start: [0.0, 0.0],
                        end: [40.0, 0.0],
                    },
                ),
                item(
                    1,
                    Geometry::Circle {
                        center: [20.0, 15.0],
                        radius: 5.0,
                    },
                ),
            ],
            ..Default::default()
        };
        let added = |e: &mut Editor| match e.take_requests().as_slice() {
            [Request::Apply { ops, .. }] => match ops.as_slice() {
                [
                    SketchOp::AddConstraint {
                        kind,
                        first,
                        second,
                        value,
                        ..
                    },
                ] => (*kind, *first, *second, *value),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        };
        let edge = |g| GeoRef {
            geo: GeoId(g),
            pos: PointPos::None,
        };
        let shift = Mods {
            shift: true,
            ..Mods::default()
        };
        for (mods, want) in [
            (
                Mods::default(),
                (
                    GeoRef {
                        geo: GeoId(1),
                        pos: PointPos::Mid,
                    },
                    15.0,
                ),
            ),
            (shift, (edge(1), 10.0)),
        ] {
            let mut e = Editor::new(state.clone());
            e.px = 0.1;
            e.start_dimension();
            e.click([25.0, 15.0], mods); // the circle's rim
            e.click([30.0, 0.0], Mods::default()); // the line
            e.click([32.0, 8.0], Mods::default()); // empty: placed
            let (kind, first, second, value) = added(&mut e);
            assert_eq!(kind, ConstraintKind::Distance);
            assert_eq!((first, second), (want.0, Some(edge(0))), "{mods:?}");
            assert_eq!(value, Some(want.1));
        }
        // a placed centre distance and a diameter, switched in place
        let mut state = state;
        let dim = |id, kind, first, second, value| cad_sketch::Constraint {
            id: ConstraintId(id),
            kind,
            first,
            second,
            third: None,
            value: Some(value),
            name: None,
            driving: true,
            active: true,
            label: None,
            expression: None,
        };
        state.constraints = vec![
            dim(
                0,
                ConstraintKind::Distance,
                GeoRef {
                    geo: GeoId(1),
                    pos: PointPos::Mid,
                },
                Some(edge(0)),
                15.0,
            ),
            dim(1, ConstraintKind::Diameter, edge(1), None, 10.0),
        ];
        let restored = |e: &mut Editor| match e.take_requests().as_slice() {
            [Request::Apply { ops, .. }] => match ops.as_slice() {
                [SketchOp::Restore { constraints, .. }] => constraints.clone(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        };
        let mut e = Editor::new(state.clone());
        e.select(
            vec![SketchItem::Constraint {
                id: ConstraintId(0),
            }],
            false,
        );
        e.set_arc_condition(None).unwrap();
        let c = restored(&mut e);
        assert_eq!((c[0].first, c[0].second), (edge(1), Some(edge(0))));
        assert_eq!(c[0].value, Some(10.0));
        assert_eq!(c[1], state.constraints[1], "the other as it was");
        assert_eq!(e.history.undo_label(), Some("Arc Condition"));
        let mut e = Editor::new(state.clone());
        e.select(
            vec![SketchItem::Constraint {
                id: ConstraintId(1),
            }],
            false,
        );
        e.set_round_kind(None).unwrap();
        let c = restored(&mut e);
        assert_eq!((c[1].kind, c[1].value), (ConstraintKind::Radius, Some(5.0)));
        // nothing of the kind selected: said
        assert!(e.set_arc_condition(None).is_err());
    }
}
