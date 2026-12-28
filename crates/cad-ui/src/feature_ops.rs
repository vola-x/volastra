//! The modelling tools a part still could not be made with
//! while they run: Revolve, ... GPUI-free. A [`FeatureTool`] running one
//! has `ToolKind::Op` and holds its state as `op`; the tool asks it for
//! its spec, what it waits for, what it picks, its fields and its handle,
//! so everything else (the session, typing, the preview, Enter and Esc)
//! is the feature tool's as for Extrude. The panel is
//! `feature_ops_panel.rs`; starting and picking, `app_ops.rs`.
//!
//! Revolve (Revolved Boss/Base, Revolved Cut,
//! Surface-Revolve): the profile is the tool's target as an extrude's (a
//! sketch, its regions or a face), the axis the op's. Its handle turns: a
//! dot on an arc about the axis, dragged round.
//!
//! Shell: the faces to open, picked on the part or on the
//! preview; the thickness its value, dragged into the material for walls
//! inside, out of it for walls outside (as a fillet's drag picks a
//! chamfer).
//!
//! Hole (Hole Wizard kept simple): where the
//! holes go (a sketch's points, or points clicked on a flat face), the
//! type, ISO metric size and fit, and the depth its value (or through
//! all), dragged down the first hole's axis.
//!
//! Patterns and Mirror are `feature_patterns`, Sweep `feature_sweep`,
//! Draft `feature_draft`, Combine and Move/Copy Bodies `feature_bodyops`
//! (how a Move/Copy moves, `feature_move`), Cut `feature_cut`, Reference
//! Axis and Point `feature_refgeom`; the surface tools after Cut
//! (Thicken, Offset Surface, Delete Face, Extend Surface, Split Surface)
//! `feature_surface`.

use crate::feature_edit::{FeatureTool, Target, ToolOption};
use crate::tool_words::{HoleFit, HoleType};
use cad_core::ids::ObjectName;
use cad_protocol::methods::feature::{ElementRef, FeatureResult, Operation};
use cad_sketch::tools::FieldKind;
use cad_words::ui::feature_ops as words;
use glam::DVec3;

/// Which of the modelling tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OpKind {
    Revolve,
    Shell,
    Hole,
    LinearPattern,
    CircularPattern,
    Mirror,
    Sweep,
    Draft,
    Combine,
    /// Cut (it replaced Split), `feature_cut`.
    Cut,
    MoveBodies,
    /// Scale, `feature_bodyops`.
    Scale,
    /// Delete/Keep Body, `feature_bodyops`.
    DeleteBody,
    Axis,
    Point,
    /// Import: a STEP file's bodies (`import_edit`).
    Import,
    /// Projected Curve, Sketch on Sketch, `feature_curve`.
    ProjectedCurve,
    /// Bridge Curve, `feature_curve`.
    BridgeCurve,
    /// Base Flange, `feature_sheet`.
    BaseFlange,
    /// Edge Flange, `feature_sheet`.
    EdgeFlange,
    Hem,
    /// Normal Cut, `feature_sheet`.
    NormalCut,
    /// Break Corner and Corner Relief, `feature_sheet`.
    BreakCorner,
    CornerRelief,
    BendNotch,
    /// A panel bent along a line, and stepped, `feature_sheet`.
    SketchedBend,
    Jog,
    /// An outline added to a panel, flanges made to meet, `feature_sheet`.
    Tab,
    ClosedCorner,
    /// The surface tools after Cut, `feature_surface`.
    Thicken,
    OffsetSurface,
    DeleteFace,
    ExtendSurface,
    /// Repair Surface (Freeform's X on a cut's edges),
    /// `feature_surface`.
    RepairSurface,
    /// Split Surface, `feature_surface`.
    SplitSurface,
}

impl OpKind {
    pub const ALL: [OpKind; 35] = [
        OpKind::Revolve,
        OpKind::Shell,
        OpKind::Hole,
        OpKind::LinearPattern,
        OpKind::CircularPattern,
        OpKind::Mirror,
        OpKind::Sweep,
        OpKind::Draft,
        OpKind::Combine,
        OpKind::Cut,
        OpKind::MoveBodies,
        OpKind::Scale,
        OpKind::DeleteBody,
        OpKind::Axis,
        OpKind::Point,
        OpKind::Import,
        OpKind::ProjectedCurve,
        OpKind::BridgeCurve,
        OpKind::BaseFlange,
        OpKind::EdgeFlange,
        OpKind::Hem,
        OpKind::NormalCut,
        OpKind::BreakCorner,
        OpKind::CornerRelief,
        OpKind::BendNotch,
        OpKind::SketchedBend,
        OpKind::Jog,
        OpKind::Tab,
        OpKind::ClosedCorner,
        OpKind::Thicken,
        OpKind::OffsetSurface,
        OpKind::DeleteFace,
        OpKind::ExtendSurface,
        OpKind::RepairSurface,
        OpKind::SplitSurface,
    ];

    /// What it is called in the language showing.
    pub fn title(self) -> &'static str {
        self.name().text()
    }

    pub fn name(self) -> cad_words::Msg {
        match self {
            OpKind::Revolve => words::REVOLVE,
            OpKind::Shell => words::SHELL,
            OpKind::Hole => words::HOLE_WIZARD,
            OpKind::LinearPattern => words::LINEAR_PATTERN,
            OpKind::CircularPattern => words::CIRCULAR_PATTERN,
            OpKind::Mirror => words::MIRROR,
            OpKind::Sweep => words::SWEEP,
            OpKind::Draft => words::DRAFT,
            OpKind::Combine => words::COMBINE,
            OpKind::Cut => words::CUT,
            OpKind::MoveBodies => words::MOVE_COPY_BODIES,
            OpKind::Scale => words::SCALE,
            OpKind::DeleteBody => words::DELETE_BODY,
            OpKind::Axis => words::AXIS,
            OpKind::Point => words::POINT,
            OpKind::Import => words::IMPORT,
            OpKind::ProjectedCurve => words::PROJECTED_CURVE,
            OpKind::BridgeCurve => words::BRIDGE_CURVE,
            OpKind::BaseFlange => words::BASE_FLANGE,
            OpKind::EdgeFlange => words::EDGE_FLANGE,
            OpKind::Hem => words::HEM,
            OpKind::NormalCut => words::NORMAL_CUT,
            OpKind::BreakCorner => words::BREAK_CORNER,
            OpKind::CornerRelief => words::CORNER_RELIEF,
            OpKind::BendNotch => words::BEND_NOTCH,
            OpKind::SketchedBend => words::SKETCHED_BEND,
            OpKind::Jog => words::JOG,
            OpKind::Tab => words::TAB,
            OpKind::ClosedCorner => words::CLOSED_CORNER,
            OpKind::Thicken => words::THICKEN,
            OpKind::OffsetSurface => words::OFFSET_SURFACE,
            OpKind::DeleteFace => words::DELETE_FACE,
            OpKind::ExtendSurface => words::EXTEND_SURFACE,
            OpKind::RepairSurface => words::REPAIR_SURFACE,
            OpKind::SplitSurface => words::SPLIT_SURFACE,
        }
    }

    /// Its command (cad-commands' builtin).
    pub fn command(self) -> &'static str {
        match self {
            OpKind::Revolve => "feature.revolve",
            OpKind::Shell => "feature.shell",
            OpKind::Hole => "feature.hole",
            OpKind::LinearPattern => "feature.linear_pattern",
            OpKind::CircularPattern => "feature.circular_pattern",
            OpKind::Mirror => "feature.mirror",
            OpKind::Sweep => "feature.sweep",
            OpKind::Draft => "feature.draft",
            OpKind::Combine => "feature.combine",
            // not `feature.cut`: Extruded Cut's
            OpKind::Cut => "feature.cut_bodies",
            OpKind::MoveBodies => "feature.move_bodies",
            OpKind::Scale => "feature.scale",
            OpKind::DeleteBody => "feature.delete_body",
            OpKind::Axis => "feature.axis",
            OpKind::Point => "feature.point",
            OpKind::Import => "feature.import",
            OpKind::ProjectedCurve => "feature.projected_curve",
            OpKind::BridgeCurve => "feature.bridge_curve",
            OpKind::BaseFlange => "feature.base_flange",
            OpKind::EdgeFlange => "feature.edge_flange",
            OpKind::Hem => "feature.hem",
            OpKind::NormalCut => "feature.normal_cut",
            OpKind::BreakCorner => "feature.break_corner",
            OpKind::CornerRelief => "feature.corner_relief",
            OpKind::BendNotch => "feature.bend_notch",
            OpKind::SketchedBend => "feature.sketched_bend",
            OpKind::Jog => "feature.jog",
            OpKind::Tab => "feature.tab",
            OpKind::ClosedCorner => "feature.closed_corner",
            OpKind::Thicken => "feature.thicken",
            OpKind::OffsetSurface => "feature.offset_surface",
            OpKind::DeleteFace => "feature.delete_face",
            OpKind::ExtendSurface => "feature.extend_surface",
            OpKind::RepairSurface => "feature.repair_surface",
            OpKind::SplitSurface => "feature.split_surface",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            OpKind::Revolve => "revolve",
            OpKind::Shell => "shell",
            OpKind::Hole => "hole",
            OpKind::LinearPattern => "linear-pattern",
            OpKind::CircularPattern => "circular-pattern",
            OpKind::Mirror => "mirror",
            OpKind::Sweep => "sweep",
            OpKind::Draft => "draft",
            OpKind::Combine => "combine",
            OpKind::Cut => "cut-bodies",
            OpKind::MoveBodies => "move-bodies",
            OpKind::Scale => "scale-bodies",
            OpKind::DeleteBody => "delete-body",
            OpKind::Axis => "axis",
            OpKind::Point => "point",
            OpKind::Import => "import-bodies",
            OpKind::ProjectedCurve => "projected-curve",
            OpKind::BridgeCurve => "bridge-curve",
            OpKind::BaseFlange => "base-flange",
            OpKind::EdgeFlange => "edge-flange",
            OpKind::Hem => "hem",
            OpKind::NormalCut => "normal-cut",
            OpKind::BreakCorner => "break-corner",
            OpKind::CornerRelief => "corner-relief",
            OpKind::BendNotch => "bend-notch",
            OpKind::SketchedBend => "sketched-bend",
            OpKind::Jog => "jog",
            OpKind::Tab => "sheet-tab",
            OpKind::ClosedCorner => "closed-corner",
            OpKind::Thicken => "thicken",
            OpKind::OffsetSurface => "offset-surface",
            OpKind::DeleteFace => "delete-face",
            OpKind::ExtendSurface => "extend-surface",
            OpKind::RepairSurface => "repair-surface",
            OpKind::SplitSurface => "split-surface",
        }
    }

    /// A value to drag or type (an angle, a thickness).
    pub fn has_value(self) -> bool {
        matches!(
            self,
            OpKind::Revolve
                | OpKind::Shell
                | OpKind::Hole
                | OpKind::LinearPattern
                | OpKind::CircularPattern
                | OpKind::Draft
                | OpKind::MoveBodies
                | OpKind::Scale
                | OpKind::Thicken
                | OpKind::OffsetSurface
                | OpKind::ExtendSurface
                | OpKind::BaseFlange
                | OpKind::EdgeFlange
                | OpKind::Hem
                | OpKind::BreakCorner
                | OpKind::SketchedBend
                | OpKind::Jog
                | OpKind::ClosedCorner
        )
    }

    /// May make a surface rather than a solid (U).
    pub fn has_surface(self) -> bool {
        matches!(self, OpKind::Revolve | OpKind::Sweep)
    }

    /// Adds or cuts as an extrude does (Q / W).
    pub fn adds_or_cuts(self) -> bool {
        matches!(self, OpKind::Revolve | OpKind::Sweep)
    }
}

/// How far a revolve turns (its end conditions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TurnEnd {
    /// The angle one way.
    #[default]
    OneWay,
    /// Half the angle each side of the profile (M).
    MidPlane,
    /// The angle one way and another the other (D).
    TwoWays,
}

/// A revolve running: what it turns about and how far.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Revolve {
    /// The axis; `None` while it waits for one to be picked (its
    /// contract's axis input, `tool_bind::sync`).
    pub axis: Option<ElementRef>,
    pub end: TurnEnd,
    /// Two directions: the angle the other way (degrees).
    pub second: f64,
    /// A point on the axis, once known: the view's guess from the line
    /// picked (`tool_bind::place`), then the kernel's
    /// (`FeatureResult::pivot`).
    pub pivot: Option<DVec3>,
}

/// A shell running: the faces it opens, as picked (on the part, or on
/// its preview, the shell itself), then as the kernel names them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shell {
    pub faces: Vec<ElementRef>,
}

/// The ISO metric sizes the Hole tool offers, the usual list (FreeCAD
/// has more; the kernel takes any it has).
pub const HOLE_SIZES: [&str; 12] = [
    "M2", "M2.5", "M3", "M4", "M5", "M6", "M8", "M10", "M12", "M16", "M20", "M24",
];

/// Where a hole's holes go, while it runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum HoleAt {
    /// Not yet: a face or a sketch is to be clicked.
    #[default]
    Nowhere,
    /// Every point of a sketch.
    Sketch(ObjectName),
    /// Points clicked on a flat face (model mm), and the face's plane
    /// (a point on it, its normal) where the view knows it.
    Face {
        face: ElementRef,
        points: Vec<[f64; 3]>,
        plane: Option<(DVec3, DVec3)>,
    },
}

/// A hole running.
#[derive(Clone, Debug, PartialEq)]
pub struct Hole {
    pub at: HoleAt,
    pub hole: HoleType,
    pub size: String,
    pub fit: HoleFit,
    /// Through all, or as deep as the tool's value.
    pub through: bool,
}

impl Default for Hole {
    fn default() -> Self {
        Self {
            at: HoleAt::Nowhere,
            hole: HoleType::Simple,
            size: "M6".into(),
            fit: HoleFit::Normal,
            through: true,
        }
    }
}

/// A running tool's own state.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Revolve(Revolve),
    Shell(Shell),
    Hole(Hole),
    /// Linear Pattern, Circular Pattern, Mirror (`feature_patterns`).
    Pattern(crate::feature_patterns::Pattern),
    /// Sweep (`feature_sweep`).
    Sweep(crate::feature_sweep::Sweep),
    /// Draft (`feature_draft`).
    Draft(crate::feature_draft::Draft),
    /// Combine, Move/Copy Bodies, Delete Body (`feature_bodyops`).
    Bodies(crate::feature_bodyops::BodyOp),
    /// Cut (`feature_cut`).
    Cut(crate::feature_cut::Cut),
    /// Reference Axis and Point (`feature_refgeom`).
    RefGeom(crate::feature_refgeom::RefGeom),
    /// Import (`import_edit`).
    Import(crate::import_edit::ImportOp),
    /// Projected Curve (`feature_curve`).
    Projected(crate::feature_curve::Projected),
    /// Bridge Curve (`feature_curve`).
    Bridging(crate::feature_curve::Bridging),
    /// Base Flange (`feature_sheet`).
    BaseFlange(crate::feature_sheet::BaseFlangeOp),
    EdgeFlange(crate::feature_sheet::EdgeFlangeOp),
    Hem(crate::feature_sheet::HemOp),
    /// Its outline is its target.
    NormalCut,
    BreakCorner(crate::feature_sheet::BreakCornerOp),
    CornerRelief(crate::feature_sheet::CornerReliefOp),
    BendNotch(crate::feature_sheet::BendNotchOp),
    /// Their line is their target.
    SketchedBend(crate::feature_sheet::LineBendOp),
    Jog(crate::feature_sheet::LineBendOp),
    /// Its outline is its target.
    Tab,
    ClosedCorner(crate::feature_sheet::ClosedCornerOp),
    /// Thicken, Offset Surface, Delete Face, Extend Surface, Split Surface
    /// (`feature_surface`).
    Surface(crate::feature_surface::SurfaceOp),
}

/// A value the panel shows and the keyboard types: the tool's main value
/// is field 0, the rest are the op's.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub label: &'static str,
    pub value: f64,
    pub kind: FieldKind,
    /// A count: whole, no unit.
    pub whole: bool,
    /// Where its value goes in the spec (`Expressions`' keys): an
    /// expression typed into it binds it to the part's variables. `None`: it takes values only.
    pub path: Option<&'static str>,
}

impl Op {
    pub fn new(kind: OpKind) -> Op {
        match kind {
            OpKind::Revolve => Op::Revolve(Revolve::default()),
            OpKind::Shell => Op::Shell(Shell::default()),
            OpKind::Hole => Op::Hole(Hole::default()),
            OpKind::LinearPattern | OpKind::CircularPattern | OpKind::Mirror => {
                Op::Pattern(crate::feature_patterns::Pattern::new(kind))
            }
            OpKind::Sweep => Op::Sweep(crate::feature_sweep::Sweep::default()),
            OpKind::Draft => Op::Draft(crate::feature_draft::Draft::default()),
            OpKind::Combine | OpKind::MoveBodies | OpKind::Scale | OpKind::DeleteBody => {
                Op::Bodies(crate::feature_bodyops::BodyOp::new(kind))
            }
            OpKind::Cut => Op::Cut(crate::feature_cut::Cut::new()),
            OpKind::Axis | OpKind::Point => Op::RefGeom(crate::feature_refgeom::RefGeom::new(kind)),
            OpKind::ProjectedCurve => Op::Projected(Default::default()),
            OpKind::BridgeCurve => Op::Bridging(crate::feature_curve::Bridging::new()),
            OpKind::BaseFlange => Op::BaseFlange(Default::default()),
            OpKind::EdgeFlange => Op::EdgeFlange(Default::default()),
            OpKind::Hem => Op::Hem(Default::default()),
            OpKind::NormalCut => Op::NormalCut,
            OpKind::BreakCorner => Op::BreakCorner(Default::default()),
            OpKind::CornerRelief => Op::CornerRelief(Default::default()),
            OpKind::BendNotch => Op::BendNotch(Default::default()),
            OpKind::SketchedBend => Op::SketchedBend(Default::default()),
            OpKind::Jog => Op::Jog(Default::default()),
            OpKind::Tab => Op::Tab,
            OpKind::ClosedCorner => Op::ClosedCorner(Default::default()),
            // started with its file (`app_import`)
            OpKind::Import => Op::Import(crate::import_edit::ImportOp::new(
                Default::default(),
                0,
                false,
            )),
            OpKind::Thicken
            | OpKind::OffsetSurface
            | OpKind::DeleteFace
            | OpKind::ExtendSurface
            | OpKind::RepairSurface
            | OpKind::SplitSurface => Op::Surface(crate::feature_surface::SurfaceOp::new(kind)),
        }
    }

    pub fn kind(&self) -> OpKind {
        match self {
            Op::Revolve(_) => OpKind::Revolve,
            Op::Shell(_) => OpKind::Shell,
            Op::Hole(_) => OpKind::Hole,
            Op::Pattern(p) => p.kind,
            Op::Sweep(_) => OpKind::Sweep,
            Op::Draft(_) => OpKind::Draft,
            Op::Bodies(b) => b.kind,
            Op::Cut(_) => OpKind::Cut,
            Op::RefGeom(g) => g.kind,
            Op::Projected(_) => OpKind::ProjectedCurve,
            Op::Bridging(_) => OpKind::BridgeCurve,
            Op::BaseFlange(_) => OpKind::BaseFlange,
            Op::EdgeFlange(_) => OpKind::EdgeFlange,
            Op::Hem(_) => OpKind::Hem,
            Op::NormalCut => OpKind::NormalCut,
            Op::BreakCorner(_) => OpKind::BreakCorner,
            Op::CornerRelief(_) => OpKind::CornerRelief,
            Op::BendNotch(_) => OpKind::BendNotch,
            Op::SketchedBend(_) => OpKind::SketchedBend,
            Op::Jog(_) => OpKind::Jog,
            Op::Tab => OpKind::Tab,
            Op::ClosedCorner(_) => OpKind::ClosedCorner,
            Op::Import(_) => OpKind::Import,
            Op::Surface(s) => s.kind,
        }
    }

    pub fn surface(&self) -> Option<&crate::feature_surface::SurfaceOp> {
        match self {
            Op::Surface(s) => Some(s),
            _ => None,
        }
    }

    pub fn surface_mut(&mut self) -> Option<&mut crate::feature_surface::SurfaceOp> {
        match self {
            Op::Surface(s) => Some(s),
            _ => None,
        }
    }

    pub fn import(&self) -> Option<&crate::import_edit::ImportOp> {
        match self {
            Op::Import(i) => Some(i),
            _ => None,
        }
    }

    pub fn import_mut(&mut self) -> Option<&mut crate::import_edit::ImportOp> {
        match self {
            Op::Import(i) => Some(i),
            _ => None,
        }
    }

    pub fn revolve(&self) -> Option<&Revolve> {
        match self {
            Op::Revolve(r) => Some(r),
            _ => None,
        }
    }

    pub fn revolve_mut(&mut self) -> Option<&mut Revolve> {
        match self {
            Op::Revolve(r) => Some(r),
            _ => None,
        }
    }

    pub fn shell(&self) -> Option<&Shell> {
        match self {
            Op::Shell(s) => Some(s),
            _ => None,
        }
    }

    pub fn hole(&self) -> Option<&Hole> {
        match self {
            Op::Hole(h) => Some(h),
            _ => None,
        }
    }

    pub fn hole_mut(&mut self) -> Option<&mut Hole> {
        match self {
            Op::Hole(h) => Some(h),
            _ => None,
        }
    }

    pub fn pattern(&self) -> Option<&crate::feature_patterns::Pattern> {
        match self {
            Op::Pattern(p) => Some(p),
            _ => None,
        }
    }

    pub fn pattern_mut(&mut self) -> Option<&mut crate::feature_patterns::Pattern> {
        match self {
            Op::Pattern(p) => Some(p),
            _ => None,
        }
    }

    pub fn sweep(&self) -> Option<&crate::feature_sweep::Sweep> {
        match self {
            Op::Sweep(s) => Some(s),
            _ => None,
        }
    }

    pub fn sweep_mut(&mut self) -> Option<&mut crate::feature_sweep::Sweep> {
        match self {
            Op::Sweep(s) => Some(s),
            _ => None,
        }
    }

    pub fn draft(&self) -> Option<&crate::feature_draft::Draft> {
        match self {
            Op::Draft(d) => Some(d),
            _ => None,
        }
    }

    pub fn draft_mut(&mut self) -> Option<&mut crate::feature_draft::Draft> {
        match self {
            Op::Draft(d) => Some(d),
            _ => None,
        }
    }

    pub fn bodies(&self) -> Option<&crate::feature_bodyops::BodyOp> {
        match self {
            Op::Bodies(b) => Some(b),
            _ => None,
        }
    }

    pub fn bodies_mut(&mut self) -> Option<&mut crate::feature_bodyops::BodyOp> {
        match self {
            Op::Bodies(b) => Some(b),
            _ => None,
        }
    }

    pub fn cut(&self) -> Option<&crate::feature_cut::Cut> {
        match self {
            Op::Cut(c) => Some(c),
            _ => None,
        }
    }

    pub fn cut_mut(&mut self) -> Option<&mut crate::feature_cut::Cut> {
        match self {
            Op::Cut(c) => Some(c),
            _ => None,
        }
    }

    pub fn refgeom(&self) -> Option<&crate::feature_refgeom::RefGeom> {
        match self {
            Op::RefGeom(g) => Some(g),
            _ => None,
        }
    }

    pub fn refgeom_mut(&mut self) -> Option<&mut crate::feature_refgeom::RefGeom> {
        match self {
            Op::RefGeom(g) => Some(g),
            _ => None,
        }
    }

    pub fn projected(&self) -> Option<&crate::feature_curve::Projected> {
        match self {
            Op::Projected(p) => Some(p),
            _ => None,
        }
    }

    pub fn projected_mut(&mut self) -> Option<&mut crate::feature_curve::Projected> {
        match self {
            Op::Projected(p) => Some(p),
            _ => None,
        }
    }
}

/// Whether it waits for input: nothing builds until it has it.
pub fn waiting(tool: &FeatureTool) -> bool {
    match tool.op.as_ref() {
        Some(Op::Pattern(p)) => crate::feature_patterns::waiting(p),
        Some(Op::Sweep(s)) => crate::feature_sweep::waiting(tool, s),
        Some(Op::Draft(d)) => crate::feature_draft::waiting(d),
        Some(Op::Bodies(b)) => crate::feature_bodyops::waiting(b),
        Some(Op::Cut(c)) => crate::feature_cut::waiting(c),
        Some(Op::RefGeom(g)) => crate::feature_refgeom::waiting(g),
        Some(Op::Projected(p)) => crate::feature_curve::waiting(p),
        Some(Op::Bridging(b)) => crate::feature_curve::bridge_waiting(b),
        // its K is typed before OK, and what it makes shows without it
        // (`FeatureTool::wants_value`)
        Some(Op::BaseFlange(_)) => false,
        Some(Op::EdgeFlange(e)) => e.edges.is_empty(),
        Some(Op::Hem(h)) => h.edges.is_empty(),
        Some(Op::NormalCut) => false,
        Some(Op::BreakCorner(b)) => b.edges.is_empty(),
        Some(Op::CornerRelief(c)) => c.corners.is_empty(),
        Some(Op::BendNotch(n)) => n.bends.is_empty(),
        Some(Op::SketchedBend(_) | Op::Jog(_) | Op::Tab) => false,
        Some(Op::ClosedCorner(c)) => c.faces.is_empty(),
        // it has its file from the start
        Some(Op::Import(_)) => false,
        Some(Op::Surface(s)) => crate::feature_surface::waiting(s),
        // on its contract its inputs say (`FeatureTool::waiting`); before
        // it is put on it, whether it has what its spec needs
        Some(Op::Revolve(r)) => matches!(tool.target, Target::Pending) || r.axis.is_none(),
        Some(Op::Shell(sh)) => sh.faces.is_empty(),
        Some(Op::Hole(h)) => match &h.at {
            HoleAt::Nowhere => true,
            HoleAt::Face { points, .. } => points.is_empty(),
            HoleAt::Sketch(_) => false,
        },
        None => false,
    }
}

/// What to click, while it waits.
pub fn waiting_for(tool: &FeatureTool) -> Option<cad_words::Msg> {
    match tool.op.as_ref()? {
        Op::Import(_) => None,
        Op::BaseFlange(_) => None,
        // on its contract: its inputs' prompts
        Op::Bodies(_)
        | Op::Revolve(_)
        | Op::Sweep(_)
        | Op::Draft(_)
        | Op::Shell(_)
        | Op::EdgeFlange(_)
        | Op::Hem(_)
        | Op::NormalCut
        | Op::BreakCorner(_)
        | Op::CornerRelief(_)
        | Op::BendNotch(_)
        | Op::SketchedBend(_)
        | Op::Jog(_)
        | Op::Tab
        | Op::ClosedCorner(_)
        | Op::Projected(_)
        | Op::Bridging(_)
        | Op::Cut(_)
        | Op::Surface(_)
        | Op::RefGeom(_)
        | Op::Hole(_)
        | Op::Pattern(_) => None,
    }
}

/// What the result is called.
pub fn result_name(tool: &FeatureTool) -> &'static str {
    match tool.op.as_ref().map(Op::kind) {
        Some(OpKind::LinearPattern | OpKind::CircularPattern | OpKind::Mirror) => tool
            .op
            .as_ref()
            .and_then(Op::pattern)
            .map(crate::feature_patterns::result_name)
            .unwrap_or(words::PATTERN.text()),
        Some(OpKind::Sweep) => crate::feature_sweep::result_name(tool),
        Some(OpKind::Draft) => words::DRAFT.text(),
        Some(OpKind::Combine | OpKind::MoveBodies | OpKind::Scale | OpKind::DeleteBody) => tool
            .op
            .as_ref()
            .and_then(Op::bodies)
            .map(crate::feature_bodyops::result_name)
            .unwrap_or(words::COMBINE.text()),
        Some(OpKind::Cut) => words::CUT.text(),
        Some(OpKind::Axis) => words::AXIS.text(),
        Some(OpKind::Point) => words::POINT.text(),
        Some(OpKind::Import) => words::IMPORT.text(),
        Some(OpKind::ProjectedCurve) => words::PROJECTED_CURVE.text(),
        Some(OpKind::BridgeCurve) => words::BRIDGE_CURVE.text(),
        Some(OpKind::BaseFlange) => words::BASE_FLANGE_2.text(),
        Some(OpKind::EdgeFlange) => words::EDGE_FLANGE_2.text(),
        Some(OpKind::Hem) => words::HEM.text(),
        Some(OpKind::NormalCut) => words::NORMAL_CUT_2.text(),
        Some(OpKind::BreakCorner) => words::BREAK_CORNER_2.text(),
        Some(OpKind::CornerRelief) => words::CORNER_RELIEF_2.text(),
        Some(OpKind::BendNotch) => words::BEND_NOTCH_2.text(),
        Some(OpKind::SketchedBend) => words::SKETCHED_BEND_2.text(),
        Some(OpKind::Jog) => words::JOG.text(),
        Some(OpKind::Tab) => words::TAB.text(),
        Some(OpKind::ClosedCorner) => words::CLOSED_CORNER_2.text(),
        Some(
            OpKind::Thicken
            | OpKind::OffsetSurface
            | OpKind::DeleteFace
            | OpKind::ExtendSurface
            | OpKind::RepairSurface
            | OpKind::SplitSurface,
        ) => tool
            .op
            .as_ref()
            .and_then(Op::surface)
            .map(crate::feature_surface::result_name)
            .unwrap_or(words::THICKEN.text()),
        Some(OpKind::Revolve) if tool.surface => words::SURFACE_REVOLVE.text(),
        Some(OpKind::Revolve) => match tool.effective_operation() {
            Operation::Cut => words::CUT_REVOLVE.text(),
            _ => words::REVOLVE.text(),
        },
        Some(OpKind::Shell) => words::SHELL.text(),
        Some(OpKind::Hole) => match tool.op.as_ref().and_then(Op::hole).map(|h| h.hole) {
            Some(HoleType::Counterbore) => words::COUNTERBORE.text(),
            Some(HoleType::Countersink) => words::COUNTERSINK.text(),
            Some(HoleType::Tapped) => words::TAPPED_HOLE.text(),
            _ => words::HOLE.text(),
        },
        None => "",
    }
}

/// The values it shows and takes typed, the tool's main value first.
pub fn fields(tool: &FeatureTool) -> Vec<Field> {
    match tool.op.as_ref() {
        Some(Op::Pattern(p)) => crate::feature_patterns::fields(tool, p),
        // a thin sweep's value is its wall's thickness
        Some(Op::Sweep(_)) => thickness_field(tool).into_iter().collect(),
        Some(Op::Draft(_)) => crate::feature_draft::fields(tool),
        Some(Op::Bodies(b)) => crate::feature_bodyops::fields(tool, b),
        Some(
            Op::RefGeom(_)
            | Op::Import(_)
            | Op::Cut(_)
            | Op::Projected(_)
            | Op::Bridging(_)
            | Op::NormalCut
            | Op::Tab,
        ) => vec![],
        Some(Op::BaseFlange(b)) => crate::feature_sheet::fields(tool, b),
        Some(Op::EdgeFlange(e)) => crate::feature_sheet::edge_fields(tool, e),
        Some(Op::Hem(h)) => crate::feature_sheet::hem_fields(tool, h),
        Some(Op::BreakCorner(_)) => crate::feature_sheet::break_fields(tool),
        Some(Op::CornerRelief(c)) => crate::feature_sheet::relief_fields(c),
        Some(Op::BendNotch(n)) => crate::feature_sheet::notch_fields(n),
        Some(Op::SketchedBend(b)) => crate::feature_sheet::bend_fields(tool, b),
        Some(Op::Jog(b)) => crate::feature_sheet::jog_fields(tool, b),
        Some(Op::ClosedCorner(_)) => crate::feature_sheet::closed_fields(tool),
        Some(Op::Surface(s)) => crate::feature_surface::fields(tool, s),
        Some(Op::Revolve(r)) => {
            let mut out = vec![Field {
                label: words::ANGLE.text(),
                value: tool.value,
                kind: FieldKind::Angle,
                whole: false,
                path: Some("angle"),
            }];
            if r.end == TurnEnd::TwoWays {
                out.push(Field {
                    label: words::DIRECTION_2.text(),
                    value: r.second,
                    kind: FieldKind::Angle,
                    whole: false,
                    path: Some("second"),
                });
            }
            // a thin revolve's wall
            out.extend(thickness_field(tool));
            out
        }
        Some(Op::Shell(_)) => vec![Field {
            label: words::THICKNESS.text(),
            value: tool.value,
            kind: FieldKind::Length,
            whole: false,
            path: Some("thickness"),
        }],
        Some(Op::Hole(_)) => vec![Field {
            label: words::DEPTH.text(),
            value: tool.value,
            kind: FieldKind::Length,
            whole: false,
            path: Some("depth"),
        }],
        // an extrude's distance, wall, drafts and Direction 2
        None if tool.kind == crate::feature_edit::ToolKind::Extrude => {
            crate::feature_extrude::fields(tool)
        }
        // Velar's Relax: how near it keeps to its guides
        None if tool.relaxes() => vec![Field {
            label: RELAX_WITHIN.text(),
            value: tool.value,
            kind: FieldKind::Length,
            whole: false,
            path: Some("relax_within"),
        }],
        // a thin loft's value is its wall's thickness
        None => thickness_field(tool).into_iter().collect(),
    }
}

/// Velar's Relax distance field's label, its contract's.
pub const RELAX_WITHIN: cad_words::Msg = words::PASSES_WITHIN;

/// A thin revolve's, sweep's or loft's wall: its
/// thickness, a sweep's and a loft's main value (`thin_is_value`).
fn thickness_field(tool: &FeatureTool) -> Option<Field> {
    let (thickness, _) = tool.thin.filter(|_| tool.takes_thin() && !tool.surface)?;
    Some(Field {
        label: THICKNESS.text(),
        value: if tool.value_is_thickness() {
            tool.value
        } else {
            thickness
        },
        kind: FieldKind::Length,
        whole: false,
        // its call's param
        path: Some("thickness"),
    })
}

/// A wall's thickness field's label: what `set_field` knows it by.
pub const THICKNESS: cad_words::Msg = words::THICKNESS;

/// How a minus typed into a tool's main value is taken: one rule for
/// every tool, said in its panel's keys ("Reverse
/// R / \u{2212}"): a minus turns it the other way, as R does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Minus {
    /// The value's sign is its way (an extrude's or a revolve's
    /// direction, a fillet or a chamfer, a shell's walls in or out, a
    /// thicken's side, an offset's, a linear pattern's): typed, it keeps
    /// the way it went, and a minus turns it round.
    Turns,
    /// Its way is a flag R turns (a draft's lean, a circular pattern's
    /// turn): a minus turns it, the value typed its size.
    TurnsFlag,
    /// Shown with its sign (a move's ΔX, a plane's offset or angle): what
    /// is typed.
    Signed,
    /// It has no other way: a minus is refused, saying why.
    Refused(cad_words::Msg),
}

/// What a minus typed into the main value does (`Minus`).
pub fn minus(tool: &FeatureTool) -> Minus {
    use crate::feature_edit::ToolKind;
    match tool.op.as_ref() {
        Some(Op::Bodies(b)) if b.kind == OpKind::Scale => {
            Minus::Refused(words::A_SCALE_IS_MORE_THAN_0)
        }
        Some(Op::Bodies(_)) | Some(Op::Import(_)) => Minus::Signed,
        Some(Op::Pattern(p)) if p.kind == OpKind::CircularPattern => Minus::TurnsFlag,
        Some(Op::Pattern(_)) => Minus::Turns,
        Some(Op::Draft(_)) => Minus::TurnsFlag,
        Some(Op::Surface(s)) => match s.kind {
            OpKind::Thicken if s.both => Minus::Refused(words::MID_PLANE_GOES_BOTH_WAYS_TYPE),
            OpKind::Thicken | OpKind::OffsetSurface => Minus::Turns,
            _ => Minus::Refused(words::IT_GOES_ON_PAST_THE_EDGE),
        },
        Some(Op::Hole(_)) => Minus::Refused(words::A_HOLE_GOES_INTO_ITS_FACE),
        Some(Op::Revolve(_) | Op::Shell(_)) => Minus::Turns,
        Some(Op::BaseFlange(_)) => Minus::Refused(words::A_SHEETS_THICKNESS_HAS_NO_WAY),
        Some(Op::EdgeFlange(_)) => Minus::Refused(words::A_FLANGE_GOES_OUT_FROM_ITS),
        Some(Op::Hem(_)) => Minus::Refused(words::A_HEM_FOLDS_BACK_USE_FLIP),
        Some(Op::BreakCorner(_)) => Minus::Refused(words::TYPE_HOW_MUCH_OF_THE_CORNER),
        Some(Op::SketchedBend(_) | Op::Jog(_)) => Minus::Refused(words::USE_FLIP_TO_BEND_THE_OTHER),
        Some(Op::ClosedCorner(_)) => Minus::Refused(words::A_CORNERS_GAP_MUST_BE_MORE),
        Some(_) => Minus::Signed,
        None => match tool.kind {
            ToolKind::Extrude | ToolKind::Fillet => Minus::Turns,
            _ => Minus::Signed,
        },
    }
}

/// A minus typed into a value whose way is a flag (`Minus::TurnsFlag`):
/// the flag turned, as R turns it.
pub fn turn_flag(tool: &mut FeatureTool) {
    match tool.op.as_mut() {
        Some(Op::Pattern(p)) => p.reversed = !p.reversed,
        Some(Op::Draft(d)) => d.reversed = !d.reversed,
        _ => return,
    }
    tool.rebuild();
}

/// A value typed for the main field, its way settled (`minus`), as the
/// op takes it: a circular pattern's count whole, a hole's depth a depth
/// (no longer through all).
pub fn typed_main(tool: &mut FeatureTool, value: f64) -> f64 {
    match tool.op.as_mut() {
        Some(Op::Pattern(p)) => crate::feature_patterns::typed_main(p, value),
        // a depth typed is a depth, not through all
        Some(Op::Hole(h)) => {
            h.through = false;
            value
        }
        _ => value,
    }
}

/// Whether a value typed shows as it is typed: not a
/// through-all hole's depth, which turns it blind (Esc could not put
/// that back); it builds on Enter, Tab or a click as before.
pub fn previews_typing(tool: &FeatureTool) -> bool {
    !matches!(tool.op.as_ref(), Some(Op::Hole(h)) if h.through)
}

/// A typed value for field `index` > 0. `false` when it does not fit.
pub fn set_field(tool: &mut FeatureTool, index: usize, value: f64) -> Result<(), cad_words::Text> {
    if matches!(tool.op, Some(Op::Bodies(_))) {
        return crate::feature_bodyops::set_field(tool, index, value);
    }
    if tool.op.is_none() && tool.kind == crate::feature_edit::ToolKind::Extrude {
        return crate::feature_extrude::set_field(tool, index, value);
    }
    let main = tool.value;
    // a thin revolve's wall, after its angles
    if matches!(tool.op, Some(Op::Revolve(_)))
        && fields(tool)
            .get(index)
            .is_some_and(|f| f.label == THICKNESS)
    {
        if value.abs() < 1e-6 {
            return Err(words::TYPE_HOW_THICK_THE_WALL_IS.into());
        }
        if let Some((t, _)) = &mut tool.thin {
            *t = value.abs();
        }
        return Ok(());
    }
    match tool.op.as_mut() {
        // more than a whole turn with the first: as much as fits
        Some(Op::Revolve(r)) if index == 1 => {
            r.second = fit_turn(value, main);
            Ok(())
        }
        Some(Op::Pattern(p)) => crate::feature_patterns::set_field(p, index, value),
        Some(Op::BaseFlange(b)) => crate::feature_sheet::set_field(b, index, value),
        Some(Op::EdgeFlange(e)) => crate::feature_sheet::set_edge_field(e, index, value),
        Some(Op::Hem(h)) => crate::feature_sheet::set_hem_field(h, index, value),
        Some(Op::CornerRelief(c)) => crate::feature_sheet::set_relief_field(c, index, value),
        Some(Op::BendNotch(n)) => crate::feature_sheet::set_notch_field(n, index, value),
        Some(Op::SketchedBend(b)) => crate::feature_sheet::set_bend_field(b, index, value),
        Some(Op::Jog(b)) => crate::feature_sheet::set_jog_field(b, index, value),
        _ => Err(words::THAT_VALUE_IS_NOT_THE_TOOLS.into()),
    }
}

/// Move/Copy's values, while it moves nothing; `None`
/// for the others, whose main value alone says (zero builds nothing).
pub fn builds_nothing(tool: &FeatureTool) -> Option<bool> {
    // a hole through all has no depth to be 0: T after a depth of 0
    // left it saying "type a depth" for good
    if let Some(Op::Hole(h)) = tool.op.as_ref() {
        return h.through.then_some(false);
    }
    if let Some(s) = tool.op.as_ref()?.surface() {
        return crate::feature_surface::builds_nothing(tool, s);
    }
    let b = tool.op.as_ref()?.bodies()?;
    (b.kind == OpKind::MoveBodies).then(|| crate::feature_move::moves_nothing(tool, &b.moving))
}

/// Whether it draws its own preview: Move/Copy's bodies
/// moved by the app from the meshes it has, the kernel building once, on
/// OK.
pub fn previews_itself(tool: &FeatureTool) -> bool {
    // faces moved on their body make the faces round them follow: the
    // engine's to build
    matches!(tool.op.as_ref(), Some(Op::Bodies(b)) if b.kind == OpKind::MoveBodies && !b.on_faces)
}

/// Asks the engine where the references it goes by are, those it has not
/// said yet (`shape.locate`).
pub fn ask_places(tool: &mut FeatureTool) {
    // one that is gone has nowhere to be: its row says so
    let gone: Vec<ElementRef> = tool.gone.iter().map(|g| g.element.clone()).collect();
    let refs = match tool.op.as_mut() {
        Some(Op::Bodies(b)) if b.kind == OpKind::MoveBodies => {
            crate::feature_move::to_locate(&mut b.moving, &gone)
        }
        _ => return,
    };
    if !refs.is_empty() {
        tool.locate(refs);
    }
}

/// The engine said where `refs` are (`None`: it could not): what it goes
/// by, or why it cannot.
pub fn located(
    tool: &mut FeatureTool,
    refs: &[ElementRef],
    places: Result<Vec<cad_protocol::methods::shape::Place>, cad_words::Text>,
) {
    let Some(Op::Bodies(b)) = tool.op.as_mut() else {
        return;
    };
    match places {
        Ok(places) => {
            crate::feature_move::located(&mut b.moving, refs, Some(&places));
            tool.error = crate::feature_move::place_problem(&b.moving);
        }
        // kept as the answer: not asked again until picked again
        Err(e) => {
            let places: Vec<_> = refs
                .iter()
                .map(|_| cad_protocol::methods::shape::Place {
                    error: Some(e.clone()),
                    ..Default::default()
                })
                .collect();
            crate::feature_move::located(&mut b.moving, refs, Some(&places));
            tool.error = Some(e);
        }
    }
}

/// What to type, while its values build nothing.
pub fn zero_message(tool: &FeatureTool) -> Option<cad_words::Msg> {
    match tool.op.as_ref() {
        Some(Op::Bodies(b)) if b.kind == OpKind::MoveBodies => {
            crate::feature_move::zero_message(&b.moving)
        }
        Some(op) => zero_value(op.kind()),
        None => None,
    }
}

/// Whether the tool's main value means anything now (Move/Copy's Point
/// to point has none).
pub fn has_main(tool: &FeatureTool) -> bool {
    match tool.op.as_ref() {
        Some(Op::Bodies(b)) if b.kind == OpKind::MoveBodies => {
            crate::feature_move::has_main(&b.moving)
        }
        // a rolled hem is all round: it has no length
        Some(Op::Hem(h)) => h.kind != crate::tool_words::HemKind::Rolled,
        _ => true,
    }
}

/// The value Tab goes on to after `field`: the next of the tool's values
/// as its panel lists them (a revolve's Direction 2 after its angle, a
/// pattern's instances after its spacing), a move's ΔX,
/// ΔY, ΔZ in their row; Shift-Tab (`!forward`) back along
/// them. None past the last: Tab then keeps the value and
/// stays (a tool of one value, Shell's thickness, Hole's depth).
pub fn next_field(tool: &FeatureTool, field: usize, forward: bool) -> Option<usize> {
    let fields = fields(tool);
    if let Some(b) = tool.op.as_ref().and_then(Op::bodies)
        && b.kind == OpKind::MoveBodies
    {
        let next = match (fields.get(field)?.path?, forward) {
            ("dx", true) => "dy",
            ("dy", true) => "dz",
            ("dz", false) => "dy",
            ("dy", false) => "dx",
            _ => return None,
        };
        return fields.iter().position(|f| f.path == Some(next));
    }
    fields.get(field)?;
    if forward {
        (field + 1 < fields.len()).then_some(field + 1)
    } else {
        field.checked_sub(1)
    }
}

/// Whether its main value is shown in its own section rather than at the
/// top of the panel: a Move/Copy's (ΔX with ΔY and ΔZ, Along's distance
/// after its direction, Rotate's angle after its axis). The
/// value is still the tool's: typed digits and the drag handle set it.
pub fn main_in_sections(tool: &FeatureTool) -> bool {
    // a thin sweep's or loft's thickness, under Result
    // a scale's factor, or X's with Y's and Z's
    // Velar's Relax distance under its switch
    // a contract's section listing it (an extrude's Direction 1): drawn there by the panel's own row
    tool.thin_is_value()
        || tool.relaxes()
        || matches!(tool.op.as_ref(), Some(Op::Bodies(b)) if matches!(b.kind, OpKind::MoveBodies | OpKind::Scale))
        || main_listed(tool)
}

/// Whether its contract lists its main param in a section shown now, the
/// value not one of its own fields there (`tool_bind::field_of`).
fn main_listed(tool: &FeatureTool) -> bool {
    let Some(on) = tool.contract.as_ref() else {
        return false;
    };
    let o = crate::tool_bind::options_of(tool);
    let Some(main) = on.tool.params_now(&o).find(|p| p.main) else {
        return false;
    };
    crate::tool_bind::field_of(tool, main.id).is_none()
        && on.tool.sections.iter().any(|s| {
            on.tool.all_hold(&o, s.only) && s.items.contains(&cad_tools::Item::Param(main.id))
        })
}

/// Whether its values are signed (a move's ΔX, its distance): shown with
/// their sign, not as a length's size.
pub fn signed(tool: &FeatureTool) -> bool {
    matches!(tool.op.as_ref(), Some(Op::Bodies(b)) if b.kind == OpKind::MoveBodies)
}

/// Why a zero main value builds nothing.
pub fn zero_value(kind: OpKind) -> Option<cad_words::Msg> {
    match kind {
        OpKind::LinearPattern => Some(words::DRAG_THE_ARROW_OR_TYPE_A),
        OpKind::CircularPattern => Some(words::TYPE_HOW_MANY),
        OpKind::Mirror | OpKind::Sweep => None,
        OpKind::Draft => Some(words::TYPE_A_DRAFT_ANGLE),
        OpKind::Combine
        | OpKind::Cut
        | OpKind::DeleteBody
        | OpKind::Axis
        | OpKind::Point
        | OpKind::Import
        | OpKind::ProjectedCurve
        | OpKind::BridgeCurve => None,
        OpKind::BaseFlange => Some(words::TYPE_A_THICKNESS),
        OpKind::EdgeFlange => Some(words::DRAG_THE_ARROW_OR_TYPE_A_2),
        OpKind::Hem => Some(words::TYPE_HOW_FAR_IT_REACHES_BACK),
        OpKind::NormalCut | OpKind::CornerRelief | OpKind::BendNotch | OpKind::Tab => None,
        OpKind::SketchedBend => Some(words::TYPE_AN_ANGLE),
        OpKind::Jog => Some(words::TYPE_HOW_FAR_IT_STEPS),
        OpKind::ClosedCorner => Some(words::TYPE_THE_GAP_BETWEEN_THE_FLANGES),
        OpKind::BreakCorner => Some(words::TYPE_HOW_MUCH_OF_THE_CORNER),
        OpKind::MoveBodies => Some(words::TYPE_HOW_FAR_OR_TURN_ABOUT),
        OpKind::Scale => Some(words::TYPE_A_SCALE_MORE_THAN_0),
        OpKind::Revolve => Some(words::DRAG_THE_DOT_ROUND_OR_TYPE),
        OpKind::Shell => Some(words::DRAG_THE_ARROW_OR_TYPE_A_3),
        OpKind::Hole => Some(words::DRAG_THE_ARROW_OR_TYPE_A_4),
        OpKind::Thicken
        | OpKind::OffsetSurface
        | OpKind::DeleteFace
        | OpKind::ExtendSurface
        | OpKind::RepairSurface
        | OpKind::SplitSurface => crate::feature_surface::zero_value(kind),
    }
}

/// Whether the handle shows: an op has none of its own. A tool on its
/// contract has its gizmos (`gizmos`), Move/Copy's values the shared
/// transform gizmo (`gizmo_use`).
pub fn has_handle(_tool: &FeatureTool) -> bool {
    false
}

/// Turns `p` about the line through `pivot` along `axis` (unit) by
/// `degrees`, right-handed.
pub fn turn(p: DVec3, pivot: DVec3, axis: DVec3, degrees: f64) -> DVec3 {
    let q = glam::DQuat::from_axis_angle(axis.normalize_or_zero(), degrees.to_radians());
    pivot + q * (p - pivot)
}

/// A build came back.
pub fn built(tool: &mut FeatureTool, result: &FeatureResult) {
    let still = !tool.in_flight_or_pending();
    match tool.op.as_mut() {
        // where its handles start, once the kernel has placed it
        Some(Op::Pattern(p)) => crate::feature_patterns::placed(
            &mut tool.anchor,
            &mut tool.axis,
            &mut tool.placed,
            p,
            result.anchor,
            result.axis,
            result.pivot,
            &result.refs,
        ),
        Some(Op::Revolve(r)) => {
            if let (Some(pivot), Some(anchor), Some(axis)) =
                (result.pivot, result.anchor, result.axis)
            {
                r.pivot = Some(DVec3::from_array(pivot));
                tool.anchor = DVec3::from_array(anchor);
                tool.axis = DVec3::from_array(axis).normalize_or_zero();
            }
        }
        Some(Op::Shell(sh)) => {
            // the kernel's names for its faces, on the part before it:
            // ones picked on the preview no longer name anything shown. The
            // faces it opens, then those kept solid and those the walls
            // follow, each box's renamed where the counts
            // say which are whose
            if still && !result.refs.is_empty() {
                tool.placed = result.refs.clone();
                let ids = ["faces", "solid", "follow"];
                let counts: Vec<usize> = ids
                    .iter()
                    .map(|id| {
                        tool.contract
                            .as_ref()
                            .map_or(0, |on| on.inputs.of(id).len())
                    })
                    .collect();
                let named: Vec<ElementRef> =
                    result.refs.iter().map(|r| r.element.clone()).collect();
                if counts.iter().sum::<usize>() == named.len() {
                    let mut at = 0;
                    for (id, n) in ids.iter().zip(&counts) {
                        let these = &named[at..at + n];
                        if *id == "faces" {
                            sh.faces = these.to_vec();
                        }
                        if let Some(on) = tool.contract.as_mut() {
                            on.rename(id, these.iter().map(crate::tool_bind::core));
                        }
                        at += n;
                    }
                } else if counts[1] + counts[2] == 0 {
                    // a face found as several: the faces it opens alone
                    sh.faces = named;
                }
            }
            if let (Some(anchor), Some(axis)) = (result.anchor, result.axis) {
                tool.anchor = DVec3::from_array(anchor);
                tool.axis = DVec3::from_array(axis).normalize_or_zero();
            }
        }
        // the first hole's place and its drilling direction
        Some(Op::Hole(_)) => {
            if let (Some(anchor), Some(axis)) = (result.anchor, result.axis) {
                tool.anchor = DVec3::from_array(anchor);
                tool.axis = DVec3::from_array(axis).normalize_or_zero();
            }
        }
        // the path's edges as the kernel names them, on the part before it
        // (some may have been picked on the preview), with where they are
        Some(Op::Sweep(s)) if still && !result.refs.is_empty() => {
            s.path = result.refs.iter().map(|r| r.element.clone()).collect();
            tool.placed = result.refs.clone();
            // on its contract: its path's picks by those names, where they
            // are as many (a whole sketch stays itself)
            if let Some(on) = tool.contract.as_mut()
                && on.inputs.of("path").len() == s.path.len()
            {
                on.rename("path", s.path.iter().map(crate::tool_bind::core));
            }
        }
        // a draft's faces as the kernel names them, on the part before it,
        // and where its handle turns the first
        Some(Op::Draft(d)) => {
            if still && !result.refs.is_empty() {
                d.faces = result.refs.iter().map(|r| r.element.clone()).collect();
                tool.placed = result.refs.clone();
                // on its contract: its faces' picks by those names
                if let Some(on) = tool.contract.as_mut()
                    && on.inputs.of("faces").len() == d.faces.len()
                {
                    on.rename("faces", d.faces.iter().map(crate::tool_bind::core));
                }
            }
            if let (Some(pivot), Some(anchor), Some(axis)) =
                (result.pivot, result.anchor, result.axis)
            {
                d.pivot = Some(DVec3::from_array(pivot));
                tool.anchor = DVec3::from_array(anchor);
                tool.axis = DVec3::from_array(axis).normalize_or_zero();
            }
        }
        // a Delete Body's as the part before it shows them, with their
        // names and which are gone
        // the bodies as the kernel names them (some may have been picked
        // on the preview: a piece, a copy), with their names as the part
        // before it shows them; on its contract, its picks by those names
        // (a combine's main body first)
        Some(Op::Bodies(b))
            if still && (b.kind == OpKind::DeleteBody || !result.refs.is_empty()) =>
        {
            b.bodies = result
                .refs
                .iter()
                .map(|r| r.element.object.clone())
                .collect();
            tool.placed = result.refs.clone();
            if let Some(on) = tool.contract.as_mut() {
                let named: Vec<cad_core::ids::ElementRef> = b
                    .bodies
                    .iter()
                    .map(|n| cad_core::ids::ElementRef {
                        object: n.clone(),
                        element: cad_core::ids::ElementName(String::new()),
                    })
                    .collect();
                let main = on.inputs.of("main").len();
                on.rename("main", named.iter().take(main).cloned());
                on.rename("bodies", named.iter().skip(main).cloned());
            }
        }
        // the bodies as the kernel names them, and its pieces, deleted or
        // kept
        Some(Op::Cut(c)) => {
            let bodies = result
                .refs
                .iter()
                .map(|r| r.element.object.clone())
                .collect();
            crate::feature_cut::built(c, still, bodies, &result.pieces);
            if still && !result.refs.is_empty() {
                tool.placed = result.refs.clone();
            }
        }
        // where the kernel put an axis or point, for the view to draw
        Some(Op::RefGeom(g)) => crate::feature_refgeom::built(g, result.anchor, result.axis),
        // the bodies its file holds, ticked or not, and the file; its box
        // the ones it keeps
        Some(Op::Import(i)) => {
            i.built(result);
            crate::tool_bind::import_ticked(tool);
        }
        // what it takes as the kernel names it, and where its arrow goes
        Some(Op::Surface(s)) => {
            if let Some((anchor, axis)) =
                crate::feature_surface::built(s, &mut tool.placed, still, result)
            {
                tool.anchor = DVec3::from_array(anchor);
                tool.axis = DVec3::from_array(axis).normalize_or_zero();
            }
        }
        // its corners as the engine names them
        Some(Op::BreakCorner(b)) => {
            if still && !result.refs.is_empty() {
                b.edges = result.refs.iter().map(|r| r.element.clone()).collect();
                tool.placed = result.refs.clone();
                let names: Vec<_> = b.edges.iter().map(crate::tool_bind::core).collect();
                if let Some(on) = tool.contract.as_mut()
                    && on.inputs.of("edges").len() == names.len()
                {
                    on.rename("edges", names);
                }
            }
        }
        Some(Op::CornerRelief(c)) => {
            if still && !result.refs.is_empty() {
                c.corners = result.refs.iter().map(|r| r.element.clone()).collect();
                tool.placed = result.refs.clone();
                let names: Vec<_> = c.corners.iter().map(crate::tool_bind::core).collect();
                if let Some(on) = tool.contract.as_mut()
                    && on.inputs.of("corners").len() == names.len()
                {
                    on.rename("corners", names);
                }
            }
        }
        Some(Op::BendNotch(n)) => {
            if still && !result.refs.is_empty() {
                n.bends = result.refs.iter().map(|r| r.element.clone()).collect();
                tool.placed = result.refs.clone();
                let names: Vec<_> = n.bends.iter().map(crate::tool_bind::core).collect();
                if let Some(on) = tool.contract.as_mut()
                    && on.inputs.of("bends").len() == names.len()
                {
                    on.rename("bends", names);
                }
            }
        }
        Some(Op::ClosedCorner(c)) => {
            if still && !result.refs.is_empty() {
                c.faces = result.refs.iter().map(|r| r.element.clone()).collect();
                tool.placed = result.refs.clone();
                let names: Vec<_> = c.faces.iter().map(crate::tool_bind::core).collect();
                if let Some(on) = tool.contract.as_mut()
                    && on.inputs.of("faces").len() == names.len()
                {
                    on.rename("faces", names);
                }
            }
        }
        // its edges as the engine names them
        Some(Op::Hem(h)) => {
            if still && !result.refs.is_empty() {
                h.edges = result.refs.iter().map(|r| r.element.clone()).collect();
                tool.placed = result.refs.clone();
                let names: Vec<_> = h.edges.iter().map(crate::tool_bind::core).collect();
                if let Some(on) = tool.contract.as_mut()
                    && on.inputs.of("edges").len() == names.len()
                {
                    on.rename("edges", names);
                }
            }
        }
        // its edges as the engine names them, and where its arrow goes
        Some(Op::EdgeFlange(e)) => {
            let arrow = crate::feature_sheet::edge_built(e, &mut tool.placed, still, result);
            if still && !result.refs.is_empty() {
                let names: Vec<_> = e.edges.iter().map(crate::tool_bind::core).collect();
                if let Some(on) = tool.contract.as_mut()
                    && on.inputs.of("edges").len() == names.len()
                {
                    on.rename("edges", names);
                }
            }
            if let Some((anchor, axis)) = arrow {
                tool.anchor = DVec3::from_array(anchor);
                tool.axis = DVec3::from_array(axis).normalize_or_zero();
            }
        }
        Some(
            Op::Sweep(_)
            | Op::Bodies(_)
            | Op::Projected(_)
            | Op::Bridging(_)
            | Op::BaseFlange(_)
            | Op::NormalCut
            | Op::SketchedBend(_)
            | Op::Jog(_)
            | Op::Tab,
        )
        | None => {}
    }
}

/// Takes `r` out of what an op was given (`FeatureTool::forget`): a body, a sketch or a feature by its object with no
/// element.
pub fn forget(op: &mut Op, r: &ElementRef) {
    let whole = r.element.as_str().is_empty();
    let named = |o: &ObjectName| whole && o == &r.object;
    let clear = |o: &mut Option<ElementRef>| {
        if o.as_ref() == Some(r) {
            *o = None;
        }
    };
    match op {
        Op::Revolve(v) => clear(&mut v.axis),
        Op::Shell(s) => s.faces.retain(|f| f != r),
        Op::Hole(h) => {
            let gone = match &h.at {
                HoleAt::Sketch(sketch) => named(sketch),
                HoleAt::Face { face, .. } => face == r,
                HoleAt::Nowhere => false,
            };
            if gone {
                h.at = HoleAt::Nowhere;
            }
        }
        Op::Pattern(p) => {
            p.copies.features.retain(|f| !named(f));
            p.copies.body_names.retain(|b| !named(b));
            clear(&mut p.first);
            clear(&mut p.second);
        }
        Op::Sweep(s) => s.path.retain(|x| x != r),
        Op::Draft(d) => {
            d.faces.retain(|f| f != r);
            clear(&mut d.neutral);
        }
        Op::Bodies(b) => {
            // as its row's ×: Combine's next body is its main one then
            b.bodies.retain(|x| !named(x));
            let m = &mut b.moving;
            for o in [
                &mut m.along,
                &mut m.from,
                &mut m.to,
                &mut m.axis,
                &mut m.centre,
            ] {
                clear(o);
            }
        }
        Op::Cut(c) => {
            clear(&mut c.tool);
            c.bodies.retain(|x| !named(x));
        }
        Op::RefGeom(g) => g.refs.retain(|(x, _)| x != r),
        Op::Projected(p) => p.sketches.retain(|s| !named(s)),
        Op::BaseFlange(_) => {}
        Op::EdgeFlange(e) => e.edges.retain(|x| x != r),
        Op::Hem(h) => h.edges.retain(|x| x != r),
        Op::NormalCut => {}
        Op::BreakCorner(b) => b.edges.retain(|x| x != r),
        Op::CornerRelief(c) => c.corners.retain(|x| x != r),
        Op::BendNotch(n) => n.bends.retain(|x| x != r),
        Op::SketchedBend(_) | Op::Jog(_) | Op::Tab => {}
        Op::ClosedCorner(c) => c.faces.retain(|x| x != r),
        Op::Bridging(b) => {
            for end in &mut b.ends {
                if end.at.as_ref() == Some(r) {
                    end.at = None;
                }
                if end.face.as_ref() == Some(r) {
                    end.face = None;
                }
            }
        }
        Op::Surface(s) => {
            s.bodies.retain(|b| !named(b));
            s.shown.retain(|(b, _)| !named(b));
            s.faces.retain(|f| f != r);
            s.edges.retain(|e| e != r);
        }
        Op::Import(_) => {}
    }
}

/// An edit opened (`feature.get`): where a turning handle's axis is.
pub fn loaded(tool: &mut FeatureTool, got: &cad_protocol::methods::feature::GetResult) {
    // an Import's bodies, ticked or not, and its file, as its call says
    if let Some(Op::Import(i)) = tool.op.as_mut()
        && let Some(op) = got.call.as_ref().and_then(|c| {
            crate::import_edit::ImportOp::editing_call(c, &got.found, got.file.as_ref())
        })
    {
        *i = op;
        crate::tool_bind::import_ticked(tool);
    }
    if let (Some(Op::Revolve(r)), Some(pivot)) = (tool.op.as_mut(), got.pivot) {
        r.pivot = Some(DVec3::from_array(pivot));
    }
    // Move/Copy: where its references are, asked at once
    ask_places(tool);
    if let (Some(Op::Draft(d)), Some(pivot)) = (tool.op.as_mut(), got.pivot) {
        d.pivot = Some(DVec3::from_array(pivot));
    }
    // a pattern's handles at once, where it is
    if let FeatureTool {
        op: Some(Op::Pattern(p)),
        anchor,
        axis,
        placed,
        ..
    } = tool
        && p.kind != OpKind::Mirror
    {
        crate::feature_patterns::placed(
            anchor,
            axis,
            placed,
            p,
            Some(got.anchor),
            Some(got.axis),
            got.pivot,
            &got.refs,
        );
    }
    if let Some(
        Op::Shell(_) | Op::Sweep(_) | Op::Draft(_) | Op::Bodies(_) | Op::Cut(_) | Op::Surface(_),
    ) = tool.op.as_ref()
    {
        tool.placed = got.refs.clone();
    }
    // a surface tool's arrow where the kernel puts it
    if let Some(Op::Surface(s)) = tool.op.as_mut() {
        s.arrow = true;
        crate::feature_surface::shown_from(s, &got.refs);
        tool.anchor = DVec3::from_array(got.anchor);
        tool.axis = DVec3::from_array(got.axis).normalize_or_zero();
    }
    if let Some(Op::Cut(c)) = tool.op.as_mut() {
        c.pieces = got.pieces.clone();
    }
}

/// The status bar's hint while it runs and has what it needs, its keys
/// the keymap's: an Import's own; every other op is on
/// its contract (`FeatureTool::fill_hint`).
pub fn hint(tool: &FeatureTool, key: crate::feature_edit::KeyOf) -> String {
    match tool.op.as_ref().and_then(Op::import) {
        Some(i) => i.hint(tool.editing.as_deref(), i.downstream, key),
        None => String::new(),
    }
}

/// An option for the op, by its key's command, before
/// what every tool takes (`FeatureTool::option`); `true` when used.
pub fn option(tool: &mut FeatureTool, option: ToolOption) -> bool {
    match (tool.op.as_mut(), option) {
        (Some(Op::Revolve(_)), ToolOption::MidPlane) => {
            set_turn_end(tool, TurnEnd::MidPlane);
            true
        }
        (Some(Op::Revolve(_)), ToolOption::TwoDirections) => {
            set_turn_end(tool, TurnEnd::TwoWays);
            true
        }
        (Some(Op::Hole(h)), ToolOption::ThroughAll) => {
            h.through = !h.through;
            tool.rebuild();
            true
        }
        // a linear pattern: Direction 2; a circular one round the other
        // way (its value is a count)
        (Some(Op::Pattern(p)), ToolOption::TwoDirections) if p.kind == OpKind::LinearPattern => {
            p.second_on = !p.second_on;
            tool.rebuild();
            true
        }
        (Some(Op::Pattern(p)), ToolOption::Reverse) if p.kind == OpKind::CircularPattern => {
            p.reversed = !p.reversed;
            tool.rebuild();
            true
        }
        // a draft pulled the other way
        (Some(Op::Draft(d)), ToolOption::Reverse) => {
            d.reversed = !d.reversed;
            tool.rebuild();
            true
        }
        // Thicken: Add or Cut, as every tool that adds or cuts; Add again keeps it merged or a new body
        (Some(Op::Surface(s)), ToolOption::Add | ToolOption::Cut) if s.kind == OpKind::Thicken => {
            use crate::tool_words::ThickenResult;
            s.result = match (option, s.result) {
                (ToolOption::Cut, _) => ThickenResult::Cut,
                (_, ThickenResult::Cut) => ThickenResult::Add,
                (_, kept) => kept,
            };
            tool.error = None;
            tool.rebuild();
            true
        }
        (Some(Op::Hole(_)), ToolOption::Smaller | ToolOption::Larger) => {
            step_size(tool, if option == ToolOption::Larger { 1 } else { -1 });
            true
        }
        _ => false,
    }
}

/// `angle` as much of it as fits beside `other` in a whole turn: a
/// revolve's two directions turn 360° at most together (the engine
/// refuses more, and did on every key typed).
pub fn fit_turn(angle: f64, other: f64) -> f64 {
    let total = angle + other;
    if total.abs() > 360.0 {
        360.0f64.copysign(total) - other
    } else {
        angle
    }
}

/// Before a build: a revolve's two directions within a whole turn
/// together, its first giving way (Direction 2 typed fits itself,
/// `set_field`), so what is built is what the panel shows.
pub fn settle_values(tool: &mut FeatureTool) {
    if let Some(Op::Revolve(r)) = tool.op.as_ref()
        && r.end == TurnEnd::TwoWays
    {
        tool.value = fit_turn(tool.value, r.second);
    }
}

/// Revolve: how far it turns. Mid-plane or two directions again goes back
/// to one way, as M and T do on an extrude.
pub fn set_turn_end(tool: &mut FeatureTool, end: TurnEnd) {
    let Some(Op::Revolve(r)) = tool.op.as_mut() else {
        return;
    };
    r.end = if r.end == end && end != TurnEnd::OneWay {
        TurnEnd::OneWay
    } else {
        end
    };
    if r.end == TurnEnd::TwoWays && r.second.abs() < 1e-9 {
        r.second = 30.0;
    }
    // a whole turn and more the other way does not fit
    if r.end == TurnEnd::TwoWays && tool.value.abs() + r.second.abs() > 360.0 {
        tool.value = (360.0 - r.second.abs()).copysign(if tool.value < 0.0 { -1.0 } else { 1.0 });
    }
    tool.rebuild();
}

/// Revolve: the axis clicked (a sketch's line, an edge, a round face),
/// and a point on it and its direction where the view knows them.
pub fn set_axis(tool: &mut FeatureTool, axis: ElementRef, line: Option<[DVec3; 2]>) {
    let Some(Op::Revolve(r)) = tool.op.as_mut() else {
        return;
    };
    r.axis = Some(axis);
    if let Some([a, b]) = line
        && (b - a).length() > 1e-9
    {
        r.pivot = Some(a);
        tool.axis = (b - a).normalize();
    } else {
        // the kernel says where it is when it has built
        r.pivot = None;
    }
    tool.error = None;
    tool.rebuild();
}

/// Hole: its type, size, fit or end, as the panel sets them.
pub fn set_hole(
    tool: &mut FeatureTool,
    hole: Option<HoleType>,
    size: Option<&str>,
    fit: Option<HoleFit>,
    through: Option<bool>,
) {
    let Some(Op::Hole(h)) = tool.op.as_mut() else {
        return;
    };
    if let Some(hole) = hole {
        h.hole = hole;
    }
    if let Some(size) = size {
        h.size = size.to_owned();
    }
    if let Some(fit) = fit {
        h.fit = fit;
    }
    if let Some(through) = through {
        h.through = through;
    }
    tool.error = None;
    tool.rebuild();
}

/// Hole: the next size up or down the list ([ and ]).
pub fn step_size(tool: &mut FeatureTool, by: i32) {
    let Some(h) = tool.op.as_ref().and_then(Op::hole) else {
        return;
    };
    let at = HOLE_SIZES.iter().position(|s| *s == h.size).unwrap_or(5) as i32;
    let to = (at + by).clamp(0, HOLE_SIZES.len() as i32 - 1) as usize;
    set_hole(tool, None, Some(HOLE_SIZES[to]), None, None);
}

/// What the running op has picked of its own, to light in the view as a
/// fillet's edges are (standard 6): nothing now. Every
/// op but Import is on its contract, which lights every pick of its
/// inputs (`tool_lit`).
pub fn lit(_tool: &FeatureTool) -> crate::tool_lit::Picked {
    crate::tool_lit::Picked::default()
}

/// The axis, as the panel names it.
pub fn axis_of(tool: &FeatureTool) -> Option<&ElementRef> {
    tool.op.as_ref()?.revolve()?.axis.as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::feature_edit::Request;
    use crate::feature_edit::ToolKind;
    use cad_core::ids::{ElementName, ObjectName};
    use cad_protocol::methods::feature::PickRef;

    fn r(object: &str, element: &str) -> ElementRef {
        ElementRef {
            object: ObjectName::from(object),
            element: ElementName(element.into()),
        }
    }

    fn revolve(target: Target, axis: Option<ElementRef>) -> FeatureTool {
        let mut t = FeatureTool::start_op(
            OpKind::Revolve,
            ObjectName::from("Part"),
            target,
            360.0,
            DVec3::new(15.0, 0.0, 15.0),
            DVec3::Z,
        );
        if let Some(axis) = axis {
            set_axis(&mut t, axis, Some([DVec3::ZERO, DVec3::Z * 10.0]));
        }
        // on its contract, its boxes from its fields: it builds by its call
        if !matches!(t.target, Target::Pending) {
            crate::tool_bind::put_on(&blank(), &mut t);
            t.rebuild();
        }
        t
    }

    fn blank() -> crate::app_state::OpenDocument {
        crate::app_state::OpenDocument::new(
            cad_core::ids::DocId(1),
            cad_core::document::DocumentState::default(),
        )
    }

    /// The calls it sent.
    fn calls(t: &mut FeatureTool) -> Vec<cad_protocol::methods::feature::ToolCall> {
        t.take_requests()
            .into_iter()
            .filter_map(|q| match q {
                Request::Call { call, .. } => Some(call),
                _ => None,
            })
            .collect()
    }

    /// Input `id`'s picks of a call as references.
    fn call_refs(c: &cad_protocol::methods::feature::ToolCall, id: &str) -> Vec<ElementRef> {
        c.input(id)
            .iter()
            .map(|p| ElementRef {
                object: p.object.clone(),
                element: p.element.clone(),
            })
            .collect()
    }

    fn typed(t: &mut FeatureTool, text: &str) -> bool {
        for c in text.chars() {
            assert!(t.type_char(c), "{c} types");
        }
        t.tab()
    }

    /// A revolve's two directions turn 360° at most
    /// together: what is typed past that is as much as fits, never sent
    /// for the engine to refuse.
    #[test]
    fn a_revolves_two_directions_fit_a_whole_turn() {
        assert_eq!(fit_turn(400.0, 90.0), 270.0);
        assert_eq!(fit_turn(100.0, 90.0), 100.0);
        assert_eq!(fit_turn(-400.0, -90.0), -270.0);
        let mut t = revolve(
            Target::Sketch(ObjectName::from("S"), vec![]),
            Some(r("Part", "Edge1")),
        );
        t.set_value(90.0);
        set_turn_end(&mut t, TurnEnd::TwoWays);
        let ends = |t: &mut FeatureTool| {
            calls(t)
                .into_iter()
                .filter(|c| c.choice("end") == Some("two_directions"))
                .filter_map(|c| Some((c.param("angle")?, c.param("second")?)))
                .collect::<Vec<_>>()
        };
        ends(&mut t);
        set_field(&mut t, 1, 400.0).unwrap();
        let Some(Op::Revolve(rv)) = t.op.as_ref() else {
            panic!()
        };
        assert_eq!(rv.second, 270.0, "Direction 2 as much as fits");
        // the first typed past it gives way
        t.value = 300.0;
        settle_values(&mut t);
        assert_eq!(t.value, 90.0);
        t.set_value(350.0);
        for (angle, second) in ends(&mut t) {
            assert!((angle + second).abs() <= 360.0 + 1e-9, "{angle} + {second}");
        }
    }

    /// One rule for a minus typed: a value typed keeps
    /// the way it went and a minus turns it round, as R does, an
    /// extrude's, a fillet's (a chamfer and back) and a shell's alike; a
    /// draft's lean is a flag the minus turns; a hole's depth has no
    /// other way and refuses one; a plane's offset, shown signed, takes
    /// the sign typed.
    #[test]
    fn a_minus_typed_turns_the_value_the_other_way_everywhere() {
        let start = |kind: ToolKind, target: Target, value: f64| {
            FeatureTool::start(
                kind,
                ObjectName::from("Part"),
                target,
                value,
                DVec3::ZERO,
                DVec3::Z,
            )
        };
        let mut e = start(
            ToolKind::Extrude,
            Target::Sketch(ObjectName::from("S"), vec![]),
            -10.0,
        );
        assert!(typed(&mut e, "12"));
        assert_eq!(e.value, -12.0, "a number keeps the way it went");
        assert!(typed(&mut e, "-5"));
        assert_eq!(e.value, 5.0, "a minus turns it round");
        let mut f = start(
            ToolKind::Fillet,
            Target::Edges(vec![r("Part", "Edge1")]),
            2.0,
        );
        assert!(typed(&mut f, "-3"));
        assert_eq!(f.value, -3.0, "a chamfer");
        assert!(typed(&mut f, "4"));
        assert_eq!(f.value, -4.0, "still a chamfer");
        assert!(typed(&mut f, "-1"));
        assert_eq!(f.value, 1.0, "and back to a fillet");
        let mut shell = FeatureTool::start_op(
            OpKind::Shell,
            ObjectName::from("Part"),
            Target::Op,
            -2.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        assert!(typed(&mut shell, "3"));
        assert_eq!(shell.value, -3.0, "walls outside stay outside");
        let mut hole = FeatureTool::start_op(
            OpKind::Hole,
            ObjectName::from("Part"),
            Target::Op,
            10.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        assert!(!typed(&mut hole, "-5"));
        assert_eq!(
            hole.error.as_ref().map(|e| e.english()).as_deref(),
            Some("The depth cannot be negative")
        );
        assert_eq!(hole.value, 10.0);
        let mut draft = FeatureTool::start_op(
            OpKind::Draft,
            ObjectName::from("Part"),
            Target::Op,
            1.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        assert!(typed(&mut draft, "-3"));
        assert_eq!(draft.value, 3.0);
        assert!(
            draft
                .op
                .as_ref()
                .and_then(Op::draft)
                .is_some_and(|d| d.reversed)
        );
        let mut plane = FeatureTool::start(
            ToolKind::Plane,
            ObjectName::from("Part"),
            Target::Plane(vec![]),
            -10.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        assert!(typed(&mut plane, "-20"));
        assert_eq!(plane.value, -20.0, "signed as it is shown");
    }

    /// A revolve on its contract: waiting for its
    /// profile, then its axis, its prompt saying which; built once it has
    /// both; its dot the profile's centre turned round the axis by its
    /// angle (`gizmos`), its arc back from the profile as far as Direction
    /// 2 turns.
    #[test]
    fn a_revolve_on_its_contract_waits_for_its_profile_then_its_axis() {
        use cad_tools::{Element, Pick};
        let mut t = revolve(Target::Pending, None);
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(&cad_tools::REVOLVE, &o));
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select a sketch, a sketch region, a flat face or curves to revolve")
        );
        assert!(
            t.view_takes().looks_for(cad_tools::Kind::Region)
                && t.view_takes().looks_for(cad_tools::Kind::Sketch)
                && t.view_takes().looks_for(cad_tools::Kind::Edge)
        );
        let on = t.contract.as_mut().unwrap();
        on.toggle(&o, "profile", Pick::whole(Element::Sketch, "S"));
        crate::tool_bind::sync(&mut t);
        assert!(t.waiting(), "still no axis");
        assert!(
            t.waiting_for()
                .map(|m| m.english())
                .unwrap()
                .starts_with("Select the axis")
        );
        assert!(calls(&mut t).is_empty(), "nothing builds while it waits");
        let line = Pick::new(Element::curve(true, true), "S", "Geo4").on("S");
        let on = t.contract.as_mut().unwrap();
        on.toggle(&o, "axis", line);
        crate::tool_bind::sync(&mut t);
        if let Some(Op::Revolve(r)) = t.op.as_mut() {
            r.pivot = Some(DVec3::ZERO);
        }
        assert!(!t.waiting());
        t.rebuild();
        let built = calls(&mut t);
        let Some(c) = built.first() else {
            panic!("{built:?}");
        };
        assert_eq!(call_refs(c, "axis"), [r("S", "Geo4")]);
        // a quarter turn about +Z takes (15, 0, 15) to (0, 15, 15)
        t.set_value(90.0);
        let main = |t: &FeatureTool| {
            crate::gizmos::of(t)
                .into_iter()
                .find(|g| g.main)
                .expect("its angle's gizmo")
        };
        let tip = main(&t).tip();
        assert!((tip - DVec3::new(0.0, 15.0, 15.0)).length() < 1e-9, "{tip}");
        assert_eq!(t.tip(), tip, "the dot the view draws");
        set_turn_end(&mut t, TurnEnd::TwoWays);
        assert_eq!(main(&t).from, -op_second(&t));
    }

    #[test]
    fn merge_result_goes_with_a_revolves_call_while_it_adds_a_solid() {
        let mut t = revolve(
            Target::Sketch(ObjectName::from("S"), vec![]),
            Some(r("S", "Geo4")),
        );
        assert!(t.adds_solid() && t.merge, "on by default");
        let merge = |c: Option<cad_protocol::methods::feature::ToolCall>| {
            c.expect("it builds").is_on(&cad_tools::REVOLVE, "merge")
        };
        assert!(merge(calls(&mut t).pop()));
        // the build back, Merge result off builds again (one in flight)
        t.built(&FeatureResult {
            feature: ObjectName::from("Revolve"),
            recompute: cad_protocol::methods::doc::RecomputeResult {
                ok: true,
                failures: vec![],
                changed: vec![],
                tree: Default::default(),
            },
            operation: Some(Operation::Add),
            follows: vec![],
            refs: vec![],
            anchor: Some([15.0, 0.0, 15.0]),
            axis: Some([0.0, 0.0, 1.0]),
            pivot: Some([0.0, 0.0, 0.0]),
            found: vec![],
            file: None,
            updated: None,
            pieces: vec![],
            reach: vec![],
            only: vec![],
            verdicts: Default::default(),
            named_before: None,
        });
        t.set_merge(false);
        assert!(!merge(calls(&mut t).pop()), "Merge result off builds again");
        t.set_surface(true);
        assert!(!t.adds_solid(), "a surface: nothing to merge");
        // an edited revolve opens with it off
        let e = edited(
            cad_protocol::methods::feature::ToolCall::of(&cad_tools::REVOLVE)
                .with_picks("profile", vec![PickRef::whole(ObjectName::from("S"))])
                .with_picks("axis", vec![PickRef::of(ObjectName::from("S"), "Geo4")])
                .with_param("angle", 90.0)
                .with_switch("merge", false),
        );
        assert!(!e.merge);
        assert!(!merge(e.build()));
    }

    /// A revolve opened for editing from its call (`tool_bind::open_call`).
    fn edited(call: cad_protocol::methods::feature::ToolCall) -> FeatureTool {
        let mut e = FeatureTool::edit_call(
            ToolKind::Op(OpKind::Revolve),
            ObjectName::from("Part"),
            DVec3::ZERO,
            DVec3::Z,
            ObjectName::from("Revolve"),
            "Revolve1".into(),
        );
        crate::tool_bind::open_call(&blank(), &mut e, &call);
        e
    }

    #[test]
    fn its_end_turns_one_way_mid_plane_or_both_and_types_both_angles() {
        let mut t = revolve(
            Target::Sketch(ObjectName::from("S"), vec![]),
            Some(r("S", "Geo4")),
        );
        // each build comes back before the next goes (one in flight)
        let ack = |t: &mut FeatureTool| {
            let built = calls(t).pop();
            t.built(&FeatureResult {
                feature: ObjectName::from("Revolve"),
                recompute: cad_protocol::methods::doc::RecomputeResult {
                    ok: true,
                    failures: vec![],
                    changed: vec![],
                    tree: Default::default(),
                },
                operation: Some(Operation::Add),
                follows: vec![],
                refs: vec![],
                anchor: Some([15.0, 0.0, 15.0]),
                axis: Some([0.0, 0.0, 1.0]),
                pivot: Some([0.0, 0.0, 0.0]),
                found: vec![],
                file: None,
                updated: None,
                pieces: vec![],
                reach: vec![],
                only: vec![],
                verdicts: Default::default(),
                named_before: None,
            });
            built
        };
        ack(&mut t);
        assert!(option(&mut t, ToolOption::MidPlane));
        let c = ack(&mut t).expect("it builds");
        assert_eq!(
            (c.choice("end"), c.param("angle")),
            (Some("mid_plane"), Some(360.0))
        );
        // Direction 2: a second angle, and the first trimmed to fit a turn
        assert!(option(&mut t, ToolOption::TwoDirections));
        assert_eq!(fields(&t).len(), 2);
        let c = ack(&mut t).expect("it builds");
        assert_eq!(
            (c.choice("end"), c.param("angle"), c.param("second")),
            (Some("two_directions"), Some(330.0), Some(30.0))
        );
        // typed into each field: the two turn a whole turn at most
        // together, so the first typed smaller leaves the
        // second room for what is typed
        t.focus_field(0);
        for c in "90".chars() {
            assert!(t.type_char(c));
        }
        assert!(t.tab());
        t.focus_field(1);
        for c in "45".chars() {
            assert!(t.type_char(c));
        }
        assert!(t.tab());
        assert_eq!(t.value, 90.0);
        assert!((op_second(&t) - 45.0).abs() < 1e-9);
        // D again: one way
        assert!(option(&mut t, ToolOption::TwoDirections));
        assert_eq!(fields(&t).len(), 1);
    }

    fn op_second(t: &FeatureTool) -> f64 {
        t.op.as_ref().and_then(Op::revolve).unwrap().second
    }

    #[test]
    fn a_shell_opens_the_faces_clicked_and_keeps_its_side_when_typed() {
        let mut t = FeatureTool::start_op(
            OpKind::Shell,
            ObjectName::from("Part"),
            Target::Op,
            2.0,
            DVec3::new(20.0, 10.0, 10.0),
            -DVec3::Z,
        );
        // on its contract
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(&cad_tools::SHELL, &o));
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select the faces to open")
        );
        assert_eq!(t.view_takes(), crate::picks::Picks::FACES);
        assert!(!t.has_handle());
        let face = cad_tools::Pick::new(
            cad_tools::Element::Face(cad_tools::FaceFacts::UNKNOWN),
            "Part",
            "Face6",
        );
        t.contract.as_mut().unwrap().toggle(&o, "faces", face);
        crate::tool_bind::sync(&mut t);
        t.rebuild();
        let built = calls(&mut t);
        let [c] = built.as_slice() else {
            panic!("{built:?}")
        };
        assert_eq!(call_refs(c, "faces"), [r("Part", "Face6")]);
        assert_eq!(
            (c.param("thickness"), c.choice("walls")),
            (Some(2.0), Some("inward"))
        );
        assert!(t.has_handle());
        assert_eq!(t.result_name(), "Shell");
        // the kernel names its faces on the part before it
        t.built(&FeatureResult {
            feature: ObjectName::from("Shell"),
            recompute: cad_protocol::methods::doc::RecomputeResult {
                ok: true,
                failures: vec![],
                changed: vec![],
                tree: Default::default(),
            },
            operation: None,
            follows: vec![],
            refs: vec![cad_protocol::methods::feature::PlacedRef {
                element: r("Extrude", "Face6"),
                points: vec![],
                problem: None,
                label: None,
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            }],
            anchor: Some([20.0, 10.0, 10.0]),
            axis: Some([0.0, 0.0, -1.0]),
            pivot: None,
            found: vec![],
            file: None,
            updated: None,
            pieces: vec![],
            reach: vec![],
            only: vec![],
            verdicts: Default::default(),
            named_before: None,
        });
        assert_eq!(
            t.op.as_ref().and_then(Op::shell).unwrap().faces,
            [r("Extrude", "Face6")]
        );
        let o = crate::tool_bind::options_of(&t);
        assert_eq!(
            t.contract.as_ref().unwrap().inputs.of("faces")[0].at,
            crate::tool_bind::core(&r("Extrude", "Face6")),
            "its pick by the engine's name"
        );
        assert_eq!(cad_tools::SHELL.chosen(&o, "walls"), Some("inward"));
        // outward: the walls outside; typing a thickness keeps them there
        let set = crate::tool_bind::option(&mut t, &serde_json::json!({ "walls": "outward" }));
        assert_eq!(set, Some(Ok(())));
        assert!(t.value < 0.0);
        t.built(&FeatureResult {
            feature: ObjectName::from("Shell"),
            recompute: cad_protocol::methods::doc::RecomputeResult {
                ok: true,
                failures: vec![],
                changed: vec![],
                tree: Default::default(),
            },
            operation: None,
            follows: vec![],
            refs: vec![],
            anchor: None,
            axis: None,
            pivot: None,
            found: vec![],
            file: None,
            updated: None,
            pieces: vec![],
            reach: vec![],
            only: vec![],
            verdicts: Default::default(),
            named_before: None,
        });
        calls(&mut t);
        for c in "3".chars() {
            assert!(t.type_char(c));
        }
        assert!(t.tab());
        let c = calls(&mut t).pop().unwrap();
        assert_eq!(
            (c.param("thickness"), c.choice("walls")),
            (Some(3.0), Some("outward"))
        );
    }

    /// A click at `at` on a flat face (`normal` its normal) into a Hole
    /// on its contract, as the app routes it (`AppState::contract_pick`):
    /// a place it has within a hole's radius, out again; else a new one.
    fn hole_click(
        t: &mut FeatureTool,
        face: (&str, &str),
        at: DVec3,
        normal: DVec3,
    ) -> crate::tool_model::Toggled {
        use cad_tools::{Element, FaceFacts, Pick};
        if t.contract.is_none() {
            let o = crate::tool_bind::options_of(t);
            t.contract = Some(crate::tool_model::OnContract::new(&cad_tools::HOLE, &o));
        }
        let o = crate::tool_bind::options_of(t);
        let face = Pick::new(Element::Face(FaceFacts::found_flat(true)), face.0, face.1)
            .in_plane(at.to_array(), normal.to_array());
        let reach = crate::tool_bind::place_reach(t);
        let on = t.contract.as_mut().unwrap();
        let pick = on
            .inputs
            .of("positions")
            .iter()
            .find(|q| crate::tool_bind::place_point(q).is_some_and(|q| (q - at).length() <= reach))
            .cloned()
            .unwrap_or_else(|| crate::tool_bind::place_on(&face, at).unwrap());
        let done = on.toggle(&o, "positions", pick);
        crate::tool_bind::sync(t);
        t.rebuild();
        done
    }

    /// Where its holes are.
    fn marks(t: &FeatureTool) -> Vec<DVec3> {
        t.contract
            .as_ref()
            .map(|on| {
                on.inputs
                    .of("positions")
                    .iter()
                    .filter_map(crate::tool_bind::place_point)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// What the engine says of a hole built whole.
    fn hole_built() -> FeatureResult {
        FeatureResult {
            feature: ObjectName::from("Hole"),
            recompute: cad_protocol::methods::doc::RecomputeResult {
                ok: true,
                failures: vec![],
                changed: vec![],
                tree: Default::default(),
            },
            operation: None,
            follows: vec![],
            refs: vec![],
            anchor: None,
            axis: None,
            pivot: None,
            found: vec![],
            file: None,
            updated: None,
            pieces: vec![],
            reach: vec![],
            only: vec![],
            verdicts: Default::default(),
            named_before: None,
        }
    }

    /// A hole's places are in a sketch its panel changes, and in every build it
    /// sends: none goes out between the sketch's change and its answer, or the
    /// places as they were would take the points back; OK waits
    /// for it too.
    #[test]
    fn a_holes_build_waits_for_its_places() {
        let mut t = FeatureTool::start_op(
            OpKind::Hole,
            ObjectName::from("Part"),
            Target::Op,
            0.0,
            DVec3::ZERO,
            -DVec3::Z,
        );
        let at = DVec3::new(10.0, 10.0, 10.0);
        hole_click(&mut t, ("Part", "Face6"), at, DVec3::Z);
        assert_eq!(calls(&mut t).len(), 1);
        t.built(&hole_built());
        t.change_sketch(
            ObjectName::from("Positions"),
            cad_words::StepName::plain("Dimension"),
            vec![],
            crate::sketch_edit::AfterApply::Restore,
            true,
        );
        assert!(calls(&mut t).is_empty(), "not with its places as they were");
        assert!(!t.accept(), "kept once it is built");
        let to = DVec3::new(10.0, 4.0, 10.0);
        let on = t.contract.as_mut().unwrap();
        let moved = crate::tool_bind::place_moved(&on.inputs.of("positions")[0], to);
        on.inputs.set("positions", vec![moved]);
        crate::tool_bind::sync(&mut t);
        t.sketch_answered(false);
        let built = calls(&mut t);
        let [c] = built.as_slice() else {
            panic!("{built:?}")
        };
        assert_eq!(call_refs(c, "positions"), [r("Part", "Face6")]);
        assert_eq!(c.input("positions")[0].at, Some([10.0, 4.0, 10.0]));
    }

    /// A depth of 0 then Through All builds (it waited for
    /// a depth for good); R keeps a hole's depth a depth; a Hole reopened
    /// takes clicks on its own face only, as one being made does.
    #[test]
    fn a_hole_through_all_ignores_its_depth_and_stays_on_its_face() {
        use crate::tool_model::Toggled;
        let whole = hole_built;
        let mut t = FeatureTool::start_op(
            OpKind::Hole,
            ObjectName::from("Part"),
            Target::Op,
            0.0,
            DVec3::ZERO,
            -DVec3::Z,
        );
        hole_click(
            &mut t,
            ("Part", "Face6"),
            DVec3::new(10.0, 10.0, 10.0),
            DVec3::Z,
        );
        assert_eq!(calls(&mut t).len(), 1, "through all: built at a depth of 0");
        t.built(&whole());
        // T, the keymap's feature.option_through_all
        assert!(option(&mut t, ToolOption::ThroughAll));
        assert!(t.error.is_some(), "blind at 0: a depth to type");
        assert!(calls(&mut t).is_empty());
        assert!(option(&mut t, ToolOption::ThroughAll));
        assert_eq!(calls(&mut t).len(), 1, "through all again: built");
        t.built(&whole());
        assert_eq!(t.error, None, "and no complaint");
        assert!(t.accept(), "it can be kept");
        // R: a depth has no other way
        let mut t = FeatureTool::start_op(
            OpKind::Hole,
            ObjectName::from("Part"),
            Target::Op,
            8.0,
            DVec3::ZERO,
            -DVec3::Z,
        );
        t.flip();
        assert_eq!(t.value, 8.0);
        // reopened: its places in its face's plane (`tool_bind::inputs_of`
        // gives them so; here its one place clicked again)
        use cad_protocol::methods::feature::{PickRef, ToolCall};
        let call = ToolCall::of(&cad_tools::HOLE)
            .with_picks(
                "positions",
                [PickRef {
                    at: Some([10.0, 10.0, 10.0]),
                    ..PickRef::of("Part", "Face6")
                }],
            )
            .with_choice("hole", "simple")
            .with_choice("size", "M6")
            .with_choice("fit", "normal")
            .with_choice("end", "blind")
            .with_param("depth", 5.0);
        let mut e = FeatureTool::edit_call(
            ToolKind::Op(OpKind::Hole),
            ObjectName::from("Part"),
            DVec3::ZERO,
            -DVec3::Z,
            ObjectName::from("Hole"),
            "M6 Hole1".into(),
        );
        let d = crate::app_state::OpenDocument::new(
            cad_core::ids::DocId(1),
            cad_core::document::DocumentState::default(),
        );
        crate::tool_bind::open_call(&d, &mut e, &call);
        assert_eq!(
            (e.value, e.op.as_ref().and_then(Op::hole).map(|h| h.through)),
            (5.0, Some(false))
        );
        let places = |e: &FeatureTool| e.contract.as_ref().unwrap().inputs.of("positions").len();
        assert_eq!(places(&e), 1, "its place reopened");
        // clicked again it goes, and back, in its face's plane
        for n in [0, 1] {
            hole_click(
                &mut e,
                ("Part", "Face6"),
                DVec3::new(10.0, 10.0, 10.0),
                DVec3::Z,
            );
            assert_eq!(places(&e), n);
        }
        assert_eq!(marks(&e).len(), 1);
        assert_eq!(
            hole_click(
                &mut e,
                ("Hole", "Face1"),
                DVec3::new(0.0, 5.0, 5.0),
                DVec3::X
            ),
            Toggled::OffPlane,
            "off its face"
        );
        assert_eq!(marks(&e).len(), 1);
        hole_click(
            &mut e,
            ("Hole", "Face3"),
            DVec3::new(30.0, 10.0, 10.0),
            DVec3::Z,
        );
        assert_eq!(marks(&e).len(), 2);
    }

    #[test]
    fn a_hole_goes_where_the_face_is_clicked() {
        let mut t = FeatureTool::start_op(
            OpKind::Hole,
            ObjectName::from("Part"),
            Target::Op,
            10.0,
            DVec3::ZERO,
            -DVec3::Z,
        );
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(&cad_tools::HOLE, &o));
        assert!(t.waiting());
        assert_eq!(t.view_takes(), crate::picks::Picks::PLACES);
        hole_click(
            &mut t,
            ("Part", "Face6"),
            DVec3::new(10.0, 10.0, 10.0),
            DVec3::Z,
        );
        assert!(!t.waiting());
        let built = calls(&mut t);
        let [c] = built.as_slice() else {
            panic!("{built:?}")
        };
        // each place the face and where on it
        assert_eq!(call_refs(c, "positions"), [r("Part", "Face6")]);
        assert_eq!(c.input("positions")[0].at, Some([10.0, 10.0, 10.0]));
        assert_eq!(
            (c.choice("end"), c.choice("size")),
            (Some("through_all"), Some("M6"))
        );
        assert!(!t.has_handle(), "through all has no depth to drag");
        // a click on a hole's own place takes it away, one beside it adds
        hole_click(
            &mut t,
            ("Part", "Face6"),
            DVec3::new(30.0, 10.0, 10.0),
            DVec3::Z,
        );
        hole_click(
            &mut t,
            ("Part", "Face6"),
            DVec3::new(31.0, 10.0, 10.0),
            DVec3::Z,
        );
        assert_eq!(marks(&t), [DVec3::new(10.0, 10.0, 10.0)]);
        hole_click(
            &mut t,
            ("Part", "Face6"),
            DVec3::new(30.0, 10.0, 10.0),
            DVec3::Z,
        );
        assert_eq!(marks(&t).len(), 2);
        // a typed depth is blind, its arrow on the first hole; T through
        // all again; [ ] step the size
        for c in "8".chars() {
            assert!(t.type_char(c));
        }
        assert!(t.tab());
        assert!(t.has_handle());
        let h = t.op.as_ref().and_then(Op::hole).unwrap();
        assert!(!h.through);
        assert!(option(&mut t, ToolOption::ThroughAll));
        assert!(t.op.as_ref().and_then(Op::hole).unwrap().through);
        assert!(option(&mut t, ToolOption::Larger));
        assert_eq!(t.op.as_ref().and_then(Op::hole).unwrap().size, "M8");
        set_hole(&mut t, Some(HoleType::Tapped), None, None, None);
        assert_eq!(t.result_name(), "Tapped Hole");
        assert!(
            crate::tool_bind::section_note(&t, "hole.spec")
                .is_some_and(|(_, n)| n.starts_with("M8x1.25"))
        );
        assert!(t.contract.as_mut().unwrap().remove("positions", 0));
        crate::tool_bind::sync(&mut t);
        assert_eq!(marks(&t), [DVec3::new(30.0, 10.0, 10.0)]);
    }

    #[test]
    fn an_edited_revolve_opens_with_its_values() {
        let e = edited(
            cad_protocol::methods::feature::ToolCall::of(&cad_tools::REVOLVE)
                .with_picks(
                    "profile",
                    vec![PickRef {
                        inside: Some([1.0, 2.0]),
                        ..PickRef::of(ObjectName::from("S"), "Region1")
                    }],
                )
                .with_picks("axis", vec![PickRef::of(ObjectName::from("Part"), "Edge3")])
                .with_choice("operation", "cut")
                .with_choice("end", "two_directions")
                .with_param("angle", 90.0)
                .with_param("second", 20.0),
        );
        assert_eq!(
            e.target,
            Target::Sketch(ObjectName::from("S"), vec![[1.0, 2.0]])
        );
        assert_eq!(e.value, 90.0);
        assert_eq!(e.operation, Operation::Cut);
        assert!(!e.surface);
        let rv = e.op.as_ref().and_then(Op::revolve).unwrap();
        assert_eq!(rv.end, TurnEnd::TwoWays);
        assert_eq!(rv.second, 20.0);
        assert_eq!(rv.axis, Some(r("Part", "Edge3")));
    }
}
