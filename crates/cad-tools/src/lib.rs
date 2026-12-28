//! # cad-tools
//!
//! Tool contracts: what every tool in
//! the app takes, declared once. The app draws every tool from its
//! contract and the engine builds every tool from it, so a rule about
//! picking or feedback is written here once and holds for every tool,
//! instead of each tool implementing the same rules again.
//!
//! - **What can be picked** ([`Picks`]): the kinds a click in the view,
//!   the tree or the Outliner may hand an input, some narrowed by a
//!   qualifier (a flat or round face, a straight edge or curve,
//!   construction geometry taken or not), and the named sets inputs name
//!   ([`Picks::PROFILE`], [`Picks::AXIS`]…, listed in [`Picks::NAMED`]),
//!   never one written inline. [`Picks::check`] says whether a set takes
//!   an [`Element`], and when not why, in its qualifier's words
//!   ([`Refusal`]). The engine sends each face's and edge's kind
//!   ([`FaceKind`], [`EdgeKind`]) with the mesh; while it sends none, a
//!   qualifier stays open, but for flatness, which the app works out.
//! - **The contract** ([`Tool`]): its inputs ([`Input`]: a named set, a
//!   [`Count`], [`Rule`]s, a prompt, whether optional, the options it
//!   exists under, the inputs it takes clicks together with), its
//!   [`Param`]s (lengths, angles, counts, with a range, a default and a
//!   [`Handle`]) and options ([`Opt`]: a choice of one or a switch, its
//!   kind deciding the control). Contracts are `const`s ([`tools`]);
//!   [`ALL`] lists them.
//! - **The logic both sides share**, on the contract and what it holds
//!   ([`Inputs`] of [`Pick`]s): which inputs exist under the [`Options`]
//!   chosen; a selection made before the tool starts filling the inputs in
//!   order ([`Tool::fill`]); Tab's order ([`Tool::next_input`]); where a
//!   click goes ([`Tool::route`]); an input's status from its picks
//!   ([`Input::status`]: counts and rules give `NeedsMore` or `TooMany`
//!   with their sentences); which prompt shows ([`Tool::prompt`]); what an
//!   option change drops ([`Tool::option_changed`]).
//! - **Verdicts** ([`Verdict`] per pick, [`InputVerdict`] per input):
//!   what the engine answers after every preview and build, and how a box
//!   shows each ([`Look`]).
//! - **Messages** ([`messages`]) in the app's voice, held to it by
//!   [`voice`] (the kernel's VoiceTests' rules, the app's for its texts).
//! - **The conformance suite's frame** ([`conformance`]): every check over
//!   a contract, without the app; `tests/conformance.rs` runs them over
//!   [`ALL`], and the engine's half (each named set with the helper that
//!   reads it) has its place there.
//!
//! - **The selection grammar** ([`gesture`]): which keys held with a click
//!   make which gesture (one, chain, whole, alike), what Shift does, what a
//!   double-click is, and what each gesture takes of each kind of thing,
//!   level by level: one table every place a click selects follows.
//!
//! What a pick *means* (a round face gives its axis) is not here: the view
//! does not need it, and the engine has it in helpers of its own
//! (`cad-features`' `resolve`).
//!
//! Rules for this crate: no GPUI, no OCCT and no engine's names:
//! the app's vocabulary, plain data and pure functions a
//! unit test can call. `make check` refuses a `Picks { … }` written
//! anywhere else, and a tool module choosing its own picks
//! (`scripts/check-tools.sh`).

pub mod conformance;
mod contract;
pub mod gesture;
mod inputs;
pub mod messages;
mod picks;
mod rules;
pub mod script;
pub mod script_names;
pub mod tools;
mod verdict;
pub mod voice;

pub use contract::{
    Action, Changed, Choice, Count, Each, Fill, Filled, Handle, Input, Item, Mark, Opt, OptKind,
    Options, Param, ParamKind, Place, Routed, Rule, Section, Shows, Tool, Value, When,
};
pub use inputs::{Inputs, Pick};
pub use picks::{
    EdgeKind, Element, FaceFacts, FaceKind, Filter, FilterKind, Kind, Picks, Refusal, Taken,
};
pub use rules::MEET;
pub use tools::{
    BASE_FLANGE, BEND_NOTCH, BOUNDARY, BREAK_CORNER, BRIDGE_CURVE, CIRCULAR_COMPONENT_PATTERN,
    CIRCULAR_PATTERN, CLOSED_CORNER, COMBINE, CORNER_RELIEF, CUT, DELETE_BODY, DELETE_FACE, DRAFT,
    EDGE_FLANGE, EXTEND_SURFACE, EXTRUDE, FILLET, HEM, HOLE, IMPORT, JOG, KNIT,
    LINEAR_COMPONENT_PATTERN, LINEAR_PATTERN, LOFT, MATE, MIRROR, MOVE_BODIES, NORMAL_CUT,
    OFFSET_SURFACE, PROJECTED_CURVE, REF_AXIS, REF_PLANE, REF_POINT, REFERENCE_IMAGE,
    REPAIR_SURFACE, REVOLVE, SCALE, SHELL, SKETCHED_BEND, SPLIT_SURFACE, SWEEP, TAB, THICKEN,
    VELAR,
};
pub use verdict::{InputVerdict, Look, Status, Verdict};

/// Every tool's contract: what the conformance suite runs over, and what
/// an engine's `kernel.hello` names among (by id and version).
pub const ALL: &[&Tool] = &[
    &REVOLVE,
    &FILLET,
    &CUT,
    &LOFT,
    &EXTRUDE,
    &BOUNDARY,
    &BRIDGE_CURVE,
    &BASE_FLANGE,
    &EDGE_FLANGE,
    &HEM,
    &NORMAL_CUT,
    &BREAK_CORNER,
    &CORNER_RELIEF,
    &BEND_NOTCH,
    &SKETCHED_BEND,
    &JOG,
    &TAB,
    &CLOSED_CORNER,
    &VELAR,
    &KNIT,
    &SWEEP,
    &DRAFT,
    &SHELL,
    &PROJECTED_CURVE,
    &THICKEN,
    &OFFSET_SURFACE,
    &EXTEND_SURFACE,
    &DELETE_FACE,
    &REPAIR_SURFACE,
    &SPLIT_SURFACE,
    &REF_AXIS,
    &REF_POINT,
    &REF_PLANE,
    &MIRROR,
    &COMBINE,
    &DELETE_BODY,
    &HOLE,
    &LINEAR_PATTERN,
    &CIRCULAR_PATTERN,
    &MOVE_BODIES,
    &SCALE,
    &IMPORT,
    &MATE,
];

/// Tools whose panel is the app's own, not drawn from their contract, and
/// which make no feature, so they are outside [`ALL`] (the conformance
/// suite, an engine's tools): their contracts give their words, and Show Me
/// How leads a user through them by their ids, as it does a feature tool.
pub const OWN_PANEL: &[&Tool] = &[&REFERENCE_IMAGE];

/// The commands that start a tool under another name (Chamfer is Fillet
/// dragged in, Extruded Cut an extrude cutting), with the contract each
/// starts: what an engine must build for the command to show.
pub const STARTED_AS: &[(&str, &Tool)] = &[
    ("feature.chamfer", &FILLET),
    ("feature.cut", &EXTRUDE),
    ("feature.surface_extrude", &EXTRUDE),
    ("feature.cut_revolve", &REVOLVE),
    ("feature.surface_revolve", &REVOLVE),
    ("feature.cut_sweep", &SWEEP),
    ("feature.surface_sweep", &SWEEP),
    ("feature.cut_loft", &LOFT),
    ("feature.surface_loft", &LOFT),
];

/// The contract the command `id` starts, if it starts a tool: its own id,
/// or another name for it ([`STARTED_AS`]).
pub fn started_by(id: &str) -> Option<&'static Tool> {
    ALL.iter()
        .copied()
        .find(|t| t.id == id)
        .or_else(|| STARTED_AS.iter().find(|(c, _)| *c == id).map(|(_, t)| *t))
}

/// The sheet metal tools: what Free mode has none of, as the Base
/// keeps no sheet metal.
pub const SHEET_METAL: &[&Tool] = &[
    &BASE_FLANGE,
    &EDGE_FLANGE,
    &HEM,
    &NORMAL_CUT,
    &BREAK_CORNER,
    &CORNER_RELIEF,
    &BEND_NOTCH,
    &SKETCHED_BEND,
    &JOG,
    &TAB,
    &CLOSED_CORNER,
];

/// The contracts the app draws with its one tool panel:
/// their picks, panel, lighting and gizmos are the frame's, none their
/// own. A tool moves here once its own panel, `picks()` and inline sets
/// are gone (`scripts/check-tools.sh` holds the app to it).
pub const ON_PANEL: &[&Tool] = &[
    &LOFT,
    &EXTRUDE,
    &BOUNDARY,
    &BRIDGE_CURVE,
    &BASE_FLANGE,
    &EDGE_FLANGE,
    &HEM,
    &NORMAL_CUT,
    &BREAK_CORNER,
    &CORNER_RELIEF,
    &BEND_NOTCH,
    &SKETCHED_BEND,
    &JOG,
    &TAB,
    &CLOSED_CORNER,
    &VELAR,
    &KNIT,
    &FILLET,
    &REVOLVE,
    &SWEEP,
    &DRAFT,
    &SHELL,
    &PROJECTED_CURVE,
    &CUT,
    &THICKEN,
    &OFFSET_SURFACE,
    &EXTEND_SURFACE,
    &DELETE_FACE,
    &REPAIR_SURFACE,
    &SPLIT_SURFACE,
    &REF_AXIS,
    &REF_POINT,
    &REF_PLANE,
    &MIRROR,
    &COMBINE,
    &DELETE_BODY,
    &HOLE,
    &LINEAR_PATTERN,
    &CIRCULAR_PATTERN,
    &MOVE_BODIES,
    &SCALE,
];
