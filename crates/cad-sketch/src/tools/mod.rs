//! Interactive sketch tools as state machines. The UI owns exactly one active
//! tool, forwards events, draws the preview, and sends `commit` batches to the
//! kernel. Tools never touch the kernel or the screen.
//!
//! Numeric entry: while a gesture is in progress a tool
//! exposes [`Field`]s (length and angle, width and height). Typing locks a
//! field ([`ToolEvent::SetField`]); the preview follows the cursor within
//! what is locked, Enter places the point, and every locked value becomes a
//! driving dimension in the same commit.

pub mod arc;
pub mod arc_center;
pub mod bezier;
pub mod bridge;
pub mod circle;
pub mod control_point;
pub mod ellipse;
pub mod extend;
pub mod fillet;
pub mod insert;
pub mod line;
pub mod mirror;
pub mod offset;
pub mod pattern;
pub mod point;
pub mod polygon;
pub mod rectangle;
pub mod rectangle_center;
pub mod save_template;
pub mod slot;
pub mod spline;
pub mod split;
pub mod text;
pub mod transform;

pub mod trim;
use crate::model::SketchModel;
use crate::snap::{Snap, SnapSettings, Snapper};
use cad_protocol::sketch::{ConstraintKind, GeoId, Geometry, Point2, SketchOp};
use cad_words::sketch::tools as words;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToolEvent {
    /// Pointer moved to a sketch-plane position.
    Move(Point2),
    /// Primary button clicked (or a press-drag released) at a position.
    Click(Point2),
    /// Lock (`Some`, mm or degrees) or unlock (`None`) a field of the
    /// current step.
    SetField { index: usize, value: Option<f64> },
    /// Enter: place the next point where the locked fields put it; with
    /// nothing locked, end the chain.
    Confirm,
    /// Right-click: end the chain, keep the tool.
    Finish,
    /// Escape: end the gesture; with nothing in progress, leave the tool.
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Length,
    Angle,
    /// A whole number (a polygon's sides).
    Count,
    /// A plain number (a scale factor).
    Factor,
    /// A share of something, typed and shown as a percentage (where along
    /// its curve a bridge's end is).
    Percent,
}

/// A value the user can type during a gesture.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    /// A message: the Terminal names the field by its English.
    pub label: cad_words::Msg,
    pub kind: FieldKind,
    /// Current value: the locked one, or what the cursor measures.
    pub value: f64,
    pub locked: bool,
    /// Where the value reads, sketch coordinates.
    pub at: Point2,
}

/// What the viewport draws while the tool is active.
#[derive(Clone, Debug, PartialEq)]
pub enum Preview {
    Geometry {
        geometry: Geometry,
        construction: bool,
    },
    /// A point of the geometry being drawn.
    Vertex(Point2),
    Snap(Snap),
    /// A relation the commit will add, drawn as a badge near `at`.
    Relation {
        kind: ConstraintKind,
        at: Point2,
    },
    /// A piece of the sketch the commit takes away (Trim), drawn struck
    /// out.
    Remove(Geometry),
    /// A curve of the model (or another sketch) the tool takes: lit as a
    /// pick when `picked`, else as what a click would take.
    Lit {
        geometry: Geometry,
        picked: bool,
    },
    /// A handle of what the tool shapes, to drag or click (the Bridge's): lit under the pointer or while held.
    Handle {
        kind: HandleKind,
        at: Point2,
        lit: bool,
    },
    /// Words beside what they are about: a bridge's end, how far along its
    /// curve and how it meets; its tension.
    Label {
        at: Point2,
        text: String,
        tone: LabelTone,
    },
    /// A curvature comb's teeth, base to tip, drawn as the sketch draws a
    /// curve's comb.
    Comb(Vec<(Point2, Point2)>),
}

/// What a [`Preview::Handle`] is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandleKind {
    /// Slides along the curve it is on: a diamond.
    Slide,
    /// An arrow from `from` to where it is: dragged out or in, how far the
    /// curve runs on that way (a tension).
    Tension { from: Point2 },
    /// A click turns it the other way: a curled arrow.
    Flip,
    /// A dot that slides along `way` (as seen, a unit), drawn with a short
    /// track through it: a bridge's G2 or G3 tension.
    Along { way: Point2 },
    /// A badge saying how an end meets, `G0` to `G3` (`order`): a click
    /// turns it to the next.
    Meet { order: u8 },
}

/// How a [`Preview::Label`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelTone {
    /// Where an end is along what it is on, in the colour of its handle.
    Along,
    /// How an end meets: a word and its G.
    Meet,
    /// A tension's value, in its arrow's colour.
    Tension,
}

/// A tool's pane, bottom left of the view as a part tool's: what it holds in boxes of picks, its switches; its
/// fields are its `fields`, typed as any tool's. The app draws it, a
/// click on a box sending clicks there (`option("box", id)`), an entry's
/// × taking it out (`option("remove", "<box>:<index>")`), a switch
/// flipping it (`option(<id>, "toggle")`). Most tools have none.
#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub title: &'static str,
    pub icon: &'static str,
    /// Reopened on what it made: the card says it edits.
    pub editing: bool,
    pub boxes: Vec<PaneBox>,
    pub switches: Vec<PaneSwitch>,
    /// A row of words typed (Text's).
    pub text: Option<PaneText>,
    /// A second row of words, under where it is kept (Save as Template's
    /// What changed).
    pub changed: Option<PaneText>,
    /// Rows that each pick one of what the app offers (Text's Font and
    /// Style): the tool says the value, the app the options.
    pub choices: Vec<PaneChoice>,
    /// What is wrong that the pane says in a sentence of its own (a text's
    /// font not on this computer).
    pub warning: Option<cad_words::Text>,
    /// What the tool will do that the pane says under its rows (the file
    /// Save as Template writes).
    pub note: Option<cad_words::Text>,
    /// The templates to put down, which the app lists (Insert Sketch
    /// Entity).
    pub list: Option<PaneList>,
    /// Parts under headings of their own, after the boxes (the Bridge's
    /// Start and End), each with its own box, choices,
    /// values and switches.
    pub groups: Vec<PaneGroup>,
    /// What a click in the view does now, as the keys card says it, where
    /// the tool says (else the box taking clicks says).
    pub click: Option<cad_words::Msg>,
    /// What Tab does while no value is typed, where the tool turns something
    /// with it (the Bridge: how an end meets); else it goes to the next value.
    pub tab: Option<cad_words::Msg>,
}

/// A part of a tool's pane under a heading of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneGroup {
    /// Its key, for its heading to fold and a script to name it.
    pub id: &'static str,
    pub title: cad_words::Msg,
    pub boxes: Vec<PaneBox>,
    pub choices: Vec<PaneOneOf>,
    /// Its values: indices into the tool's `fields`, which the pane's
    /// Parameters then leaves out.
    pub fields: Vec<usize>,
    pub switches: Vec<PaneSwitch>,
}

/// One of several (`controls::segmented`): picked, the app runs
/// `option(id, value)`.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneOneOf {
    pub id: &'static str,
    pub label: &'static str,
    pub value: &'static str,
    pub options: Vec<PaneOption>,
}

/// An option of a [`PaneOneOf`].
#[derive(Clone, Debug, PartialEq)]
pub struct PaneOption {
    pub value: &'static str,
    pub label: &'static str,
    /// What it means, in its tooltip.
    pub tip: Option<&'static str>,
    /// Why it cannot be picked now: greyed, this in its tooltip.
    pub why_not: Option<cad_words::Text>,
}

/// A pane's list of sketch entity templates: the app knows what there is,
/// the tool which it has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaneList {
    /// The template file the tool has, by name.
    pub picked: Option<String>,
    /// The part's own template the tool has, by its identity.
    pub picked_part: Option<String>,
    /// The organisation's template the tool has, by its entry.
    pub picked_entry: Option<String>,
}

/// Why a tool that makes curves from curves (Mirror, the patterns) refuses
/// `geos`: a text or a copy of a template among them changes only whole, and `verb` says what Explode Entities lets be done.
pub fn whole_only(
    model: &SketchModel,
    geos: &[GeoId],
    verb: cad_words::Msg,
) -> Option<cad_words::Text> {
    let e = geos.iter().find_map(|g| model.entity_of(*g))?;
    Some(words::name_changes_only_as_a_whole(e.name(), verb))
}

/// `name` as a field's label (a template's variable): each
/// name kept once for the life of the app, as labels are `&'static`, so a
/// template's variables cost a few bytes each, ever.
pub fn label_of(name: &str) -> cad_words::Msg {
    static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut names) = NAMES.lock() else {
        return words::VALUE;
    };
    if let Some(n) = names.iter().find(|n| **n == name) {
        return cad_words::Msg::typed(n);
    }
    let n: &'static str = Box::leak(name.to_owned().into_boxed_str());
    names.push(n);
    cad_words::Msg::typed(n)
}

/// A row picking one of what the app offers: a font, a
/// style. Picked, the app runs `option(id, value)`.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneChoice {
    pub id: &'static str,
    pub label: &'static str,
    /// What is picked; "" the app's default (a family's Regular).
    pub value: String,
    /// Why it cannot be changed now, greyed with this in its tooltip.
    pub why_not: Option<String>,
}

/// Words typed in a tool's pane (Text's): the app keeps
/// the field, every key that types going to it while the tool runs, and
/// hands the tool what it holds (`option(id, words)`).
#[derive(Clone, Debug, PartialEq)]
pub struct PaneText {
    pub id: &'static str,
    pub label: &'static str,
    pub value: String,
    /// What it says empty.
    pub waiting: &'static str,
    /// Why the words cannot be changed now (their font is not on this
    /// computer), greyed with this in its tooltip.
    pub why_not: Option<String>,
}

/// A box of picks in a tool's pane.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneBox {
    pub id: &'static str,
    pub title: cad_words::Msg,
    pub items: Vec<crate::items::SketchItem>,
    /// What a click in the view puts in it: a named set
    /// (`cad_tools::Picks::NAMED`), never one of its own.
    /// While it takes clicks, the editor's one picker
    /// ([`crate::items::take_with`]) lights and takes what the set takes,
    /// as for every box; the tool adds only its own rule
    /// ([`SketchTool::admits`]).
    pub picks: cad_tools::Picks,
    /// Clicks in the view go into it: ringed.
    pub active: bool,
    /// What it says empty while it takes clicks.
    pub waiting: &'static str,
    /// What it stands for empty, where something does (a centre of its
    /// own).
    pub fallback: Option<&'static str>,
}

/// An on-or-off choice in a tool's pane.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneSwitch {
    pub id: &'static str,
    pub label: &'static str,
    pub on: bool,
}

/// Result of feeding one event.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolOutput {
    pub preview: Vec<Preview>,
    /// Batch to send to the kernel as one undo step. Empty when nothing was
    /// committed by this event.
    pub commit: Vec<SketchOp>,
    /// Undo label for `commit`.
    pub commit_name: cad_words::Msg,
    /// The tool is finished; the UI returns to selection.
    pub done: bool,
    /// One-line hint for the cursor and the status bar, in the language
    /// showing whenever it is drawn.
    pub hint: cad_words::Text,
    /// Values the user can type now, in Tab order.
    pub fields: Vec<Field>,
    /// What the tool asks of the app that no sketch op does (a template
    /// file written).
    pub request: Option<ToolRequest>,
}

/// Where Save as Template keeps what it makes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SaveTo {
    /// In the part, with no file: only this part's sketches use it.
    #[default]
    Part,
    /// A file in the user's templates folder.
    Folder,
    /// The organisation's in Imbrex, a version of it (an admin's).
    Imbrex,
}

impl SaveTo {
    pub const ALL: [SaveTo; 3] = [SaveTo::Part, SaveTo::Folder, SaveTo::Imbrex];

    /// As the pane's `to` choice and its option name it.
    pub fn id(self) -> &'static str {
        match self {
            SaveTo::Part => "part",
            SaveTo::Folder => "folder",
            SaveTo::Imbrex => "imbrex",
        }
    }

    pub fn of(id: &str) -> Option<SaveTo> {
        Self::ALL.into_iter().find(|t| t.id() == id)
    }
}

/// What a tool asks of the app beyond the sketch's ops.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolRequest {
    /// Save as Sketch Entity Template…: `curves` written
    /// as a template named `name`, placed by `origin`.
    SaveTemplate {
        curves: Vec<GeoId>,
        origin: cad_protocol::sketch::GeoRef,
        name: String,
        to: SaveTo,
        /// What this version changed, for Imbrex.
        changed: String,
        /// The curves replaced by a copy of it once it is written.
        replace: bool,
    },
}

pub struct ToolContext<'a> {
    pub model: &'a SketchModel,
    /// Snapping, already switched off when inference is suppressed.
    pub snap: SnapSettings,
    /// Add relations automatically (Cmd held turns this off for a click).
    pub infer: bool,
    /// New geometry is construction geometry.
    pub construction: bool,
    /// A click into a pane's box: what the editor's one picker took there
    /// for it ([`PaneBox::picks`]), or nothing. `None` for every other
    /// event and tool.
    pub taken: Option<crate::items::SketchItem>,
    /// Other sketches and the model under the sketch, as far as the pointer
    /// reaches (the editor's, [`crate::items::Underlay`]), for what a tool
    /// takes of them ([`Self::take`]). None: all of it, the model's.
    pub under: Option<&'a crate::items::Underlay<'a>>,
    /// A 3D sketch, as a tool that works in space reads it (the Bridge's);
    /// None on a plane.
    pub space: Option<&'a SpaceCx<'a>>,
}

/// A 3D sketch as a tool that works in space reads it:
/// how it is seen, where its curves and the model's are, and the face under
/// the pointer.
pub struct SpaceCx<'a> {
    pub lens: &'a crate::space::Lens,
    /// The sketch as the engine holds it: where its curves are.
    pub truth: &'a cad_protocol::sketch::SketchState,
    /// The model under it, by the underlay's ids, each where it is
    /// (`UnderlayItem::space`).
    pub underlay: &'a [cad_protocol::sketch::UnderlayItem],
    /// The model's face under the pointer, or where the click came down.
    pub face: Option<&'a OnFace>,
}

/// A face of the model under the pointer in a 3D sketch: which, where, and
/// its normal there, as the view sees the part.
#[derive(Clone, Debug, PartialEq)]
pub struct OnFace {
    pub face: cad_protocol::methods::feature::ElementRef,
    pub place: cad_protocol::sketch::Point3,
    pub normal: cad_protocol::sketch::Point3,
}

impl<'a> ToolContext<'a> {
    pub fn snapper(&self) -> Snapper<'a> {
        Snapper::new(self.model, self.snap)
    }

    /// What a click at `p` takes of what the named set `picks` takes and
    /// the tool's own `rule` admits: the editor's one picker
    /// ([`crate::items::take_with`]), the same for every tool and box
    /// (a tool picks by a set, never by code of its own).
    pub fn take(
        &self,
        p: Point2,
        picks: cad_tools::Picks,
        rule: impl Fn(crate::items::SketchItem) -> bool,
    ) -> Option<crate::items::SketchItem> {
        let all = |_: usize| true;
        let none = |_: GeoId| false;
        let model_alone = crate::items::Underlay {
            reaches: &all,
            theirs: &none,
            construction: &none,
        };
        let under = self.under.unwrap_or(&model_alone);
        crate::items::take_with(self.model, p, self.snap.tolerance, picks, under, rule)
    }
}

pub trait SketchTool {
    fn id(&self) -> &'static str;
    fn handle(&mut self, event: ToolEvent, ctx: &ToolContext<'_>) -> ToolOutput;
    /// The kernel created the last commit's geometry with these ids (in
    /// `AddGeometry` order). The UI holds further events until this arrives.
    fn committed(&mut self, _new_geometry: &[GeoId]) {}
    /// A gesture is in progress: Escape ends it rather than the tool.
    fn busy(&self) -> bool;
    /// The sketch is seen another way (a 3D sketch, the view turned in the
    /// middle of a gesture): the points it holds as they are seen now.
    fn remap(&mut self, _to: &dyn Fn(Point2) -> Point2) {}
    /// What a click at `p` would take of the sketch: a curve, or a point
    /// of one. The editor lights it under the pointer as it lights what
    /// a click would select with no tool, so every tool
    /// that clicks on geometry shows it the one way; each answers with
    /// the very test its click makes. `None` where a click takes nothing,
    /// and for a tool that places points (its snap shows where).
    fn takes_at(&self, _p: Point2, _ctx: &ToolContext<'_>) -> Option<crate::items::SketchItem> {
        None
    }
    /// The pointer moved with the button held (a press-drag): a power
    /// trim's stroke. Most tools take it as a move.
    fn press_drag(&mut self, p: Point2, ctx: &ToolContext<'_>) -> ToolOutput {
        self.handle(ToolEvent::Move(p), ctx)
    }
    /// The tool acts on what is selected when it starts (Offset, Mirror,
    /// Move...): it is handed the selection, which stays shown.
    fn takes_selection(&self) -> bool {
        false
    }
    fn begin_with(&mut self, _selection: &[crate::items::SketchItem]) {}
    /// A choice the tool offers while it runs (Trim's `mode`): whether it
    /// took it.
    /// A sketch entity template's copy the app read for it (Insert Sketch
    /// Entity); false where the tool takes none.
    fn take_template(&mut self, _copy: cad_protocol::sketch::TemplateCopy) -> bool {
        false
    }

    /// Whether it may move to another sketch while busy: what it holds
    /// refers to nothing in this one (Insert Sketch Entity's template). A
    /// drawing's sketch tool follows the pointer to another view between
    /// gestures, and this one's gesture is only that.
    fn may_move(&self) -> bool {
        false
    }

    /// The template's copy it was given, if any: a drawing's sketch tool
    /// that moves to another view takes it along.
    fn template(&self) -> Option<&cad_protocol::sketch::TemplateCopy> {
        None
    }

    fn option(&mut self, _name: &str, _value: &str) -> bool {
        false
    }

    /// The app could not do what the tool asked of it (a [`ToolRequest`]):
    /// `why`, which the tool says in its pane. False: the tool asks nothing.
    fn app_refused(&mut self, _why: cad_words::Text) -> bool {
        false
    }
    /// Its pane, for a tool that has one (a sketch pattern's).
    fn pane(&self) -> Option<Pane> {
        None
    }
    /// Whether the box that takes clicks may take `item`, which its set
    /// takes ([`PaneBox::picks`]): the tool's own rule beyond the set (a
    /// pattern takes none of the copies it makes). The editor's picker
    /// asks it of what lies under the pointer, so hover and click agree.
    fn admits(&self, _item: crate::items::SketchItem, _ctx: &ToolContext<'_>) -> bool {
        true
    }
    /// Its fields can be typed before a gesture (a fillet's radius).
    fn fields_idle(&self) -> bool {
        false
    }
    /// A press dragged across the sketch is its gesture (Power Trim): a
    /// host that clicks on release (a drawing's sheet) sends a dragged
    /// release to it as a click too.
    fn strokes(&self) -> bool {
        false
    }
}

/// The sketch's own curve under `p` (not an axis, not the model's, not a
/// control point's circle, not an ellipse's axis: what goes with a curve).
pub(crate) fn curve_at(ctx: &ToolContext<'_>, p: Point2) -> Option<GeoId> {
    // the sketch's own curves and points, construction too, through the one
    // picker by their set: a point geometry as itself,
    // never a curve's end standing for it, nor a part of a curve (an
    // ellipse's axes, a spline's legs)
    ctx.take(p, cad_tools::Picks::ENTITIES, |item| match item {
        crate::items::SketchItem::Edge { geo } => !ctx.model.is_curve_part(geo),
        crate::items::SketchItem::Point { geo, .. } => matches!(
            ctx.model.geometry(geo).map(|g| &g.geometry),
            Some(Geometry::Point { .. })
        ),
        crate::items::SketchItem::Constraint { .. } => false,
    })
    .and_then(|item| item.geo())
}

/// The end of a curve a snap landed on, and the way the curve runs there: what
/// a new curve started there may leave tangent. The sketch's own curves, and
/// the model's lines: the engine's numbering of a projected arc's or spline's
/// ends need not follow their drawing, and an arc of the
/// model's is left by its end as it has been.
pub(crate) fn curve_end(
    ctx: &ToolContext<'_>,
    snap: &crate::snap::Snap,
) -> Option<(cad_protocol::sketch::GeoRef, Point2)> {
    use cad_protocol::sketch::PointPos;
    let crate::snap::SnapKind::Point { geo, pos } = snap.kind else {
        return None;
    };
    if !matches!(pos, PointPos::Start | PointPos::End) {
        return None;
    }
    let curve = &ctx.model.geometry(geo)?.geometry;
    if geo.0 < 0 && !matches!(curve, Geometry::Line { .. } | Geometry::Arc { .. }) {
        return None;
    }
    Some((
        crate::autoconstrain::at(geo, pos),
        crate::edit::way_out(curve, pos)?,
    ))
}

/// A placed point and what it snapped to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Anchor {
    pub point: Point2,
    pub snap: Snap,
}

impl Anchor {
    pub(crate) fn remap(&mut self, to: &dyn Fn(Point2) -> Point2) {
        self.point = to(self.point);
        self.snap.point = to(self.snap.point);
    }
}

/// Before the first click: where the cursor snaps and the relation that
/// snap would bring, with `hint`.
pub(crate) fn hovering(
    ctx: &ToolContext<'_>,
    cursor: Option<Point2>,
    hint: impl Into<cad_words::Text>,
) -> ToolOutput {
    let snap = cursor
        .map(|c| ctx.snapper().snap(c, &[], &[]))
        .unwrap_or(Snap::free([0.0, 0.0]));
    let mut preview = vec![Preview::Snap(snap)];
    if ctx.infer
        && let Some(kind) = crate::autoconstrain::snap_relation(ctx.model, &snap)
    {
        preview.push(Preview::Relation {
            kind,
            at: snap.point,
        });
    }
    ToolOutput {
        preview,
        hint: hint.into(),
        ..Default::default()
    }
}

/// The badge for what a snapped point will be held to, if inference is on.
pub(crate) fn relation_badge(ctx: &ToolContext<'_>, snap: &Snap) -> Option<Preview> {
    if !ctx.infer {
        return None;
    }
    crate::autoconstrain::snap_relation(ctx.model, snap).map(|kind| Preview::Relation {
        kind,
        at: snap.point,
    })
}

/// The tool for a command id.
pub fn for_command(id: &str) -> Option<Box<dyn SketchTool>> {
    // Trim's four, each its own command
    if let Some(mode) = trim::TrimMode::from_command(id) {
        return Some(Box::new(trim::TrimTool::with_mode(mode)));
    }
    match id {
        "sketch.line" => Some(Box::new(line::LineTool::new())),
        "sketch.rectangle" => Some(Box::new(rectangle::RectangleTool::new())),
        "sketch.circle" => Some(Box::new(circle::CircleTool::new())),
        "sketch.arc_three_point" => Some(Box::new(arc::ArcTool::new())),
        "sketch.point" => Some(Box::new(point::PointTool::new())),
        "sketch.spline" => Some(Box::new(spline::SplineTool::new())),
        "sketch.bezier" => Some(Box::new(bezier::BezierTool::new())),
        "sketch.bridge" => Some(Box::new(bridge::BridgeTool::new())),
        "sketch.ellipse" => Some(Box::new(ellipse::EllipseTool::new(false))),
        "sketch.partial_ellipse" => Some(Box::new(ellipse::EllipseTool::new(true))),
        "sketch.insert_control_point" => {
            Some(Box::new(control_point::InsertControlPointTool::new()))
        }
        "sketch.rectangle_center" => Some(Box::new(rectangle_center::CenterRectangleTool::new())),
        "sketch.arc_center" => Some(Box::new(arc_center::CenterArcTool::new())),
        "sketch.slot" => Some(Box::new(slot::SlotTool::new())),
        "sketch.polygon" => Some(Box::new(polygon::PolygonTool::new())),
        "sketch.split" => Some(Box::new(split::SplitTool::new())),
        "sketch.extend" => Some(Box::new(extend::ExtendTool::new())),
        "sketch.fillet" => Some(Box::new(fillet::FilletTool::new(false))),
        "sketch.chamfer" => Some(Box::new(fillet::FilletTool::new(true))),
        "sketch.offset" => Some(Box::new(offset::OffsetTool::new())),
        "sketch.mirror" => Some(Box::new(mirror::MirrorTool::new())),
        "sketch.move" => Some(Box::new(transform::TransformTool::new(
            transform::Mode::Move,
        ))),
        "sketch.copy" => Some(Box::new(transform::TransformTool::new(
            transform::Mode::Copy,
        ))),
        "sketch.rotate" => Some(Box::new(transform::TransformTool::new(
            transform::Mode::Rotate,
        ))),
        "sketch.scale" => Some(Box::new(transform::TransformTool::new(
            transform::Mode::Scale,
        ))),
        "sketch.linear_pattern" => Some(Box::new(pattern::PatternTool::new(pattern::Kind::Linear))),
        "sketch.save_template" => Some(Box::new(save_template::SaveTemplateTool::new())),
        "sketch.insert_entity" => Some(Box::new(insert::InsertTool::new())),
        "sketch.circular_pattern" => {
            Some(Box::new(pattern::PatternTool::new(pattern::Kind::Circular)))
        }
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    use super::*;
    use cad_protocol::sketch::{ConstraintKind, SketchOp};

    pub fn ctx(model: &SketchModel) -> ToolContext<'_> {
        ToolContext {
            model,
            snap: SnapSettings::default(),
            infer: true,
            construction: false,
            taken: None,
            under: None,
            space: None,
        }
    }

    /// The geometry of the batch's `AddGeometry` ops, in order.
    pub fn added(ops: &[SketchOp]) -> Vec<Geometry> {
        ops.iter()
            .filter_map(|op| match op {
                SketchOp::AddGeometry { geometry, .. } => Some(geometry.clone()),
                _ => None,
            })
            .collect()
    }

    /// The batch's constraints as (kind, first, second, value).
    pub fn constraints(
        ops: &[SketchOp],
    ) -> Vec<(
        ConstraintKind,
        cad_protocol::sketch::GeoRef,
        Option<cad_protocol::sketch::GeoRef>,
        Option<f64>,
    )> {
        ops.iter()
            .filter_map(|op| match op {
                SketchOp::AddConstraint {
                    kind,
                    first,
                    second,
                    value,
                    ..
                } => Some((*kind, *first, *second, *value)),
                _ => None,
            })
            .collect()
    }

    pub fn kinds(ops: &[SketchOp]) -> Vec<ConstraintKind> {
        ops.iter()
            .filter_map(|op| match op {
                SketchOp::AddConstraint { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect()
    }
}

/// What a click takes is what lights under the pointer, for every tool.
#[cfg(test)]
mod takes_at_tests {
    use super::test_support::ctx;
    use super::*;
    use crate::autoconstrain::at;
    use crate::items::SketchItem;
    use crate::model::SketchModel;
    use cad_protocol::sketch::{
        Constraint, ConstraintId, ConstraintKind, GeometryItem, PointPos, SketchState,
    };

    /// A centerline at x = 0, a line, a circle, and two lines meeting at
    /// a corner (30, 0).
    fn model() -> SketchModel {
        let item = |id, geometry, construction| GeometryItem {
            id: GeoId(id),
            geometry,
            construction,
        };
        let line = |start, end| Geometry::Line { start, end };
        SketchModel::new(SketchState {
            geometry: vec![
                item(0, line([0.0, -10.0], [0.0, 10.0]), true),
                item(1, line([3.0, 0.0], [8.0, 5.0]), false),
                item(
                    2,
                    Geometry::Circle {
                        center: [6.0, -4.0],
                        radius: 2.0,
                    },
                    false,
                ),
                item(3, line([10.0, 0.0], [30.0, 0.0]), false),
                item(4, line([30.0, 0.0], [30.0, 15.0]), false),
            ],
            constraints: vec![Constraint {
                id: ConstraintId(0),
                kind: ConstraintKind::Coincident,
                first: at(GeoId(3), PointPos::End),
                second: Some(at(GeoId(4), PointPos::Start)),
                third: None,
                value: None,
                name: None,
                driving: true,
                active: true,
                label: None,
                expression: None,
            }],
            ..Default::default()
        })
    }

    const CENTERLINE: Point2 = [0.0, 5.0];
    const LINE: Point2 = [5.5, 2.5];
    const CIRCLE: Point2 = [8.0, -4.0];
    const CORNER: Point2 = [29.9, 0.1];

    fn edge(id: i32) -> Option<SketchItem> {
        Some(SketchItem::Edge { geo: GeoId(id) })
    }

    /// A tool that commits on a click lights there exactly when its
    /// click commits.
    #[test]
    fn a_tool_lights_where_its_click_acts() {
        let m = model();
        let c = ctx(&m);
        let points = [
            CENTERLINE,
            LINE,
            CIRCLE,
            [15.0, 0.0],
            [29.0, 0.1],
            [30.0, 8.0],
            [50.0, 50.0],
        ];
        for id in ["sketch.trim", "sketch.split", "sketch.extend"] {
            for p in points {
                let mut t = for_command(id).unwrap();
                t.handle(ToolEvent::Move(p), &c);
                let lit = t.takes_at(p, &c);
                let out = t.handle(ToolEvent::Click(p), &c);
                assert_eq!(
                    lit.is_some(),
                    !out.commit.is_empty(),
                    "{id} at {p:?}: {lit:?}"
                );
            }
        }
    }

    /// A line selected, Mirror; the line to mirror about lights, a
    /// centerline too, not what is mirrored nor a curve that is no line.
    #[test]
    fn mirror_lights_the_line_to_mirror_about() {
        let m = model();
        let c = ctx(&m);
        let mut t = for_command("sketch.mirror").unwrap();
        t.begin_with(&[SketchItem::Edge { geo: GeoId(1) }]);
        t.handle(ToolEvent::Move([50.0, 50.0]), &c);
        assert_eq!(t.takes_at(CENTERLINE, &c), edge(0));
        assert_eq!(t.takes_at([15.0, 0.0], &c), edge(3));
        assert_eq!(t.takes_at(LINE, &c), None, "itself");
        assert_eq!(t.takes_at(CIRCLE, &c), None, "no line");
        // started with nothing: any curve goes in or out
        let mut t = for_command("sketch.mirror").unwrap();
        t.handle(ToolEvent::Move(CIRCLE), &c);
        assert_eq!(t.takes_at(CIRCLE, &c), edge(2));
    }

    /// Every tool picks through the one picker by a set:
    /// its own curves and points by `ENTITIES` (never a model edge under them), a
    /// line to mirror about of the model by `LINE`, only where the editor
    /// says the pointer reaches it, as a box's would.
    #[test]
    fn tools_pick_through_the_one_picker_by_their_sets() {
        use crate::items::Underlay;
        use cad_core::ids::{ElementKind, ElementName};
        use cad_protocol::methods::feature::ElementRef;
        use cad_protocol::sketch::UnderlayItem;
        let mut m = model();
        // a model edge along y = 20, off the sketch's own curves
        m.set_underlay(vec![UnderlayItem {
            source: ElementRef {
                object: "Pad".into(),
                element: ElementName::new(ElementKind::Edge, 1),
            },
            geometry: Geometry::Line {
                start: [-10.0, 20.0],
                end: [40.0, 20.0],
            },
            in_plane: true,
            crosses: false,
            space: None,
        }]);
        let on_edge: Point2 = [15.0, 20.0];
        let c = ctx(&m);
        // the sketch's own curves alone: a model edge is no curve of its
        assert_eq!(curve_at(&c, on_edge), None);
        assert_eq!(curve_at(&c, LINE), Some(GeoId(1)));
        // Mirror takes the model's line, as far as the pointer reaches
        let mut t = for_command("sketch.mirror").unwrap();
        t.begin_with(&[SketchItem::Edge { geo: GeoId(1) }]);
        t.handle(ToolEvent::Move([50.0, 50.0]), &c);
        let model_line = Some(SketchItem::Edge {
            geo: crate::model::underlay_id(0),
        });
        assert_eq!(t.takes_at(on_edge, &c), model_line, "no editor: all of it");
        for (reached, takes) in [(true, model_line), (false, None)] {
            let reaches = move |_: usize| reached;
            let no = |_: GeoId| false;
            let under = Underlay {
                reaches: &reaches,
                theirs: &no,
                construction: &no,
            };
            let c = ToolContext {
                under: Some(&under),
                ..ctx(&m)
            };
            assert_eq!(t.takes_at(on_edge, &c), takes, "reached: {reached}");
        }
    }

    /// Picking tools light the curve a click takes; a fillet, the corner
    /// it rounds, or the line it starts from.
    #[test]
    fn picking_tools_light_what_a_click_takes() {
        let m = model();
        let c = ctx(&m);
        for id in ["sketch.offset", "sketch.move", "sketch.rotate"] {
            let mut t = for_command(id).unwrap();
            t.handle(ToolEvent::Move(LINE), &c);
            assert_eq!(t.takes_at(LINE, &c), edge(1), "{id}");
            assert_eq!(t.takes_at([50.0, 50.0], &c), None, "{id}");
        }
        // Offset: once picked, a click places it
        let mut t = for_command("sketch.offset").unwrap();
        t.handle(ToolEvent::Click(LINE), &c);
        assert_eq!(t.takes_at(LINE, &c), None);
        let mut t = for_command("sketch.fillet").unwrap();
        t.handle(ToolEvent::Move(CORNER), &c);
        assert_eq!(
            t.takes_at(CORNER, &c),
            Some(SketchItem::Point {
                geo: GeoId(3),
                pos: PointPos::End
            })
        );
        assert_eq!(t.takes_at([15.0, 0.0], &c), edge(3));
        assert_eq!(t.takes_at(CIRCLE, &c), None, "no line");
    }
}
