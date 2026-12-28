//! A feature tool while it runs (Extrude, Fillet): what it is building,
//! the value being dragged or typed, and the kernel requests that keep the
//! preview live. GPUI-free; the app state sends the requests and feeds the
//! replies back, as with the sketch editor.
//!
//! The preview is the real feature: the tool opens a transaction, creates
//! the feature, updates it for every drag step or typed value (one update
//! in flight; the latest value waits), and commits on Enter or aborts on
//! Escape (protocol: feature sessions). Agreed UX: one Extrude whose drag direction picks adding or cutting,
//! Q/W force Add/Cut; one Fillet whose drag direction picks fillet or
//! chamfer; options in a floating command panel.
//!
//! Surfaces: Extrude and Loft make a solid or a
//! surface (U); Boundary and Fill make a surface from picked edges (of the
//! model, or a sketch's curves); Knit joins picked surface bodies, a solid
//! when they close; Plane is a reference plane at an offset. Tools with no
//! value to drag build as their input is picked, Knit too: its open edges
//! show where it does not close.
//!
//! Typed values preview as they are typed: each key that
//! leaves a number is the value at once, built once typing pauses
//! (`TYPED_PAUSE`); a build of a value since typed over is not shown; Esc
//! puts back what the field held. Move/Copy draws its own preview from
//! the meshes the app has (`move_preview`) and builds once, on OK.

use crate::tool_words::{BoundaryCurve, BoundaryFill, Contact, FillSolver, PlaneMethod, Profile};
use crate::value_field::{self, Typed, ValueField};
use cad_core::document::Variable;
use cad_core::expr::Kind;
use cad_core::ids::{ElementName, ObjectName};
use cad_core::units::{Length, Vars};
use cad_protocol::methods::feature::{
    ElementRef, Expressions, FeatureResult, Operation, PlacedRef, Scope, ToolCall, Verdicts,
};
use cad_sketch::entry;
use cad_words::ui::feature_edit as words;
use glam::DVec3;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Extrude,
    Fillet,
    Loft,
    Boundary,
    /// Velar: the one fill, solved by Velarium, the app's own surface solver
    /// (Fill merged into it).
    Velar,
    Knit,
    Plane,
    /// The modelling tools (Revolve, ...): their own
    /// state is the tool's `op` (`feature_ops`).
    Op(crate::feature_ops::OpKind),
}

impl ToolKind {
    /// What it is called in the language showing.
    pub fn title(self) -> &'static str {
        self.name().text()
    }

    pub fn name(self) -> cad_words::Msg {
        match self {
            ToolKind::Extrude => words::EXTRUDE,
            ToolKind::Fillet => words::FILLET,
            ToolKind::Loft => words::LOFT,
            ToolKind::Boundary => words::BOUNDARY_SURFACE,
            ToolKind::Velar => words::VELAR_FILL,
            ToolKind::Knit => words::KNIT_SURFACES,
            ToolKind::Plane => words::PLANE,
            ToolKind::Op(k) => k.name(),
        }
    }

    /// Whether it has a value to drag or type (a distance, a radius, an
    /// offset); the others build from what is picked alone.
    pub fn has_value(self) -> bool {
        match self {
            ToolKind::Op(k) => k.has_value(),
            _ => matches!(self, ToolKind::Extrude | ToolKind::Fillet | ToolKind::Plane),
        }
    }

    /// Whether it may make a surface rather than a solid (U).
    pub fn has_surface(self) -> bool {
        match self {
            ToolKind::Op(k) => k.has_surface(),
            _ => matches!(self, ToolKind::Extrude | ToolKind::Loft),
        }
    }

    /// Whether it adds or cuts (Q / W).
    pub fn adds_or_cuts(self) -> bool {
        match self {
            ToolKind::Op(k) => k.adds_or_cuts(),
            _ => matches!(self, ToolKind::Extrude | ToolKind::Loft),
        }
    }

    /// Fill or Velar: a patch inside a loop of edges, the one by the
    /// engine, the other by Velarium.
    pub fn fills(self) -> bool {
        self == ToolKind::Velar
    }
}

/// What the tool works on.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A sketch: the regions with these points inside (sketch
    /// coordinates), or every region.
    Sketch(ObjectName, Vec<[f64; 2]>),
    Face(ElementRef),
    Edges(Vec<ElementRef>),
    /// A loft's profiles, in order.
    Profiles(Vec<Profile>),
    /// Knit: the surface bodies (`Body::name`) to join.
    Bodies(Vec<ObjectName>),
    /// Plane: its references, in the order picked (planes by their
    /// object with no element, faces, edges, vertices, sketches' curves).
    Plane(Vec<ElementRef>),
    /// Boundary: its curves in two directions.
    Directions(Directions),
    /// Started with nothing selected: waiting for its input to be clicked.
    Pending,
    /// A modelling tool's input is its own (`FeatureTool::op`).
    Op,
}

/// The objects a call's picks name (its sketches among them): every object
/// a feature names, for the caller to ask which are what it wants (a
/// sketch), one rule for every tool.
pub fn names_of_call(call: &ToolCall) -> std::collections::BTreeSet<ObjectName> {
    call.inputs
        .values()
        .flatten()
        .map(|p| p.object.clone())
        .collect()
}

/// One of a boundary surface's two directions.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Direction {
    #[default]
    First,
    Second,
}

impl Direction {
    pub fn other(self) -> Direction {
        match self {
            Direction::First => Direction::Second,
            Direction::Second => Direction::First,
        }
    }

    pub fn arg(self) -> u8 {
        match self {
            Direction::First => 1,
            Direction::Second => 2,
        }
    }

    pub fn parse(n: u64) -> Option<Direction> {
        match n {
            1 => Some(Direction::First),
            2 => Some(Direction::Second),
            _ => None,
        }
    }
}

/// A boundary surface's curves (Boundary Surface): Direction 1's in order
/// and Direction 2's across them, and which a click adds to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Directions {
    pub first: Vec<BoundaryCurve>,
    pub second: Vec<BoundaryCurve>,
    pub active: Direction,
}

impl Directions {
    pub fn list(&self, d: Direction) -> &Vec<BoundaryCurve> {
        match d {
            Direction::First => &self.first,
            Direction::Second => &self.second,
        }
    }

    pub fn list_mut(&mut self, d: Direction) -> &mut Vec<BoundaryCurve> {
        match d {
            Direction::First => &mut self.first,
            Direction::Second => &mut self.second,
        }
    }

    pub fn total(&self) -> usize {
        self.first.len() + self.second.len()
    }

    /// Where a curve is: its direction and place in it.
    pub fn find(&self, curve: &ElementRef) -> Option<(Direction, usize)> {
        [Direction::First, Direction::Second]
            .into_iter()
            .find_map(|d| {
                self.list(d)
                    .iter()
                    .position(|c| &c.curve == curve)
                    .map(|i| (d, i))
            })
    }

    /// Enough to build: two curves in all, and two in a direction that is
    /// alone.
    pub fn ready(&self) -> bool {
        match (self.first.len(), self.second.len()) {
            (0, n) | (n, 0) => n >= 2,
            _ => true,
        }
    }

    /// A patch of 2 to 4 curves round its edge, every one meeting by
    /// contact: its fill style shapes it.
    pub fn takes_fill(&self) -> bool {
        (1..=2).contains(&self.first.len())
            && (1..=2).contains(&self.second.len())
            && self
                .first
                .iter()
                .chain(&self.second)
                .all(|c| c.contact == Contact::Contact)
    }

    /// The curves of a loop picked all at once, split into the two
    /// directions: opposite sides together, as a patch is drawn. `ends`
    /// gives each curve's ends; curves that do not make one loop of 2 to 4
    /// all go to Direction 1, in the order given.
    pub fn from_picks(curves: Vec<ElementRef>, ends: &[Option<[DVec3; 2]>]) -> Directions {
        let into = |c: &ElementRef| BoundaryCurve {
            curve: c.clone(),
            contact: Contact::Contact,
            joined: None,
            other_face: false,
        };
        let all_first = |curves: &[ElementRef]| Directions {
            first: curves.iter().map(into).collect(),
            ..Default::default()
        };
        if !(2..=4).contains(&curves.len()) || ends.len() != curves.len() {
            return all_first(&curves);
        }
        let Some(ends) = ends.iter().copied().collect::<Option<Vec<_>>>() else {
            return all_first(&curves);
        };
        match loop_order(&ends) {
            Some(order) => {
                let looped: Vec<&ElementRef> = order.iter().map(|&i| &curves[i]).collect();
                Directions {
                    first: looped.iter().step_by(2).map(|c| into(c)).collect(),
                    second: looped.iter().skip(1).step_by(2).map(|c| into(c)).collect(),
                    active: Direction::First,
                }
            }
            None => all_first(&curves),
        }
    }
}

/// The order curves go round in, end to end, if they make one closed
/// loop (the tolerance is a few microns, as the kernel's).
pub fn loop_order(ends: &[[DVec3; 2]]) -> Option<Vec<usize>> {
    const TOL: f64 = 1e-3;
    let n = ends.len();
    if n < 2 {
        return None;
    }
    let mut order = vec![0];
    let mut at = ends[0][1];
    let mut used = vec![false; n];
    used[0] = true;
    while order.len() < n {
        let next = (0..n).find(|&j| {
            !used[j] && (ends[j][0].distance(at) < TOL || ends[j][1].distance(at) < TOL)
        })?;
        at = if ends[next][0].distance(at) < TOL {
            ends[next][1]
        } else {
            ends[next][0]
        };
        used[next] = true;
        order.push(next);
    }
    (at.distance(ends[0][0]) < TOL).then_some(order)
}

/// Work for the kernel, sent in order by the app state.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Opens the transaction that makes the whole tool one undo step.
    Begin {
        label: cad_words::StepName,
    },
    /// Its tool's call: an
    /// update of `feature` once it exists, a create before. `expressions`
    /// bind params by their ids to the part's variables.
    Call {
        feature: Option<ObjectName>,
        call: ToolCall,
        scope: Scope,
        expressions: Expressions,
    },
    /// A dimension of a sketch it uses, changed in its pane: inside its step, its build after it.
    Sketch {
        sketch: ObjectName,
        name: cad_words::StepName,
        ops: Vec<cad_protocol::sketch::SketchOp>,
        then: crate::sketch_edit::AfterApply,
    },
    /// An item another part offers, brought in inside its step, so that Cancel and Undo take it out with the feature.
    BringIn(Box<crate::app_state::interface::BringIn>),
    Commit,
    Abort,
    /// Where references are (`shape.locate`), building nothing: what a
    /// tool that draws its own preview goes by. Named on
    /// the part before `before` (an edit), else at the bar.
    Locate {
        refs: Vec<ElementRef>,
        before: Option<ObjectName>,
    },
}

/// A face double-clicked that is a copy: what it opened is the feature that
/// was copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    /// The features that copied it on the way, the last to copy it first.
    pub by: Vec<ObjectName>,
    /// The copy, as the part shown numbers it: it stays lit.
    pub face: (ObjectName, ElementName),
}

/// Where an extrude ends (its end conditions).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum End {
    /// At the distance.
    Blind,
    /// Half the distance each side of the profile (M).
    MidPlane,
    /// Through all the solid; the distance only says which way (T).
    ThroughAll,
    /// To the first face that closes it off (N); the distance only says
    /// which way.
    UpToNext,
    /// Level with a vertex or a sketch's point picked.
    UpToVertex,
    /// To a face, a plane or a surface picked, shaped by it.
    UpToSurface,
    /// To where it meets a body picked.
    UpToBody,
    /// A distance short of a face picked, or past it: the value is the
    /// offset.
    OffsetFromSurface,
}

impl End {
    /// Every end, as the drop-down lists them: those
    /// that keep a distance, then those that end at something.
    pub const ALL: [End; 8] = [
        End::Blind,
        End::ThroughAll,
        End::MidPlane,
        End::UpToNext,
        End::UpToVertex,
        End::UpToSurface,
        End::UpToBody,
        End::OffsetFromSurface,
    ];

    /// Its name in the panel.
    pub fn title(self) -> &'static str {
        match self {
            End::Blind => words::BLIND.text(),
            End::MidPlane => words::MID_PLANE.text(),
            End::ThroughAll => words::THROUGH_ALL.text(),
            End::UpToNext => words::UP_TO_NEXT.text(),
            End::UpToVertex => words::UP_TO_VERTEX.text(),
            End::UpToSurface => words::UP_TO_SURFACE.text(),
            End::UpToBody => words::UP_TO_BODY.text(),
            End::OffsetFromSurface => words::OFFSET_FROM_SURFACE.text(),
        }
    }

    /// Its word in `feature.option {"end": word}`.
    pub fn word(self) -> &'static str {
        match self {
            End::Blind => "blind",
            End::MidPlane => "mid_plane",
            End::ThroughAll => "through_all",
            End::UpToNext => "up_to_next",
            End::UpToVertex => "up_to_vertex",
            End::UpToSurface => "up_to_surface",
            End::UpToBody => "up_to_body",
            End::OffsetFromSurface => "offset_from_surface",
        }
    }

    pub fn parse(word: &str) -> Option<End> {
        End::ALL.into_iter().find(|e| e.word() == word)
    }

    /// What it does, for its tooltip.
    pub fn tip(self) -> &'static str {
        match self {
            End::Blind => words::ENDS_AT_THE_DISTANCE.text(),
            End::MidPlane => words::HALF_THE_DISTANCE_EACH_SIDE.text(),
            End::ThroughAll => words::THROUGH_THE_WHOLE_PART_DRAG_FOR.text(),
            End::UpToNext => words::TO_THE_FIRST_FACE_IT_MEETS.text(),
            End::UpToVertex => words::LEVEL_WITH_A_VERTEX_OR_A.text(),
            End::UpToSurface => words::TO_A_FACE_A_PLANE_OR.text(),
            End::UpToBody => words::TO_WHERE_IT_MEETS_A_BODY.text(),
            End::OffsetFromSurface => words::A_DISTANCE_SHORT_OF_A_FACE.text(),
        }
    }

    /// Whether its value is a length it goes (Blind, Mid Plane) or a
    /// face's offset: a value the panel shows and the handle drags. The
    /// others' value only says which way.
    pub fn has_value(self) -> bool {
        matches!(self, End::Blind | End::MidPlane | End::OffsetFromSurface)
    }

    /// Whether it ends at something picked: a box of its own.
    pub fn takes_pick(self) -> bool {
        matches!(
            self,
            End::UpToVertex | End::UpToSurface | End::UpToBody | End::OffsetFromSurface
        )
    }
}

/// A running tool's option as its key sets it: each a
/// command, `feature.option_*`, bound in the keymap's tool context
/// (`cad_commands::FEATURE_TOOL`), so it remaps in Settings and every
/// hint reads its key from the keymap. What one means is the tool's
/// (`FeatureTool::option`, `feature_ops::option`); where it means
/// nothing it does nothing, silently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolOption {
    /// Q: adding, forced; again, the drag decides.
    Add,
    /// W: cutting, forced.
    Cut,
    /// U: a surface rather than a solid (Knit: a solid or not).
    Surface,
    /// R: the other way.
    Reverse,
    /// T: through all (an extrude's end, a hole's depth).
    ThroughAll,
    /// M: half each side (an extrude's, a revolve's).
    MidPlane,
    /// D: a second direction (a revolve's, a linear pattern's, an
    /// extrude's Direction 2).
    TwoDirections,
    /// N: an extrude up to the next face.
    UpToNext,
    /// [: a hole a size smaller.
    Smaller,
    /// ]: a hole a size larger.
    Larger,
}

impl ToolOption {
    pub const ALL: [ToolOption; 10] = [
        ToolOption::Add,
        ToolOption::Cut,
        ToolOption::Surface,
        ToolOption::Reverse,
        ToolOption::ThroughAll,
        ToolOption::MidPlane,
        ToolOption::TwoDirections,
        ToolOption::UpToNext,
        ToolOption::Smaller,
        ToolOption::Larger,
    ];

    /// Its command.
    pub fn command(self) -> &'static str {
        match self {
            ToolOption::Add => "feature.option_add",
            ToolOption::Cut => "feature.option_cut",
            ToolOption::Surface => "feature.option_surface",
            ToolOption::Reverse => "feature.option_reverse",
            ToolOption::ThroughAll => "feature.option_through_all",
            ToolOption::MidPlane => "feature.option_mid_plane",
            ToolOption::TwoDirections => "feature.option_two_directions",
            ToolOption::UpToNext => "feature.option_up_to_next",
            ToolOption::Smaller => "feature.option_smaller",
            ToolOption::Larger => "feature.option_larger",
        }
    }

    pub fn from_command(id: &str) -> Option<ToolOption> {
        ToolOption::ALL.into_iter().find(|o| o.command() == id)
    }
}

/// OK's and Cancel's commands while a feature tool runs: their keys are
/// the tool context's (Enter, Esc by default).
pub const OK_COMMAND: &str = "feature.accept";
pub const CANCEL_COMMAND: &str = "feature.cancel";

/// A command's key as a hint names it where keys go now
/// (`AppState::key_label`), `None` where no key runs it: what the
/// GPUI-free hints are handed, so none types a key (as the
/// Mate's `MateTool::hint`).
pub type KeyOf<'a> = &'a dyn Fn(&str) -> Option<String>;

/// An option's key, as [`KeyOf`] names it.
pub fn option_key(key: KeyOf, option: ToolOption) -> Option<String> {
    key(option.command())
}

/// Two options' keys as one hint says them, "Q / W"; one alone where the
/// other has none here; `None` for neither.
pub fn option_keys(key: KeyOf, a: ToolOption, b: ToolOption) -> Option<String> {
    match (option_key(key, a), option_key(key, b)) {
        (Some(a), Some(b)) => Some(format!("{a} / {b}")),
        (a, b) => a.or(b),
    }
}

/// What reverses a tool, as its keys card says it: Reverse's key, or a
/// minus typed (the one rule for the sign).
pub fn reverse_keys(key: KeyOf) -> String {
    match option_key(key, ToolOption::Reverse) {
        Some(k) => format!("{k} / \u{2212}"),
        None => "\u{2212}".into(),
    }
}

/// `line` of a running tool that can finish, then Cancel's key: how OK
/// finishes it is the tray's [OK ↵ RMB], said once (as Mate's status line).
pub fn and_keeps(line: impl std::fmt::Display, key: KeyOf) -> String {
    and_cancels(line, key)
}

/// `line`, then Cancel's key when it has one: " · Esc cancels".
pub fn and_cancels(line: impl std::fmt::Display, key: KeyOf) -> String {
    match key(CANCEL_COMMAND) {
        Some(k) => words::line_k_cancels(&k, &line.to_string()).to_string(),
        None => line.to_string(),
    }
}

/// The default keymap's key for a command in the tool context, as a hint
/// names it: what tests hand the hints.
#[cfg(test)]
pub(crate) fn default_key(id: &str) -> Option<String> {
    let r = cad_commands::CommandRegistry::with_builtins();
    cad_commands::Keymap::defaults(&r)
        .keys_for(id, Some(cad_commands::FEATURE_TOOL))
        .first()
        .map(|k| crate::kit::chord_label(k))
}

/// What the status bar says of a sketch's dimensions shown.
const DIMENSION: cad_words::Msg = words::DOUBLE_CLICK_A_DIMENSION;

/// Values below this (mm) build nothing: an extrude or fillet of zero.
const MIN_VALUE: f64 = 1e-3;

/// A full rebuild slower than this (ms) is too slow to follow a drag: the
/// drag previews rolled back and the final part rebuilds on release.
pub const SLOW_REBUILD_MS: u32 = 100;

/// What a running tool did when another was chosen
/// ([`FeatureTool::make_way`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MakeWay {
    /// Kept as OK keeps it (its Commit queued, or nothing to commit).
    Kept,
    /// Nothing to keep yet: gone as Cancel goes (its Abort queued).
    Dropped,
    /// Kept once the build out comes back whole (`accept_after_build`).
    Building,
    /// Cannot be kept; its panel says why. Nothing else starts.
    Stays,
}

/// A new tool's [`FeatureTool::session`]: one more than the last.
fn next_session() -> u64 {
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    LAST.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1
}

/// What a tool's build jobs and its Cancel share. A job
/// says while its feature request is out on the engine, so Cancel stops
/// the engine only while that request is the one it works on: a stop
/// reaches whichever request is in flight, which might be the previous
/// tool's Abort. Cancel says the tool is gone, so a build still queued
/// behind other work is never sent.
#[derive(Debug, Default)]
pub struct Builds {
    dropped: AtomicBool,
    out: AtomicBool,
}

impl Builds {
    /// The tool is gone: whether its request is out on the engine now,
    /// for the engine to be stopped. Said before the job looks (`out`),
    /// so one that looks after it sends nothing.
    pub fn drop_all(&self) -> bool {
        self.dropped.store(true, Ordering::SeqCst);
        self.out.load(Ordering::SeqCst)
    }

    /// Whether its request is out on the engine now, for a build whose
    /// answer nobody waits for any more to be stopped there.
    pub fn is_out(&self) -> bool {
        self.out.load(Ordering::SeqCst)
    }

    /// Its request goes out now, said so until the guard goes; `None`
    /// where the tool is gone and it is not to be sent.
    pub fn go_out(&self) -> Option<Out<'_>> {
        self.out.store(true, Ordering::SeqCst);
        let out = Out(&self.out);
        (!self.dropped.load(Ordering::SeqCst)).then_some(out)
    }
}

/// Why a tool's build was stopped on the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopping {
    /// What it builds has changed since: the build of what it is now goes
    /// out as soon as it has stopped.
    Stale,
    /// The panel's Stop: nothing is built until something changes.
    Asked,
}

/// A build's request out on the engine ([`Builds::go_out`]).
pub struct Out<'a>(&'a AtomicBool);

impl Drop for Out<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Which way an extrude goes, and whose saying it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The app's: out to add, into the material to cut.
    Open,
    /// The app's, turned round as a cut met nothing the first way.
    Turned,
    /// The user's (turned with R, dragged, a minus typed), or a feature's
    /// opened to edit.
    Said,
}

#[derive(Clone, Debug)]
pub struct FeatureTool {
    pub kind: ToolKind,
    pub body: ObjectName,
    pub target: Target,
    /// Extrude: distance along `axis`, signed. Fillet: radius, or a
    /// chamfer's size when negative.
    pub value: f64,
    /// Extrude: what the user asked for (Q/W); `Auto` lets the direction
    /// decide.
    pub operation: Operation,
    /// The side its dot was last dragged to (+1 or −1, 0 before a drag):
    /// a drag through zero gives Add or Cut chosen back to the build
    /// (`dragged_through`).
    pub drag_side: f64,
    /// Extrude, Loft: a surface rather than a solid (U).
    pub surface: bool,
    /// Loft: straight between profiles.
    pub ruled: bool,
    /// Loft: back from the last profile to the first.
    pub closed: bool,
    /// Extrude, Loft adding a solid: Merge result (on by
    /// default); off, what it adds is a new body.
    pub merge: bool,
    /// Boundary: how it fills between its edges.
    pub fill: BoundaryFill,
    /// Fill: how it meets the faces beside its edges, all of them as the
    /// panel sets them together, and an edge picked from then on.
    pub contact: Contact,
    /// Fill: how each edge meets the face beside it, set on its own
    /// (a curvature control, per edge), in `Target::Edges`'s
    /// order; an edge past its end meets as `contact` says.
    pub edge_contacts: Vec<Contact>,
    /// What was said of each edge and the one above it, in
    /// the same order; nothing said, the engine reads how they meet.
    pub edge_joined: Vec<Option<bool>>,
    /// Each edge's other face beside it, where it has two.
    pub edge_other: Vec<bool>,
    /// Whether each edge takes a choice of how it meets (its input's: a
    /// model edge), in the same order; empty, every one. One that does not (a
    /// sketch's curve, beside no face) only touches, whatever is chosen for
    /// them all.
    pub edge_takes: Vec<bool>,
    /// How far a surface runs on from its ends before it turns.
    pub tension: [f64; 2],
    /// What each end's tension can do, as last built (`tool_bind::take_pulls`).
    pub pulls: [crate::tool_bind::Tension; 2],
    /// Velar's Relax: its guides pull it near them rather than hold it to
    /// them, its edges met exactly as ever; how near, in
    /// mm, is its value while on (`relaxes`).
    pub relax: bool,
    /// Opened from one built before Velarium took these tools on: its spec
    /// says what it was built with until something is changed, so looking at
    /// it changes nothing.
    pub as_built: Option<FillSolver>,
    /// Fill, Velar: what it passes through inside its edges (its
    /// guides), curves and points in the order picked:
    /// the spec's `guides`.
    pub guides: Vec<ElementRef>,
    /// Fill, Velar: the pick box clicks in the view go into.
    /// Knit: a solid when the surfaces close.
    pub solid: bool,
    /// Move/Copy builds on OK: it finishes once that build
    /// comes back whole.
    pub accept_after_build: bool,
    /// Which way an extrude goes, while nobody has said.
    pub way: Way,
    /// Changes of its sketches asked of the engine (`change_sketch`) and not
    /// answered yet (`sketch_answered`).
    sketches_out: usize,
    /// One of them moves a hole's places, which its builds send: none is built
    /// until it answers.
    places_out: bool,
    /// Duplicate's: what it made is selected once kept, in
    /// either mode, as Freeform selects every tool's.
    pub select_made: bool,
    /// What the kernel applied last (`Add` or `Cut`).
    pub applied: Option<Operation>,
    /// The handle: an arrow from `anchor` along `axis` (unit), its tip at
    /// `anchor + axis * value`.
    pub anchor: DVec3,
    pub axis: DVec3,
    /// The feature in the kernel, once created.
    pub feature: Option<ObjectName>,
    /// The value being typed (the shared numeric field, `value_field`):
    /// opened on a click it holds the current value, selected, which the
    /// first key replaces and Enter keeps as it was.
    pub entry: Option<ValueField>,
    /// Inputs bound to the part's variables: spec path (`value_path`) to
    /// the expression typed. Sent with every build; the
    /// engine keeps them following the variables.
    pub expressions: cad_protocol::methods::feature::Expressions,
    /// The part's variables, for `=name` in the value.
    pub variables: Vec<Variable>,
    /// The part's units: its values read and are typed in them
    /// (kept in step by `AppState::sync_variables`).
    pub units: cad_core::units::Units,
    /// Why the last build failed, or why a typed value was refused: drawn in
    /// the language showing as it is drawn (the engine sends it by id).
    pub error: Option<cad_words::Text>,
    /// The field (0: the main value) that was clicked, typed at or dragged
    /// while it follows a variable: refused, since a field
    /// never changes a variable; its panel says so with Show Variable
    /// until the next thing done.
    pub refused: Option<usize>,
    /// Why its last build failed, while no build since has gone out: OK keeps nothing then, for every tool, its
    /// value or none. Apart from `error`, which a refused pick or a typed
    /// value also says without the build being any less whole.
    failed: Option<cad_words::Text>,
    /// What the engine itself said of that failure, beside the message
    /// it goes with: the panel shows it behind Details only while that
    /// message is the error, so the many places that
    /// set or clear `error` need not know of it.
    pub error_detail: Option<(cad_words::Text, String)>,
    /// What its input will make, said before the engine is asked: an
    /// extrude of a whole sketch whose outline is open makes no solid. Worked out once for `caution_for`, the sketch
    /// as the sketches last came (`OpenDocument::update_caution`).
    pub caution: Option<cad_sketch::check::Caution>,
    pub caution_for: Option<(ObjectName, u64)>,
    /// Dragging the handle: the offset between the cursor's distance along
    /// the axis and the value when the drag began.
    pub drag: Option<f64>,
    /// Extrude: where it ends.
    pub end: End,
    /// Extrude: what it ends at, Direction 2 and draft (`feature_extrude`).
    pub extrude: crate::feature_extrude::Extrude,
    /// A thin feature's wall: its thickness, mm, and side (Extrude; Revolve, Sweep and Loft). Sweep and
    /// Loft, which have no value of their own, keep the thickness as their
    /// value (`thin_is_value`), typed as any tool's.
    pub thin: Option<(f64, crate::tool_words::ThinSide)>,
    /// Fillet: how many more edges the kernel carries it on to, along
    /// tangent edges (`FeatureResult::follows`).
    pub follows: usize,
    /// The bodies, by lasting id, its last build made or changed, and every
    /// body that build left: what Freeform leaves selected once its OK
    /// folds (`OpenDocument::made_by_tool`).
    pub made: Vec<ObjectName>,
    pub built_bodies: Vec<ObjectName>,
    /// The bodies its last build left, as its preview's faces name them.
    pub bodies: Vec<cad_core::document::Body>,
    /// A body its last build made is a surface: an extrude, revolve or
    /// sweep of curves that close no flat face, Solid chosen or not; its
    /// Result section says so.
    pub made_surface: bool,
    /// Editing an existing feature (its label) rather than making one.
    pub editing: Option<String>,
    /// Fillet: the feature it builds on, whose edges the view shows over
    /// the preview to pick from.
    pub base: Option<ObjectName>,
    /// Fillet: where its edges are, as the kernel last built them.
    pub placed: Vec<PlacedRef>,
    /// The bodies it is limited to, as the engine last named them
    /// (`FeatureResult::only`).
    pub only: Vec<PlacedRef>,
    /// What the engine said of each pick of the call it last answered
    /// (`FeatureResult::verdicts`, `GetResult`'s), by
    /// the pick as that call named it: what its boxes light.
    pub verdicts: Vec<(ElementRef, crate::picks::Verdict)>,
    /// The faces' and edges' names on the part before the feature edited,
    /// of the part as it was built (`feature.get`'s `named_before`): what a
    /// click is named by while the edit opens showing that, until a build
    /// shows (`OpenDocument::named_before`).
    pub as_built_names: Option<cad_protocol::methods::feature::NamedBefore>,
    /// The call last sent, which the next result answers (one in flight).
    sent_call: Option<ToolCall>,
    /// Fillet: where edges it lost were (an edited feature the model before
    /// it changed under). Any build drops them: an edge that is gone
    /// cannot be sent.
    pub missing: Vec<Vec<[f64; 3]>>,
    /// Extrude: regions it was made from that its sketch no longer has (a
    /// point of each, in sketch coordinates), listed to drop. Never sent.
    pub lost: Vec<[f64; 2]>,
    /// What it was given that the part before it no longer has
    /// (`GetResult::lost`): a body, a face or an edge, a
    /// sketch, a plane, a feature. Each stays where it was given (its
    /// target or op), its row there shown missing (`gone`); any build
    /// drops them (`forget`), as a fillet's missing edges: one that is
    /// gone cannot be sent. But a loft's profiles, which it waits for
    /// (`drop_gone`).
    pub gone: Vec<PlacedRef>,
    /// Extrude from a sketch with more than one region: which to extrude
    /// is the user's to say (the whole of a busy sketch is seldom what was
    /// meant, and FreeCAD's guess at it can be a mess). Nothing builds,
    /// and it does not finish, while none is picked.
    pub needs_regions: bool,
    /// The dimensions of the sketches it uses show in the view, to change
    /// there.
    pub dimensions: bool,
    /// Opened from a copy of what it makes.
    pub copied: Option<Copied>,
    /// Shows the final part while it runs, rebuilding everything after it;
    /// otherwise the part is rolled back to it.
    pub final_result: bool,
    /// Plane: how it is placed; inferred from its references until the
    /// user picks one.
    pub plane_method: PlaneMethod,
    pub plane_chosen: bool,
    /// Plane: what the app knew of each reference picked beyond its name
    /// (`plane_kinds`): a whole object that is a reference
    /// axis or point, not a plane; a sketch's curve that is no line.
    pub plane_known: HashMap<ElementRef, PlaneRef>,
    /// Plane: where its last build put it (origin, x, y, normal), drawn
    /// while it runs.
    pub plane_frame: Option<[DVec3; 4]>,
    /// Plane: how big it is drawn there, in its own axes: as it will be
    /// once made (`OpenDocument::plane_rect`), set as each
    /// build comes back.
    pub plane_rect: cad_render::overlays::PlaneRect,
    /// Plane: the value that build had, so an angle's gizmo knows the
    /// plane at 0° (`tool_bind::plane_hinge`).
    pub plane_built: Option<f64>,
    /// A full rebuild took this long (ms, over `SLOW_REBUILD_MS`): drags
    /// preview rolled back, the final part follows on release.
    pub slow: Option<u32>,
    /// A modelling tool's own state (`feature_ops`).
    pub op: Option<crate::feature_ops::Op>,
    /// Which value `entry` types: 0 the main one, more an op's
    /// (`feature_ops::fields`).
    pub field: usize,
    /// The value a digit typed with no field open goes to, by its path:
    /// the one the handle last dragged, or the key driving it, sets; `None`, the main value.
    pub type_at: Option<&'static str>,
    /// Which tool this is, of every one opened while the app runs: a
    /// build's answer names the tool that sent it, so one cancelled while
    /// it built, answered late, never lands on the tool opened after it.
    pub session: u64,
    /// What its build jobs and Cancel share.
    pub builds: Arc<Builds>,
    in_flight: bool,
    pending: bool,
    /// When the last build went out: how long the one in flight has run
    /// (`building_since`).
    sent_at: Option<Instant>,
    /// Why the engine was told to stop the build in flight, once it was.
    stopping: Option<Stopping>,
    /// When the panel's Stop was pressed on it.
    asked_at: Option<Instant>,
    /// The value of the build in flight.
    sent: f64,
    /// Every object the feature it builds names (`names_in`), as last
    /// built or opened: which sketches it uses, for the view to show
    /// them while it runs.
    pub uses: std::collections::BTreeSet<ObjectName>,
    /// The build waiting (`pending`) is of a typed value: the one in
    /// flight is stale, and its reply is not shown (`stale_reply`).
    pending_typed: bool,
    /// The transaction is asked for (with the first build, or on finish).
    begun: bool,
    /// Opened to look at, its document one that cannot be changed here: its panel's controls are greyed, it has no handles,
    /// nothing of it goes to the engine and it closes without a word to it.
    pub viewing: bool,
    /// Sections that start folded and whether each is open, where this one
    /// is not as the panel remembers it: opened to edit, a feature shows
    /// what was set in them (an extrude's Start with an offset;
    /// `tool_panel::holding`).
    pub sections_open: std::collections::BTreeMap<&'static str, bool>,
    outbox: Vec<Request>,
    /// Typing previews as it goes: what the field typed
    /// into held before (its index, value and the extrude's end), to put
    /// back on Esc.
    typed_from: Option<(usize, f64, End)>,
    /// A typed value previewed but not built yet, and when it was typed:
    /// the build goes out once typing pauses (`TYPED_PAUSE`).
    typed_dirty: bool,
    typed_at: Option<Instant>,
    /// `send` is building a typed value.
    typed_change: bool,
    /// A tool that draws its own preview had a value or input changed
    /// (an edit left as it was builds nothing on OK).
    touched: bool,
    /// On its contract: its picks, the box clicks go
    /// into and the entry selected, which the one tool panel draws and
    /// the view lights (`tool_model`); its per-feature fields follow
    /// them (`tool_bind::sync`).
    pub contract: Option<crate::tool_model::OnContract>,
    /// A shared gizmo dragged that is not the main value's (`gizmos`).
    pub gizmo_drag: Option<crate::gizmos::GizmoDrag>,
}

/// The tool's inputs' states, indexed (`FeatureTool::input_states`): the
/// engine's verdict on each (refused, lost), else the last build's problem
/// with one as it renamed it, else that the part before the feature no
/// longer has it (`gone`).
pub struct InputStates<'a> {
    verdicts: HashMap<&'a ElementRef, &'a crate::picks::Verdict>,
    placed: HashMap<&'a ElementRef, Option<&'a cad_words::Text>>,
    /// The protocol's word for it: "missing" or "deleted".
    gone: HashMap<&'a ElementRef, String>,
}

impl InputStates<'_> {
    /// An element's (a face, an edge, a sketch's curve).
    pub fn of(&self, r: &ElementRef) -> crate::picks::Verdict {
        use crate::picks::Verdict;
        if let Some(v) = self.verdicts.get(r) {
            return (*v).clone();
        }
        if let Some(Some(problem)) = self.placed.get(r) {
            return Verdict::Refused {
                reason: (*problem).clone(),
            };
        }
        self.gone
            .get(r)
            .map_or(Verdict::Ok, |word| crate::picks::lost(word))
    }

    /// A body's, a sketch's or a feature's: its object, no element.
    pub fn of_object(&self, name: &ObjectName) -> crate::picks::Verdict {
        self.of(&ElementRef {
            object: name.clone(),
            element: ElementName(String::new()),
        })
    }
}

/// Each pick of `call` with the engine's verdict on it, by its input and
/// place (`FeatureResult::verdicts`), named as the call named it.
fn verdicts_by_pick(
    call: Option<&ToolCall>,
    verdicts: &Verdicts,
) -> Vec<(ElementRef, crate::picks::Verdict)> {
    let Some(call) = call else { return vec![] };
    verdicts
        .iter()
        .flat_map(|(id, said)| {
            call.input(id).iter().zip(said).map(|(p, v)| {
                (
                    ElementRef {
                        object: p.object.clone(),
                        element: p.element.clone(),
                    },
                    v.clone(),
                )
            })
        })
        .collect()
}

/// How long typing pauses before what is typed so far is built: longer than between two keys of a number typed
/// steadily, short enough to read as following it.
pub const TYPED_PAUSE: Duration = Duration::from_millis(100);

impl FeatureTool {
    /// Starts the tool: opens the transaction and builds the first preview.
    pub fn start(
        kind: ToolKind,
        body: ObjectName,
        target: Target,
        value: f64,
        anchor: DVec3,
        axis: DVec3,
    ) -> Self {
        Self::start_with(kind, body, target, value, anchor, axis, false)
    }

    /// `start`, on a sketch whose regions must be picked first
    /// (`needs_regions`): it waits for one before building anything.
    pub fn start_with(
        kind: ToolKind,
        body: ObjectName,
        target: Target,
        value: f64,
        anchor: DVec3,
        axis: DVec3,
        needs_regions: bool,
    ) -> Self {
        let mut t = Self {
            kind,
            body,
            target,
            value,
            operation: Operation::Auto,
            drag_side: 0.0,
            surface: false,
            ruled: false,
            closed: false,
            merge: true,
            fill: BoundaryFill::Curved,
            contact: Contact::Contact,
            edge_contacts: vec![],
            edge_joined: vec![],
            edge_other: vec![],
            edge_takes: vec![],
            tension: [1.0, 1.0],
            pulls: Default::default(),
            relax: false,
            as_built: None,
            guides: vec![],
            solid: false,
            accept_after_build: false,
            way: Way::Said,
            sketches_out: 0,
            places_out: false,
            select_made: false,
            applied: None,
            anchor,
            axis: axis.normalize_or_zero(),
            feature: None,
            entry: None,
            refused: None,
            expressions: Default::default(),
            caution: None,
            caution_for: None,
            variables: Vec::new(),
            units: cad_core::units::Units::MM,
            error: None,
            error_detail: None,
            failed: None,
            drag: None,
            end: End::Blind,
            extrude: Default::default(),
            thin: None,
            follows: 0,
            made: vec![],
            built_bodies: vec![],
            bodies: vec![],
            made_surface: false,
            editing: None,
            base: None,
            placed: vec![],
            only: vec![],
            verdicts: vec![],
            as_built_names: None,
            sent_call: None,
            missing: vec![],
            lost: vec![],
            gone: vec![],
            needs_regions,
            dimensions: false,
            copied: None,
            final_result: false,
            plane_method: PlaneMethod::Offset,
            plane_chosen: false,
            plane_known: HashMap::new(),
            plane_frame: None,
            plane_rect: cad_render::overlays::STANDARD_RECT,
            plane_built: None,
            slow: None,
            op: None,
            field: 0,
            type_at: None,
            session: next_session(),
            builds: Arc::default(),
            in_flight: false,
            stopping: None,
            asked_at: None,
            sent_at: None,
            pending: false,
            sent: 0.0,
            uses: Default::default(),
            pending_typed: false,
            begun: false,
            viewing: false,
            outbox: vec![],
            typed_from: None,
            typed_dirty: false,
            typed_at: None,
            typed_change: false,
            touched: false,
            contract: None,
            sections_open: Default::default(),
            gizmo_drag: None,
        };
        t.send();
        t
    }

    /// Starts a modelling tool: its op fresh, waiting for
    /// what it has not been given.
    pub fn start_op(
        kind: crate::feature_ops::OpKind,
        body: ObjectName,
        target: Target,
        value: f64,
        anchor: DVec3,
        axis: DVec3,
    ) -> Self {
        // Pending builds nothing: the op goes in first.
        let mut t = Self::start(
            ToolKind::Op(kind),
            body,
            Target::Pending,
            value,
            anchor,
            axis,
        );
        t.op = Some(crate::feature_ops::Op::new(kind));
        t.target = target;
        t.send();
        t
    }

    /// Plane, on its contract: waiting for what places
    /// it, offset until its references say otherwise (`set_plane_refs`,
    /// from its box). Pending builds nothing.
    pub fn start_plane(body: ObjectName) -> Self {
        Self::start(
            ToolKind::Plane,
            body,
            Target::Pending,
            20.0,
            DVec3::ZERO,
            DVec3::Z,
        )
    }

    /// Waiting for the user to pick which regions to extrude.
    pub fn waiting_for_regions(&self) -> bool {
        !self.surface
            && self.needs_regions
            && matches!(&self.target, Target::Sketch(_, r) if r.is_empty())
    }

    /// An edit opened from its tool's call: nothing
    /// in it yet, building nothing, until its call's picks, options and
    /// params go in (`tool_bind::open_call`).
    pub fn edit_call(
        kind: ToolKind,
        body: ObjectName,
        anchor: DVec3,
        axis: DVec3,
        feature: ObjectName,
        label: String,
    ) -> Self {
        let mut t = Self::start(kind, body, Target::Pending, 0.0, anchor, axis);
        t.feature = Some(feature);
        t.editing = Some(label);
        // a modelling tool's op, fresh (its call fills it)
        if let ToolKind::Op(k) = kind {
            t.op = Some(crate::feature_ops::Op::new(k));
            t.target = Target::Op;
        }
        t
    }

    /// The transaction's name: the tool, or "Edit Fillet1"; an Import's
    /// edit that starts with Update from File, "Update Import1 from File".
    fn begin(&mut self) {
        if !self.begun {
            self.begun = true;
            let updating = self
                .op
                .as_ref()
                .and_then(crate::feature_ops::Op::import)
                .is_some_and(|i| i.update_from_file);
            let label = match &self.editing {
                Some(l) if updating => words::update_l_from_file(&l).into(),
                Some(l) => words::edit_l(&l).into(),
                None => self.kind.name().into(),
            };
            self.outbox.push(Request::Begin { label });
        }
    }

    /// Whether its step is open: its first build sent (or opened inside one
    /// the app opened), so what the app asks now joins it (a held curve
    /// moved in Freeform).
    pub fn begun(&self) -> bool {
        self.begun
    }

    /// A dimension of a sketch it uses changed in its pane: its step opened if it was not, the sketch changed in
    /// it, and what the tool makes built again: once it answers where it holds
    /// the tool's `places`, as they were they would be sent back into it.
    pub fn change_sketch(
        &mut self,
        sketch: ObjectName,
        name: cad_words::StepName,
        ops: Vec<cad_protocol::sketch::SketchOp>,
        then: crate::sketch_edit::AfterApply,
        places: bool,
    ) {
        self.begin();
        self.outbox.push(Request::Sketch {
            sketch,
            name,
            ops,
            then,
        });
        self.sketches_out += 1;
        self.places_out |= places;
        self.error = None;
        self.send();
    }

    /// An item another part offers comes in, in its step, opened if it was
    /// not.
    pub fn bring_in(&mut self, item: crate::app_state::interface::BringIn) {
        self.begin();
        self.outbox.push(Request::BringIn(Box::new(item)));
    }

    /// The engine answered a change of a sketch of its (`change_sketch`);
    /// `back`, that brought a region it had lost back
    /// (`OnContract::lost_regions_back`): built again with it. OK pressed
    /// meanwhile waits for this answer (`may_come_back`): still waiting for a
    /// region, it says what to click.
    pub fn sketch_answered(&mut self, back: bool) {
        self.sketches_out = self.sketches_out.saturating_sub(1);
        // the build that waited for its places
        let waited = self.sketches_out == 0 && std::mem::take(&mut self.places_out) && self.pending;
        if waited && !self.in_flight {
            self.pending = false;
        }
        if back || (waited && !self.in_flight) {
            self.error = None;
            self.send();
        }
        if self.accept_after_build
            && self.sketches_out == 0
            && let Some(what) = self.waiting_for()
        {
            self.accept_after_build = false;
            self.error = Some(what.into());
        }
    }

    /// A change of its sketch is out that may bring back a region it lost:
    /// waiting for a region is not yet its last word.
    fn may_come_back(&self) -> bool {
        self.sketches_out > 0 && self.contract.as_ref().is_some_and(|on| !on.lost.is_empty())
    }

    /// `sketch` came back changed, its regions as `regions` numbers them
    /// (`before` as they were): each it holds is found again by the curves
    /// round it where the point inside it was, as the build
    /// finds it, and held by a point inside it now, in its boxes and in the
    /// call whose answer is awaited. Without `before`, by
    /// the point alone.
    pub fn regions_again(
        &mut self,
        sketch: &ObjectName,
        before: Option<&cad_sketch::regions::Regions>,
        regions: &cad_sketch::regions::Regions,
    ) {
        let now = |at: [f64; 2]| -> Option<(usize, [f64; 2])> {
            let i = match before.and_then(|b| Some((b, b.at(at)?))) {
                Some((b, was)) => regions.find_again(b.bounds(was), at)?,
                None => regions.at(at)?,
            };
            Some((
                i,
                if regions.at(at) == Some(i) {
                    at
                } else {
                    regions.inside(i)
                },
            ))
        };
        // a region held by another point now (its curves moved it): the
        // build that went out with the sketch's change had the old points
        // and finds it nowhere, so it is built again with these, after that
        // build's answer if it is still out
        let moved = self
            .contract
            .as_mut()
            .is_some_and(|on| on.regions_again(sketch, now));
        // what was said of its picks was of the sketch before, by its numbers
        self.verdicts.retain(|(at, _)| &at.object != sketch);
        let picks = self
            .sent_call
            .iter_mut()
            .flat_map(|c| c.inputs.values_mut());
        for p in picks.flatten().filter(|p| &p.object == sketch) {
            if let Some(at) = p.inside {
                let there = now(at);
                p.element = crate::app_state::region_named(there.map(|(n, _)| n));
                p.inside = Some(there.map_or(at, |(_, q)| q));
            }
        }
        if moved {
            self.error = None;
            self.send();
        }
    }

    /// Opened inside a transaction the app opened already (Freeform's Edit
    /// of a note, `part.remake`): no Begin of its own, and OK commits and Esc
    /// aborts even where nothing was changed, as the remake is in it.
    pub fn opened_in_transaction(&mut self) {
        self.begun = true;
    }

    /// Whether the tool is finishing by keeping its feature (its last
    /// queued request is a commit).
    pub fn finishing_with_commit(&self) -> bool {
        matches!(self.outbox.last(), Some(Request::Commit))
    }

    /// Asks where `refs` are (`Request::Locate`): on the part before the
    /// feature being edited, else at the bar.
    pub(crate) fn locate(&mut self, refs: Vec<ElementRef>) {
        let before = self
            .editing
            .is_some()
            .then(|| self.feature.clone())
            .flatten();
        self.outbox.push(Request::Locate { refs, before });
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        let mut out = std::mem::take(&mut self.outbox);
        // the last word on a tool only looked at: whatever asked for a
        // change of it, the engine never hears. Where its picks are is
        // asked, which changes nothing.
        if self.viewing {
            let asked = out.len();
            out.retain(|r| matches!(r, Request::Locate { .. }));
            if out.len() < asked {
                log::error!(
                    "{}: {} changes asked of a feature only looked at, none sent",
                    self.result_name(),
                    asked - out.len()
                );
                self.in_flight = false;
                self.begun = false;
            }
        }
        out
    }

    pub fn busy(&self) -> bool {
        self.in_flight
    }

    /// A build is out, or another waits for it.
    pub fn in_flight_or_pending(&self) -> bool {
        self.in_flight || self.pending
    }

    /// Since when its build has been out, while one is:
    /// a preview holds nothing, so its panel says how long it runs, and
    /// offers Stop once it has run `busy::STOP_AFTER`.
    pub fn building_since(&self) -> Option<Instant> {
        match self.is_stopping() {
            true => self.asked_at,
            false => self.sent_at.filter(|_| self.in_flight && !self.waiting()),
        }
    }

    /// Whether the build in flight is of picks or values since changed, and
    /// has run long enough that waiting for it holds up the build of what
    /// they are now (`busy::SHOW_AFTER`): it is then stopped on the engine
    /// rather than waited for. A drag's own builds run on, each one shown as
    /// it comes: stopped at every step of it, none would be.
    pub fn build_is_stale(&self, now: Instant) -> bool {
        self.in_flight
            && self.stopping.is_none()
            && self.drag.is_none()
            && (self.pending || self.waiting() || self.held())
            && self.builds.is_out()
            && self
                .sent_at
                .is_some_and(|at| now.saturating_duration_since(at) >= crate::busy::SHOW_AFTER)
    }

    /// The panel's Stop can end the build in flight: it is out on the
    /// engine, which has not been asked already.
    pub fn can_stop(&self) -> bool {
        self.in_flight && self.stopping != Some(Stopping::Asked) && self.builds.is_out()
    }

    /// The panel's Stop was pressed and the engine has not stopped yet: it
    /// does at its next step, seconds away on a freeform body.
    pub fn is_stopping(&self) -> bool {
        self.in_flight && self.stopping == Some(Stopping::Asked)
    }

    /// What its panel says while a build is out.
    pub fn panel_word(&self) -> &'static str {
        match self.is_stopping() {
            true => words::STOPPING.text(),
            false => self.running_word(),
        }
    }

    /// The engine was told to stop the build in flight.
    pub fn stopping(&mut self, why: Stopping) {
        self.stopping = Some(why);
        if why == Stopping::Asked {
            self.asked_at = Some(crate::clock::now());
            self.pending = false;
            self.pending_typed = false;
            self.accept_after_build = false;
        }
    }

    /// The build in flight came back stopped: what waited goes out now, or
    /// what it is now where nobody asked for the stop. Stopped by the panel's
    /// Stop with nothing changed since, it says so and builds on the next
    /// change.
    pub fn build_stopped(&mut self) {
        self.in_flight = false;
        let asked = self.stopping.take() == Some(Stopping::Asked);
        if asked && !self.pending {
            self.accept_after_build = false;
            self.error = Some(words::STOPPED_CHANGE_SOMETHING.into());
            self.failed = self.error.clone();
            self.set_error_detail(None);
            return;
        }
        self.error = None;
        self.failed = None;
        self.pending = false;
        self.send();
    }

    /// What its panel says while it builds: "Building", a Velar fill
    /// "Solving" (Velarium solves it).
    pub fn running_word(&self) -> &'static str {
        if self.kind == ToolKind::Velar {
            words::SOLVING.text()
        } else {
            words::BUILDING.text()
        }
    }

    /// How long the arrow is: a mid-plane extrude reaches half its
    /// distance each way, so the dot sits on the end face it drags.
    pub fn reach(&self) -> f64 {
        if self.kind == ToolKind::Extrude {
            // where its end is as built, an end at something's
            return crate::feature_extrude::reach(self);
        }
        match self.end {
            End::MidPlane => self.value / 2.0,
            _ => self.value,
        }
    }

    /// Where the handle's tip is.
    pub fn tip(&self) -> DVec3 {
        // on its contract: its main value's gizmo's (`gizmos`)
        if self.contract.is_some()
            && let Some(g) = crate::gizmos::of(self).into_iter().find(|g| g.main)
        {
            return g.tip();
        }
        self.anchor + self.axis * self.reach()
    }

    /// The handle's value where the cursor's ray points: the distance
    /// along the arrow, or the angle round a turning handle's axis.
    pub fn handle_param(&mut self, origin: DVec3, dir: DVec3) -> Option<f64> {
        cad_render::manipulator::axis_param(origin, dir, self.anchor, self.axis)
    }

    /// What a drag rounds to: `step` (mm, for the zoom) or whole degrees
    /// for a handle that turns.
    pub fn drag_step(&self, step: f64) -> f64 {
        step
    }

    /// M / T / N: mid-plane, through all or up to next; again goes back
    /// to a distance.
    pub fn set_end(&mut self, end: End) {
        if self.kind != ToolKind::Extrude {
            return;
        }
        let end = if self.end == end { End::Blind } else { end };
        crate::feature_extrude::choose_end(self, end);
    }

    /// What a build sends now: its tool's call, once it is moved off its
    /// spec, else its spec; none while it has too
    /// little to build from.
    pub fn build(&self) -> Option<ToolCall> {
        // waiting for a pick or a value: too little to build from
        if self.waiting() {
            return None;
        }
        crate::tool_bind::call_of(self)
    }

    /// An extrude that cuts (Extruded Cut, W, or dragged into the
    /// material): its panel says Cut-Extrude, and the Solids tab lights
    /// Extruded Cut, not Extrude.
    pub fn cuts_by_extrude(&self) -> bool {
        self.kind == ToolKind::Extrude
            && !self.surface
            && self.effective_operation() == Operation::Cut
    }

    /// The icon of what it makes, as the tree will show it
    /// (`feature_tree::feature_icon`): its panel's and the properties
    /// pane's. The tool's own, as its title is, so the panel draws every
    /// tool alike (no tool keeps an arm in the panel's files).
    pub fn icon(&self) -> &'static str {
        use cad_words::ui::{feature_ops, feature_surface, feature_sweep};
        // by the name it makes, in the language showing as that name is
        const BY_NAME: [(cad_words::Msg, &str); 10] = [
            (words::CHAMFER, "chamfer"),
            (words::CUT_EXTRUDE, "cut"),
            (words::SURFACE_EXTRUDE, "surface"),
            (feature_ops::CUT_REVOLVE, "cut-revolve"),
            (feature_ops::SURFACE_REVOLVE, "surface-revolve"),
            (feature_sweep::CUT_SWEEP, "cut-sweep"),
            (feature_sweep::SURFACE_SWEEP, "surface-sweep"),
            (words::CUT_LOFT, "cut-loft"),
            (words::SURFACE_LOFT, "surface-loft"),
            (feature_surface::CUT_THICKEN, "cut-thicken"),
        ];
        let name = self.result_name();
        match BY_NAME.iter().find(|(m, _)| *m == name) {
            Some((_, icon)) => icon,
            None => match self.kind {
                ToolKind::Fillet => "fillet",
                ToolKind::Loft => "loft",
                ToolKind::Boundary => "boundary",
                ToolKind::Velar => "velar",
                ToolKind::Knit => "knit",
                ToolKind::Plane => "plane",
                ToolKind::Op(k) => k.icon(),
                ToolKind::Extrude => "boss",
            },
        }
    }

    /// What the result is called, for the panel: Boss-Extrude or
    /// Cut-Extrude, Fillet or Chamfer.
    pub fn result_name(&self) -> &'static str {
        match self.kind {
            ToolKind::Extrude if self.surface => words::SURFACE_EXTRUDE.text(),
            ToolKind::Extrude => match self.effective_operation() {
                Operation::Cut => words::CUT_EXTRUDE.text(),
                _ => words::BOSS_EXTRUDE.text(),
            },
            ToolKind::Fillet if self.value < 0.0 => words::CHAMFER.text(),
            ToolKind::Fillet => words::FILLET.text(),
            ToolKind::Loft if self.surface => words::SURFACE_LOFT.text(),
            ToolKind::Loft => match self.effective_operation() {
                Operation::Cut => words::CUT_LOFT.text(),
                _ => words::LOFT.text(),
            },
            ToolKind::Boundary => words::BOUNDARY_SURFACE_2.text(),
            ToolKind::Velar => words::VELAR.text(),
            ToolKind::Knit => words::SURFACE_KNIT.text(),
            ToolKind::Plane => words::PLANE.text(),
            ToolKind::Op(_) => crate::feature_ops::result_name(self),
        }
    }

    /// Extrude, Loft: a surface or a solid (U).
    pub fn set_surface(&mut self, on: bool) {
        // (an op that makes either: `has_surface`)
        if !self.kind.has_surface() || self.surface == on {
            return;
        }
        self.surface = on;
        self.error = None;
        self.send();
    }

    /// A loft whose sections hold model edges: it makes a surface and
    /// nothing else (`feature_extrude::SURFACE_ONLY`).
    pub fn surface_only(&self) -> bool {
        self.kind == ToolKind::Loft
            && matches!(&self.target, Target::Profiles(p)
                if p.iter().any(|p| matches!(p, crate::tool_words::Profile::Curve(_))))
    }

    /// Loft: straight between profiles, or smooth through them.
    pub fn set_ruled(&mut self, on: bool) {
        if self.kind == ToolKind::Loft && self.ruled != on {
            self.ruled = on;
            self.send();
        }
    }

    /// Loft: back to the first profile, a ring.
    pub fn set_closed(&mut self, on: bool) {
        if self.kind == ToolKind::Loft && self.closed != on {
            self.closed = on;
            self.send();
        }
    }

    /// Whether what it builds now adds a solid (Extrude or Loft, a solid,
    /// adding): Merge result is for it alone.
    pub fn adds_solid(&self) -> bool {
        self.kind.has_surface() && !self.surface && self.effective_operation() != Operation::Cut
    }

    /// Merge result: what it adds merges into the solids it touches, or
    /// is a new body.
    pub fn set_merge(&mut self, on: bool) {
        if self.kind.has_surface() && self.merge != on {
            self.merge = on;
            self.error = None;
            self.send();
        }
    }

    /// Fill: how it meets the faces beside its edges, every edge alike.
    pub fn set_contact(&mut self, contact: Contact) {
        if self.kind.fills() && self.common_contact() != Some(contact) {
            self.contact = contact;
            self.edge_contacts.clear();
            self.send();
        }
    }

    /// Fill: how one edge (its place in `Target::Edges`) meets the face
    /// beside it, the others as they were.
    pub fn set_edge_contact(&mut self, index: usize, contact: Contact) {
        let Target::Edges(edges) = &self.target else {
            return;
        };
        let n = edges.len();
        if !self.kind.fills() || index >= n || self.edge_contact(index) == contact {
            return;
        }
        let rest = self.contact;
        self.edge_contacts.resize(n, rest);
        self.edge_contacts[index] = contact;
        self.settle_contacts();
        self.edges_changed();
    }

    /// Fill: edges all meeting alike again are one choice, which an edge
    /// picked next takes too: each edge keeps its own only while they
    /// differ.
    fn settle_contacts(&mut self) {
        if let Some(c) = self.common_contact() {
            self.contact = c;
            self.edge_contacts.clear();
        }
    }

    /// Fill: how its `index`th edge meets the face beside it; one that
    /// takes no choice ([`Self::edge_takes`]) only touches.
    pub fn edge_contact(&self, index: usize) -> Contact {
        if self.edge_takes.get(index) == Some(&false) {
            return Contact::Contact;
        }
        self.edge_contacts
            .get(index)
            .copied()
            .unwrap_or(self.contact)
    }

    /// Fill: how every edge that takes a choice meets the face beside it when they
    /// all meet alike, the panel's choice for them all (a sketch's curve among
    /// them, which only touches, does not make them differ); none when they
    /// differ. With none that takes one, every edge's.
    pub fn common_contact(&self) -> Option<Contact> {
        let n = match &self.target {
            Target::Edges(edges) => edges.len(),
            _ => 0,
        };
        let takes = |i: usize| self.edge_takes.get(i) != Some(&false);
        let mut rows: Vec<usize> = (0..n).filter(|&i| takes(i)).collect();
        if rows.is_empty() {
            rows = (0..n).collect();
        }
        let first = self.edge_contact(rows.first().copied().unwrap_or(0));
        rows.iter()
            .all(|&i| self.edge_contact(i) == first)
            .then_some(first)
    }

    /// Knit: a solid when they close.
    pub fn set_solid(&mut self, on: bool) {
        if self.kind == ToolKind::Knit && self.solid != on {
            self.solid = on;
            self.error = None;
            self.send();
        }
    }

    /// Knit: a body clicked (by a face of it): in or out.
    pub fn toggle_body(&mut self, body: ObjectName) {
        let Target::Bodies(bodies) = &mut self.target else {
            return;
        };
        match bodies.iter().position(|b| b == &body) {
            Some(i) => {
                bodies.remove(i);
            }
            None => bodies.push(body),
        }
        self.error = None;
        // knitted as it is picked
        self.send();
    }

    /// Plane: its references as its box has them (`tool_bind::sync`), with
    /// what the app knows of each beyond its name (`plane_known`).
    /// Changed, the method follows what is picked unless the user chose
    /// one that still fits (Plane infers so); the same, nothing
    /// changes. An edit opened keeps the method it was saved with, whatever
    /// the app can tell of its references (by name alone, where the part
    /// shown does not have them): it is the engine's, and inferring another
    /// would be written back by the first change made.
    pub fn set_plane_refs(&mut self, refs: Vec<ElementRef>, known: Vec<(ElementRef, PlaneRef)>) {
        if self.kind != ToolKind::Plane {
            return;
        }
        self.plane_known.extend(known);
        if matches!(&self.target, Target::Plane(now) if *now == refs) {
            return;
        }
        let opening = self.editing.is_some() && self.target == Target::Pending;
        let kinds = plane_kinds(&refs, &self.plane_known);
        if !(opening && self.plane_chosen)
            && (!self.plane_chosen || !plane_could_fit(self.plane_method, &kinds))
        {
            self.plane_chosen = false;
            if let Some(m) = infer_plane_of(&refs, &self.plane_known) {
                self.switch_plane_method(m);
            }
        }
        self.target = Target::Plane(refs);
        self.error = None;
    }

    /// Plane: the user picks how it is placed.
    pub fn set_plane_method(&mut self, method: PlaneMethod) {
        if self.kind != ToolKind::Plane {
            return;
        }
        self.plane_chosen = true;
        self.switch_plane_method(method);
        self.error = None;
        self.send();
    }

    fn switch_plane_method(&mut self, method: PlaneMethod) {
        if method != self.plane_method {
            // each method's own first value: an angle is no distance
            self.value = match method {
                PlaneMethod::Offset => 20.0,
                PlaneMethod::Angle => 30.0,
                _ => 0.0,
            };
            self.entry = None;
        }
        self.plane_method = method;
    }

    /// Plane: its references so far.
    pub fn plane_refs(&self) -> &[ElementRef] {
        match &self.target {
            Target::Plane(refs) => refs,
            _ => &[],
        }
    }

    /// Fillet: an edge of what it builds on, clicked: added, or taken out
    /// again.
    pub fn toggle_edge(&mut self, edge: ElementRef) {
        if let Target::Directions(d) = &mut self.target {
            // a boundary: a curve clicked goes into the direction being
            // picked, or comes out of whichever has it
            match d.find(&edge) {
                Some((dir, i)) => {
                    d.list_mut(dir).remove(i);
                }
                None => {
                    let active = d.active;
                    d.list_mut(active).push(BoundaryCurve {
                        curve: edge,
                        contact: Contact::Contact,
                        joined: None,
                        other_face: false,
                    });
                }
            }
            self.edges_changed();
            return;
        }
        let Target::Edges(edges) = &mut self.target else {
            return;
        };
        match edges.iter().position(|e| e == &edge) {
            Some(i) => {
                edges.remove(i);
                self.placed.retain(|p| p.element != edge);
                if i < self.edge_contacts.len() {
                    self.edge_contacts.remove(i);
                }
                if i < self.edge_joined.len() {
                    self.edge_joined.remove(i);
                }
                if i < self.edge_other.len() {
                    self.edge_other.remove(i);
                }
                self.settle_contacts();
            }
            None => edges.push(edge),
        }
        self.edges_changed();
    }

    /// Fillet: the × on an edge in the panel.
    pub fn remove_edge(&mut self, index: usize) {
        let Target::Edges(edges) = &mut self.target else {
            return;
        };
        if index < edges.len() {
            let edge = edges.remove(index);
            self.placed.retain(|p| p.element != edge);
            if index < self.edge_contacts.len() {
                self.edge_contacts.remove(index);
            }
            self.settle_contacts();
            self.edges_changed();
        }
    }

    /// Why `r`, as it was given, is not there before the feature
    /// (`gone`), in a word for its row: "missing", or "deleted" (a
    /// Delete Body before it removes it).
    pub fn gone(&self, r: &ElementRef) -> Option<String> {
        self.gone.iter().find(|g| &g.element == r).map(|g| {
            g.problem
                .as_ref()
                .map_or_else(|| "missing".to_owned(), |p| p.english())
        })
    }

    /// `gone` of a body, a sketch or a feature: its object, no element.
    pub fn gone_object(&self, name: &ObjectName) -> Option<String> {
        self.gone(&ElementRef {
            object: name.clone(),
            element: ElementName(String::new()),
        })
    }

    /// What the kernel called a body, a sketch or a feature that is gone,
    /// where the app may not have it to look up.
    pub fn gone_label(&self, name: &ObjectName) -> Option<String> {
        self.gone
            .iter()
            .find(|g| &g.element.object == name && g.element.element.as_str().is_empty())
            .and_then(|g| g.label.clone())
    }

    /// What an element that is gone was (`Edge`, `Curve`), for its row.
    pub fn gone_word(&self, r: &ElementRef) -> Option<&str> {
        self.gone
            .iter()
            .find(|g| &g.element == r && !r.element.as_str().is_empty())
            .and_then(|g| g.label.as_deref())
    }

    /// Each input's state for its row in a pick box, looked up once per
    /// panel drawn rather than a search of every placed reference per row
    /// (quadratic in the picks: 26 ms a frame at 3,000 edges).
    pub fn input_states(&self) -> InputStates<'_> {
        let mut verdicts = HashMap::with_capacity(self.verdicts.len());
        // (picks of one name, two regions their sketch lost: what is wrong
        // with either)
        for (at, v) in self.verdicts.iter().filter(|(_, v)| !v.is_ok()) {
            verdicts.entry(at).or_insert(v);
        }
        let mut placed = HashMap::with_capacity(self.placed.len());
        for p in &self.placed {
            // the first, as a search would find it; one with no problem
            // hides a later one's
            placed.entry(&p.element).or_insert(p.problem.as_ref());
        }
        let mut gone = HashMap::with_capacity(self.gone.len());
        for g in &self.gone {
            // the protocol's word, never shown as it is
            gone.entry(&g.element).or_insert(
                g.problem
                    .as_ref()
                    .map_or_else(|| "missing".to_owned(), |p| p.english()),
            );
        }
        InputStates {
            verdicts,
            placed,
            gone,
        }
    }

    /// The engine's verdicts on `call`'s picks, by the pick as it named it.
    pub fn take_verdicts(&mut self, call: Option<&ToolCall>, verdicts: &Verdicts) {
        self.verdicts = verdicts_by_pick(call, verdicts);
    }

    /// Takes `r` out of what it was given, wherever it is:
    /// a lost reference (`gone`), which cannot be sent. A body, a sketch
    /// or a feature is named by its object with no element.
    pub fn forget(&mut self, r: &ElementRef) {
        let whole = r.element.as_str().is_empty();
        let named = |o: &ObjectName| whole && o == &r.object;
        let profile_is = |p: &Profile| match p {
            Profile::Sketch { sketch, .. } => named(sketch),
            Profile::Face(face) => face == r,
            Profile::Curve(c) => &c.curve == r,
        };
        let pending = match &mut self.target {
            Target::Sketch(sketch, _) => named(sketch),
            Target::Face(face) => face == r,
            Target::Edges(edges) => {
                edges.retain(|e| e != r);
                false
            }
            Target::Profiles(profiles) => {
                profiles.retain(|p| !profile_is(p));
                false
            }
            Target::Bodies(bodies) => {
                bodies.retain(|b| !named(b));
                false
            }
            Target::Plane(refs) => {
                refs.retain(|x| x != r);
                false
            }
            Target::Directions(d) => {
                d.first.retain(|c| &c.curve != r);
                d.second.retain(|c| &c.curve != r);
                false
            }
            Target::Pending | Target::Op => false,
        };
        if pending {
            // its profile: it waits for another
            self.target = Target::Pending;
        }
        // a fill's guide
        self.guides.retain(|g| g != r);
        // on its contract: out of its inputs
        if let Some(on) = self.contract.as_mut() {
            on.forget(&crate::tool_bind::core(r));
        }
        // what an extrude's end stopped at
        crate::feature_extrude::forget(self, r);
        self.placed.retain(|p| &p.element != r);
        if let Some(op) = self.op.as_mut() {
            crate::feature_ops::forget(op, r);
        }
    }

    /// Every lost reference out of what it was given, before a build
    /// (`gone`), but two kinds: a body it is limited to, which stays until its
    /// ×, for without the last of them it would reach every body, and one its
    /// box holds as lost, a loft's profile, which it waits for
    /// (`tool_bind::faces_gone`).
    fn drop_gone(&mut self) {
        let on = self.contract.as_ref();
        let stays = |g: &PlacedRef| {
            let at = crate::tool_bind::core(&g.element);
            on.is_some_and(|on| {
                on.lost_of(&at).is_some() || on.inputs.of("only").iter().any(|p| p.at == at)
            })
        };
        let (kept, gone): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.gone).into_iter().partition(stays);
        self.gone = kept;
        for g in &gone {
            self.forget(&g.element);
        }
        if !gone.is_empty() {
            crate::tool_bind::main_gone(self);
        }
    }

    /// Fillet: the × on a missing edge. All of them go (the kernel drops
    /// every edge that is gone on the next build). Extrude: the lost
    /// regions go.
    pub fn drop_missing(&mut self) {
        self.missing.clear();
        self.lost.clear();
        match self.kind {
            ToolKind::Extrude => self.regions_changed(),
            _ => self.edges_changed(),
        }
    }

    /// Extrude from a sketch: the sketch.
    pub fn sketch(&self) -> Option<&ObjectName> {
        match &self.target {
            Target::Sketch(sketch, _) => Some(sketch),
            _ => None,
        }
    }

    /// Extrude from a sketch: a region clicked in the view, by a point
    /// inside it, added; none picked was the whole sketch, so now it is
    /// that region alone.
    pub fn add_region(&mut self, inside: [f64; 2]) {
        if let Target::Sketch(_, regions) = &mut self.target {
            regions.push(inside);
            self.regions_changed();
        }
    }

    /// Extrude from a sketch: a picked region clicked again, or its × in
    /// the panel. The last one out leaves the whole sketch.
    pub fn remove_region(&mut self, index: usize) {
        if let Target::Sketch(_, regions) = &mut self.target
            && index < regions.len()
        {
            regions.remove(index);
            self.regions_changed();
        }
    }

    /// The × on the profile (a flat face, or the sketch of a surface): out
    /// again, the tool waiting for another to be clicked.
    pub fn clear_profile(&mut self) {
        if matches!(self.target, Target::Sketch(..) | Target::Face(_)) {
            self.target = Target::Pending;
            self.needs_regions = false;
            self.lost.clear();
            self.error = None;
            self.send();
        }
    }

    fn regions_changed(&mut self) {
        self.error = None;
        self.send();
    }

    /// Builds again as it stands: an edit opened on a feature that broke,
    /// whose regions are still there, mends it at once.
    pub fn rebuild(&mut self) {
        self.send();
    }

    fn edges_changed(&mut self) {
        self.error = None;
        self.send();
    }

    /// Waiting for its input, picked once it runs: a fillet
    /// with no edges, an extrude with nothing to extrude yet, or one of a
    /// busy sketch with no region picked. Nothing builds, it has no handle
    /// and it does not finish until then.
    pub fn waiting(&self) -> bool {
        if let Some(on) = &self.contract {
            // an input wanting picks; what its fields still want; fields
            // with too little to build from however full its boxes are
            return on.waiting(&crate::tool_bind::options_of(self))
                || crate::tool_bind::waits(self).is_some()
                || self.lacks_fields();
        }
        if self.op.is_some() {
            return crate::feature_ops::waiting(self);
        }
        match &self.target {
            Target::Pending => true,
            Target::Directions(d) => !d.ready(),
            Target::Edges(e) => e.is_empty(),
            Target::Profiles(p) => p.len() < 2,
            Target::Bodies(b) => b.is_empty(),
            Target::Plane(refs) => {
                !plane_fits(self.plane_method, &plane_kinds(refs, &self.plane_known))
            }
            // what an end stops at, not yet picked
            _ if self.kind == ToolKind::Extrude => {
                self.waiting_for_regions() || crate::feature_extrude::waiting_for(self).is_some()
            }
            _ => self.waiting_for_regions(),
        }
    }

    /// Its fields hold too little for `spec`, whatever its boxes hold: a
    /// target not read from its picks yet (`tool_bind::sync`), or what a
    /// modelling tool's own fields still lack.
    fn lacks_fields(&self) -> bool {
        match self.op {
            Some(_) => crate::feature_ops::waiting(self),
            None => matches!(self.target, Target::Pending | Target::Op),
        }
    }

    /// What its boxes or its fields still want, on its contract: a profile
    /// that is gone before how many more a box takes.
    fn wanted(&self, on: &crate::tool_model::OnContract) -> Option<cad_words::Msg> {
        crate::tool_bind::profile_gone(self)
            .or_else(|| crate::tool_bind::prompt_of(self, on.active?))
            .or_else(|| on.prompt(&crate::tool_bind::options_of(self)))
            .or_else(|| crate::tool_bind::waits(self))
            .or_else(|| self.wants_value())
    }

    /// A value it cannot do without, though what it makes shows already: a Base
    /// Flange's K, typed and never assumed. OK keeps nothing
    /// until it is typed.
    pub fn wants_value(&self) -> Option<cad_words::Msg> {
        match &self.op {
            Some(crate::feature_ops::Op::BaseFlange(b)) if crate::feature_sheet::wants_k(b) => {
                Some(crate::feature_sheet::WANTS_K)
            }
            _ => None,
        }
    }

    /// What to click while `waiting`, or type (`wants_value`), before OK keeps it.
    pub fn waiting_for(&self) -> Option<cad_words::Msg> {
        if !self.waiting() {
            return self.wants_value();
        }
        if let Some(on) = &self.contract {
            return self.wanted(on);
        }
        if self.op.is_some() {
            return crate::feature_ops::waiting_for(self);
        }
        // the regions first, then what an end stops at
        if self.kind == ToolKind::Extrude
            && !matches!(self.target, Target::Pending)
            && !self.waiting_for_regions()
            && let Some(what) = crate::feature_extrude::waiting_for(self)
        {
            return Some(what);
        }
        Some(match (&self.target, self.kind) {
            (Target::Pending, ToolKind::Plane) => words::CLICK_PLANES_FACES_EDGES_OR_VERTICES,
            (Target::Plane(refs), _) if refs.is_empty() && !self.plane_chosen => {
                words::CLICK_PLANES_FACES_EDGES_OR_VERTICES
            }
            (Target::Plane(_), _) => plane_needs(self.plane_method),
            (Target::Pending, _) => words::CLICK_A_SKETCH_A_REGION_OF,
            (Target::Directions(d), _) => match (d.active, d.list(d.active).len()) {
                (Direction::First, 0) => words::CLICK_CURVES_FOR_DIRECTION_1_THE,
                (Direction::Second, 0) => words::CLICK_CURVES_FOR_DIRECTION_2_ACROSS,
                _ => words::CLICK_ANOTHER_CURVE_OR_TAB_FOR,
            },
            // Velarium fills between edges that do not meet
            (Target::Edges(_), ToolKind::Velar) => words::CLICK_THE_EDGES_TO_FILL_BETWEEN,
            (Target::Edges(_), kind) if kind.fills() => words::CLICK_THE_EDGES_ALL_THE_WAY,
            (Target::Profiles(p), _) if p.is_empty() => words::CLICK_TWO_OR_MORE_SKETCHES_REGIONS,
            (Target::Profiles(_), _) => words::CLICK_ANOTHER_SKETCH_REGION_FACE_OR,
            (Target::Bodies(_), _) => words::CLICK_THE_SURFACES_TO_KNIT,
            _ => words::CLICK_THE_REGIONS_TO_EXTRUDE,
        })
    }

    /// Whether clicks go into its guides' box (a fill's, a loft's): the
    /// view then crosses the vertex under the pointer, to be picked.
    pub fn picking_guides(&self) -> bool {
        match &self.contract {
            Some(on) => on.active == Some("guides"),
            None => false,
        }
    }

    /// Fill, Velar: the status bar's line, by the box clicks go into: what to click there, and Tab to the other; OK's
    /// and Cancel's keys the keymap's. None for another
    /// tool.
    pub fn fill_hint(&self, key: KeyOf) -> Option<String> {
        let name = self.result_name();
        // an Import's: how far its file's read is, what it leaves out and
        // that a click in the view keeps or leaves out a body, as its panel
        // says
        if let Some(i) = self.op.as_ref().and_then(crate::feature_ops::Op::import) {
            return Some(i.hint(self.editing.as_deref(), i.downstream, key));
        }
        // on its contract: what the box clicks go into wants, else
        // what a click does (the box and the status bar say the same)
        if let Some(on) = &self.contract {
            let o = crate::tool_bind::options_of(self);
            let line = match self.wanted(on) {
                Some(p) => words::name_wanted(&name, p).to_string(),
                // a main value: dragged by its gizmo where it shows one, or
                // typed
                None if self.has_main() && on.tool.params_now(&o).any(|p| p.main) => {
                    let main = on.tool.params_now(&o).find(|p| p.main);
                    let what = main
                        .map(|p| crate::tool_bind::typed_words(self, p))
                        .unwrap_or_default();
                    let dot = crate::gizmos::of(self).iter().any(|g| g.main);
                    match (dot, self.dimensions) {
                        (true, true) => {
                            words::name_drag_the_dot_type_what(DIMENSION, &name, &what).to_string()
                        }
                        (true, false) => words::name_drag_the_dot_or_type(&name, &what).to_string(),
                        (false, true) => {
                            words::name_type_what_or_dimension(DIMENSION, &name, &what).to_string()
                        }
                        (false, false) => words::name_type_what(&name, &what).to_string(),
                    }
                }
                None => {
                    let line = match self.dimensions {
                        true => words::name_click_to_add_or_remove(DIMENSION, &name).to_string(),
                        false => words::name_click_to_add_or_remove_2(&name).to_string(),
                    };
                    match crate::tool_bind::note(self) {
                        Some((_, note)) => words::line_note(&line, &note).to_string(),
                        None => line,
                    }
                }
            };
            return Some(if self.waiting() {
                and_cancels(line, key)
            } else {
                and_keeps(line, key)
            });
        }
        None
    }

    /// Fill, Velar: what its guide `r` is to the fill, in a word, as its
    /// last build found (`PlacedRef::problem`: out of reach, missed), or
    /// gone from the part before it (`gone`).
    pub fn guide_problem(&self, r: &ElementRef) -> Option<String> {
        self.placed
            .iter()
            .find(|p| &p.element == r)
            .and_then(|p| p.problem.as_ref().map(ToString::to_string))
            .or_else(|| self.gone(r))
    }

    /// What the view looks for while it runs: what the box clicks go into
    /// takes, with the boxes it takes clicks together with (the active input's
    /// set, never a tool's own choice); while the first pick
    /// chooses how it is placed, whatever it could be.
    pub fn view_takes(&self) -> crate::picks::Picks {
        self.view_takes_in(cad_tools::Filter::ALL)
    }

    /// [`Self::view_takes`] under the selection filter in effect: each box's set narrowed by it, never widened
    /// (`Tool::view_takes_in`), as a click is routed (`Tool::route_in`).
    pub fn view_takes_in(&self, filter: cad_tools::Filter) -> crate::picks::Picks {
        use crate::picks::Picks;
        let Some(on) = &self.contract else {
            return Picks::NONE;
        };
        let o = crate::tool_bind::options_of(self);
        if crate::tool_bind::inferring(self) {
            return on.tool.infer_takes_in(filter);
        }
        match on.active_now(&o) {
            Some(i) => on.tool.view_takes_in(&o, i.id, filter),
            None => Picks::NONE,
        }
    }

    /// What the box clicks go into takes alone, under the selection filter
    /// in effect, without the boxes taking clicks with it: `None` while the
    /// first pick chooses how it is placed, which has no such box yet.
    pub fn active_takes_in(&self, filter: cad_tools::Filter) -> Option<crate::picks::Picks> {
        let on = self.contract.as_ref()?;
        let o = crate::tool_bind::options_of(self);
        if crate::tool_bind::inferring(self) {
            return None;
        }
        on.active_now(&o).map(|i| i.set.narrowed(filter))
    }

    /// The selection filter's kinds its boxes taking clicks now take
    /// anything of: the place the filter is narrowed to while it runs
    /// (`OpenDocument::filter_place`).
    pub fn kinds(&self) -> cad_tools::Filter {
        self.view_takes().kinds()
    }

    /// What its next build rebuilds: the final part, unless that is too
    /// slow to follow a drag in progress.
    pub fn scope(&self) -> Scope {
        if self.final_result && (self.slow.is_none() || self.drag.is_none()) {
            Scope::All
        } else {
            Scope::Feature
        }
    }

    /// An edit whose preview shows the part as built through its feature,
    /// the later ones waiting. Not one only looked at, nor one still as an
    /// older engine built it, which a build would change.
    pub fn rolled_back(&self) -> bool {
        self.begun
            && self.editing.is_some()
            && !self.viewing
            && self.as_built.is_none()
            && self.scope() == Scope::Feature
    }

    /// Show the final part while it runs, or roll back to it.
    pub fn set_final(&mut self, on: bool) {
        if self.final_result != on {
            self.final_result = on;
            if self.feature.is_some() {
                self.send();
            }
        }
    }

    /// A build of `scope` took `ms`.
    pub fn timed(&mut self, scope: Scope, ms: u32) {
        if scope == Scope::All && ms > SLOW_REBUILD_MS {
            self.slow = Some(ms);
        }
    }

    /// Whether the handle shows: a fillet with no edges has nowhere to put
    /// it, and a tool with no value has none.
    pub fn has_handle(&self) -> bool {
        if self.viewing {
            return false;
        }
        // on its contract: while its main value has a gizmo (`gizmos`)
        if self.contract.is_some() {
            return crate::gizmos::of(self).iter().any(|g| g.main);
        }
        if self.op.is_some() {
            return crate::feature_ops::has_handle(self);
        }
        self.kind.has_value() && !self.waiting()
    }

    /// Where an edge is, as last built.
    pub fn points_of(&self, edge: &ElementRef) -> Option<&[[f64; 3]]> {
        self.placed
            .iter()
            .find(|p| &p.element == edge)
            .map(|p| p.points.as_slice())
    }

    /// Builds the current value: an update once the feature exists, a
    /// create before; one request in flight, the latest value waits.
    fn send(&mut self) {
        // only looked at: nothing of it is built
        if self.viewing {
            log::error!(
                "{}: a build asked of a feature only looked at, not made",
                self.result_name()
            );
            return;
        }
        // whatever comes of it, the last build's failure is past
        self.failed = None;
        // something changed: an old fill or boundary is Velarium's from here
        self.as_built = None;
        // what is gone cannot be sent: a build drops it
        self.drop_gone();
        crate::feature_ops::settle_values(self);
        crate::feature_ops::ask_places(self);
        // (a target still pending has no spec and counts as waiting: a tool on
        // its contract holds its picks before the app has made them its target)
        if self.waiting() || self.held() {
            self.uses.clear();
            return;
        }
        // a tool is built from its contract's call: started, it builds once
        // the app has put it on its contract (`tool_bind::put_on`, then
        // `contract_edited`), not before (an Import's call is its own)
        if self.contract.is_none()
            && !matches!(self.op, Some(crate::feature_ops::Op::Import(_)))
            && crate::tool_bind::contract_of(self.kind).is_some()
        {
            self.uses.clear();
            return;
        }
        let Some(call) = self.build() else {
            // it said it could build and cannot: a fault of ours, said in
            // the log, the tool still open and nothing lost
            log::error!("{}: nothing to build from", self.result_name());
            self.uses.clear();
            return;
        };
        self.uses = names_of_call(&call);
        if self.zero() {
            // Move/Copy started with nothing typed yet: its panel says
            // what to type, no error until something was built
            let quiet = (self.feature.is_none()
                && crate::feature_ops::builds_nothing(self).is_some())
                // still typing ("0" on the way to "0.5")
                || self.entry.is_some();
            if !quiet {
                // no words where the value means nothing (Mirror, Sweep)
                self.error = Some(
                    self.zero_message()
                        .map_or_else(|| cad_words::Text::verbatim(""), Into::into),
                );
            }
            return;
        }
        // Move/Copy draws its own preview from the meshes the app has: the kernel builds once, on OK
        if crate::feature_ops::previews_itself(self) && !self.accept_after_build {
            self.error = None;
            self.touched = true;
            return;
        }
        if self.in_flight || self.places_out {
            self.pending = true;
            self.pending_typed = self.typed_change;
            return;
        }
        self.missing.clear();
        self.begin();
        let expressions = self.live_expressions();
        self.sent = self.value;
        self.sent_call = Some(call.clone());
        self.outbox.push(Request::Call {
            feature: self.feature.clone(),
            expressions: crate::tool_bind::call_expressions(&call, expressions),
            call,
            scope: self.scope(),
        });
        self.in_flight = true;
        self.stopping = None;
        self.sent_at = Some(crate::clock::now());
        self.pending = false;
        self.pending_typed = false;
    }

    /// Its values build nothing: a zero main value, or (Move/Copy) the
    /// op's own say.
    fn zero(&self) -> bool {
        crate::feature_ops::builds_nothing(self).unwrap_or_else(|| {
            (self.kind.has_value() || self.thin_is_value())
                && self.kind != ToolKind::Plane
                && self.value.abs() < MIN_VALUE
        })
    }

    fn zero_message(&self) -> Option<cad_words::Msg> {
        if self.thin_is_value() {
            return Some(words::TYPE_HOW_THICK_THE_WALL_IS);
        }
        match self.kind {
            ToolKind::Extrude => Some(words::DRAG_THE_ARROW_OR_TYPE_A),
            ToolKind::Op(_) => crate::feature_ops::zero_message(self),
            _ => Some(words::DRAG_THE_ARROW_OR_TYPE_A_2),
        }
    }

    /// Whether it has a main value to type now (Move/Copy's Point to
    /// point has none).
    pub fn has_main(&self) -> bool {
        (self.kind.has_value() || self.thin_is_value() || self.relaxes())
            && crate::feature_ops::has_main(self)
    }

    /// Velar with Relax on: its value is how near it keeps
    /// to its guides, in mm.
    pub fn relaxes(&self) -> bool {
        self.kind == ToolKind::Velar && self.relax
    }

    /// Whether it may be a thin feature (Result: Solid | Thin | Surface):
    /// Extrude, Revolve, Sweep and Loft.
    pub fn takes_thin(&self) -> bool {
        matches!(
            self.kind,
            ToolKind::Extrude
                | ToolKind::Loft
                | ToolKind::Op(crate::feature_ops::OpKind::Revolve)
                | ToolKind::Op(crate::feature_ops::OpKind::Sweep)
        )
    }

    /// Whether a wall's thickness is its value: Sweep's and Loft's, which
    /// have none of their own.
    pub fn value_is_thickness(&self) -> bool {
        matches!(
            self.kind,
            ToolKind::Loft | ToolKind::Op(crate::feature_ops::OpKind::Sweep)
        )
    }

    /// Whether the value is the wall's thickness now: a thin sweep or
    /// loft, typed as a shell's thickness is.
    pub fn thin_is_value(&self) -> bool {
        self.value_is_thickness() && self.thin.is_some() && !self.surface
    }

    /// The wall the spec asks for: none for a solid or a surface; Sweep's
    /// and Loft's thickness their value.
    pub fn thin_wall(&self) -> Option<crate::tool_words::ThinWall> {
        let (thickness, side) = self.thin.filter(|_| self.takes_thin() && !self.surface)?;
        let thickness = if self.value_is_thickness() {
            self.value.abs()
        } else {
            thickness
        };
        Some(crate::tool_words::ThinWall {
            thickness: Length(thickness),
            side,
        })
    }

    pub fn set_value(&mut self, value: f64) {
        if (value - self.value).abs() < 1e-9 && self.feature.is_some() {
            return;
        }
        self.value = value;
        self.send();
    }

    /// Add or Cut as the panel shows it: what the build did, else what was
    /// asked for (a Cut tool that has built nothing yet still says Cut).
    pub fn shown_operation(&self) -> Operation {
        match self.effective_operation() {
            Operation::Cut => Operation::Cut,
            _ => Operation::Add,
        }
    }

    /// Whether it takes material away (a cut, a hole): what it takes and
    /// the faces it leaves show in the cut's colour.
    pub fn takes_away(&self) -> bool {
        let hole = self
            .op
            .as_ref()
            .is_some_and(|o| o.kind() == crate::feature_ops::OpKind::Hole);
        hole || (!self.surface && self.effective_operation() == Operation::Cut)
    }

    /// Whether a knit's surfaces close a volume, as its last build found: it then can be a solid. `None` before one.
    pub fn knit_closed(&self) -> Option<bool> {
        (self.kind == ToolKind::Knit && self.feature.is_some() && !self.in_flight)
            .then_some(self.placed.is_empty() && self.error.is_none())
    }

    /// What the build did, else what was asked for: a tool starts with
    /// `applied` Auto, which says nothing yet.
    pub fn effective_operation(&self) -> Operation {
        match self.applied {
            Some(op) if op != Operation::Auto => op,
            _ => self.operation,
        }
    }

    /// Q / W: force adding or cutting; pressing it again goes back to
    /// letting the direction decide.
    pub fn force(&mut self, operation: Operation) {
        if !self.kind.adds_or_cuts() {
            return;
        }
        self.start_as(if self.operation == operation {
            Operation::Auto
        } else {
            operation
        });
        // the way it goes with it, as Extrude and Extruded Cut start: out
        // to add, into the material to cut
        if self.way != Way::Said {
            self.way = Way::Open;
            if (self.operation == Operation::Cut) != (self.value < 0.0) {
                self.turn();
            }
        }
        self.send();
    }

    /// Turned the other way by the app: what is being typed goes that way
    /// too. Not one that follows a variable, whose sign is the variable's.
    fn turn(&mut self) -> bool {
        if self.bound().is_some() || self.value == 0.0 {
            return false;
        }
        self.value = -self.value;
        if let Some((0, was, _)) = &mut self.typed_from {
            *was = -*was;
        }
        true
    }

    /// A cut that met nothing the way the app started it goes the other way,
    /// once: its sketch is on a plane the part stands on the other side of.
    fn turn_to_the_model(&mut self, failed: &cad_words::Text) -> bool {
        use cad_words::features::bodies as said;
        let missed = failed.is(said::THE_CUT_DOES_NOT_TOUCH_THE)
            || failed.is(said::THE_CUT_DOES_NOT_TOUCH_THE_2);
        if !missed
            || self.pending
            || self.way != Way::Open
            || self.operation != Operation::Cut
            || self.end == End::MidPlane
            || self.extrude.second.is_some()
        {
            return false;
        }
        self.way = Way::Turned;
        self.turn()
    }

    /// Add or Cut as the tool starts, and no build: its first is the
    /// app's, once its target has followed its picks (`contract_edited`).
    pub fn start_as(&mut self, operation: Operation) {
        self.operation = operation;
        // said at once: a reply to a build made before this one (a tool
        // started as Cut first built as Auto) must not say Add
        if operation != Operation::Auto {
            self.applied = Some(operation);
        }
    }

    /// Turns the arrow round.
    pub fn flip(&mut self) {
        // what has no way to turn (a hole's depth, a mid-plane thicken)
        // keeps its value: R made a hole's depth negative
        if matches!(
            crate::feature_ops::minus(self),
            crate::feature_ops::Minus::Refused(_)
        ) {
            return;
        }
        self.way = Way::Said;
        self.set_value(-self.value);
    }

    /// An option's key or command, as every tool takes it; a modelling tool's own come first
    /// (`feature_ops::option`). `false` where it means nothing here.
    pub fn option(&mut self, option: ToolOption) -> bool {
        match option {
            ToolOption::Add | ToolOption::Cut if self.kind.adds_or_cuts() => {
                self.force(if option == ToolOption::Add {
                    Operation::Add
                } else {
                    Operation::Cut
                });
                true
            }
            ToolOption::Reverse => {
                self.flip();
                true
            }
            // a loft through curves makes a surface only: refused as the
            // Solid button refuses it, nothing sent (U sent a
            // Solid, and the panel said to set the Surface it showed)
            ToolOption::Surface if self.surface_only() => {
                self.thin = None;
                self.surface = true;
                self.error = Some(crate::feature_extrude::SURFACE_ONLY.into());
                true
            }
            ToolOption::Surface if self.kind.has_surface() => {
                let on = !self.surface;
                self.set_surface(on);
                true
            }
            // Knit: Solid or Surface, as every tool's Result
            ToolOption::Surface if self.kind == ToolKind::Knit => {
                let on = !self.solid;
                self.set_solid(on);
                true
            }
            ToolOption::MidPlane if self.kind == ToolKind::Extrude => {
                self.set_end(End::MidPlane);
                true
            }
            ToolOption::ThroughAll if self.kind == ToolKind::Extrude => {
                self.set_end(End::ThroughAll);
                true
            }
            ToolOption::UpToNext if self.kind == ToolKind::Extrude => {
                self.set_end(End::UpToNext);
                true
            }
            // Direction 2, on or off
            ToolOption::TwoDirections if self.kind == ToolKind::Extrude => {
                let on = self.extrude.second.is_none();
                crate::feature_extrude::set_second(self, on);
                true
            }
            _ => false,
        }
    }

    // ------------------------------------------------------------ dragging

    /// Starts dragging the handle with the cursor at distance `t` along
    /// the axis.
    pub fn drag_begin(&mut self, t: f64) {
        // a value that follows a variable is not dragged off it
        if self.bound().is_some() {
            self.refused = Some(0);
            self.drag = None;
            return;
        }
        self.refused = None;
        self.way = Way::Said;
        // the side its dot starts on, for a drag through zero
        self.drag_side = if self.value == 0.0 {
            0.0
        } else {
            self.value.signum()
        };
        self.drag = Some(t - self.reach());
        self.entry = None;
        self.typed_from = None;
    }

    /// The cursor is at distance `t` along the axis; `step` rounds the
    /// value (0 for none).
    pub fn drag_to(&mut self, t: f64, step: f64) {
        let Some(grab) = self.drag else { return };
        // The dot is at `reach`: half the distance for a mid-plane.
        let scale = if self.end == End::MidPlane { 2.0 } else { 1.0 };
        let mut v = (t - grab) * scale;
        if step > 0.0 {
            v = (v / step).round() * step;
        }
        self.dragged_through(v);
        if self.kind == ToolKind::Extrude {
            // an end at something becomes Blind where the dot goes; an
            // offset follows it
            let was = self.end;
            v = crate::feature_extrude::dragged(self, v);
            if self.end != was {
                self.value = v;
                self.send();
                return;
            }
        }
        self.set_value(v);
    }

    /// Add or Cut chosen gives way once the drag takes the dot through the
    /// profile (an extrude) or the turn through nothing (a revolve): the
    /// build decides again, as before either was chosen, so into a body is a
    /// cut and out of it a boss. The side is the
    /// one it was last on, as a drag passes through zero; what goes both
    /// ways (Mid Plane) or makes a surface has no side to change.
    fn dragged_through(&mut self, v: f64) {
        if v == 0.0 {
            return;
        }
        let both_ways = self.end == End::MidPlane
            || self
                .op
                .as_ref()
                .and_then(crate::feature_ops::Op::revolve)
                .is_some_and(|r| r.end == crate::feature_ops::TurnEnd::MidPlane);
        let was = std::mem::replace(&mut self.drag_side, v.signum());
        if self.operation != Operation::Auto
            && self.kind.adds_or_cuts()
            && !self.surface
            && !both_ways
            && was != 0.0
            && v.signum() != was
        {
            // what it shows stays until the build answers with what it did
            self.operation = Operation::Auto;
        }
    }

    pub fn drag_end(&mut self) {
        self.drag = None;
        // Dragged rolled back because the final part is slow: it follows
        // now.
        if self.final_result && self.slow.is_some() && self.feature.is_some() {
            self.send();
        }
    }

    // -------------------------------------------------------------- typing

    /// The sketch an extrude makes a solid of whole (no regions picked,
    /// none to pick, not a surface): what `caution` is about.
    pub fn whole_sketch(&self) -> Option<&ObjectName> {
        match &self.target {
            Target::Sketch(sketch, regions)
                if self.kind == ToolKind::Extrude
                    && regions.is_empty()
                    && !self.needs_regions
                    && !self.surface
                    && self.thin.is_none() =>
            {
                Some(sketch)
            }
            _ => None,
        }
    }

    /// What it will make of its input, when there is something to say
    /// of it now (`caution`, for the sketch it extrudes).
    pub fn caution_now(&self) -> Option<&cad_sketch::check::Caution> {
        let sketch = self.whole_sketch()?;
        self.caution
            .as_ref()
            .filter(|_| self.caution_for.as_ref().map(|(s, _)| s) == Some(sketch))
    }

    /// What its whole sketch makes, worked out `of` it; held back before
    /// and building now (the sketch closed since), it builds.
    pub fn set_caution(
        &mut self,
        of: Option<(ObjectName, u64)>,
        caution: Option<cad_sketch::check::Caution>,
    ) {
        let was = self.held();
        self.caution_for = of;
        self.caution = caution;
        if was && !self.held() {
            self.send();
        }
    }

    /// Its input makes nothing (an open sketch as a solid): no build is
    /// asked of the engine, and it does not finish.
    pub fn held(&self) -> bool {
        self.caution_now().is_some_and(|c| !c.builds)
    }

    /// Drops the build queued before it was known to make nothing (the
    /// first, sent as it started). One queued is the one in flight (`send`
    /// queues only when none is), not yet gone; one that has gone stays
    /// in flight until it comes back, its result not shown (`held`).
    pub fn hold_back(&mut self) {
        if !self.held() {
            return;
        }
        let queued = self.outbox.len();
        self.outbox.retain(|r| !matches!(r, Request::Call { .. }));
        if self.outbox.len() < queued {
            self.in_flight = false;
            self.pending = false;
        }
        // The transaction asked for with the build dropped, nothing left
        // to send it with (`flush_feature` sends a begin with the request
        // after it): not asked for, the next build asks again. Kept, it
        // was lost on the way while the tool thought it open, its builds
        // went outside it and Enter committed a transaction never opened,
        // which app's engine refuses (a
        // Surface-Extrude, held as a solid of an open sketch the moment
        // it started).
        if let Some(i) = self
            .outbox
            .iter()
            .position(|r| matches!(r, Request::Begin { .. }))
            && !self.outbox[i..].iter().any(|r| {
                matches!(
                    r,
                    Request::Commit | Request::Abort | Request::Sketch { .. } | Request::BringIn(_)
                )
            })
        {
            self.outbox.remove(i);
            self.begun = false;
        }
        self.uses.clear();
    }

    /// Where the tool's value goes in its spec (`Expressions`' keys); an
    /// op's, its first field's.
    pub fn value_path(&self) -> Option<&'static str> {
        match self.kind {
            ToolKind::Extrude => Some(crate::feature_extrude::main_path(self)),
            ToolKind::Fillet if self.value < 0.0 => Some("size"),
            ToolKind::Fillet => Some("radius"),
            // its call's offset or angle
            ToolKind::Plane if self.plane_method == PlaneMethod::Angle => Some("angle"),
            ToolKind::Plane => Some("offset"),
            ToolKind::Op(_) => crate::feature_ops::fields(self)
                .first()
                .and_then(|f| f.path),
            // a thin loft's value is its wall's thickness
            ToolKind::Loft if self.thin_is_value() => Some("thickness"),
            // Relax's distance
            ToolKind::Velar if self.relax => Some("relax_within"),
            _ => None,
        }
    }

    /// Where field `index` goes in the spec: the main value's path, else
    /// an op's other field's (`feature_ops::fields`).
    pub fn field_path(&self, index: usize) -> Option<&'static str> {
        if index == 0 {
            return self.value_path();
        }
        crate::feature_ops::fields(self).get(index)?.path
    }

    /// The index of the field at `path`: 0 the main value's, more an op's.
    pub fn field_of(&self, path: &str) -> Option<usize> {
        if self.value_path() == Some(path) {
            return Some(0);
        }
        crate::feature_ops::fields(self)
            .iter()
            .position(|f| f.path == Some(path))
    }

    /// The expression the value is bound to, if any.
    pub fn bound(&self) -> Option<&str> {
        self.bound_at(0)
    }

    /// The expression field `index` is bound to, if any.
    pub fn bound_at(&self, index: usize) -> Option<&str> {
        self.field_path(index)
            .and_then(|p| self.expressions.get(p))
            .map(String::as_str)
    }

    /// Binds the field at `path` to what was typed, or unbinds it for a
    /// plain value; `true` when that changed.
    fn bind(&mut self, path: Option<&'static str>, typed: &Typed) -> bool {
        let Some(path) = path else { return false };
        let was = self.expressions.get(path).cloned();
        match typed {
            Typed::Bound { expression, .. } => {
                self.expressions.insert(path.into(), expression.clone());
            }
            Typed::Value(_) => {
                self.expressions.remove(path);
            }
        }
        self.expressions.get(path) != was.as_ref()
    }

    /// The bindings that still have a field to go to: one of a revolve's
    /// second direction goes once it turns one way.
    fn live_expressions(&self) -> Expressions {
        let paths: Vec<&str> = match self.kind {
            ToolKind::Op(_) | ToolKind::Extrude => crate::feature_ops::fields(self)
                .iter()
                .filter_map(|f| f.path)
                .collect(),
            _ => self.value_path().into_iter().collect(),
        };
        self.expressions
            .iter()
            .filter(|(p, _)| paths.contains(&p.as_str()))
            .map(|(p, e)| (p.clone(), e.clone()))
            .collect()
    }

    pub(crate) fn value_kind(&self) -> Kind {
        // an op's main value is its own kind (a revolve's angle)
        if let Some(f) = crate::feature_ops::fields(self).first() {
            return op_kind(f);
        }
        if self.kind == ToolKind::Plane && self.plane_method == PlaneMethod::Angle {
            Kind::Angle
        } else {
            Kind::Length
        }
    }

    /// The value field or its label in the view was clicked: what it holds
    /// (its expression, else its value), selected, ready to be typed over.
    pub fn focus_entry(&mut self) {
        if !self.has_main() {
            return;
        }
        // typed in already: a click in it places the caret (field_mouse),
        // never starts it over
        if self.entry.is_some() && self.field == 0 {
            return;
        }
        if self.refuse_bound(0) {
            return;
        }
        self.typed_from = None;
        self.field = 0;
        let shown = if self.kind == ToolKind::Fillet {
            self.value.abs()
        } else {
            self.value
        };
        let kind = self.value_kind();
        self.entry = Some(ValueField::open(
            shown,
            self.bound(),
            kind,
            self.units,
            &Vars(&self.variables),
        ));
        self.error = None;
    }

    /// An op's field clicked (`feature_ops::fields`; 0 is the main
    /// value): its value, selected, ready to be typed over.
    pub fn focus_field(&mut self, index: usize) {
        if index == 0 {
            return self.focus_entry();
        }
        let Some(f) = crate::feature_ops::fields(self).into_iter().nth(index) else {
            return;
        };
        if self.entry.is_some() && self.field == index {
            return;
        }
        if self.refuse_bound(index) {
            return;
        }
        self.typed_from = None;
        self.field = index;
        let kind = op_kind(&f);
        // shown as the panel shows it: a length without its side (a
        // move's values with theirs)
        let shown = if kind == Kind::Length && !crate::feature_ops::signed(self) {
            f.value.abs()
        } else {
            f.value
        };
        self.entry = Some(ValueField::open(
            shown,
            self.bound_at(index),
            kind,
            self.units,
            &Vars(&self.variables),
        ));
        self.error = None;
    }

    /// Field `index` follows a variable that varies by configuration
    /// (`value_field::locked`): nothing opens to type in, and the panel
    /// says why (`refused`). Whether it was refused. One following other
    /// variables opens on its expression.
    fn refuse_bound(&mut self, index: usize) -> bool {
        self.refused = self
            .bound_at(index)
            .is_some_and(|e| crate::value_field::locked(e, &self.variables))
            .then_some(index);
        if self.refused.is_some() {
            self.entry = None;
        }
        self.refused.is_some()
    }

    /// Why the field refused says it will not be typed in, when one was,
    /// as it is drawn.
    pub fn refused_note(&self) -> Option<String> {
        let e = self.bound_at(self.refused?)?;
        Some(
            crate::value_field::refused_note(e, &self.variables)
                .render()
                .into_owned(),
        )
    }

    /// Whether the field refused follows a variable that varies by
    /// configuration, which the Configuration table alone changes.
    pub fn refused_varies(&self) -> bool {
        self.refused
            .and_then(|i| self.bound_at(i))
            .is_some_and(|e| crate::value_field::varying(e, &self.variables).is_some())
    }

    /// The variable the field refused follows, for Show Variable.
    pub fn refused_variable(&self) -> Option<String> {
        crate::value_field::follows(self.bound_at(self.refused?)?)
    }

    /// Field `index` as a variable would hold it: a name made from its
    /// label, and what it comes to as its panel shows it.
    /// What field `index` measures (0: the main value).
    pub fn kind_at(&self, index: usize) -> Kind {
        match crate::feature_ops::fields(self).get(index) {
            Some(f) if index > 0 => op_kind(f),
            _ => self.value_kind(),
        }
    }

    pub fn field_as_variable(&self, index: usize) -> Option<(String, f64)> {
        let fields = crate::feature_ops::fields(self);
        let (label, value) = match fields.get(index) {
            Some(f) if index > 0 => {
                let unsigned = op_kind(f) == Kind::Length && !crate::feature_ops::signed(self);
                (f.label, if unsigned { f.value.abs() } else { f.value })
            }
            first => {
                if !self.has_main() {
                    return None;
                }
                let v = if self.kind == ToolKind::Fillet {
                    self.value.abs()
                } else {
                    self.value
                };
                (first.map_or("value", |f| f.label), v)
            }
        };
        self.field_path(index)?;
        let name: String = label
            .to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        Some((name, value))
    }

    /// Binds field `index` to `expression` as if it had been typed there
    /// (Vary by Configuration makes the variable and binds its field).
    pub fn bind_to(&mut self, index: usize, expression: &str) -> bool {
        let Some(path) = self.field_path(index) else {
            return false;
        };
        self.refused = None;
        self.entry = None;
        self.expressions.insert(path.into(), expression.to_owned());
        self.send();
        true
    }

    /// Unlink (the field's menu): field `index` keeps what it comes to
    /// and follows nothing, so it is typed in again; built again, since
    /// what the feature follows changed.
    pub fn unlink(&mut self, index: usize) -> bool {
        self.refused = None;
        let Some(path) = self.field_path(index) else {
            return false;
        };
        if self.expressions.remove(path).is_none() {
            return false;
        }
        self.send();
        true
    }

    /// A typed character; `true` if the tool used it. A field typed in
    /// takes every character, a letter over its selected value too (a
    /// variable's name, a unit), as the sketch's and the Mate tool's
    /// fields do: before, a letter there went on to the keymap, so P
    /// with the Distance clicked hid the planes and S opened a sketch. With no field open only what starts a value
    /// types; a letter is a key.
    pub fn type_char(&mut self, c: char) -> bool {
        // typed without a field clicked: the value the gizmo last dragged
        // sets (`type_at`), else the main one
        let at = self.type_at.and_then(|p| self.field_of(p)).unwrap_or(0);
        let kind = match at {
            0 => self.value_kind(),
            i => crate::feature_ops::fields(self)
                .get(i)
                .map_or_else(|| self.value_kind(), op_kind),
        };
        let main = self.has_main();
        let follows = self.bound_at(at).is_some();
        match &mut self.entry {
            Some(f) => f.type_char(c),
            // typed at a value that follows a variable: refused, the key
            // taken (it is no key of the keymap's)
            None if entry::starts_value(c) && main && follows => {
                self.refused = Some(at);
                return true;
            }
            None if entry::starts_value(c) && main => {
                self.refused = None;
                self.field = at;
                self.entry = Some(ValueField::starting(c, kind, self.units));
            }
            None => return false,
        }
        self.error = None;
        self.preview_entry();
        true
    }

    /// A variable picked from the list under the field being typed
    /// (`variable_list`): its name in place of what was typed of it
    /// (`word`, bytes), previewed as typing is.
    pub fn complete_entry(&mut self, word: std::ops::Range<usize>, name: &str) -> bool {
        let Some(f) = &mut self.entry else {
            return false;
        };
        f.complete(word, name);
        self.error = None;
        self.preview_entry();
        true
    }

    /// Forward delete (⌦) while a value is typed: the field's. `false` when nothing is typed.
    pub fn delete_forward(&mut self) -> bool {
        self.caret_key("delete", crate::text_field::KeyMods::default())
    }

    /// The caret's keys while a value is typed (`ValueField::caret_key`): ← → Home End, Shift selecting, Option by
    /// words; Backspace and Delete (Option a word, ⌘ to the start),
    /// previewed as typing is, every character taken back the value as it
    /// was. `false` when nothing is typed.
    pub fn caret_key(&mut self, key: &str, m: crate::text_field::KeyMods) -> bool {
        let Some(f) = &mut self.entry else {
            return false;
        };
        let was = f.text().to_owned();
        let all = f.all_selected();
        if !f.caret_key(key, m) {
            return false;
        }
        if f.text() == was {
            return true;
        }
        // erased character by character to nothing: the value as it was;
        // all of it selected and erased, an empty field to type in
        if f.text().is_empty() && !all {
            self.entry = None;
            self.drop_typed();
            return true;
        }
        self.preview_entry();
        true
    }

    /// A ⌘ key while a value is typed (`ValueField::cmd_key`): ⌘A selects its text, ⌘Z and ⌘⇧Z undo and
    /// redo its typing, previewed as typing is; taken back to nothing
    /// typed, the value as it was. `false` for the keymap's keys.
    /// ⌘X, ⌘C or ⌘V in the value typed (`AppState::field_clip`): what
    /// goes on the clipboard, the value previewed once its text changed.
    /// `None` with nothing typed.
    pub fn entry_clip(
        &mut self,
        clip: crate::text_field::Clip,
        pasted: Option<&str>,
    ) -> Option<Option<String>> {
        use crate::text_field::Clip;
        let f = self.entry.as_mut()?;
        let was = f.text().to_owned();
        let out = match clip {
            Clip::Copy => f.copied(),
            Clip::Cut => f.cut(),
            Clip::Paste => {
                if let Some(p) = pasted {
                    f.paste(p);
                }
                None
            }
        };
        if f.text() != was {
            self.error = None;
            self.preview_entry();
        }
        Some(out)
    }

    pub fn entry_cmd_key(&mut self, key: &str, shift: bool) -> bool {
        let Some(f) = &mut self.entry else {
            return false;
        };
        if !f.cmd_key(key, shift) {
            return false;
        }
        if key == "z" {
            if f.untouched() {
                self.drop_typed();
            } else if f.text().is_empty() {
                // every character taken back, as Backspace leaves it
                self.entry = None;
                self.drop_typed();
            } else {
                self.error = None;
                self.preview_entry();
            }
        }
        true
    }

    pub fn backspace(&mut self) -> bool {
        self.caret_key("backspace", crate::text_field::KeyMods::default())
    }

    /// The main value a typed number stands for, by the one rule for a
    /// minus (`feature_ops::minus`): typed, a value
    /// keeps the way it went (`base`, as it was before the typing), and a
    /// minus turns it the other way, as R does; a value shown with its
    /// sign takes the sign typed; one with no other way refuses a minus.
    /// A bound expression is as the engine will take it. Then the op's
    /// own reading (`feature_ops::typed_main`: a count whole, a depth not
    /// through all).
    fn typed_main(&mut self, typed: &Typed, base: f64) -> Result<f64, cad_words::Text> {
        use crate::feature_ops::Minus;
        let raw = typed.value();
        let v = match crate::feature_ops::minus(self) {
            Minus::Signed => raw,
            // a chamfer's size stays a chamfer's (its path is `size`)
            _ if typed.expression().is_some() && base < 0.0 && self.kind == ToolKind::Fillet => {
                -raw.abs()
            }
            _ if typed.expression().is_some() => raw,
            Minus::Refused(why) if raw < 0.0 => return Err(why.into()),
            Minus::Refused(_) | Minus::TurnsFlag => raw.abs(),
            Minus::Turns => {
                let way = if base < 0.0 { -1.0 } else { 1.0 };
                if raw < 0.0 {
                    self.way = Way::Said;
                    -way * raw.abs()
                } else {
                    way * raw
                }
            }
        };
        Ok(crate::feature_ops::typed_main(self, v))
    }

    /// The main value as it was before the typing began.
    fn typed_base(&self) -> f64 {
        match self.typed_from {
            Some((0, was, _)) => was,
            _ => self.value,
        }
    }

    /// What is typed so far, previewed: a number that
    /// reads is the value at once (a tool that draws its own preview
    /// shows it on the next frame; a build goes out once typing pauses,
    /// `TYPED_PAUSE`); one that does not read yet ("-", "=wid") leaves
    /// the last preview. Enter, Tab or a click keeps it; Esc puts back
    /// what the field held.
    fn preview_entry(&mut self) {
        if !crate::feature_ops::previews_typing(self) {
            return;
        }
        let Some(f) = self.entry.as_ref().filter(|f| !f.untouched()) else {
            return;
        };
        // read quietly: a number half typed is no error
        let Ok(typed) = value_field::read(f.text(), f.kind, f.units, &Vars(&self.variables)) else {
            return;
        };
        let field = self.field;
        if field > 0 {
            let Some(was) = crate::feature_ops::fields(self).get(field).map(|f| f.value) else {
                return;
            };
            if (typed.value() - was).abs() < 1e-9 {
                return;
            }
            if crate::feature_ops::set_field(self, field, typed.value()).is_err() {
                return;
            }
            self.typed_from.get_or_insert((field, was, self.end));
        } else {
            // a minus that turns a flag (a draft's lean) is shown kept
            if typed.value() < 0.0
                && typed.expression().is_none()
                && matches!(
                    crate::feature_ops::minus(self),
                    crate::feature_ops::Minus::TurnsFlag
                )
            {
                return;
            }
            let base = self.typed_base();
            let Ok(v) = self.typed_main(&typed, base) else {
                return;
            };
            self.typed_from.get_or_insert((0, self.value, self.end));
            // a typed distance means a distance, not through all nor up
            // to something
            if !self.end.has_value() {
                crate::feature_extrude::typed_distance(self);
            } else if (v - self.value).abs() < 1e-9 {
                return;
            }
            self.value = v;
        }
        self.typed_dirty = true;
        self.typed_at = Some(crate::clock::now());
    }

    /// The typing is dropped (Esc, or every character taken back): the
    /// field's value as it was before, built again if a preview of the
    /// typing went out.
    fn drop_typed(&mut self) {
        let Some((field, was, end)) = self.typed_from.take() else {
            return;
        };
        self.typed_dirty = false;
        if field > 0 {
            let _ = crate::feature_ops::set_field(self, field, was);
        } else {
            self.value = was;
            self.end = end;
        }
        self.send();
    }

    /// A typed value is previewed but not built yet.
    pub fn typed_waiting(&self) -> bool {
        self.typed_dirty
    }

    /// Typing has paused long enough to build what is typed.
    pub fn typed_due(&self, now: Instant) -> bool {
        self.typed_dirty
            && self
                .typed_at
                .is_none_or(|t| now.saturating_duration_since(t) >= TYPED_PAUSE)
    }

    /// Builds what is typed so far.
    pub fn flush_typed(&mut self) {
        if std::mem::take(&mut self.typed_dirty) {
            self.typed_change = true;
            self.send();
            self.typed_change = false;
        }
    }

    /// The build that came back was of a value since typed over, whose
    /// build waits: not to be shown (what shows would jump back).
    pub fn stale_reply(&self) -> bool {
        self.pending && self.pending_typed
    }

    /// The Tab key: take the typed value, and go on to the next value
    /// where values are typed in a row (a move's ΔX, ΔY, ΔZ). A click elsewhere takes it without going on (`tab`).
    pub fn tab_key(&mut self) -> bool {
        self.tab_key_to(true)
    }

    /// Tab, or Shift-Tab (`!forward`) back to the value before.
    pub fn tab_key_to(&mut self, forward: bool) -> bool {
        let from = self.entry.is_some().then_some(self.field);
        if !self.tab() {
            return false;
        }
        if let Some(next) = from.and_then(|f| crate::feature_ops::next_field(self, f, forward)) {
            self.focus_field(next);
            // Tab onto one that follows a variable passes it by, unsaid
            self.refused = None;
        }
        true
    }

    /// Tab: take the typed value and stay in the tool.
    pub fn tab(&mut self) -> bool {
        // on its contract: the next input's box, its fields following
        if self.entry.is_none()
            && let Some(mut on) = self.contract.take()
        {
            let moved = on.tab(&crate::tool_bind::options_of(self));
            self.contract = Some(on);
            if moved {
                crate::tool_bind::sync(self);
                return true;
            }
        }
        self.apply_entry()
    }

    /// Applies the typed value: a value, or an expression of the part's
    /// variables that binds it; `false` if it does not read (the error
    /// shows in the panel and the text stays).
    fn apply_entry(&mut self) -> bool {
        let Some(mut f) = self.entry.clone() else {
            return true;
        };
        if f.untouched() {
            // clicked into and left as it was: nothing changes (a
            // chamfer's size must not come back as a fillet's radius)
            self.entry = None;
            self.field = 0;
            return true;
        }
        let read = f.read(&Vars(&self.variables));
        match read {
            // an op's other values (`feature_ops::fields`) take what the
            // text comes to, and bind to it as the main value does
            Ok(typed) if self.field > 0 => {
                self.entry = None;
                let field = std::mem::take(&mut self.field);
                if let Err(e) = crate::feature_ops::set_field(self, field, typed.value()) {
                    self.error = Some(e.into());
                    return false;
                }
                let rebound = self.bind(self.field_path(field), &typed);
                // previewed as it was typed: built now unless that went out
                self.typed_from = None;
                if std::mem::take(&mut self.typed_dirty)
                    || rebound
                    || self.error.is_some()
                    || !self.begun
                {
                    self.send();
                }
                true
            }
            Ok(typed) => {
                let base = self.typed_base();
                let v = match self.typed_main(&typed, base) {
                    Ok(v) => v,
                    Err(e) => {
                        self.error = Some(e);
                        self.entry = Some(f);
                        return false;
                    }
                };
                self.entry = None;
                self.typed_from = None;
                // A typed distance means a distance, not through all nor
                // up to something.
                if !self.end.has_value() {
                    crate::feature_extrude::typed_distance(self);
                }
                // a minus turns a flag once, as R (a draft's lean)
                if typed.value() < 0.0
                    && typed.expression().is_none()
                    && matches!(
                        crate::feature_ops::minus(self),
                        crate::feature_ops::Minus::TurnsFlag
                    )
                {
                    crate::feature_ops::turn_flag(self);
                }
                let path = self.value_path();
                let rebound = self.bind(path, &typed);
                let dirty = std::mem::take(&mut self.typed_dirty);
                if (v - self.value).abs() < 1e-9 {
                    // previewed as typed: built now unless that went out;
                    // the binding alone changed: build again to keep it
                    if dirty || rebound || self.error.is_some() || self.feature.is_none() {
                        self.send();
                    }
                } else {
                    self.set_value(v);
                }
                true
            }
            Err(e) => {
                self.error = Some(e.into());
                self.entry = Some(f);
                false
            }
        }
    }

    /// Enter or right-click: take any typed value and finish. `false` while
    /// there is nothing valid to keep.
    pub fn accept(&mut self) -> bool {
        // only looked at: it closes
        if self.viewing {
            return true;
        }
        if !self.apply_entry() {
            return false;
        }
        // an Import still reading its file has nothing to keep yet (OK is
        // faint): Esc stops it
        if self
            .op
            .as_ref()
            .and_then(crate::feature_ops::Op::import)
            .is_some_and(crate::import_edit::ImportOp::loading)
        {
            return false;
        }
        if let Some(what) = self.waiting_for() {
            if self.may_come_back() {
                self.accept_after_build = true;
            } else {
                self.error = Some(what.into());
            }
            return false;
        }
        // its panel says why it makes nothing
        if self.held() {
            return false;
        }
        if self.zero() {
            // no words where the value means nothing (Mirror, Sweep)
            self.error = Some(
                self.zero_message()
                    .map_or_else(|| cad_words::Text::verbatim(""), Into::into),
            );
            return false;
        }
        // Move/Copy: build now what the app previewed; it
        // finishes when that comes back whole (`built`), or stays open to
        // say why not. An edit of it left as it was has nothing to build.
        // (A knit builds as it is picked.)
        let builds_now =
            crate::feature_ops::previews_itself(self) && (self.editing.is_none() || self.touched);
        if builds_now && !self.accept_after_build {
            self.accept_after_build = true;
            self.send();
            return false;
        }
        // A build still out: kept once it comes back whole
        // (`ready_to_finish`); one that fails stays open saying why. Committed behind it, a value typed too big came
        // into the tree red.
        if self.in_flight_or_pending() {
            self.accept_after_build = true;
            return false;
        }
        // its last build failed, a value or none: nothing whole to keep
        if let Some(why) = &self.failed {
            self.error = Some(why.clone());
            return false;
        }
        // An edit left as it was built nothing: there is nothing to keep,
        // and no empty step to wait on the engine for.
        if self.begun {
            self.outbox.push(Request::Commit);
        }
        true
    }

    /// Another tool or a feature chosen while this one runs: OK on it, then the switch. What is typed
    /// is taken first; a tool with nothing to keep yet (waiting for its
    /// picks, nothing it would make) goes as Cancel would; else it is kept
    /// as OK keeps it, now or once its build comes back; one that cannot be
    /// kept (what is typed refused, its last build failed) stays, saying
    /// why, and nothing else starts.
    pub fn make_way(&mut self) -> MakeWay {
        // only looked at: there is nothing of it to keep
        if self.viewing {
            return MakeWay::Dropped;
        }
        if !self.apply_entry() {
            return MakeWay::Stays;
        }
        // an Import reading its file: Esc stops it, a start does not
        if self
            .op
            .as_ref()
            .and_then(crate::feature_ops::Op::import)
            .is_some_and(crate::import_edit::ImportOp::loading)
        {
            return MakeWay::Stays;
        }
        let waits = self.waiting_for().is_some() && !self.may_come_back();
        if waits || self.held() || self.zero() {
            // the note that a field follows a variable is Esc's first
            // layer: not this one's
            self.refused = None;
            return match self.escape() {
                true => MakeWay::Dropped,
                false => MakeWay::Stays,
            };
        }
        if self.accept() {
            MakeWay::Kept
        } else if self.accept_after_build {
            MakeWay::Building
        } else {
            MakeWay::Stays
        }
    }

    /// What it still needs before OK keeps it, where starting something
    /// else would drop it (`make_way`): an input, a value, or an input
    /// that makes something. An Add or a Commit refuses its item with it
    /// rather than drop the tool and what it holds.
    pub fn not_ready(&self) -> Option<cad_words::Text> {
        if self.viewing {
            return None;
        }
        if !self.may_come_back()
            && let Some(what) = self.waiting_for()
        {
            return Some(what.into());
        }
        if self.held() {
            return self.caution_now().map(|c| c.text.clone());
        }
        if self.zero() {
            return self.zero_message().map(Into::into);
        }
        None
    }

    /// Escape: drop the typed text first; then leave, discarding the
    /// feature. `true` when the tool is finished. A tool that never built
    /// (still waiting for its input, an edit left as it was) leaves
    /// without a word to the engine, which it never changed: an empty
    /// transaction and the model fetched again held the app for seconds
    /// on a big part.
    pub fn escape(&mut self) -> bool {
        // the note that a field follows a variable goes first
        if self.refused.take().is_some() {
            return false;
        }
        if self.entry.take().is_some() {
            self.drop_typed();
            self.field = 0;
            self.error = None;
            return false;
        }
        if self.begun {
            self.outbox.push(Request::Abort);
        }
        true
    }

    // ------------------------------------------------------------- replies

    /// A create or update came back.
    pub fn built(&mut self, result: &FeatureResult) {
        self.in_flight = false;
        self.stopping = None;
        self.feature = Some(result.feature.clone());
        // what the engine says of each pick of the call it answers
        let answered = self.sent_call.take();
        self.take_verdicts(answered.as_ref(), &result.verdicts);
        if let Some(op) = result.operation {
            // a forced Cut stays Cut over a late reply to the build before
            self.applied = Some(if self.operation == Operation::Auto {
                op
            } else {
                self.operation
            });
        }
        self.follows = result.follows.len();
        // what it made or changed: a body at the bar named after it, as the
        // engine names a body a feature changed ("Loft1", "Loft1:Body3")
        let bodies = result.recompute.tree.part.iter().flat_map(|p| &p.bodies);
        let id = |b: &cad_core::document::Body| match b.id.as_str().is_empty() {
            true => b.name.clone(),
            false => b.id.clone(),
        };
        let mine = |b: &cad_core::document::Body| {
            let name = b.name.as_str();
            name.strip_prefix(result.feature.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(':'))
        };
        self.made = bodies.clone().filter(|b| mine(b)).map(id).collect();
        // the bodies it is limited to, by their lasting ids
        self.only = result.only.clone();
        if !self.pending
            && let Some(on) = self.contract.as_mut()
            && on.inputs.of("only").len() == self.only.len()
        {
            on.rename(
                "only",
                self.only.iter().map(|r| crate::tool_bind::core(&r.element)),
            );
        }
        self.made_surface = bodies
            .clone()
            .any(|b| mine(b) && b.kind == cad_core::document::BodyKind::Surface);
        self.bodies = bodies.clone().cloned().collect();
        self.built_bodies = bodies.map(id).collect();
        if self.kind == ToolKind::Plane {
            self.plane_frame = result
                .recompute
                .tree
                .part
                .iter()
                .flat_map(|p| &p.planes)
                .find(|p| p.name == result.feature)
                .map(|p| p.frame.map(DVec3::from_array));
            self.plane_built = self.plane_frame.map(|_| self.sent);
        }
        // Its own failure only: another feature that does not build (it is
        // skipped, the rest builds) is not this tool's to report.
        let own = result
            .recompute
            .failures
            .iter()
            .find(|f| f.object == result.feature)
            .filter(|f| {
                // built again the other way: nothing to say of this one
                let turned = self.turn_to_the_model(&f.message);
                self.pending |= turned;
                !turned
            });
        self.error = own.map(|f| f.message.clone());
        self.failed = self.error.clone();
        self.set_error_detail(own.map(|f| f.raw.as_str()));
        // OK pressed while it built, or OK's build of what the app
        // previewed, did not build: open again, saying why; kept only whole (`ready_to_finish`)
        if self.error.is_some() {
            self.accept_after_build = false;
        }
        // a boundary's curves, named afresh in the spec's order
        if let Target::Directions(d) = &mut self.target
            && result.refs.len() == d.total()
            && !self.pending
        {
            let n = d.first.len();
            for (i, r) in result.refs.iter().enumerate() {
                let c = if i < n {
                    &mut d.first[i]
                } else {
                    &mut d.second[i - n]
                };
                c.curve = r.element.clone();
            }
            if let Some(on) = self.contract.as_mut() {
                on.rename(
                    "first",
                    d.first.iter().map(|c| crate::tool_bind::core(&c.curve)),
                );
                on.rename(
                    "second",
                    d.second.iter().map(|c| crate::tool_bind::core(&c.curve)),
                );
            }
            self.placed = result.refs.clone();
            crate::tool_bind::read_curves(self);
        } else if self.kind.fills()
            && let Target::Edges(edges) = &mut self.target
            && !result.refs.is_empty()
            && !self.pending
        {
            // The kernel's names for its edges and then its guides, on what it builds on, in the spec's
            // order: the ones picked on the part before the preview
            // replaced it no longer name anything shown.
            let named: Vec<ElementRef> = result.refs.iter().map(|r| r.element.clone()).collect();
            let n = edges.len();
            if named.len() == n + self.guides.len() {
                self.guides = named[n..].to_vec();
                *edges = named[..n].to_vec();
            } else if self.guides.is_empty() {
                *edges = named;
            }
            // a fill's edges' own contacts stay with them, in that order
            self.edge_contacts.truncate(edges.len());
            if let Some(on) = self.contract.as_mut() {
                on.rename("edges", edges.iter().map(crate::tool_bind::core));
                on.rename("guides", self.guides.iter().map(crate::tool_bind::core));
            }
            self.placed = result.refs.clone();
            crate::tool_bind::read_curves(self);
        } else if self.kind == ToolKind::Loft && !self.pending {
            // its curve rows named as the kernel names them, on what it builds
            // on, then where its guides are as built, to
            // light them
            let mut named = result.refs.iter().map(|r| r.element.clone());
            if let Target::Profiles(profiles) = &mut self.target {
                for p in profiles.iter_mut() {
                    if let Profile::Curve(c) = p
                        && let Some(n) = named.next()
                    {
                        c.curve = n;
                    }
                }
            }
            if let Some(on) = self.contract.as_mut() {
                let mut named = result.refs.iter().map(|r| r.element.clone());
                let names: Vec<cad_core::ids::ElementRef> = on
                    .inputs
                    .of("profiles")
                    .iter()
                    .map(|p| match p.element {
                        // every curve row, a 2D sketch's too,
                        // as the spec's rows are named above
                        cad_tools::Element::Edge(_) | cad_tools::Element::Curve { .. } => named
                            .next()
                            .map_or_else(|| p.at.clone(), |n| crate::tool_bind::core(&n)),
                        _ => p.at.clone(),
                    })
                    .collect();
                on.rename("profiles", names);
                // then its guides, one a row: a model edge's
                // named on what it builds on, so the build's reading of each
                // finds its row
                let guides: Vec<cad_core::ids::ElementRef> =
                    named.map(|n| crate::tool_bind::core(&n)).collect();
                if guides.len() == on.inputs.of("guides").len() {
                    on.rename("guides", guides);
                }
            }
            self.placed = result.refs.clone();
            crate::tool_bind::read_curves(self);
        } else if matches!(self.kind, ToolKind::Fillet | ToolKind::Boundary)
            && !matches!(self.target, Target::Directions(_))
            && !result.refs.is_empty()
            && !self.pending
        {
            // The kernel's names for its edges, on what it builds on: the
            // ones picked on the part before the preview replaced it no
            // longer name anything shown.
            self.target = Target::Edges(result.refs.iter().map(|r| r.element.clone()).collect());
            self.placed = result.refs.clone();
            // on its contract: its picks by those names
            if let (Some(on), Target::Edges(edges)) = (self.contract.as_mut(), &self.target) {
                on.rename("edges", edges.iter().map(crate::tool_bind::core));
            }
        }
        if self.error.is_none() {
            crate::tool_bind::take_pulls(self, &result.refs);
        }
        // a knit's open edges, where it does not close
        if self.kind == ToolKind::Knit {
            self.placed = result.refs.clone();
        }
        crate::feature_ops::built(self, result);
        // on its contract: its picks by the names the kernel gave them
        crate::tool_bind::built_op(self);
        crate::feature_extrude::built(self, result, self.pending);
        if self.kind == ToolKind::Fillet
            && let (Some(anchor), Some(axis)) = (result.anchor, result.axis)
        {
            // The handle follows the first edge (edges come and go).
            self.anchor = DVec3::from_array(anchor);
            self.axis = DVec3::from_array(axis).normalize_or_zero();
        }
        self.follow_renames(answered.as_ref(), &result.verdicts);
        if self.pending {
            self.send();
        }
    }

    /// Each verdict on a pick the kernel renamed above (on what the feature
    /// builds on, a pick clicked on its own preview) said of it by its new
    /// name too, so its row still lights: matched by place
    /// where the input holds as many picks as the call answered had.
    fn follow_renames(&mut self, call: Option<&ToolCall>, verdicts: &Verdicts) {
        let (Some(call), Some(on)) = (call, self.contract.as_ref()) else {
            return;
        };
        for (id, said) in verdicts {
            let (sent, now) = (call.input(id), on.inputs.of(id));
            if sent.len() != now.len() {
                continue;
            }
            for ((s, p), v) in sent.iter().zip(now).zip(said) {
                let at = crate::tool_bind::wire(&p.at);
                if !v.is_ok() && (at.object != s.object || at.element != s.element) {
                    self.verdicts.push((at, v.clone()));
                }
            }
        }
    }

    /// Why OK keeps nothing now, OK faint with this in its tooltip: its
    /// last build failed. None while a build is out (OK
    /// then waits for it) or while it waits for input (the panel says
    /// what to click).
    pub fn ok_refused(&self) -> Option<&cad_words::Text> {
        if self.in_flight_or_pending() || self.waiting() {
            return None;
        }
        self.failed.as_ref()
    }

    /// Why OK would keep nothing now, OK faint with this in its tooltip: it
    /// waits for its input or for a value, which OK pressed says over the
    /// panel, or its last build failed (`ok_refused`). None
    /// while a value is typed: OK takes it first, and it may be what is
    /// wanted.
    pub fn ok_waits(&self) -> Option<cad_words::Text> {
        if self.viewing || self.entry.is_some() {
            return None;
        }
        if !self.may_come_back()
            && let Some(what) = self.waiting_for()
        {
            return Some(what.into());
        }
        self.ok_refused().cloned()
    }

    /// Nothing of its own to show: it waits for its
    /// input, its input makes nothing, or its last build failed and none
    /// is out since. The view then shows the part before the feature
    /// (`OpenDocument::show_unbuilt`), never a build gone stale nor,
    /// editing, the feature as it was built.
    pub fn shows_nothing(&self) -> bool {
        self.waiting() || self.held() || (self.failed.is_some() && !self.in_flight_or_pending())
    }

    /// OK pressed (Move/Copy's, or any tool's while it built): its build
    /// came back whole, so it can finish.
    pub fn ready_to_finish(&self) -> bool {
        self.accept_after_build && !self.in_flight && self.error.is_none() && self.feature.is_some()
    }

    /// Finishes after the build OK asked for (Move/Copy).
    pub fn commit_now(&mut self) {
        self.begin();
        self.outbox.push(Request::Commit);
    }

    /// The engine refused the call it was sent for `picks`, each by its
    /// input and place in that call: each lit refused in its box, `reason`
    /// its tooltip, the others as they are. Nothing where it
    /// named none: the sentence over the boxes says it all.
    pub fn refuse_picks(&mut self, picks: &[(String, usize)], reason: &cad_words::Text) {
        if picks.is_empty() {
            return;
        }
        let Some(call) = self.sent_call.as_ref() else {
            return;
        };
        let mut said = Verdicts::new();
        for (input, index) in picks {
            let n = call.input(input).len();
            if *index >= n {
                continue;
            }
            let row = said
                .entry(input.clone())
                .or_insert_with(|| vec![crate::picks::Verdict::Ok; n]);
            row[*index] = crate::picks::Verdict::Refused {
                reason: reason.clone(),
            };
        }
        self.verdicts = verdicts_by_pick(Some(call), &said);
    }

    /// A create or update failed outright (the kernel refused it):
    /// `message` in the app's words, `detail` the engine's.
    pub fn build_failed(&mut self, message: impl Into<cad_words::Text>, detail: Option<&str>) {
        self.in_flight = false;
        self.stopping = None;
        self.accept_after_build = false;
        self.error = Some(message.into());
        self.failed = self.error.clone();
        self.set_error_detail(detail);
        if self.pending {
            self.send();
        }
    }
}

impl FeatureTool {
    /// What the engine said of the error now shown, kept beside it.
    pub fn set_error_detail(&mut self, detail: Option<&str>) {
        self.error_detail = match (&self.error, detail.map(str::trim)) {
            (Some(message), Some(d)) if !d.is_empty() => Some((message.clone(), d.to_owned())),
            _ => None,
        };
    }

    /// The engine's words for the error shown, if it said any.
    pub fn error_detail(&self) -> Option<&str> {
        match (&self.error, &self.error_detail) {
            (Some(message), Some((of, detail))) if message == of => Some(detail),
            _ => None,
        }
    }
}

/// What one of an op's fields reads as (`feature_ops::fields`): a count
/// is a plain number, the rest a length or an angle.
fn op_kind(f: &crate::feature_ops::Field) -> Kind {
    if f.whole {
        Kind::Number
    } else {
        entry::kind_of(f.kind)
    }
}

/// The element names of `edges` on `body`, as references.
pub fn edge_refs(body: &ObjectName, edges: &[ElementName]) -> Vec<ElementRef> {
    edges
        .iter()
        .map(|e| ElementRef {
            object: body.clone(),
            element: e.clone(),
        })
        .collect()
}

/// What a plane's reference is: a plane (its object, no element), a
/// face (flat or not: the engine knows), an edge (a sketch's line, a
/// reference axis, or an edge straight or not), a curve (a sketch's
/// curve that is no line), a vertex (a sketch's point, a reference
/// point).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaneRef {
    Plane,
    Face,
    Edge,
    Curve,
    Point,
}

/// What `r` is, as far as its name tells: a whole object, a plane.
pub fn plane_kind(r: &ElementRef) -> PlaneRef {
    let e = r.element.as_str();
    if e.is_empty() {
        PlaneRef::Plane
    } else if e.starts_with("Face") {
        PlaneRef::Face
    } else if e.starts_with("Vertex")
        || cad_protocol::sketch::GeoRef::of_element(&r.element).is_some()
    {
        // a vertex, or a sketch's point
        PlaneRef::Point
    } else {
        PlaneRef::Edge
    }
}

/// The kind of each reference: what the app knew of it (`known`), else
/// what its name tells.
pub fn plane_kinds(refs: &[ElementRef], known: &HashMap<ElementRef, PlaneRef>) -> Vec<PlaneRef> {
    refs.iter()
        .map(|r| known.get(r).copied().unwrap_or_else(|| plane_kind(r)))
        .collect()
}

/// Whether `method` can place a plane from references of these kinds (in
/// any order).
pub fn plane_fits(method: PlaneMethod, kinds: &[PlaneRef]) -> bool {
    use PlaneRef::*;
    let count = |k: PlaneRef| kinds.iter().filter(|x| **x == k).count();
    let (planes, faces, points) = (count(Plane), count(Face), count(Point));
    // a curve known not to be straight is no line
    let (lines, edges) = (count(Edge), count(Edge) + count(Curve));
    let flat = planes + faces;
    match method {
        PlaneMethod::Offset => kinds.len() == 1 && flat == 1,
        PlaneMethod::Angle => kinds.len() == 2 && flat == 1 && lines == 1,
        PlaneMethod::ThreePoints => kinds.len() == 3 && points == 3,
        PlaneMethod::ParallelThrough => kinds.len() == 2 && flat == 1 && points == 1,
        PlaneMethod::MidPlane => kinds.len() == 2 && flat == 2,
        PlaneMethod::NormalToCurve => {
            edges == 1 && (kinds.len() == 1 || (kinds.len() == 2 && points == 1))
        }
        PlaneMethod::LineAndPoint => kinds.len() == 2 && lines == 1 && points == 1,
        PlaneMethod::Tangent => kinds.len() == 2 && faces == 1 && points == 1,
    }
}

/// Whether references of these kinds could be `method`'s once more are
/// picked: each one of its references, none left over. A method chosen on
/// the panel is kept while the picks build up to it (a plane's method
/// changes once it is made, its references following).
pub fn plane_could_fit(method: PlaneMethod, kinds: &[PlaneRef]) -> bool {
    use PlaneRef::*;
    /// One reference a method takes, by what may fill it.
    #[derive(Clone, Copy)]
    enum Slot {
        Flat,
        Line,
        AnyEdge,
        Point,
        CurvedFace,
    }
    let takes = |slot: Slot, k: PlaneRef| match slot {
        Slot::Flat => matches!(k, Plane | Face),
        Slot::Line => k == Edge,
        Slot::AnyEdge => matches!(k, Edge | Curve),
        Slot::Point => k == Point,
        Slot::CurvedFace => k == Face,
    };
    let slots: &[Slot] = match method {
        PlaneMethod::Offset => &[Slot::Flat],
        PlaneMethod::Angle => &[Slot::Flat, Slot::Line],
        PlaneMethod::ThreePoints => &[Slot::Point, Slot::Point, Slot::Point],
        PlaneMethod::ParallelThrough => &[Slot::Flat, Slot::Point],
        PlaneMethod::MidPlane => &[Slot::Flat, Slot::Flat],
        PlaneMethod::NormalToCurve => &[Slot::AnyEdge, Slot::Point],
        PlaneMethod::LineAndPoint => &[Slot::Line, Slot::Point],
        PlaneMethod::Tangent => &[Slot::CurvedFace, Slot::Point],
    };
    // each kind into a slot of its own (three at most: tried every way)
    fn place(
        kinds: &[PlaneRef],
        slots: &[Slot],
        used: u8,
        takes: &dyn Fn(Slot, PlaneRef) -> bool,
    ) -> bool {
        match kinds.split_first() {
            None => true,
            Some((k, rest)) => slots.iter().enumerate().any(|(i, s)| {
                used & (1 << i) == 0 && takes(*s, *k) && place(rest, slots, used | (1 << i), takes)
            }),
        }
    }
    place(kinds, slots, 0, &takes)
}

/// The method these references mean most often (`infer_plane`); a
/// sketch's curve and its own end, normal to the curve there: a line through a point on it places no plane, and a
/// curve is no line.
pub fn infer_plane_of(
    refs: &[ElementRef],
    known: &HashMap<ElementRef, PlaneRef>,
) -> Option<PlaneMethod> {
    let its_end = |curve: &ElementRef, point: &ElementRef| {
        let geo = curve.element.as_str().strip_prefix("Geo");
        curve.object == point.object
            && geo
                .and_then(|n| n.parse::<i32>().ok())
                .zip(cad_protocol::sketch::GeoRef::of_element(&point.element))
                .is_some_and(|(n, p)| p.geo.0 == n)
    };
    if let [a, b] = refs
        && (its_end(a, b) || its_end(b, a))
    {
        return Some(PlaneMethod::NormalToCurve);
    }
    infer_plane(&plane_kinds(refs, known))
}

/// The method references of these kinds mean most often: a plane alone, an offset; with an edge, an angle;
/// three points; with a point, parallel through it; two planes, midway;
/// a curve alone, normal to it; an edge and a point, through both.
pub fn infer_plane(kinds: &[PlaneRef]) -> Option<PlaneMethod> {
    [
        PlaneMethod::Offset,
        PlaneMethod::Angle,
        PlaneMethod::ThreePoints,
        PlaneMethod::ParallelThrough,
        PlaneMethod::MidPlane,
        PlaneMethod::LineAndPoint,
        PlaneMethod::NormalToCurve,
    ]
    .into_iter()
    .find(|m| plane_fits(*m, kinds))
}

/// What a plane method takes, as the panel and status bar say it.
pub fn plane_needs(m: PlaneMethod) -> cad_words::Msg {
    match m {
        PlaneMethod::Offset => words::A_PLANE_OR_FLAT_FACE,
        PlaneMethod::Angle => words::A_PLANE_OR_FLAT_FACE_AND,
        PlaneMethod::ThreePoints => words::THREE_VERTICES,
        PlaneMethod::ParallelThrough => words::A_PLANE_OR_FLAT_FACE_AND_2,
        PlaneMethod::MidPlane => words::TWO_PARALLEL_PLANES_OR_FLAT_FACES,
        PlaneMethod::NormalToCurve => words::A_CURVE_AND_A_VERTEX_ON,
        PlaneMethod::LineAndPoint => words::A_STRAIGHT_EDGE_AND_A_VERTEX,
        PlaneMethod::Tangent => words::A_CURVED_FACE_AND_A_VERTEX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_core::document::DocumentState;
    use cad_protocol::methods::doc::RecomputeResult;

    /// An extrude of a sketch whole, on its contract, as the app starts
    /// one: its first build out.
    fn tool() -> FeatureTool {
        let mut t = FeatureTool::start(
            ToolKind::Extrude,
            "Body".into(),
            Target::Pending,
            10.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        on_extrude(&mut t, "Sketch");
        t.rebuild();
        t
    }

    /// An extrude put on its contract with `sketch` whole its profile.
    fn on_extrude(t: &mut FeatureTool, sketch: &str) {
        let o = crate::tool_bind::options_of(t);
        let mut on = crate::tool_model::OnContract::new(&cad_tools::EXTRUDE, &o);
        on.inputs.put(
            "profile",
            cad_tools::Pick::whole(cad_tools::Element::Sketch, sketch),
        );
        t.contract = Some(on);
        crate::tool_bind::sync(t);
    }

    /// A refused build says it in the app's words, the
    /// engine's kept for Details only while that message shows.
    #[test]
    fn the_engines_words_go_with_the_failure_they_explain() {
        let mut t = tool();
        t.build_failed(
            cad_words::Text::verbatim("The profile could not be revolved about that axis"),
            Some("what the engine said"),
        );
        assert_eq!(t.error_detail(), Some("what the engine said"));
        // another error since (a typed value refused): not its words
        t.error = Some(cad_words::Text::verbatim("Type a distance"));
        assert_eq!(t.error_detail(), None);
        t.build_failed(
            cad_words::Text::verbatim("These profiles could not be lofted"),
            None,
        );
        assert_eq!(t.error_detail(), None);
        t.build_failed(
            cad_words::Text::verbatim("These profiles could not be lofted"),
            Some("  "),
        );
        assert_eq!(t.error_detail(), None, "nothing said, no Details");
    }

    /// A build's verdicts light its picks: a pick the
    /// engine refused says why, though no reference names it; the others
    /// are fine; a later result's verdicts replace them.
    #[test]
    fn a_picks_verdict_from_the_engine_lights_it() {
        use crate::picks::Verdict;
        use cad_protocol::methods::feature::PickRef;
        let edge = |i: usize| ElementRef {
            object: "Part".into(),
            element: ElementName(format!("Edge{i}")),
        };
        let mut t = FeatureTool::start(
            ToolKind::Fillet,
            "Part".into(),
            Target::Edges(vec![edge(1), edge(2)]),
            2.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        let call = ToolCall::of(&cad_tools::FILLET).with_picks(
            "edges",
            [PickRef::of("Part", "Edge1"), PickRef::of("Part", "Edge2")],
        );
        let too_short = Verdict::Refused {
            reason: cad_words::Text::verbatim("It is too short for the radius"),
        };
        let said = Verdicts::from([("edges".to_owned(), vec![Verdict::Ok, too_short.clone()])]);
        t.take_verdicts(Some(&call), &said);
        let states = t.input_states();
        assert!(states.of(&edge(1)).is_ok());
        assert_eq!(states.of(&edge(2)), too_short);
        let fine = Verdicts::from([("edges".to_owned(), vec![Verdict::Ok, Verdict::Ok])]);
        t.take_verdicts(Some(&call), &fine);
        assert!(t.input_states().of(&edge(2)).is_ok());
    }

    /// A fillet of thousands of edges: its panel looks
    /// up each listed edge's state by index, not by a search of every
    /// placed edge per row, and lists a hundred: well inside a frame.
    #[test]
    fn a_panel_of_thousands_of_picks_draws_inside_a_frame() {
        use crate::picks::Verdict;
        let edge = |i: usize| ElementRef {
            object: "Part".into(),
            element: ElementName(format!("Edge{i}")),
        };
        let n = 3_000;
        let mut t = FeatureTool::start(
            ToolKind::Fillet,
            "Part".into(),
            Target::Edges((1..=n).map(edge).collect()),
            2.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        t.placed = (1..=n)
            .map(|i| PlacedRef {
                element: edge(i),
                points: vec![],
                problem: (i % 7 == 0).then(|| cad_words::Text::verbatim("does not fit")),
                label: None,
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            })
            .collect();
        t.gone = vec![PlacedRef {
            element: edge(5),
            points: vec![],
            problem: None,
            label: None,
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        }];
        let Target::Edges(edges) = &t.target else {
            unreachable!()
        };
        let start = Instant::now();
        let states = t.input_states();
        let (shown, more) = crate::pick_box::shown_rows(edges.len());
        let listed: Vec<Verdict> = edges[..shown].iter().map(|e| states.of(e)).collect();
        let took = start.elapsed();
        assert_eq!((shown, more), (crate::pick_box::PICK_ROWS, n - shown));
        assert_eq!(
            listed[6],
            Verdict::Refused {
                reason: cad_words::Text::verbatim("does not fit")
            }
        );
        assert_eq!(listed[4], crate::picks::lost("missing"));
        assert!(listed[0].is_ok());
        assert!(
            took < crate::perf::TEST_BUDGET / 20,
            "{took:?} to look up a panel's picks"
        );
    }

    /// The × on a surface's sketch or a face (the audit): the
    /// profile is out, the tool waits for another and builds nothing.
    #[test]
    fn the_profile_can_be_taken_out_again() {
        let mut t = tool();
        t.set_surface(true);
        t.take_requests();
        t.clear_profile();
        assert!(t.waiting());
        assert!(matches!(t.target, Target::Pending));
        assert!(
            t.take_requests().is_empty(),
            "nothing builds while it waits"
        );
        // a face too; a plane's or an edge's references are not profiles
        let face = ElementRef {
            object: "Body".into(),
            element: ElementName("Face3".into()),
        };
        let mut t = tool();
        t.target = Target::Face(face);
        t.clear_profile();
        assert!(t.waiting());
        let mut t = tool();
        t.target = Target::Edges(vec![]);
        t.clear_profile();
        assert!(matches!(t.target, Target::Edges(_)));
    }

    /// An extrude opened from its call (`tool_bind::open_call`).
    fn edited_extrude(call: &cad_protocol::methods::feature::ToolCall) -> FeatureTool {
        let mut t = FeatureTool::edit_call(
            ToolKind::Extrude,
            "Body".into(),
            DVec3::ZERO,
            DVec3::Z,
            "Pocket".into(),
            "Cut-Extrude1".into(),
        );
        let d =
            crate::app_state::OpenDocument::new(cad_core::ids::DocId(1), DocumentState::default());
        crate::tool_bind::open_call(&d, &mut t, call);
        t
    }

    #[test]
    fn editing_sends_nothing_until_a_change() {
        let call = cad_protocol::methods::feature::ToolCall::of(&cad_tools::EXTRUDE)
            .with_picks(
                "profile",
                [cad_protocol::methods::feature::PickRef::whole(
                    ObjectName::from("Sketch"),
                )],
            )
            .with_choice("operation", "cut")
            .with_choice("end", "mid_plane")
            .with_param("distance", 6.0);
        let mut t = edited_extrude(&call);
        assert!(t.take_requests().is_empty());
        assert_eq!(
            (t.value, t.end, t.operation),
            (6.0, End::MidPlane, Operation::Cut)
        );
        assert_eq!(t.result_name(), "Cut-Extrude");
        t.set_value(8.0);
        let sent = t.take_requests();
        assert!(matches!(&sent[0], Request::Begin { label } if label == "Edit Cut-Extrude1"));
        assert!(
            matches!(&sent[1], Request::Call { feature: Some(feature), .. } if feature.0 == "Pocket")
        );
        // Left unchanged, an edit sends nothing: no empty transaction.
        let mut t = edited_extrude(&call);
        assert!(t.accept());
        assert!(t.take_requests().is_empty());
        assert!(!t.finishing_with_commit());
    }

    #[test]
    fn mid_plane_and_through_all() {
        let mut t = tool();
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        t.take_requests();
        t.set_end(End::MidPlane);
        assert!(matches!(
            t.take_requests().as_slice(),
            [Request::Call { call, .. }]
                if call.choice("end") == Some("mid_plane") && call.param("distance") == Some(10.0)
        ));
        assert_eq!(t.tip(), DVec3::Z * 5.0, "the dot on the end face");
        // Dragging the dot to 7 above the profile makes it 14 long.
        t.built(&result("Pad", Operation::Add));
        t.drag_begin(5.0);
        t.drag_to(7.0, 0.0);
        assert_eq!(t.value, 14.0);
        t.drag_end();
        t.built(&result("Pad", Operation::Add));
        t.take_requests();
        t.set_end(End::ThroughAll);
        t.built(&result("Pad", Operation::Add));
        t.flip();
        assert!(matches!(
            t.take_requests().last(),
            Some(Request::Call { call, .. })
                if call.choice("end") == Some("through_all")
                    && call.param("distance").is_some_and(|d| d < 0.0)
        ));
        // Typing a distance goes back to one, the way it went
        // (a minus would turn it round).
        t.built(&result("Pad", Operation::Add));
        t.type_char('3');
        t.tab();
        assert_eq!(t.end, End::Blind);
        assert_eq!(t.value, -3.0);
        // Pressing the same key again goes back too.
        t.set_end(End::MidPlane);
        t.set_end(End::MidPlane);
        assert_eq!(t.end, End::Blind);
    }

    fn result(feature: &str, op: Operation) -> FeatureResult {
        FeatureResult {
            feature: feature.into(),
            recompute: RecomputeResult {
                ok: true,
                failures: vec![],
                changed: vec![],
                tree: DocumentState::default(),
            },
            operation: Some(op),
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

    #[test]
    fn start_opens_a_session_and_builds_the_first_preview() {
        let mut t = tool();
        let reqs = t.take_requests();
        assert!(
            matches!(&reqs[..], [Request::Begin { label }, Request::Call { feature: None, .. }] if label == "Extrude")
        );
        assert!(t.busy());
    }

    /// Held back: the build queued as it started is
    /// dropped and nothing is in flight; one that had gone stays in
    /// flight until it comes back; once its sketch builds, it builds.
    #[test]
    fn a_tool_held_back_keeps_one_build_in_flight_and_builds_once_free() {
        let no_solid = || {
            Some(cad_sketch::check::Caution {
                text: cad_words::Text::verbatim("No solid"),
                builds: false,
            })
        };
        let sketch = || Some((ObjectName::from("Sketch"), 0));
        // known before the first build went: it never goes, nor the
        // transaction asked for with it, which nothing would carry
        let mut t = tool();
        t.set_caution(sketch(), no_solid());
        t.hold_back();
        assert!(t.take_requests().is_empty());
        assert!(!t.in_flight_or_pending());
        // made a surface (a Surface-Extrude as it starts): its build asks
        // for the transaction again, and Enter commits that one
        t.set_surface(true);
        assert!(matches!(
            &t.take_requests()[..],
            [Request::Begin { .. }, Request::Call { feature: None, call, .. }]
                if call.choice("result") == Some("surface")
        ));
        t.built(&result("Surface-Extrude1", Operation::Add));
        assert!(t.accept());
        assert_eq!(t.take_requests(), [Request::Commit]);
        // Esc with nothing built leaves without a word to the engine
        let mut t = tool();
        t.set_caution(sketch(), no_solid());
        t.hold_back();
        t.take_requests();
        assert!(t.escape());
        assert!(t.take_requests().is_empty());
        // known after: it stays in flight, and nothing more goes
        let mut t = tool();
        t.take_requests();
        t.set_caution(sketch(), no_solid());
        t.hold_back();
        assert!(t.in_flight_or_pending(), "its build is out");
        t.set_value(20.0);
        t.built(&result("Pad", Operation::Add));
        assert!(t.take_requests().is_empty() && !t.in_flight_or_pending());
        // the sketch closed since: it builds
        t.set_caution(Some(("Sketch".into(), 1)), None);
        assert!(
            matches!(&t.take_requests()[..], [Request::Call { feature: Some(feature), .. }] if feature.as_str() == "Pad")
        );
    }

    #[test]
    fn drags_keep_one_update_in_flight_and_send_the_latest() {
        let mut t = tool();
        t.take_requests();
        t.drag_begin(10.0);
        t.drag_to(12.0, 0.0);
        t.drag_to(14.0, 0.0);
        assert!(t.take_requests().is_empty(), "waits for the create");
        t.built(&result("Pad", Operation::Add));
        match &t.take_requests()[..] {
            [
                Request::Call {
                    feature: Some(feature),
                    call,
                    ..
                },
            ] => {
                assert_eq!(feature.as_str(), "Pad");
                assert_eq!(call.param("distance"), Some(14.0));
            }
            other => panic!("{other:?}"),
        }
        // Dragged below the sketch, with half-millimetre steps.
        t.drag_to(-3.2, 0.5);
        assert_eq!(t.value, -3.0);
        // The update for 14 is still in flight: -3 waits, then goes.
        t.built(&result("Pad", Operation::Add));
        assert!(
            matches!(&t.take_requests()[..], [Request::Call { call, .. }] if call.param("distance") == Some(-3.0))
        );
        // It started into material, so the kernel cut; the name follows.
        t.built(&result("Pocket", Operation::Cut));
        assert_eq!(t.result_name(), "Cut-Extrude");
        assert_eq!(t.feature.as_ref().unwrap().as_str(), "Pocket");
    }

    /// Typed values preview as they are typed: each key
    /// that leaves a number is the value at once; the build goes out once
    /// typing pauses; a build of a value since typed over is not shown;
    /// a number half typed keeps the last; Esc puts back what was there.
    #[test]
    fn typing_previews_as_it_goes() {
        let mut t = tool();
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        let at = t.value;
        assert!(t.type_char('2'));
        assert_eq!(t.value, 2.0, "the value at once");
        assert!(t.take_requests().is_empty(), "built once typing pauses");
        let now = Instant::now();
        assert!(t.typed_waiting() && !t.typed_due(now));
        assert!(t.typed_due(now + TYPED_PAUSE));
        t.flush_typed();
        assert!(
            matches!(&t.take_requests()[..], [Request::Call { call, .. }] if call.param("distance") == Some(2.0))
        );
        // typed on while 2 builds: 25 waits, and 2's build is stale
        assert!(t.type_char('5'));
        t.flush_typed();
        assert!(t.stale_reply());
        t.built(&result("Pad", Operation::Add));
        assert!(!t.stale_reply());
        assert!(
            matches!(&t.take_requests()[..], [Request::Call { call, .. }] if call.param("distance") == Some(25.0))
        );
        t.built(&result("Pad", Operation::Add));
        // half a number keeps it: "25." is 25, "25.-" is nothing yet
        assert!(t.type_char('.'));
        assert!(t.type_char('-'));
        assert_eq!(t.value, 25.0);
        assert!(t.error.is_none(), "no error while typing");
        // Esc: as it was before the typing, built again
        assert!(!t.escape());
        assert_eq!(t.value, at);
        assert!(
            matches!(&t.take_requests()[..], [Request::Call { call, .. }] if call.param("distance") == Some(at))
        );
        // typed and kept at once (Tab before the pause): built once
        t.built(&result("Pad", Operation::Add));
        assert!(t.type_char('7'));
        assert!(t.tab());
        assert_eq!(t.take_requests().len(), 1);
        assert!(!t.typed_waiting());
    }

    #[test]
    fn typing_then_enter_takes_the_value_and_commits() {
        let mut t = tool();
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        assert!(t.type_char('2'));
        assert!(t.type_char('5'));
        // OK waits for the build of what was typed: kept once it is
        // whole
        assert!(!t.accept());
        let reqs = t.take_requests();
        assert!(
            matches!(
                &reqs[..],
                [Request::Call {
                    feature: Some(_),
                    ..
                }]
            ),
            "{reqs:?}"
        );
        assert_eq!(t.value, 25.0);
        assert!(!t.ready_to_finish());
        t.built(&result("Pad", Operation::Add));
        assert!(t.ready_to_finish());
        t.commit_now();
        assert!(t.finishing_with_commit());
    }

    /// A valued tool whose build failed (a fillet too big,
    /// a shell too thick) keeps nothing on OK; it says why, OK faint, and
    /// Esc still cancels. OK pressed while the failing build was out
    /// leaves it open too.
    #[test]
    fn ok_on_a_failed_build_keeps_nothing() {
        let failure = |message: &'static str| {
            let mut r = result("Pad", Operation::Add);
            r.recompute.ok = false;
            r.recompute
                .failures
                .push(cad_protocol::methods::doc::RecomputeFailure {
                    object: "Pad".into(),
                    message: cad_words::Text::verbatim(message.to_owned()),
                    raw: String::new(),
                    elements: vec![],
                });
            r
        };
        let mut t = tool();
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        t.set_value(500.0);
        t.take_requests();
        assert_eq!(t.ok_refused(), None, "a build out: OK waits for it");
        let r = failure("The fillet is too big");
        t.built(&r);
        assert_eq!(
            t.ok_refused().map(|e| e.english()).as_deref(),
            Some("The fillet is too big")
        );
        // a pick refused since says something else; still nothing to keep
        t.error = Some(cad_words::Text::verbatim("Click a face"));
        assert!(!t.accept());
        assert_eq!(
            t.error.as_ref().map(|e| e.english()).as_deref(),
            Some("The fillet is too big")
        );
        assert!(!t.finishing_with_commit());
        // OK while the next build is out, and it fails too: still open
        t.set_value(400.0);
        t.take_requests();
        assert!(!t.accept());
        t.built(&r);
        assert!(!t.ready_to_finish());
        // mended: kept
        t.set_value(5.0);
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        assert_eq!(t.ok_refused(), None);
        assert!(t.accept());
        assert!(t.finishing_with_commit());
        // refused outright by the engine: the same
        let mut t = tool();
        t.take_requests();
        t.build_failed(
            cad_words::Text::verbatim("The cut does not touch the model"),
            None,
        );
        assert_eq!(
            t.ok_refused().map(|e| e.english()).as_deref(),
            Some("The cut does not touch the model")
        );
        assert!(!t.accept());
        assert!(t.escape(), "Esc cancels");
    }

    /// OK looked ready while a tool waited for its input, and
    /// only said why once pressed. While a value is typed it stays lit, as it
    /// takes that first.
    #[test]
    fn ok_is_faint_while_a_tool_waits_for_its_input() {
        let mut t = tool();
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        assert_eq!(t.ok_waits(), None);
        // its profile's ×
        t.clear_profile();
        t.contract.as_mut().unwrap().inputs = cad_tools::Inputs::default();
        let why = t.ok_waits().expect("nothing to extrude");
        assert!(!t.accept());
        assert_eq!(t.error.as_ref(), Some(&why), "what OK says is its tooltip");
        t.entry = Some(ValueField::starting('4', Kind::Length, t.units));
        assert_eq!(t.ok_waits(), None);
    }

    /// Cut chosen in an extrude off a solid's face kept
    /// pointing out of it.
    #[test]
    fn a_cut_goes_into_the_material_until_the_user_says_which_way() {
        let missed = || {
            let mut r = result("Pad", Operation::Cut);
            r.recompute
                .failures
                .push(cad_protocol::methods::doc::RecomputeFailure {
                    object: "Pad".into(),
                    message: cad_words::features::bodies::THE_CUT_DOES_NOT_TOUCH_THE_2.into(),
                    raw: String::new(),
                    elements: vec![],
                });
            r
        };
        let mut t = tool();
        t.way = Way::Open;
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        t.force(Operation::Cut);
        assert_eq!(t.value, -10.0);
        t.take_requests();
        t.built(&result("Pad", Operation::Cut));
        // Cut again: as it was
        t.force(Operation::Cut);
        assert_eq!((t.value, t.operation), (10.0, Operation::Auto));
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        // the part is on the other side: that way, asked for at once, once
        t.force(Operation::Cut);
        t.take_requests();
        t.built(&missed());
        assert_eq!(t.value, 10.0);
        assert_eq!(t.error, None);
        assert!(!t.take_requests().is_empty(), "built again");
        t.built(&missed());
        assert_eq!(t.value, 10.0);
        assert!(t.error.is_some());
        // turned by the user, it stays so
        t.flip();
        t.take_requests();
        t.built(&missed());
        assert_eq!(t.value, -10.0);
        assert!(t.error.is_some());
        t.force(Operation::Add);
        assert_eq!(t.value, -10.0);
    }

    #[test]
    fn a_bad_value_stays_for_correction_and_escape_peels() {
        let mut t = tool();
        t.take_requests();
        t.type_char('2');
        t.type_char('x');
        assert!(!t.accept());
        assert!(t.error.is_some());
        assert!(!t.escape(), "first Escape drops the text");
        assert!(t.entry.is_none());
        assert!(t.escape(), "second leaves");
        assert_eq!(t.take_requests().last(), Some(&Request::Abort));
    }

    /// A sketch selected and Extruded Cut pressed. The tool
    /// holds its pick on its contract before the app has made it the target,
    /// and saying Cut sent it there: a spec of a pending target, which aborted
    /// the app.
    #[test]
    fn a_tool_told_cut_before_its_target_is_set_waits_for_it() {
        let mut t = FeatureTool::start_with(
            ToolKind::Extrude,
            ObjectName::from("Body"),
            Target::Pending,
            10.0,
            DVec3::ZERO,
            DVec3::Z,
            false,
        );
        let pick = cad_tools::Pick::whole(cad_tools::Element::Sketch, "Sketch1");
        let (on, _) = crate::tool_model::OnContract::filled(
            &cad_tools::EXTRUDE,
            &crate::tool_bind::options_of(&t),
            std::slice::from_ref(&pick),
        );
        t.contract = Some(on);
        assert!(t.waiting(), "its pick is held, its target not set yet");
        t.force(Operation::Cut);
        assert!(t.take_requests().is_empty(), "nothing to build from yet");
        assert_eq!(t.operation, Operation::Cut, "kept for when it is sent");
    }

    #[test]
    fn forcing_toggles_back_to_auto_and_zero_builds_nothing() {
        let mut t = tool();
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        t.force(Operation::Cut);
        assert_eq!(t.operation, Operation::Cut);
        t.built(&result("Pocket", Operation::Cut));
        t.force(Operation::Cut);
        assert_eq!(t.operation, Operation::Auto);
        t.built(&result("Pad", Operation::Add));
        t.take_requests();
        t.set_value(0.0);
        assert!(t.take_requests().is_empty(), "zero builds nothing");
        assert!(
            t.error
                .as_ref()
                .map(|e| e.english())
                .as_deref()
                .unwrap()
                .contains("type a distance")
        );
        assert!(!t.accept(), "nothing to keep at zero");
    }

    /// A fillet on its contract, as the app starts it (`start_fillet`),
    /// `edges` in its box: clicks then go through its contract
    /// (`AppState::contract_pick`).
    fn fillet_on(t: &mut FeatureTool, edges: &[ElementRef]) {
        contract_on(t, "edges", edges.iter().map(edge_pick).collect());
    }

    /// A tool on its contract, as the app starts or opens it, `picks` in
    /// `input`.
    fn contract_on(t: &mut FeatureTool, input: &'static str, picks: Vec<cad_tools::Pick>) {
        let tool = crate::tool_bind::contract_of(t.kind).expect("on the one panel");
        let o = crate::tool_bind::options_of(t);
        let mut on = crate::tool_model::OnContract::new(tool, &o);
        for p in picks {
            on.inputs.put(input, p);
        }
        t.contract = Some(on);
        crate::tool_bind::sync(t);
    }

    /// A click into `input`, as `contract_pick` takes it: in, or out again.
    fn click_in(t: &mut FeatureTool, input: &'static str, pick: cad_tools::Pick) {
        let o = crate::tool_bind::options_of(t);
        t.contract.as_mut().unwrap().toggle(&o, input, pick);
        crate::tool_bind::sync(t);
        t.rebuild();
    }

    fn body_pick(name: &str) -> cad_tools::Pick {
        cad_tools::Pick::whole(cad_tools::Element::Body, name)
    }

    /// The objects input `id` of a call names.
    fn objects<'a>(call: &'a ToolCall, id: &str) -> Vec<&'a str> {
        call.input(id).iter().map(|p| p.object.as_str()).collect()
    }

    fn edge_pick(e: &ElementRef) -> cad_tools::Pick {
        cad_tools::Pick::new(
            cad_tools::Element::Edge(None),
            e.object.clone(),
            e.element.as_str(),
        )
    }

    /// An edge clicked in the view, as `contract_pick` takes it: in, or
    /// out again.
    fn click_edge(t: &mut FeatureTool, e: &ElementRef) {
        click_in(t, "edges", edge_pick(e));
    }

    /// The call of the last build sent.
    fn last_call(reqs: &[Request]) -> Option<&ToolCall> {
        reqs.iter().rev().find_map(|r| match r {
            Request::Call { call, .. } => Some(call),
            _ => None,
        })
    }

    #[test]
    fn fillet_turns_into_a_chamfer_below_zero() {
        let mut t = FeatureTool::start(
            ToolKind::Fillet,
            "Body".into(),
            Target::Edges(vec![]),
            2.0,
            DVec3::ZERO,
            DVec3::X,
        );
        fillet_on(
            &mut t,
            &edge_refs(&"Body".into(), &[ElementName("Edge3".into())]),
        );
        let call = crate::tool_bind::call_of(&t).unwrap();
        assert_eq!((call.tool.as_str(), call.version), ("feature.fillet", 1));
        assert_eq!(call.choice("type"), Some("fillet"));
        assert_eq!(call.param("radius"), Some(2.0));
        assert_eq!(call.input("edges").len(), 1);
        assert_eq!(call.input("edges")[0].element.as_str(), "Edge3");
        t.value = -1.5;
        let call = crate::tool_bind::call_of(&t).unwrap();
        assert_eq!(call.choice("type"), Some("chamfer"));
        assert_eq!(call.choice("chamfer_type"), Some("equal"));
        assert_eq!(
            (call.param("size"), call.param("radius")),
            (Some(1.5), None)
        );
        assert_eq!(t.result_name(), "Chamfer");
    }

    /// The value typed as an expression of the part's
    /// variables binds it; every build carries the binding; a plain value
    /// or a drag unbinds it.
    #[test]
    fn a_typed_expression_binds_the_value() {
        let mut t = tool();
        t.variables = vec![cad_core::document::Variable {
            name: "depth".into(),
            expression: "12".into(),
            value: 12.0,
            ..Default::default()
        }];
        t.built(&result("Pad", Operation::Add));
        t.take_requests();
        for c in "=depth/2".chars() {
            assert!(t.type_char(c));
        }
        assert!(t.tab());
        assert_eq!(t.value, 6.0);
        assert_eq!(t.bound(), Some("=depth/2"));
        match t.take_requests().last() {
            Some(Request::Call { expressions, .. }) => {
                assert_eq!(
                    expressions.get("distance").map(String::as_str),
                    Some("=depth/2")
                )
            }
            other => panic!("{other:?}"),
        }
        // it follows a variable now: a click opens it on its expression,
        // to edit; a stray key or a drag never unlinks it, and the panel says how to change it
        t.take_requests();
        t.focus_entry();
        assert_eq!(t.entry.as_ref().map(|f| f.text()), Some("=depth/2"));
        assert_eq!(t.refused, None);
        assert!(!t.escape(), "Esc drops the typing, the tool stays");
        assert!(t.type_char('8'), "the key is taken");
        assert!(t.entry.is_none());
        assert_eq!(t.refused, Some(0));
        assert_eq!(
            t.refused_note().as_deref(),
            Some("This uses depth. Click it to change its expression.")
        );
        assert_eq!(t.refused_variable().as_deref(), Some("depth"));
        // one that varies by configuration does not open: its values are
        // the Configuration table's
        t.refused = None;
        t.variables[0].varies = true;
        t.focus_entry();
        assert!(t.entry.is_none(), "nothing opens to type in");
        assert_eq!(
            t.refused_note().as_deref(),
            Some("depth is different in each configuration. Change it in the Configuration table.")
        );
        assert!(!t.escape(), "Esc drops the note, the tool stays");
        assert_eq!(t.refused, None);
        t.variables[0].varies = false;
        t.drag_begin(0.0);
        assert_eq!(t.bound(), Some("=depth/2"), "a drag leaves it bound");
        assert_eq!(t.value, 6.0);
        assert_eq!(t.take_requests(), [], "nothing was sent");
        // Unlink: it keeps what it comes to and is typed in again
        t.built(&result("Pad", Operation::Add));
        assert!(t.unlink(0));
        assert_eq!(t.bound(), None);
        assert_eq!(t.value, 6.0);
        match t.take_requests().last() {
            Some(Request::Call { expressions, .. }) => assert!(expressions.is_empty()),
            other => panic!("{other:?}"),
        }
        // a name that is not a variable stays, with why
        for c in "=nope".chars() {
            t.type_char(c);
        }
        assert!(!t.tab());
        assert!(
            t.error
                .as_ref()
                .map(|e| e.english())
                .as_deref()
                .unwrap()
                .contains("nope")
        );
        t.escape();
    }

    #[test]
    fn clicking_the_value_selects_it_for_typing_over() {
        let mut t = FeatureTool::start(
            ToolKind::Fillet,
            "Body".into(),
            Target::Edges(vec![]),
            -1.5,
            DVec3::ZERO,
            DVec3::X,
        );
        fillet_on(
            &mut t,
            &edge_refs(&"Body".into(), &[ElementName("Edge3".into())]),
        );
        t.rebuild();
        t.take_requests();
        t.focus_entry();
        assert_eq!(t.entry.as_ref().map(|f| f.text()), Some("1.5"));
        // Enter with it untouched changes nothing: the chamfer stays one,
        // nothing sent again. OK waits for the build that is out and keeps
        // it once it is whole.
        assert!(!t.accept(), "its first build is out");
        assert_eq!(t.value, -1.5);
        assert_eq!(t.take_requests(), [], "nothing changed");
        t.built(&result("Fillet", Operation::Add));
        assert!(t.ready_to_finish());
        let mut t = tool();
        t.focus_entry();
        assert!(t.type_char('7'));
        let text = |t: &FeatureTool| t.entry.as_ref().map(|f| f.text().to_owned());
        assert_eq!(text(&t).as_deref(), Some("7"), "the first key replaces it");
        assert!(t.type_char('5'));
        assert_eq!(text(&t).as_deref(), Some("75"));
        // a click in the field typed in keeps the typing, its caret put
        // where the click lands
        t.focus_entry();
        assert_eq!(text(&t).as_deref(), Some("75"));
        t.entry.as_mut().unwrap().select_all();
        assert!(t.backspace());
        assert_eq!(text(&t).as_deref(), Some(""));
    }

    /// A letter typed over the selected value is the
    /// field's (a variable's name, a unit), never a key of the keymap's
    /// (P hid the planes, S opened a sketch); with no field open a letter
    /// is a key, and only what starts a value opens one.
    #[test]
    fn a_letter_over_the_selected_value_is_the_fields() {
        let text = |t: &FeatureTool| t.entry.as_ref().map(|f| f.text().to_owned());
        let mut t = tool();
        t.built(&result("Pad", Operation::Add));
        assert!(!t.type_char('p'), "no field open: P is a key");
        assert_eq!(text(&t), None);
        t.focus_entry();
        assert!(t.type_char('p'), "the field takes it");
        assert_eq!(text(&t).as_deref(), Some("p"), "over the value");
        assert!(!t.escape(), "Esc drops the text, the tool stays");
        assert_eq!(text(&t), None);
        // a value with its unit
        t.focus_entry();
        for c in "25mm".chars() {
            assert!(t.type_char(c), "{c}");
        }
        assert_eq!(text(&t).as_deref(), Some("25mm"));
        t.take_requests();
        // OK takes the value, then waits for its build
        assert!(!t.accept());
        assert_eq!(t.value, 25.0);
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        assert!(t.ready_to_finish());
    }

    /// An extrude that cuts, forced or as
    /// built, is Extruded Cut's; a surface one never is.
    #[test]
    fn an_extrude_that_cuts_is_extruded_cuts() {
        let mut t = tool();
        assert!(!t.cuts_by_extrude(), "Auto, nothing built");
        t.built(&result("Pad", Operation::Add));
        assert!(!t.cuts_by_extrude());
        t.built(&result("Pocket", Operation::Cut));
        assert!(t.cuts_by_extrude(), "dragged into the material");
        t.built(&result("Pad", Operation::Add));
        t.force(Operation::Cut);
        assert!(t.cuts_by_extrude(), "W");
        t.force(Operation::Cut);
        t.built(&result("Pad", Operation::Add));
        assert!(!t.cuts_by_extrude(), "back to Auto, adding");
        t.set_surface(true);
        assert!(!t.cuts_by_extrude(), "a surface");
    }

    #[test]
    fn edits_preview_rolled_back_unless_the_final_part_is_asked_for() {
        let mut t = tool();
        t.built(&result("Pad", Operation::Add));
        t.take_requests();
        let scope = |t: &mut FeatureTool| match &t.take_requests()[..] {
            [Request::Call { scope, .. }] => *scope,
            other => panic!("{other:?}"),
        };
        t.set_value(4.0);
        assert_eq!(scope(&mut t), Scope::Feature, "rolled back by default");
        t.built(&result("Pad", Operation::Add));
        t.set_final(true);
        assert_eq!(scope(&mut t), Scope::All, "the final part, rebuilt at once");
        // A full rebuild over the limit: drags preview rolled back, the
        // final part follows on release.
        t.timed(Scope::All, SLOW_REBUILD_MS + 50);
        t.built(&result("Pad", Operation::Add));
        t.drag_begin(0.0);
        t.drag_to(2.0, 0.0);
        assert_eq!(scope(&mut t), Scope::Feature);
        t.built(&result("Pad", Operation::Add));
        t.drag_end();
        assert_eq!(scope(&mut t), Scope::All);
    }

    /// A region of the sketch, clicked into an extrude's profile box (out
    /// again when it is in).
    fn click_region(t: &mut FeatureTool, n: usize, at: [f64; 2]) {
        let pick = cad_tools::Pick::new(
            cad_tools::Element::Region,
            "Sketch",
            format!("Region{n}").as_str(),
        )
        .on("Sketch")
        .inside(at);
        let o = crate::tool_bind::options_of(t);
        t.contract.as_mut().unwrap().toggle(&o, "profile", pick);
        crate::tool_bind::sync(t);
        t.rebuild();
    }

    #[test]
    fn an_extrudes_regions_go_in_and_out_from_the_whole_sketch() {
        // A sketch extruded whole, then narrowed to regions:
        // on its contract its profile's box takes a sketch, its regions, a
        // flat face or curves, as it started
        let mut t = tool();
        assert_eq!(t.view_takes(), crate::picks::Picks::PROFILE_CURVES);
        assert_eq!(t.sketch(), Some(&ObjectName::from("Sketch")));
        t.built(&result("Pad", Operation::Add));
        t.take_requests();
        let regions = |reqs: &[Request]| match reqs.last() {
            Some(Request::Call { call, .. }) => call
                .input("profile")
                .iter()
                .filter_map(|p| p.inside)
                .collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        };
        click_region(&mut t, 1, [1.0, 2.0]);
        assert_eq!(regions(&t.take_requests()), vec![[1.0, 2.0]]);
        t.built(&result("Pad", Operation::Add));
        click_region(&mut t, 2, [5.0, 5.0]);
        assert_eq!(regions(&t.take_requests()), vec![[1.0, 2.0], [5.0, 5.0]]);
        t.built(&result("Pad", Operation::Add));
        click_region(&mut t, 1, [1.0, 2.0]);
        assert_eq!(regions(&t.take_requests()), vec![[5.0, 5.0]]);
        t.built(&result("Pad", Operation::Add));
        // Regions its sketch lost are listed until dropped, never sent.
        let lost = cad_tools::Pick::new(cad_tools::Element::Region, "Sketch", "LostRegion1")
            .on("Sketch")
            .inside([90.0, 90.0]);
        let on = t.contract.as_mut().unwrap();
        on.lost
            .push((lost.at.clone(), crate::picks::lost("missing")));
        on.inputs.put("profile", lost);
        crate::tool_bind::sync(&mut t);
        assert_eq!(t.lost, vec![[90.0, 90.0]]);
        t.rebuild();
        assert_eq!(regions(&t.take_requests()), vec![[5.0, 5.0]]);
        // Extruding a face picks nothing more.
        let mut face = tool();
        face.target = Target::Face(ElementRef {
            object: "Body".into(),
            element: ElementName("Face1".into()),
        });
        face.contract = None;
        assert_eq!(face.view_takes(), crate::picks::Picks::NONE);
    }

    #[test]
    fn a_sketch_of_several_regions_waits_for_them_to_be_picked() {
        // The whole of a busy sketch is never extruded unasked; busy
        // when its curves cross, touch or stay open
        // (`tool_bind::ambiguous`).
        let mut t = FeatureTool::start_with(
            ToolKind::Extrude,
            "Body".into(),
            Target::Sketch("Sketch".into(), vec![]),
            10.0,
            DVec3::ZERO,
            DVec3::Z,
            true,
        );
        on_extrude(&mut t, "Sketch");
        t.rebuild();
        assert!(t.take_requests().is_empty(), "nothing builds");
        assert!(t.waiting_for_regions() && !t.has_handle());
        t.set_value(12.0);
        assert!(t.take_requests().is_empty(), "nor on a new distance");
        assert!(!t.accept(), "nor finishes");
        assert!(t.error.is_some());
        click_region(&mut t, 1, [1.0, 2.0]);
        assert!(matches!(
            &t.take_requests()[..],
            [Request::Begin { .. }, Request::Call { feature: None, .. }]
        ));
        assert!(t.has_handle());
        t.built(&result("Pad", Operation::Add));
        // The last one out: waiting again, and it cannot finish so.
        click_region(&mut t, 1, [1.0, 2.0]);
        assert!(t.take_requests().is_empty());
        assert!(!t.accept());
    }

    /// A knit opened on a surface whose feature was deleted:
    /// listed missing where it was given, named as the kernel last knew
    /// it; a click on another surface builds without it.
    #[test]
    fn a_knits_lost_surface_is_dropped_by_the_next_build() {
        use cad_protocol::methods::feature::LOST_MISSING;
        let mut t = FeatureTool::edit_call(
            ToolKind::Knit,
            "Part".into(),
            DVec3::ZERO,
            DVec3::Z,
            "Knit".into(),
            "Knit1".into(),
        );
        contract_on(
            &mut t,
            "surfaces",
            vec![body_pick("Loft"), body_pick("Loft001")],
        );
        t.gone = vec![PlacedRef {
            element: ElementRef {
                object: "Loft001".into(),
                element: ElementName(String::new()),
            },
            points: vec![],
            problem: Some(cad_words::Text::verbatim(LOST_MISSING)),
            label: Some("Surface-Loft2".into()),
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        }];
        assert_eq!(
            t.gone_object(&"Loft001".into()).as_deref(),
            Some(LOST_MISSING)
        );
        assert_eq!(
            t.gone_label(&"Loft001".into()).as_deref(),
            Some("Surface-Loft2")
        );
        assert!(t.take_requests().is_empty(), "looking changes nothing");
        click_in(&mut t, "surfaces", body_pick("Extrude"));
        let reqs = t.take_requests();
        assert!(
            matches!(&reqs[..], [Request::Begin { .. }, Request::Call { feature: Some(_), call, .. }]
                if objects(call, "surfaces") == ["Loft", "Extrude"]),
            "{reqs:?}"
        );
        assert!(t.gone.is_empty());
    }

    /// A loft's missing guide is dropped by the next build, as any tool's pick:
    /// only a profile is waited for.
    #[test]
    fn a_lofts_lost_guide_is_dropped_by_the_next_build() {
        let guide = ElementRef {
            object: "Part".into(),
            element: ElementName("LostEdge1f".into()),
        };
        let mut t = FeatureTool::edit_call(
            ToolKind::Loft,
            "Part".into(),
            DVec3::ZERO,
            DVec3::Z,
            "Loft".into(),
            "Loft1".into(),
        );
        contract_on(&mut t, "profiles", vec![whole("Bottom"), whole("Top")]);
        let on = t.contract.as_mut().unwrap();
        on.inputs.put("guides", edge_pick(&guide));
        t.gone = vec![PlacedRef {
            element: guide,
            points: vec![],
            problem: None,
            label: Some("Edge".into()),
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        }];
        click_in(&mut t, "profiles", whole("Middle"));
        let reqs = t.take_requests();
        assert!(
            matches!(&reqs[..], [Request::Begin { .. }, Request::Call { call, .. }]
                if objects(call, "profiles") == ["Bottom", "Top", "Middle"]
                    && call.input("guides").is_empty()),
            "{reqs:?}"
        );
        assert!(t.gone.is_empty());
    }

    #[test]
    fn a_fillets_edges_go_in_and_out_and_lost_ones_are_dropped() {
        let edge = |o: &str, e: &str| ElementRef {
            object: o.into(),
            element: ElementName(e.into()),
        };
        let mut t = FeatureTool::edit_call(
            ToolKind::Fillet,
            "Body".into(),
            DVec3::ZERO,
            DVec3::X,
            "Fillet".into(),
            "Fillet1".into(),
        );
        t.value = 2.0;
        fillet_on(&mut t, &[edge("Pocket", "Edge4")]);
        t.missing = vec![vec![[0.0; 3], [0.0, 0.0, 1.0]]];
        assert!(t.take_requests().is_empty(), "looking changes nothing");
        // A click on an edge of what it builds on adds it, and builds.
        click_edge(&mut t, &edge("Pocket", "Edge7"));
        let reqs = t.take_requests();
        assert!(matches!(
            &reqs[..],
            [Request::Begin { .. }, Request::Call { feature: Some(f), call, .. }]
                if f.as_str() == "Fillet" && call.input("edges").len() == 2
        ));
        assert!(
            t.missing.is_empty(),
            "a build drops the edges that are gone"
        );
        // The kernel's names for them replace the ones sent.
        let mut built = result("Fillet", Operation::Add);
        built.refs = vec![
            PlacedRef {
                element: edge("Pocket", "Edge4"),
                points: vec![[0.0; 3], [0.0, 0.0, 4.0]],
                problem: None,
                label: None,
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            },
            PlacedRef {
                element: edge("Pocket", "Edge7"),
                points: vec![],
                problem: Some(cad_words::Text::verbatim("does not fit")),
                label: None,
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            },
        ];
        t.built(&built);
        assert_eq!(
            t.points_of(&edge("Pocket", "Edge4")).map(|p| p.len()),
            Some(2)
        );
        // Clicking it again takes it out; the last one cannot go.
        click_edge(&mut t, &edge("Pocket", "Edge7"));
        assert!(matches!(&t.target, Target::Edges(e) if e.len() == 1));
        assert_eq!(
            last_call(&t.take_requests()).map(|c| c.input("edges").len()),
            Some(1)
        );
        t.built(&result("Fillet", Operation::Add));
        t.take_requests();
        click_edge(&mut t, &edge("Pocket", "Edge4"));
        assert!(t.take_requests().is_empty());
        // Waiting for an edge again: it cannot finish so.
        assert!(t.waiting());
        assert!(!t.accept());
    }

    #[test]
    fn tools_started_with_nothing_wait_for_their_input() {
        // A fillet with no edges, an extrude with nothing.
        let mut fillet = FeatureTool::start(
            ToolKind::Fillet,
            "Body".into(),
            Target::Edges(vec![]),
            2.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        assert!(fillet.take_requests().is_empty() && !fillet.has_handle());
        // on its contract, as the app starts it: its edges' box
        let o = crate::tool_bind::options_of(&fillet);
        fillet.contract = Some(crate::tool_model::OnContract::new(&cad_tools::FILLET, &o));
        assert_eq!(fillet.view_takes(), crate::picks::Picks::FACE_EDGES);
        assert_eq!(
            fillet.waiting_for().map(|m| m.english()),
            Some("Select the edges to round, or a face to round all its edges")
        );
        assert!(!fillet.accept());
        click_edge(
            &mut fillet,
            &ElementRef {
                object: "Pad".into(),
                element: ElementName("Edge3".into()),
            },
        );
        assert!(matches!(
            &fillet.take_requests()[..],
            [Request::Begin { .. }, Request::Call { feature: None, .. }]
        ));
        let mut extrude = FeatureTool::start(
            ToolKind::Extrude,
            "Body".into(),
            Target::Pending,
            10.0,
            DVec3::ZERO,
            DVec3::Z,
        );
        assert!(extrude.take_requests().is_empty() && !extrude.has_handle());
        // on its contract, as the app starts it: its profile's box
        let o = crate::tool_bind::options_of(&extrude);
        extrude.contract = Some(crate::tool_model::OnContract::new(&cad_tools::EXTRUDE, &o));
        assert_eq!(extrude.view_takes(), crate::picks::Picks::PROFILE_CURVES);
        assert_eq!(
            extrude.waiting_for().map(|m| m.english()),
            Some("Select a sketch, a sketch region, a flat face or curves")
        );
        extrude.set_value(12.0);
        extrude.force(Operation::Cut);
        assert!(extrude.take_requests().is_empty(), "nothing to build yet");
        assert!(!extrude.accept());
    }

    fn start(kind: ToolKind, target: Target) -> FeatureTool {
        FeatureTool::start(kind, "Part".into(), target, 0.0, DVec3::ZERO, DVec3::Z)
    }

    /// A loft on its contract: a click into its
    /// profiles' box, its fields following and a build going out, as the
    /// app does (`AppState::contract_edited`).
    fn loft_click(t: &mut FeatureTool, pick: cad_tools::Pick) {
        let o = crate::tool_bind::options_of(t);
        if let Some(on) = t.contract.as_mut() {
            on.toggle(&o, "profiles", pick);
        }
        crate::tool_bind::sync(t);
        t.rebuild();
    }

    fn loft() -> FeatureTool {
        let mut t = start(ToolKind::Loft, Target::Profiles(vec![]));
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(&cad_tools::LOFT, &o));
        t
    }

    fn whole(name: &str) -> cad_tools::Pick {
        cad_tools::Pick::whole(cad_tools::Element::Sketch, name)
    }

    fn region_of(name: &str, n: usize, at: [f64; 2]) -> cad_tools::Pick {
        cad_tools::Pick::new(cad_tools::Element::Region, name, format!("Region{n}"))
            .on(name)
            .inside(at)
    }

    #[test]
    fn a_loft_builds_once_it_has_two_profiles() {
        let mut t = loft();
        assert!(t.take_requests().is_empty());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select two or more curves, regions, faces or chains of edges")
        );
        loft_click(&mut t, whole("Bottom"));
        assert!(t.take_requests().is_empty(), "one profile is not a loft");
        loft_click(&mut t, whole("Top"));
        let reqs = t.take_requests();
        assert!(matches!(
            &reqs[..],
            [Request::Begin { label }, Request::Call { feature: None, call, .. }]
                if label == "Loft" && call.input("profiles").len() == 2
                    && call.choice("result") == Some("solid")
        ));
        assert!(!t.has_handle(), "nothing to drag");
        t.built(&result("Loft", Operation::Add));
        // U: a surface instead
        t.set_surface(true);
        assert!(matches!(
            t.take_requests().last(),
            Some(Request::Call { call, .. }) if call.choice("result") == Some("surface")
        ));
        assert_eq!(t.result_name(), "Surface-Loft");
        // the bottom clicked again goes; a region of the top replaces it
        t.built(&result("Loft", Operation::Add));
        loft_click(&mut t, whole("Bottom"));
        assert!(t.take_requests().is_empty(), "back to waiting for a second");
        loft_click(&mut t, region_of("Top", 1, [1.0, 1.0]));
        assert!(matches!(&t.target, Target::Profiles(p) if p.len() == 1));
        assert!(!t.accept(), "a loft of one cannot be kept");
    }

    /// Regions of one sketch picked into a loft are one profile in its
    /// spec, where its first is; dragged to another place
    /// in the box, the profiles' order follows.
    #[test]
    fn a_lofts_regions_of_one_sketch_go_together_and_rows_reorder_it() {
        let mut t = loft();
        loft_click(&mut t, region_of("Bottom", 1, [-1.0, 0.0]));
        loft_click(&mut t, whole("Top"));
        loft_click(&mut t, region_of("Bottom", 2, [1.0, 0.0]));
        let order = |t: &FeatureTool| match &t.target {
            Target::Profiles(p) => p
                .iter()
                .map(|p| match p {
                    Profile::Sketch { sketch, regions } => format!("{sketch}{}", regions.len()),
                    Profile::Face(f) => f.element.to_string(),
                    Profile::Curve(c) => c.curve.element.to_string(),
                })
                .collect::<Vec<_>>(),
            _ => vec![],
        };
        assert_eq!(order(&t), ["Bottom2", "Top0"], "one profile of two regions");
        let o = crate::tool_bind::options_of(&t);
        assert!(
            t.contract
                .as_mut()
                .is_some_and(|on| on.move_pick(&o, "profiles", 1, 1, 0))
        );
        crate::tool_bind::sync(&mut t);
        assert_eq!(order(&t), ["Top0", "Bottom2"]);
    }

    #[test]
    fn a_boundary_picks_its_curves_in_two_directions() {
        // on its contract, as the app starts it: a
        // click routed into the box clicks go into, its fields following
        let edge = |e: &str| cad_tools::Pick::new(cad_tools::Element::Edge(None), "Extrude", e);
        let mut t = start(
            ToolKind::Boundary,
            Target::Directions(Directions::default()),
        );
        let o = crate::tool_bind::options_of(&t);
        t.contract = Some(crate::tool_model::OnContract::new(&cad_tools::BOUNDARY, &o));
        let click = |t: &mut FeatureTool, e: &str| {
            let o = crate::tool_bind::options_of(t);
            if let Some(on) = t.contract.as_mut() {
                let input = on.active_now(&o).map(|i| i.id).unwrap_or("first");
                on.toggle(&o, input, edge(e));
            }
            crate::tool_bind::sync(t);
            t.rebuild();
        };
        assert!(t.waiting());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select the curves that run in Direction 1")
        );
        click(&mut t, "Edge1");
        assert!(t.take_requests().is_empty(), "one curve builds nothing");
        assert!(t.tab(), "Tab: Direction 2");
        click(&mut t, "Edge2");
        assert!(matches!(
            t.take_requests().last(),
            Some(Request::Call { feature: None, call, .. })
                if call.input("first").len() == 1 && call.input("second").len() == 1
        ));
        t.built(&result("Boundary", Operation::Add));
        // a curve clicked again comes out of its direction
        click(&mut t, "Edge2");
        let Target::Directions(d) = &t.target else {
            panic!("directions")
        };
        assert!(d.second.is_empty() && !d.ready());
        assert_eq!(
            t.waiting_for().map(|m| m.english()),
            Some("Select another curve, or Tab for the other direction"),
            "one direction alone needs two"
        );
        click(&mut t, "Edge3");
        assert!(t.tab(), "Tab: Direction 1");
        click(&mut t, "Edge4");
        let Target::Directions(d) = &t.target else {
            panic!("directions")
        };
        assert_eq!((d.first.len(), d.second.len()), (2, 1));
        t.built(&result("Boundary", Operation::Add));
        t.built(&result("Boundary", Operation::Add));
        t.take_requests();
        // each model edge its own contact (`feature.pick_option`)
        let o = crate::tool_bind::options_of(&t);
        assert!(
            t.contract
                .as_mut()
                .is_some_and(|on| on.set_each(&o, "first", 0, "tangent"))
        );
        crate::tool_bind::sync(&mut t);
        t.rebuild();
        assert!(matches!(
            t.take_requests().last(),
            Some(Request::Call { call, .. })
                if call.input("first")[0].choice.as_deref() == Some("tangent")
        ));
        t.built(&result("Boundary", Operation::Add));
        // a row dragged up its direction (`feature.move_pick`)
        assert!(
            t.contract
                .as_mut()
                .is_some_and(|on| on.move_pick(&o, "first", 1, 1, 0))
        );
        crate::tool_bind::sync(&mut t);
        let Target::Directions(d) = &t.target else {
            panic!("directions")
        };
        assert_eq!(d.first[0].curve.element.as_str(), "Edge4", "moved up");
        assert_eq!(d.first[1].contact, Contact::Tangent, "its contact with it");
    }

    /// Picked before the tool: a loop's opposite sides become its two
    /// directions; anything else goes to Direction 1 in order.
    #[test]
    fn picked_curves_split_into_directions_when_they_loop() {
        let edge = |e: &str| ElementRef {
            object: "Part".into(),
            element: ElementName(e.into()),
        };
        let p = |x: f64, y: f64| DVec3::new(x, y, 0.0);
        // a square's sides, picked out of order and one reversed
        let ends = [
            Some([p(0., 0.), p(1., 0.)]),
            Some([p(1., 1.), p(0., 1.)]),
            Some([p(0., 1.), p(0., 0.)]),
            Some([p(1., 1.), p(1., 0.)]),
        ];
        let curves: Vec<ElementRef> = ["E1", "E2", "E3", "E4"].map(edge).to_vec();
        let d = Directions::from_picks(curves.clone(), &ends);
        let names = |l: &Vec<BoundaryCurve>| -> Vec<String> {
            l.iter().map(|c| c.curve.element.0.clone()).collect()
        };
        assert_eq!(names(&d.first), ["E1", "E2"]);
        assert_eq!(names(&d.second), ["E4", "E3"]);
        assert!(d.takes_fill());
        // not a loop: all Direction 1, as picked
        let open = [ends[0], ends[1], None, ends[3]];
        let d = Directions::from_picks(curves, &open);
        assert_eq!(names(&d.first), ["E1", "E2", "E3", "E4"]);
        assert!(d.second.is_empty() && !d.takes_fill());
    }

    /// A Velar on its contract, as the app starts it, its edges picked on
    /// "Extrude"; its first build out and taken.
    fn velar_on(edges: &[&str]) -> FeatureTool {
        let mut t = start(ToolKind::Velar, Target::Edges(vec![]));
        contract_on(
            &mut t,
            "edges",
            edges.iter().map(|e| velar_edge(e)).collect(),
        );
        t.rebuild();
        t.take_requests();
        t
    }

    fn velar_edge(e: &str) -> cad_tools::Pick {
        cad_tools::Pick::new(cad_tools::Element::Edge(None), "Extrude", e)
    }

    /// How each edge of a fill's call meets the face beside it.
    fn contacts_of(call: &ToolCall) -> Vec<Contact> {
        call.input("edges")
            .iter()
            .map(|p| match p.choice.as_deref() {
                Some("tangent") => Contact::Tangent,
                Some("curvature") => Contact::Curvature,
                _ => Contact::Contact,
            })
            .collect()
    }

    fn contacts(t: &FeatureTool) -> Vec<Contact> {
        contacts_of(&crate::tool_bind::call_of(t).expect("a call"))
    }

    #[test]
    fn a_fill_asks_every_edge_to_meet_as_set() {
        let mut t = velar_on(&["Edge1"]);
        t.built(&result("Velar", Operation::Add));
        assert!(crate::tool_bind::set_option(
            &mut t,
            &serde_json::json!({"contact": "tangent"})
        ));
        assert!(matches!(
            t.take_requests().last(),
            Some(Request::Call { call, .. })
                if call.tool == "feature.velar"
                    && contacts_of(call).iter().all(|c| *c == Contact::Tangent)
        ));
    }

    #[test]
    fn a_fill_meets_each_edge_as_set_for_it() {
        use Contact::{Contact as C, Curvature as K, Tangent as T};
        let set = |t: &mut FeatureTool, args: serde_json::Value| {
            assert!(crate::tool_bind::set_option(t, &args));
        };
        let mut t = velar_on(&["Edge1", "Edge2", "Edge3"]);
        t.built(&result("Velar", Operation::Add));
        set(&mut t, serde_json::json!({"contact": "tangent", "edge": 1}));
        assert!(matches!(
            t.take_requests().last(),
            Some(Request::Call { call, .. }) if contacts_of(call) == [C, T, C]
        ));
        assert_eq!(t.common_contact(), None, "they differ: none for them all");
        // a new edge meets in contact; one taken out leaves the others theirs
        t.built(&result("Velar", Operation::Add));
        click_in(&mut t, "edges", velar_edge("Edge4"));
        assert_eq!(contacts(&t), [C, T, C, C]);
        t.built(&result("Velar", Operation::Add));
        click_in(&mut t, "edges", velar_edge("Edge1"));
        assert_eq!(contacts(&t), [T, C, C]);
        // the choice for them all sets every edge
        set(&mut t, serde_json::json!({"contact": "curvature"}));
        assert_eq!(contacts(&t), [K, K, K]);
        assert_eq!(t.common_contact(), Some(K));
        // set alike one by one, they are one choice again
        let mut t = velar_on(&["Edge1", "Edge2"]);
        set(&mut t, serde_json::json!({"contact": "tangent", "edge": 0}));
        set(&mut t, serde_json::json!({"contact": "tangent", "edge": 1}));
        assert_eq!(t.common_contact(), Some(T));
        // an edge past the last is nothing to set
        crate::tool_bind::set_option(
            &mut t,
            &serde_json::json!({"contact": "curvature", "edge": 7}),
        );
        assert_eq!(contacts(&t), [T, T]);
    }

    #[test]
    fn a_fill_reopened_keeps_each_edges_contact() {
        let edge = |e: &str, c: Option<&str>| cad_protocol::methods::feature::PickRef {
            choice: c.map(str::to_owned),
            ..cad_protocol::methods::feature::PickRef::of(ObjectName::from("Extrude"), e)
        };
        let call = ToolCall::of(&cad_tools::VELAR).with_picks(
            "edges",
            [
                edge("Edge1", Some("tangent")),
                edge("Edge2", None),
                edge("Edge3", Some("curvature")),
            ],
        );
        let mut t = FeatureTool::edit_call(
            ToolKind::Velar,
            "Part".into(),
            DVec3::ZERO,
            DVec3::Z,
            "Velar".into(),
            "Velar1".into(),
        );
        let d =
            crate::app_state::OpenDocument::new(cad_core::ids::DocId(1), DocumentState::default());
        crate::tool_bind::open_call(&d, &mut t, &call);
        assert!(t.take_requests().is_empty(), "looking changes nothing");
        use Contact::{Contact as C, Curvature as K, Tangent as T};
        assert_eq!(contacts(&t), [T, C, K]);
        assert_eq!(t.common_contact(), None);
        // its edges named afresh by the build keep their own
        let mut built = result("Velar", Operation::Add);
        built.refs = ["Edge7", "Edge8", "Edge9"]
            .map(|e| PlacedRef {
                element: ElementRef {
                    object: "Extrude".into(),
                    element: ElementName(e.into()),
                },
                points: vec![],
                problem: None,
                label: None,
                body: None,
                met: None,
                joined: false,
                section: None,
                tension: None,
            })
            .to_vec();
        t.built(&built);
        let again = crate::tool_bind::call_of(&t).unwrap();
        let named: Vec<&str> = again
            .input("edges")
            .iter()
            .map(|p| p.element.as_str())
            .collect();
        assert_eq!(named, ["Edge7", "Edge8", "Edge9"]);
        assert_eq!(contacts_of(&again), [T, C, K]);
    }

    #[test]
    fn velar_is_a_fill_velarium_solves() {
        let mut t = velar_on(&["Edge1"]);
        assert_eq!(t.view_takes(), crate::picks::Picks::CURVES);
        t.built(&result("Velar", Operation::Add));
        assert!(crate::tool_bind::set_option(
            &mut t,
            &serde_json::json!({"contact": "tangent"})
        ));
        assert!(matches!(
            t.take_requests().last(),
            Some(Request::Call { call, .. })
                if call.tool == "feature.velar"
                    && contacts_of(call).iter().all(|c| *c == Contact::Tangent)
        ));
        assert_eq!((t.kind.title(), t.result_name()), ("Velar Fill", "Velar"));
    }

    #[test]
    fn a_knit_builds_as_it_is_picked_and_says_where_it_is_open() {
        let mut t = start(ToolKind::Knit, Target::Bodies(vec![]));
        contract_on(&mut t, "surfaces", vec![]);
        assert!(
            t.take_requests().is_empty(),
            "nothing picked: nothing built"
        );
        click_in(&mut t, "surfaces", body_pick("Extrude"));
        assert!(matches!(
            &t.take_requests()[..],
            [Request::Begin { .. }, Request::Call { feature: None, call, .. }]
                if objects(call, "surfaces") == ["Extrude"]
                    && call.choice("knit_result") == Some("surface")
        ));
        assert_eq!(t.knit_closed(), None, "until it has built");
        // built open: its open edges kept, to draw
        let mut open = result("Knit", Operation::Add);
        open.refs = vec![PlacedRef {
            element: ElementRef {
                object: "Knit".into(),
                element: ElementName("Edge1".into()),
            },
            points: vec![[0.0; 3], [1.0, 0.0, 0.0]],
            problem: None,
            label: None,
            body: None,
            met: None,
            joined: false,
            section: None,
            tension: None,
        }];
        t.built(&open);
        assert_eq!((t.placed.len(), t.knit_closed()), (1, Some(false)));
        // another surface: an update at once
        click_in(&mut t, "surfaces", body_pick("Fill"));
        assert!(matches!(
            &t.take_requests()[..],
            [Request::Call { feature: Some(_), call, .. }] if call.input("surfaces").len() == 2
        ));
        t.built(&result("Knit", Operation::Add));
        assert_eq!(t.knit_closed(), Some(true));
        // a solid asked of what does not close: refused, it stays open to
        // say why, and Enter keeps nothing until it builds again
        t.set_solid(true);
        t.take_requests();
        t.build_failed(
            cad_words::Text::verbatim("These surfaces do not enclose a volume"),
            None,
        );
        assert!(!t.accept());
        t.set_solid(false);
        t.take_requests();
        t.built(&result("Knit", Operation::Add));
        assert!(t.accept());
        assert!(t.finishing_with_commit());
    }

    #[test]
    fn a_plane_waits_for_what_it_offsets_from() {
        let mut t = FeatureTool::start_plane("Part".into());
        assert!(t.take_requests().is_empty());
        assert!(!t.has_handle());
        contract_on(
            &mut t,
            "refs",
            vec![cad_tools::Pick::whole(
                cad_tools::Element::Plane,
                "XY_Plane",
            )],
        );
        assert!(!t.waiting());
        t.rebuild();
        assert!(matches!(
            t.take_requests().as_slice(),
            [Request::Begin { .. }, Request::Call { call, .. }]
                if call.choice("plane_method") == Some("offset") && call.param("offset") == Some(20.0)
        ));
    }

    #[test]
    fn extrude_makes_a_surface_on_u() {
        let mut t = tool();
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        t.set_surface(true);
        assert!(matches!(
            t.take_requests().last(),
            Some(Request::Call { call, .. }) if call.choice("result") == Some("surface")
        ));
        assert_eq!(t.result_name(), "Surface-Extrude");
    }

    /// Merge result: on by default, sent with the spec;
    /// offered only while it adds a solid; an edit opens as it was made.
    #[test]
    fn merge_result_goes_with_the_call_while_it_adds_a_solid() {
        let mut t = tool();
        let merges =
            |c: &cad_protocol::methods::feature::ToolCall| c.is_on(&cad_tools::EXTRUDE, "merge");
        assert!(
            t.merge && merges(&crate::tool_bind::call_of(&t).unwrap()),
            "on by default"
        );
        t.take_requests();
        t.built(&result("Pad", Operation::Add));
        assert!(t.adds_solid());
        t.set_merge(false);
        let sent = t.take_requests();
        let Some(Request::Call { call, .. }) = sent.last() else {
            panic!("an update: {sent:?}");
        };
        assert!(!merges(call));
        t.built(&result("Pad", Operation::Cut));
        assert!(!t.adds_solid(), "cutting: nothing to merge");
        t.built(&result("Pad", Operation::Add));
        t.set_surface(true);
        assert!(!t.adds_solid(), "a surface: nothing to merge");
        let mut edited = FeatureTool::edit_call(
            ToolKind::Loft,
            "Body".into(),
            DVec3::ZERO,
            DVec3::Z,
            "Loft".into(),
            "Loft1".into(),
        );
        let d =
            crate::app_state::OpenDocument::new(cad_core::ids::DocId(1), DocumentState::default());
        crate::tool_bind::open_call(
            &d,
            &mut edited,
            &ToolCall::of(&cad_tools::LOFT)
                .with_choice("operation", "add")
                .with_switch("merge", false),
        );
        assert!(!edited.merge && edited.adds_solid());
    }
}

#[cfg(test)]
mod plane_tests {
    use super::*;

    fn r(element: &str) -> ElementRef {
        ElementRef {
            object: if element.is_empty() {
                "XY_Plane"
            } else {
                "Part"
            }
            .into(),
            element: ElementName(element.into()),
        }
    }

    /// What is picked says how the plane goes, as Plane infers it;
    /// the user can pick another method that fits.
    #[test]
    fn the_references_say_how_a_plane_goes() {
        let kinds = |refs: &[&str]| {
            plane_kinds(
                &refs.iter().map(|e| r(e)).collect::<Vec<_>>(),
                &HashMap::new(),
            )
        };
        assert_eq!(infer_plane(&kinds(&[""])), Some(PlaneMethod::Offset));
        assert_eq!(
            infer_plane(&kinds(&["Face3", "Edge2"])),
            Some(PlaneMethod::Angle)
        );
        assert_eq!(
            infer_plane(&kinds(&["Vertex1", "Vertex2", "Vertex5"])),
            Some(PlaneMethod::ThreePoints)
        );
        assert_eq!(
            infer_plane(&kinds(&["", "Vertex4"])),
            Some(PlaneMethod::ParallelThrough)
        );
        assert_eq!(
            infer_plane(&kinds(&["Face1", "Face2"])),
            Some(PlaneMethod::MidPlane)
        );
        assert_eq!(
            infer_plane(&kinds(&["Geo0"])),
            Some(PlaneMethod::NormalToCurve)
        );
        assert_eq!(
            infer_plane(&kinds(&["Edge1", "Vertex3"])),
            Some(PlaneMethod::LineAndPoint)
        );
        assert!(plane_fits(
            PlaneMethod::NormalToCurve,
            &kinds(&["Edge1", "Vertex3"])
        ));
        assert!(plane_fits(
            PlaneMethod::Tangent,
            &kinds(&["Face4", "Vertex3"])
        ));
        assert_eq!(
            infer_plane(&kinds(&["Vertex1", "Vertex2"])),
            None,
            "one more point"
        );
    }

    /// A sketch's curve and its own end: normal to the
    /// curve there, whichever is picked first; another curve's point,
    /// through the line and it.
    #[test]
    fn a_curve_and_its_end_place_a_plane_normal_to_it() {
        let s = |e: &str| ElementRef {
            object: "Sketch".into(),
            element: ElementName(e.into()),
        };
        assert_eq!(
            plane_kinds(&[s("End2")], &HashMap::new()),
            vec![PlaneRef::Point]
        );
        for refs in [[s("Geo2"), s("End2")], [s("Start2"), s("Geo2")]] {
            assert_eq!(
                infer_plane_of(&refs, &HashMap::new()),
                Some(PlaneMethod::NormalToCurve)
            );
        }
        assert_eq!(
            infer_plane_of(&[s("Geo2"), s("End1")], &HashMap::new()),
            Some(PlaneMethod::LineAndPoint)
        );
        let mut t = FeatureTool::start_plane("Part".into());
        t.set_plane_refs(vec![s("End2")], vec![]);
        t.set_plane_refs(vec![s("End2"), s("Geo2")], vec![]);
        assert_eq!(t.plane_method, PlaneMethod::NormalToCurve);
    }

    /// A reference axis and point, whole objects as a plane is: through the axis and the point, and parallel to a
    /// plane through the point.
    #[test]
    fn a_reference_axis_and_point_place_a_plane() {
        let whole = |o: &str| ElementRef {
            object: o.into(),
            element: ElementName(String::new()),
        };
        let known = HashMap::from([(whole("Point"), PlaneRef::Point)]);
        assert_eq!(
            plane_kinds(&[whole("Point"), whole("XY_Plane")], &known),
            vec![PlaneRef::Point, PlaneRef::Plane]
        );
        let mut t = FeatureTool::start_plane("Part".into());
        t.set_plane_refs(vec![whole("Point")], known.into_iter().collect());
        assert!(t.waiting(), "a point alone places no plane");
        let axis = (whole("Axis"), PlaneRef::Edge);
        t.set_plane_refs(vec![whole("Point"), whole("Axis")], vec![axis]);
        assert_eq!(t.plane_method, PlaneMethod::LineAndPoint);
        assert!(!t.waiting());
        t.set_plane_refs(vec![whole("Point"), whole("XY_Plane")], vec![]);
        assert_eq!(t.plane_method, PlaneMethod::ParallelThrough);
        // a sketch's curve that is no line, and a point at its end:
        // normal to it, never through a line
        let curve = ElementRef {
            object: "Sketch".into(),
            element: ElementName("Geo0".into()),
        };
        let known = vec![(curve.clone(), PlaneRef::Curve)];
        t.set_plane_refs(vec![whole("Point"), curve], known);
        assert_eq!(t.plane_method, PlaneMethod::NormalToCurve);
        assert!(!plane_fits(
            PlaneMethod::LineAndPoint,
            &[PlaneRef::Curve, PlaneRef::Point]
        ));
    }

    #[test]
    fn picks_add_up_and_the_chosen_method_stays_while_it_fits() {
        let mut t = FeatureTool::start_plane("Part".into());
        assert!(t.waiting());
        t.set_plane_refs(vec![r("Edge1")], vec![]);
        assert_eq!(t.plane_method, PlaneMethod::NormalToCurve);
        t.set_plane_refs(vec![r("Edge1"), r("Vertex3")], vec![]);
        assert_eq!(t.plane_method, PlaneMethod::LineAndPoint);
        t.set_plane_method(PlaneMethod::NormalToCurve);
        let _ = t.take_requests();
        // the vertex out and in again: still normal to the curve
        t.set_plane_refs(vec![r("Edge1")], vec![]);
        t.set_plane_refs(vec![r("Edge1"), r("Vertex3")], vec![]);
        assert_eq!(t.plane_method, PlaneMethod::NormalToCurve);
        // an angle takes its own first value
        let mut a = FeatureTool::start_plane("Part".into());
        a.set_plane_refs(vec![r("Face6"), r("Edge2")], vec![]);
        assert_eq!(a.plane_method, PlaneMethod::Angle);
        assert_eq!(a.value, 30.0);
        // on its contract, as the app runs it: built by its call
        let o = crate::tool_bind::options_of(&a);
        let mut on = crate::tool_model::OnContract::new(&cad_tools::REF_PLANE, &o);
        on.inputs.put(
            "refs",
            cad_tools::Pick::new(
                cad_tools::Element::Face(cad_tools::FaceFacts::found_flat(true)),
                "Part",
                "Face6",
            ),
        );
        on.inputs.put(
            "refs",
            cad_tools::Pick::new(cad_tools::Element::Edge(None), "Part", "Edge2"),
        );
        a.contract = Some(on);
        crate::tool_bind::sync(&mut a);
        a.rebuild();
        assert!(matches!(
            a.take_requests().as_slice(),
            [Request::Begin { .. }, Request::Call { call, .. }]
                if call.choice("plane_method") == Some("angle")
                    && call.input("refs").len() == 2
                    && call.param("angle") == Some(30.0)
        ));
    }
}
