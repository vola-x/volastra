//! The extension protocol's messages (version 2):
//! method names, the part as an extension sees it, and the *view* an
//! extension describes itself with: a tree of nodes (a flow simulation,
//! its analyses, their reports), the selected node's settings floating in
//! the view, a report or a run in the right pane, a run's progress, the
//! command-bar tabs, and viewport layers. The app draws views with its
//! own controls; nothing here is a pixel or a colour (data layers name a
//! data palette, tones name a verdict).
//!
//! Version 2 replaced version 1's panes of sections
//! and its single command-bar tab with the tree, the floating settings and
//! the right pane: what a mode with many things in it (simulations, each
//! with analyses and runs) needs. The controls, layers and handles carry
//! over. Framing and envelopes are the kernel's (`cad_protocol`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Bumped on every incompatible change; the manifest and the ready line
/// both say it.
pub const PROTOCOL_VERSION: u32 = 2;

/// The line an extension prints before its first frame:
/// `EXTENSION_READY <version>`. The protocol's names name no product: an extension keeps working whatever the host is called.
pub const READY_SENTINEL: &str = "EXTENSION_READY";

/// Environment variables the host sets.
pub mod env {
    pub const PROTOCOL: &str = "EXTENSION_PROTOCOL";
    pub const DATA: &str = "EXTENSION_DATA";
    pub const REPLAY: &str = "EXTENSION_REPLAY";
}

/// Methods, by who sends them.
pub mod method {
    // host -> extension
    pub const HELLO: &str = "extension.hello";
    pub const OPEN: &str = "mode.open";
    pub const PART: &str = "mode.part";
    pub const INPUT: &str = "mode.input";
    pub const ACTION: &str = "mode.action";
    pub const PICK: &str = "mode.pick";
    pub const SELECT: &str = "mode.select";
    pub const RUN: &str = "mode.run";
    pub const STOP: &str = "mode.stop";
    pub const NEW: &str = "mode.new";
    pub const ADD: &str = "mode.add";
    pub const RENAME: &str = "mode.rename";
    pub const DELETE: &str = "mode.delete";
    pub const CLOSE: &str = "mode.close";
    pub const REPLAY: &str = "extension.replay";
    pub const SHUTDOWN: &str = "extension.shutdown";
    // extension -> host
    pub const PART_MESH: &str = "part.mesh";
    pub const PART_MASS: &str = "part.mass";
    pub const PART_SECTIONS: &str = "part.sections";
    // events, extension -> host
    pub const VIEW: &str = "mode.view";
    pub const LAYER: &str = "mode.layer";
    pub const LOG: &str = "log";
}

/// The host's number for one open tab of a mode.
pub type Session = u64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HelloParams {
    pub protocol: u32,
    /// The host's name where a user reads it (`cad_brand::APP`), for an
    /// extension's own words about it.
    pub app: String,
    pub app_version: String,
    pub data_dir: String,
    pub replay: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HelloResult {
    pub name: String,
    #[serde(default)]
    pub version: String,
}

/// A body of the part, as the extension knows it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BodyInfo {
    /// Opaque (the engine's id for it).
    pub id: String,
    /// What the user calls it.
    pub name: String,
    /// `solid` or `surface`.
    pub kind: String,
    pub visible: bool,
}

/// The part a mode reads: millimetres, the part's frame, Z up.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PartInfo {
    pub label: String,
    /// Rises whenever the part's shape changes. `mode.part` also comes
    /// without it rising, for anything else the extension reads that
    /// changed: a body renamed, hidden, given a material or a typed mass.
    pub revision: u64,
    pub units: String,
    pub bodies: Vec<BodyInfo>,
    #[serde(default)]
    pub bbox: Option<[[f64; 3]; 2]>,
    /// The part's reference axes: the origin's X, Y and Z ("X Axis"), then its Axis features:
    /// what an axis pick names (`AxisPick::axis`), so an extension can
    /// follow one that moves.
    #[serde(default)]
    pub axes: Vec<AxisInfo>,
}

/// A reference axis of the part: a point on it and its direction (unit),
/// mm in the part's frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AxisInfo {
    /// Its name: what `AxisPick::axis` says.
    pub name: String,
    /// What the user calls it ("Axis1").
    pub label: String,
    pub origin: [f64; 3],
    pub direction: [f64; 3],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenParams {
    pub session: Session,
    pub mode: String,
    pub part: PartInfo,
    /// The `state` the extension last sent for this tab (a file reopened,
    /// a restart); or, for a part saved with tabs of modes this one
    /// replaces (`ModeSpec::replaces`, an earlier version's), the
    /// [`Replaced`] states; else null.
    #[serde(default)]
    pub saved: Value,
}

/// `mode.open`'s `saved` when the part's file has tabs of modes this mode
/// replaces (a version 1 extension's numbered tabs, several per part):
/// `{"replaced": [{"mode", "state"}, ...]}`, in the order they were open.
/// The extension takes them in as it can.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Replaced {
    pub replaced: Vec<ReplacedTab>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplacedTab {
    pub mode: String,
    #[serde(default)]
    pub state: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PartParams {
    pub session: Session,
    pub part: PartInfo,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputParams {
    pub session: Session,
    /// The node whose panel the control is in (`Panel::node`); for a
    /// handle dragged in the view, the selected node.
    #[serde(default)]
    pub node: Option<String>,
    pub id: String,
    /// A number, null (back to the computed default), a string (a choice,
    /// a selection), a boolean (a switch) or a handle's move.
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ActionParams {
    pub session: Session,
    /// The node whose panel the button is in; none for the command bar's.
    #[serde(default)]
    pub node: Option<String>,
    pub action: String,
    #[serde(default)]
    pub args: Value,
}

/// A click on a body of the part in the view, one the view picks
/// (`View::pick`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PickParams {
    pub session: Session,
    /// The body's id (`BodyInfo::id`).
    pub body: String,
}

/// `mode.select`, `mode.run`, `mode.stop`, `mode.delete`: a node of the
/// tree (`Node::id`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NodeParams {
    pub session: Session,
    pub node: String,
}

/// `mode.rename`: a node's new name, as typed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RenameParams {
    pub session: Session,
    pub node: String,
    pub label: String,
}

/// `mode.new` (a new top-level node of a kind: New Simulation) and
/// `mode.add` (a node of a kind added to the selection: an analysis to a
/// simulation). `node`: the node selected when it was asked, which the
/// extension adds to (or to its parent, as it sees fit); none for `new`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KindParams {
    pub session: Session,
    pub kind: String,
    #[serde(default)]
    pub node: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionParams {
    pub session: Session,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReplayParams {
    pub pause_at: Option<f64>,
}

/// `part.mesh`'s params: which bodies (none: every one).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeshParams {
    pub session: Session,
    #[serde(default)]
    pub bodies: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeshBody {
    pub id: String,
    pub name: String,
    pub triangles: u32,
}

/// `part.mesh`'s result; the arrays are attachments (`positions`,
/// `triangles`, `bodies`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeshResult {
    pub revision: u64,
    pub bodies: Vec<MeshBody>,
}

/// `part.mass`'s params: which bodies (none: every one).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MassParams {
    pub session: Session,
    #[serde(default)]
    pub bodies: Option<Vec<String>>,
}

/// One body's weight, as `part.mass` gives it: what a
/// flight analysis balances. Lengths in mm in the part's frame, masses in
/// kg, inertia in kg·m²; nulls are written out, so every body has every
/// field.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MassBody {
    /// `BodyInfo::id`.
    pub id: String,
    pub name: String,
    /// `solid` or `surface`.
    pub kind: String,
    /// Its material's name; null: it has none.
    pub material: Option<String>,
    /// kg/m³: its material's, when the library has it.
    pub density: Option<f64>,
    /// mm³, a solid's.
    pub volume: Option<f64>,
    /// mm².
    pub area: f64,
    /// kg; null when it has none (`note` says why).
    pub mass: Option<f64>,
    /// mm: its centre of mass (of its volume, or of its area for a
    /// surface, when it has no mass).
    pub centre: [f64; 3],
    /// kg·m², the inertia tensor about `centre` along the part's axes
    /// (products -∫xy dm); null when it has no mass.
    pub inertia: Option<[[f64; 3]; 3]>,
    /// Why it has no mass, in plain words; null when it has one.
    pub note: Option<String>,
    /// Its mass or centre is typed over what its material gives: `mass`, `centre` and `inertia` are the typed ones.
    #[serde(default)]
    pub overridden: bool,
}

/// `part.mass`'s result: each body asked about and the bodies together.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MassResult {
    /// The part's shape's revision (`PartInfo::revision`). A material can
    /// change without it rising (a `mode.part` with the same revision
    /// says so): ask again rather than keep an answer.
    pub revision: u64,
    pub bodies: Vec<MassBody>,
    /// kg: the bodies that have one.
    pub mass: f64,
    /// mm: the centre of gravity; null when nothing has a mass.
    pub centre: Option<[f64; 3]>,
    /// kg·m², about `centre`, along the part's axes (products -∫xy dm);
    /// null when nothing has a mass.
    pub inertia: Option<[[f64; 3]; 3]>,
    /// The solids whose mass is not counted (no material, or one the
    /// library does not have), by id: say so.
    pub unweighed: Vec<String>,
}

// ------------------------------------------------- part.sections

/// `part.sections`' params: the bodies cut across a span, a wing's
/// sections. Lengths in mm in the part's frame.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SectionsParams {
    pub session: Session,
    /// `BodyInfo::id`s; none: every body.
    #[serde(default)]
    pub bodies: Option<Vec<String>>,
    /// The direction stations are measured along; none: the longest side
    /// of the bodies' box.
    #[serde(default)]
    pub span: Option<[f64; 3]>,
    /// mm along `span` from the part's origin; none: the engine's spacing
    /// (the middle, the ends, every twentieth, either side of each kink).
    #[serde(default)]
    pub stations: Option<Vec<f64>>,
}

/// `part.sections`' result: the engine's cut and the shape's revision it was cut from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SectionsResult {
    pub revision: u64,
    #[serde(flatten)]
    pub cut: cad_protocol::evaluate::SectionsResult,
}

/// `mode.view`'s params.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewEvent {
    pub session: Session,
    pub view: View,
}

/// `mode.layer`'s params; the arrays are attachments.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayerEvent {
    pub session: Session,
    pub layer: LayerData,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LogEvent {
    #[serde(default)]
    pub level: String,
    pub message: String,
}

// ------------------------------------------------------------------ view

/// Everything a tab shows, sent whole.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct View {
    /// The tab's name; empty: the mode's title and the part's name.
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub status: Option<String>,
    /// Something runs; the tab's label shows it.
    #[serde(default)]
    pub busy: bool,
    /// Opaque: saved in the part's file, handed back on reopening.
    #[serde(default)]
    pub state: Value,
    /// The left pane: the extension's things, as a tree.
    #[serde(default)]
    pub tree: Tree,
    /// The node selected (`Node::id`): what the settings, the right pane
    /// and the layers are about.
    #[serde(default)]
    pub selected: Option<String>,
    /// The selected node's settings, floating over the view's left as a
    /// feature's panel does.
    #[serde(default)]
    pub settings: Option<Panel>,
    /// The right pane: a report, or a run going on.
    #[serde(default)]
    pub pane: Option<Panel>,
    /// A run going on, in a pill at the bottom of the view.
    #[serde(default)]
    pub progress: Option<Progress>,
    /// The command bar's tabs.
    #[serde(default)]
    pub bar: Bar,
    #[serde(default)]
    pub part: PartLook,
    /// A body's own look, over `part` (by `BodyInfo::id`): what a
    /// simulation leaves out, a ghost.
    #[serde(default)]
    pub bodies: BTreeMap<String, PartLook>,
    /// The bodies a click in the view takes (`mode.pick`), each with what
    /// the status bar says while the pointer is on it.
    #[serde(default)]
    pub pick: BTreeMap<String, String>,
    #[serde(default)]
    pub layers: Vec<Layer>,
    #[serde(default)]
    pub banner: Option<Banner>,
    /// Where the part points, in its frame (an aircraft's nose): the Top
    /// and Bottom views turn so it points up the screen. None: the standard views as they are.
    #[serde(default)]
    pub forward: Option<[f64; 3]>,
    /// What the request this view answers asked cannot be done, and why:
    /// sent once, in
    /// that answer; the host shows it on the control that asked.
    #[serde(default)]
    pub refusal: Option<Refusal>,
}

/// A request the extension cannot do (Play on a mode whose stability
/// could not be worked out, Run with a hinge not picked), said where the
/// user asked: the host turns the control pressed to its warning look
/// with this beside it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Refusal {
    /// A few words: "Can't play the phugoid".
    pub title: String,
    /// Why, in a sentence or two.
    pub reason: String,
    /// What to do about it, when there is something honest to say.
    #[serde(default)]
    pub todo: Option<String>,
    /// What it answers, named as the request named it: the node, and the
    /// action (with its args) or the input; neither, the node's row.
    #[serde(default)]
    pub on: Option<Asked>,
}

/// A control by what it asks of the extension: a button by its panel's
/// node, its action and args (`mode.action`); a field by its node and id
/// (`mode.input`); a row by its node alone (its Run, `mode.run`). The
/// bar's buttons have no node.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    #[serde(default)]
    pub node: Option<String>,
    #[serde(default)]
    pub action: Option<String>,
    /// The action's args; null matches any.
    #[serde(default)]
    pub args: Value,
    #[serde(default)]
    pub input: Option<String>,
}

impl Asked {
    /// A button of a panel (`node`) or of the bar (none).
    pub fn action(node: Option<&str>, action: &str, args: &Value) -> Self {
        Self {
            node: node.map(str::to_owned),
            action: Some(action.to_owned()),
            args: args.clone(),
            input: None,
        }
    }

    /// A field of a node's panel.
    pub fn input(node: Option<&str>, id: &str) -> Self {
        Self {
            node: node.map(str::to_owned),
            input: Some(id.to_owned()),
            ..Self::default()
        }
    }

    /// A row of the tree (its Run).
    pub fn row(node: &str) -> Self {
        Self {
            node: Some(node.to_owned()),
            ..Self::default()
        }
    }

    /// Whether `self` (what a refusal names) is the control `drawn`: the
    /// same node, action and input; the args too when it names them.
    pub fn names(&self, drawn: &Asked) -> bool {
        self.node == drawn.node
            && self.action == drawn.action
            && self.input == drawn.input
            && (self.args.is_null() || self.args == drawn.args)
    }
}

impl View {
    pub fn layer(&self, id: &str) -> Option<&Layer> {
        self.layers.iter().find(|l| l.id == id)
    }

    /// The node with this id, anywhere in the tree.
    pub fn node(&self, id: &str) -> Option<&Node> {
        fn find<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
            nodes
                .iter()
                .find_map(|n| (n.id == id).then_some(n).or_else(|| find(&n.children, id)))
        }
        find(&self.tree.nodes, id)
    }

    /// The nodes that run or wait to (`RunState`, running or waiting), in
    /// the tree's order: what closing the tab, its part or the app stops,
    /// and asks about first.
    pub fn runs(&self) -> impl Iterator<Item = &Node> {
        fn walk<'a>(nodes: &'a [Node], out: &mut Vec<&'a Node>) {
            for n in nodes {
                if n.run
                    .as_ref()
                    .is_some_and(|r| matches!(r.state, Phase::Running | Phase::Waiting))
                {
                    out.push(n);
                }
                walk(&n.children, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.tree.nodes, &mut out);
        out.into_iter()
    }

    /// The node a node is under; none at the tree's top (or not found).
    pub fn parent_of(&self, id: &str) -> Option<&Node> {
        fn find<'a>(nodes: &'a [Node], id: &str) -> Option<&'a Node> {
            nodes.iter().find_map(|n| {
                if n.children.iter().any(|c| c.id == id) {
                    Some(n)
                } else {
                    find(&n.children, id)
                }
            })
        }
        find(&self.tree.nodes, id)
    }

    /// The ids of the nodes a node is under, its parent first.
    pub fn ancestors(&self, id: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut at = id.to_owned();
        while let Some(p) = self.parent_of(&at) {
            out.push(p.id.clone());
            at = p.id.clone();
        }
        out
    }

    /// The plot the view shows for a selection: the selected node when it is a
    /// plot, else its first plot
    /// (a report's row selected shows its first plot); none otherwise.
    pub fn showing_plot(&self, selected: Option<&str>) -> Option<&Node> {
        let n = self.node(selected?)?;
        if n.is_plot() {
            return Some(n);
        }
        n.children.iter().find(|c| c.is_plot())
    }

    /// The panels showing: the settings and the right pane.
    pub fn panels(&self) -> impl Iterator<Item = &Panel> {
        self.settings.iter().chain(self.pane.iter())
    }

    /// Every control of every panel (both levels of the settings, their
    /// feet), for finding one by id.
    pub fn controls(&self) -> impl Iterator<Item = &Control> {
        self.panels().flat_map(Panel::controls)
    }

    /// The command-bar tab by its id.
    pub fn bar_tab(&self, id: &str) -> Option<&BarTab> {
        self.bar.tabs.iter().find(|t| t.id == id)
    }
}

/// The left pane's tree (a flow tab's simulations, analyses, reports).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tree {
    /// Its heading ("Simulations"); its + runs the bar's New.
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub nodes: Vec<Node>,
    /// What an empty tree says.
    #[serde(default)]
    pub empty: Option<String>,
}

/// A row of the tree and the rows under it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// Unique in the tree; what the verbs name.
    pub id: String,
    /// The extension's word for what it is (`simulation`, `analysis`,
    /// `report`): for its menu's words and tests, not drawn.
    #[serde(default)]
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// Faint, at the row's right ("Coarse", "No runs").
    #[serde(default)]
    pub summary: Option<String>,
    /// A result at the row's right, in its tone's colour ("margin 10%"
    /// good, "drag 1.44 N"); over `summary` when both are given.
    #[serde(default)]
    pub headline: Option<Headline>,
    /// It runs (an analysis): a Run button, or its progress and Stop.
    #[serde(default)]
    pub run: Option<RunState>,
    /// F2, a double-click and the menu's Rename type a new name.
    #[serde(default)]
    pub rename: bool,
    /// The menu's Delete and ⌫ take it (and what is under it) away,
    /// after a question (`delete_ask`).
    #[serde(default)]
    pub delete: bool,
    /// What Delete asks first, in the extension's words: what goes with
    /// it and a run it stops ("Delete General Simulation 001 and its 3
    /// reports?"). None: the host asks "Delete <label>?".
    /// Nothing an extension makes comes back once deleted (no undo yet), so Delete always asks.
    #[serde(default)]
    pub delete_ask: Option<Ask>,
    /// Its children start folded away: the host folds the row the first
    /// time it sees it; after that folding is the user's (an older
    /// report's plots).
    #[serde(default)]
    pub folded: bool,
    #[serde(default)]
    pub children: Vec<Node>,
}

/// A question asked before a verb that cannot be undone (Delete): its
/// title, a line of what it means, and a warning in the error colour
/// (a run it stops).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    pub title: String,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub warning: Option<String>,
}

/// The node kind the host knows: a way of showing its parent's results
/// in the view, one at a time (a simulation's plots; a Flow report's Speed Range).
pub const PLOT: &str = "plot";

impl Node {
    /// A plot (`kind: "plot"`): selecting it shows it in the view.
    pub fn is_plot(&self) -> bool {
        self.kind == PLOT
    }
}

/// A row's result: its words and how good it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Headline {
    pub text: String,
    #[serde(default)]
    pub tone: Tone,
}

/// Where a node that runs is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RunState {
    #[serde(default)]
    pub state: Phase,
    /// How far, 0 to 1 (running); none: not known.
    #[serde(default)]
    pub fraction: Option<f64>,
    /// The step in words ("Angle 3 of 9: solving").
    #[serde(default)]
    pub step: Option<String>,
    /// Run cannot be pressed now (`tip` says why).
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub tip: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Not running: a Run button.
    #[default]
    Idle,
    /// Running: its progress and Stop.
    Running,
    /// Waiting for another run to finish.
    Waiting,
}

/// A node's settings (floating in the view) or its report (the right
/// pane): a heading, sections of controls, and what stays at its foot.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Panel {
    /// Whose it is (`Node::id`): inputs from it name it.
    pub node: String,
    pub title: String,
    /// Under the title ("Shared by its analyses", "in Flight Simulation 001").
    #[serde(default)]
    pub subtitle: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    /// Buttons in its heading (Stop; Compare…, Export).
    #[serde(default)]
    pub actions: Vec<ButtonItem>,
    /// What shows: the simple level when `advanced` is given.
    #[serde(default)]
    pub sections: Vec<Section>,
    /// The advanced level: given, the heading has Simple | Advanced and
    /// the host shows the one chosen (no round trip).
    #[serde(default)]
    pub advanced: Option<Vec<Section>>,
    /// Under the sections, not scrolled with them (Run Wind Tunnel).
    #[serde(default)]
    pub foot: Vec<Control>,
}

impl Panel {
    /// Every control of both levels and the foot.
    pub fn controls(&self) -> impl Iterator<Item = &Control> {
        self.sections
            .iter()
            .chain(self.advanced.iter().flatten())
            .flat_map(|s| s.controls.iter())
            .chain(self.foot.iter())
    }

    /// The sections at a level.
    pub fn level(&self, advanced: bool) -> &[Section] {
        match (&self.advanced, advanced) {
            (Some(a), true) => a,
            _ => &self.sections,
        }
    }

    /// What its controls showing at a level ask, each as a refusal would
    /// name it (`Asked`): the heading's buttons, the sections' buttons
    /// (a row's too: a verdict's, a list's) and fields, the foot's.
    pub fn asked(&self, advanced: bool) -> Vec<Asked> {
        let node = Some(self.node.as_str());
        let mut out: Vec<Asked> = self
            .actions
            .iter()
            .map(|b| Asked::action(node, &b.action, &b.args))
            .collect();
        let controls = self
            .level(advanced)
            .iter()
            .flat_map(|s| s.switch.iter().map(|sw| Asked::input(node, &sw.id)))
            .collect::<Vec<_>>();
        out.extend(controls);
        let all = self
            .level(advanced)
            .iter()
            .flat_map(|s| s.controls.iter())
            .chain(self.foot.iter());
        for c in all {
            match c {
                Control::Button(b) => out.push(Asked::action(node, &b.action, &b.args)),
                Control::Verdicts(v) => out.extend(
                    v.rows
                        .iter()
                        .filter_map(|r| r.button.as_ref())
                        .map(|b| Asked::action(node, &b.action, &b.args)),
                ),
                Control::List(l) => out.extend(
                    l.rows
                        .iter()
                        .filter_map(|r| r.button.as_ref())
                        .map(|b| Asked::action(node, &b.action, &b.args)),
                ),
                Control::Range(r) => {
                    out.push(Asked::input(node, &r.from.id));
                    out.push(Asked::input(node, &r.to.id));
                }
                other => out.extend(other.id().map(|id| Asked::input(node, id))),
            }
        }
        out
    }
}

/// A run going on, as the pill at the bottom of the view shows it: its
/// Stop stops `node`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub node: String,
    /// What runs ("Wind Tunnel").
    pub label: String,
    #[serde(default)]
    pub step: Option<String>,
    #[serde(default)]
    pub fraction: Option<f64>,
    /// "3:10 left".
    #[serde(default)]
    pub left: Option<String>,
}

/// The command bar: tabs of the kinds of things the extension makes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    #[serde(default)]
    pub tabs: Vec<BarTab>,
    /// The tab the selection belongs to: the bar goes to it when this
    /// changes (a Flight simulation selected shows Flight).
    #[serde(default)]
    pub tab: Option<String>,
}

/// One command-bar tab: New, then what can be added to the selection,
/// then its tools.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BarTab {
    pub id: String,
    pub label: String,
    /// Shown greyed (later).
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub tip: Option<String>,
    /// New ("New Simulation"): `mode.new {kind}`.
    #[serde(default)]
    pub new: Option<KindItem>,
    /// What can be added to the selection: `mode.add {kind, node}`.
    #[serde(default)]
    pub add: Vec<KindItem>,
    /// What `add` adds to, by name ("Adds to Flight Simulation 001").
    #[serde(default)]
    pub adds_to: Option<String>,
    #[serde(default)]
    pub items: Vec<Item>,
}

/// A New or Add button: the kind it makes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KindItem {
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub tip: Option<String>,
}

/// A command-bar button, or a divider.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Item {
    Separator { separator: bool },
    Button(ButtonItem),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Size {
    /// Icon over label.
    #[default]
    Large,
    /// Icon only, two to a column; its label is the tooltip's.
    Small,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ButtonItem {
    pub action: String,
    #[serde(default)]
    pub args: Value,
    pub label: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub primary: bool,
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub tip: Option<String>,
    /// In the command bar.
    #[serde(default)]
    pub size: Size,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Section {
    #[serde(default)]
    pub title: Option<String>,
    /// Its heading is a switch that turns what the section is about on
    /// or off (an optional group box; a plot's Pressure,
    /// Streamlines): the switch's label is the heading, in place of
    /// `title`; the extension leaves out what does not apply while it is
    /// off.
    #[serde(default)]
    pub switch: Option<SwitchControl>,
    /// The plot (`Node::id`, kind `plot`) that shows this section's
    /// results in the view: the right pane scrolls to the section when
    /// the plot is selected, and its heading carries the plot's link.
    ///
    #[serde(default)]
    pub plot: Option<String>,
    /// What the section reports is in the view now: its heading says "In
    /// the view".
    #[serde(default)]
    pub shown: bool,
    #[serde(default)]
    pub controls: Vec<Control>,
}

/// How the part draws under the layers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartLook {
    #[default]
    Shown,
    /// See-through.
    Faded,
    /// Fainter, its edges too: left out of what the extension does (a
    /// body not in a flow simulation), there to see and pick, barely.
    Ghost,
    Hidden,
}

/// How a note, a banner, a headline or a card reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Info,
    /// A good verdict (stable, settled).
    Good,
    Warning,
    Error,
    Muted,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Banner {
    pub text: String,
    #[serde(default)]
    pub tone: Tone,
}

/// A control, by `type`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Control {
    Number(NumberControl),
    Choice(ChoiceControl),
    Select(SelectControl),
    Switch(SwitchControl),
    Slider(SliderControl),
    Button(ButtonItem),
    Progress(ProgressControl),
    Steps(StepsControl),
    Values(ValuesControl),
    Cards(CardsControl),
    Bars(BarsControl),
    Chart(ChartControl),
    Table(TableControl),
    Note(NoteControl),
    /// A value on a scale of toned zones.
    Scale(ScaleControl),
    Axis(AxisControl),
    /// A motion layer's playhead in a panel (the report's speed bar): the
    /// host draws it from the layer and drags the playhead itself, so it
    /// and the view's scrubber are one value.
    Playhead(PlayheadControl),
    /// Rows of verdicts: a label, the verdict in its tone (a badge, or a
    /// dot when it has no word) and what it means (a
    /// flight report's stability and flight modes).
    Verdicts(VerdictsControl),
    /// A motion layer's Exaggeration and Playback, bound to the host's
    /// playhead (a plot's settings): while a panel
    /// showing has it, the view's bar and corner leave them out.
    Playback(PlaybackControl),
    /// Two numbers on one row: a range's low and high ends (a plot's
    /// pressure colours).
    Range(RangeControl),
    /// Rows to choose among, each with a small button (a plot's flight
    /// modes and their Play).
    List(ListControl),
}

impl Control {
    /// The id an input control reports with.
    pub fn id(&self) -> Option<&str> {
        match self {
            Control::Number(c) => Some(&c.id),
            Control::Choice(c) => Some(&c.id),
            Control::Select(c) => Some(&c.id),
            Control::Switch(c) => Some(&c.id),
            Control::Slider(c) => Some(&c.id),
            Control::Chart(c) => Some(&c.id),
            Control::Axis(c) => Some(&c.id),
            _ => None,
        }
    }

    /// Its typed number fields: a number's, a range's two.
    pub fn numbers(&self) -> Vec<&NumberControl> {
        match self {
            Control::Number(n) => vec![n],
            Control::Range(r) => vec![&r.from, &r.to],
            _ => Vec::new(),
        }
    }
}

// ------------------------------------------------------------ axis picks

/// What an axis control takes from the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AxisKind {
    /// A straight edge of the part (a curved one is refused).
    Edge,
    /// One of the part's reference axes (`PartInfo::axes`).
    Axis,
}

fn edge_or_axis() -> Vec<AxisKind> {
    vec![AxisKind::Edge, AxisKind::Axis]
}

/// A line the user picks in the view: a row with its label and what was picked,
/// or `empty` faint.
/// While it waits for a pick, the view's straight edges (and axes) light
/// under the pointer and a click takes one: `mode.input {id, value:
/// AxisPick}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AxisControl {
    pub id: String,
    pub label: String,
    /// What was picked; none yet: the row shows `empty`.
    #[serde(default)]
    pub value: Option<AxisPick>,
    /// What a click may take: edges, axes or both (the default).
    #[serde(default = "edge_or_axis")]
    pub picks: Vec<AxisKind>,
    /// What the row says while nothing is picked ("Select a hinge").
    #[serde(default)]
    pub empty: Option<String>,
    /// What the status bar says while the view waits for it ("Click
    /// Elevon R's hinge: a straight edge or an axis").
    #[serde(default)]
    pub hint: Option<String>,
    /// The extension waits for this one now (the first still to pick):
    /// the view picks for it without a click on its row. One per panel.
    #[serde(default)]
    pub waiting: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub tip: Option<String>,
}

impl AxisControl {
    pub fn takes(&self, kind: AxisKind) -> bool {
        self.picks.contains(&kind)
    }
}

/// An axis picked in the view: two points on it, mm in the part's frame
/// (an edge's ends; on an axis, the stretch the view draws), and what it
/// is, so the extension can show it, draw it and keep it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AxisPick {
    pub from: [f64; 3],
    pub to: [f64; 3],
    /// An edge's element in the part's shape ("Edge57").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edge: Option<String>,
    /// The body the edge is of (`BodyInfo::id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// An axis's name (`AxisInfo::name`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<String>,
    /// What the row shows: "Edge of Elevon R · 300 mm", "Axis1".
    #[serde(default)]
    pub label: String,
}

impl AxisPick {
    /// Its direction and length; none when its ends meet.
    pub fn direction(&self) -> Option<([f64; 3], f64)> {
        let d = [0, 1, 2].map(|i| self.to[i] - self.from[i]);
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        (len > 1e-9 && len.is_finite()).then(|| (d.map(|x| x / len), len))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NumberControl {
    pub id: String,
    pub label: String,
    /// None: the placeholder (a computed default) applies.
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub placeholder: Option<f64>,
    #[serde(default)]
    pub unit: String,
    #[serde(default = "two")]
    pub decimals: u32,
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub tip: Option<String>,
}

fn two() -> u32 {
    2
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChoiceOption {
    pub value: String,
    pub label: String,
    #[serde(default)]
    pub tip: Option<String>,
}

/// One of several (never two on: `controls::segmented`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChoiceControl {
    pub id: String,
    pub label: String,
    pub options: Vec<ChoiceOption>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub disabled: bool,
}

/// One of several as a pop-up list: more choices than a segmented row
/// holds, or a choice per row of a list (each body's role).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SelectControl {
    pub id: String,
    pub label: String,
    pub options: Vec<ChoiceOption>,
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub tip: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SwitchControl {
    pub id: String,
    pub label: String,
    pub value: bool,
    #[serde(default)]
    pub disabled: bool,
    #[serde(default)]
    pub tip: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SliderControl {
    pub id: String,
    pub label: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    #[serde(default)]
    pub step: Option<f64>,
    /// The readout ("120 mm").
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub disabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProgressControl {
    pub label: String,
    /// None: how far is not known.
    #[serde(default)]
    pub fraction: Option<f64>,
    #[serde(default)]
    pub detail: Option<String>,
}

/// A run's steps: each done (a tick), going (its detail lit) or to come.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StepsControl {
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub label: String,
    /// At its right, in the numbers' face ("289,831 cells · 0:18").
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub state: StepState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    #[default]
    Waiting,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ValueRow {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub unit: Option<String>,
    #[serde(default)]
    pub strong: bool,
    #[serde(default)]
    pub tip: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ValuesControl {
    pub rows: Vec<ValueRow>,
}

/// Headline numbers, big, side by side (a report's drag, lift, lift over
/// drag).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CardsControl {
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub label: String,
    pub value: String,
    #[serde(default)]
    pub unit: Option<String>,
    /// A line under the value ("at 12.5 m/s").
    #[serde(default)]
    pub detail: Option<String>,
    /// The value's colour as a verdict; `info`: plain.
    #[serde(default)]
    pub tone: Tone,
    #[serde(default)]
    pub tip: Option<String>,
}

/// Amounts as bars against the largest (drag by body).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BarsControl {
    pub rows: Vec<BarRow>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BarRow {
    pub label: String,
    pub value: f64,
    /// The value as read ("0.613 N").
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Series {
    pub label: String,
    pub points: Vec<[f64; 2]>,
    /// Each point drawn as a dot too (measurements: a sweep's angles as
    /// they finish).
    #[serde(default)]
    pub dots: bool,
    /// Drawn dashed (a simulation compared with).
    #[serde(default)]
    pub dash: bool,
}

/// A vertical line across a chart at `x`, labelled (the trim's angle).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChartMark {
    pub x: f64,
    #[serde(default)]
    pub label: String,
}

/// A band of a chart's x shaded in a tone's colour (where it stalls).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChartShade {
    pub from: f64,
    pub to: f64,
    #[serde(default)]
    pub tone: Tone,
    #[serde(default)]
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChartControl {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub x_label: Option<String>,
    #[serde(default)]
    pub y_label: Option<String>,
    #[serde(default)]
    pub log_y: bool,
    pub series: Vec<Series>,
    /// The x axis from and to (the angles a sweep will run, before they
    /// have); the data's own range when absent.
    #[serde(default)]
    pub x_range: Option<[f64; 2]>,
    #[serde(default)]
    pub y_range: Option<[f64; 2]>,
    #[serde(default)]
    pub marks: Vec<ChartMark>,
    #[serde(default)]
    pub shade: Vec<ChartShade>,
    /// A motion layer along time whose playhead the chart shows as a line
    /// across at its time and drags (`playback.scrub {at, layer}`;
    /// a disturbance's traces in the report).
    #[serde(default)]
    pub playhead: Option<String>,
}

/// A value on a scale of toned zones: the static
/// margin and its band, red, amber, green, amber; a speed bar with its
/// speeds marked. `label` and `verdict` (in its tone's colour) head it,
/// `detail` goes under it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScaleControl {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub verdict: Option<String>,
    #[serde(default)]
    pub tone: Tone,
    pub min: f64,
    pub max: f64,
    #[serde(default)]
    pub zones: Vec<ScaleZone>,
    /// Where the marker stands (clamped to the scale); none: no marker.
    #[serde(default)]
    pub value: Option<f64>,
    #[serde(default)]
    pub marks: Vec<ScaleMark>,
    /// The scale's unit: its ends are written under it, `min` and `max
    /// unit` (a speed bar's "0" and "25 m/s"); none: no ends.
    #[serde(default)]
    pub unit: Option<String>,
    /// A motion layer along the scale's quantity whose playhead the scale
    /// shows as a thumb and drags (`playback.scrub {at, layer}`, which
    /// opens the motion where it was closed; the
    /// report's speed bar and the view's scrubber are one value).
    #[serde(default)]
    pub playhead: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
    #[serde(default)]
    pub tip: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScaleZone {
    pub from: f64,
    pub to: f64,
    #[serde(default)]
    pub tone: Tone,
}

/// A labelled tick on the scale (a speed: stall, trim, best glide), its
/// label along the bar, above or below it where labels crowd.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScaleMark {
    pub at: f64,
    #[serde(default)]
    pub label: String,
    /// The tick's and its label's colour; none: the accent.
    #[serde(default)]
    pub tone: Option<Tone>,
}

/// Rows of verdicts: a flight report's stability
/// (Pitch: Stable, the nose comes back after a bump) and its flight
/// modes (Phugoid: a dot, a slow swoop every 5.4 s).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VerdictsControl {
    #[serde(default)]
    pub rows: Vec<VerdictRow>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VerdictRow {
    pub label: String,
    /// The verdict's word, on a badge in its tone; none: a dot in it.
    #[serde(default)]
    pub verdict: Option<String>,
    #[serde(default)]
    pub tone: Tone,
    /// What the verdict means, in plain words.
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub tip: Option<String>,
    /// A small button at the row's end, its icon alone (a flight mode's
    /// Play).
    #[serde(default)]
    pub button: Option<ButtonItem>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Left,
    Right,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TableControl {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    #[serde(default)]
    pub align: Vec<Align>,
}

/// A motion layer's playhead, bound: drawn by the host as the layer's
/// scrubber (its zones, marks and thumb) or its trace, dragged as
/// `playback.scrub {at, layer}`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlayheadControl {
    /// The motion layer (`Layer::id`).
    pub layer: String,
    #[serde(default)]
    pub label: Option<String>,
}

/// Two number fields on one row, "Range [−1.00] to [1.00]": each a number
/// of its own, typed and sent by its id (`mode.input {id: from.id}`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RangeControl {
    pub label: String,
    pub from: NumberControl,
    pub to: NumberControl,
}

/// A motion layer's playback settings in a panel: Exaggeration ×1 | ×N where the motion has it, and its
/// rates, each a row the host draws from the layer and sets itself
/// (`playback.motion`, `playback.rate`), as the bar did.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlaybackControl {
    /// The motion layer (`Layer::id`): its group's playhead.
    pub layer: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NoteControl {
    pub text: String,
    #[serde(default)]
    pub tone: Tone,
    /// With a title the note is a row of its own tinted in its tone, the
    /// title over the text: what a plot's tool pane says for as long as
    /// it cannot do what it is for ("The modes can't play").
    #[serde(default)]
    pub title: Option<String>,
}

/// Rows to choose among, each a name and a small button at its end: a
/// Flight Modes plot's modes, each with Play; `selected` lights the
/// one the plot shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListControl {
    #[serde(default)]
    pub rows: Vec<ListRow>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListRow {
    pub label: String,
    #[serde(default)]
    pub selected: bool,
    #[serde(default)]
    pub tip: Option<String>,
    /// At the row's end, its icon alone, its label in the tooltip.
    #[serde(default)]
    pub button: Option<ButtonItem>,
}

// ---------------------------------------------------------------- layers

/// The data palettes a layer can name (`cad_theme::data`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaletteName {
    #[default]
    Sequential,
    Diverging,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Legend {
    pub title: String,
    #[serde(default)]
    pub unit: String,
    pub min: f64,
    pub max: f64,
    #[serde(default)]
    pub palette: PaletteName,
}

/// A layer's metadata, in the view; its geometry comes by `mode.layer`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub visible: bool,
    /// Values map to colours over its range; shown in the view.
    #[serde(default)]
    pub legend: Option<Legend>,
    /// Draw the legend in the view (a layer may colour by a legend and
    /// keep it out of the view: two slices sharing one).
    #[serde(default = "yes")]
    pub show_legend: bool,
    /// Points of it the user drags in the view (a seed box's faces); a
    /// layer with handles draws in the handles' colour.
    #[serde(default)]
    pub handles: Vec<Handle>,
    /// The input a handle's drag sends (`mode.input`); the layer's id when
    /// absent.
    #[serde(default)]
    pub input: Option<String>,
    /// Lines' width on screen, in points (the host's own when absent).
    /// Lines coloured by values draw as lit tubes.
    #[serde(default)]
    pub width: Option<f32>,
    /// Lines draw dashed, as the view's other dashed lines (what is still
    /// to come: a hinge still to pick).
    #[serde(default)]
    pub dash: bool,
    /// Drawn over the part, never hidden by it, as handles are (a gizmo:
    /// a hinge inside a wing).
    #[serde(default)]
    pub over: bool,
    /// The colour of its lines without values: a tone's (`good` green for
    /// a CG range, `muted` for a reference line); the accent when absent.
    #[serde(default)]
    pub tone: Option<Tone>,
    /// Points drawn over the view a fixed size on screen, each a symbol
    /// and a label (the CG, the neutral point).
    #[serde(default)]
    pub marks: Vec<Mark>,
    /// What its symbols are, in a card at the view's bottom right with
    /// the legends (a motion's CG, neutral point, elevons and forces). With a key, a motion's forces are labelled with
    /// their size alone and its markers without their names: the key
    /// names them.
    #[serde(default)]
    pub key: Vec<KeyItem>,
    /// What of a motion layer the host leaves out of the view (the plot's
    /// Also show switches off): its `markers`, its
    /// control `surfaces`' look and their turn's words. Changing it does
    /// not start the motion again.
    #[serde(default)]
    pub hide: Vec<MotionPart>,
}

/// A row of a layer's key: a symbol in its tone's colour and what it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeyItem {
    #[serde(default)]
    pub symbol: KeySymbol,
    pub label: String,
    /// Its colour; the accent when absent (the CG's roundel: the text's).
    #[serde(default)]
    pub tone: Option<Tone>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeySymbol {
    #[default]
    Dot,
    /// The centre of gravity's roundel.
    Cg,
    Diamond,
    /// A control surface: a filled sliver.
    Surface,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Line,
    Dash,
}

/// A part of a motion layer's drawing that can be left out (`Layer::hide`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionPart {
    /// The markers on the part (the CG's roundel, the neutral point).
    Markers,
    /// The control surfaces drawn in the accent, and their turn in words.
    Surfaces,
}

/// A point of a layer drawn over the view: a symbol a fixed size on
/// screen, a label beside it. A mark that names one of its layer's
/// handles is that handle's look: drawn instead of the handle's dot,
/// dragged as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Mark {
    pub id: String,
    /// Millimetres, the part's frame.
    pub at: [f64; 3],
    #[serde(default)]
    pub symbol: MarkSymbol,
    #[serde(default)]
    pub label: Option<String>,
    /// Its colour; the accent when absent.
    #[serde(default)]
    pub tone: Option<Tone>,
    #[serde(default)]
    pub handle: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkSymbol {
    /// A dot.
    #[default]
    Dot,
    /// The centre of gravity's sign: a circle, two opposite quarters
    /// filled.
    Cg,
    /// A diamond (a neutral point).
    Diamond,
}

impl Layer {
    /// The input id its handles' drags go to.
    pub fn input_id(&self) -> &str {
        self.input.as_deref().unwrap_or(&self.id)
    }

    /// Whether the host draws this part of its motion.
    pub fn shows(&self, part: MotionPart) -> bool {
        !self.hide.contains(&part)
    }
}

fn yes() -> bool {
    true
}

/// A point of a layer the user drags in the view: drawn as the app's drag
/// handle, it follows the pointer
/// as its constraint allows, and each move is an input
/// (`mode.input {id: Layer::input_id, value: HandleMove}`) the extension
/// answers with the layer's new geometry and handles.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Handle {
    pub id: String,
    /// Where it is: millimetres, the part's frame.
    pub at: [f64; 3],
    /// It moves only along this direction through `at` (a box's face).
    #[serde(default)]
    pub along: Option<[f64; 3]>,
    /// It moves in the plane through `at` with this normal (an end of a
    /// line across the flow). Neither: in the plane facing the view.
    #[serde(default)]
    pub plane: Option<[f64; 3]>,
    /// What the status bar says while the pointer is on it.
    #[serde(default)]
    pub tip: String,
}

/// How a handle may move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum HandleMotion {
    Along([f64; 3]),
    InPlane([f64; 3]),
    FacingView,
}

impl Handle {
    pub fn motion(&self) -> HandleMotion {
        match (self.along, self.plane) {
            (Some(a), _) => HandleMotion::Along(a),
            (None, Some(n)) => HandleMotion::InPlane(n),
            (None, None) => HandleMotion::FacingView,
        }
    }
}

/// An input's value when a handle is dragged: where the pointer took it
/// (the part's frame, mm); `done` on the release.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandleMove {
    pub handle: String,
    pub at: [f64; 3],
    #[serde(default)]
    pub done: bool,
}

/// `mode.layer`'s layer: its kind and the fields that need no arrays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayerData {
    pub id: String,
    pub kind: LayerKind,
    #[serde(default)]
    pub min: Option<[f64; 3]>,
    #[serde(default)]
    pub max: Option<[f64; 3]>,
    #[serde(default)]
    pub from: Option<[f64; 3]>,
    #[serde(default)]
    pub to: Option<[f64; 3]>,
    /// A `motion` layer's metadata; its arrays are attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<Box<crate::motion::MotionMeta>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerKind {
    /// Triangles, coloured by a value per point.
    Surface,
    /// Polylines, coloured by a value per point.
    Lines,
    /// An outline box.
    Box,
    /// An arrow (where the flow comes from).
    Arrow,
    /// The part posed along time or another axis, played by the host
    /// (`LayerData::motion`, `crate::motion`).
    Motion,
    /// No geometry (removed).
    None,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A whole view parses into the types.
    #[test]
    fn the_documented_view_parses() {
        let view: View = serde_json::from_value(json!({
            "title": "",
            "status": "Wind Tunnel: solving (34%)",
            "busy": true,
            "state": {"simulations": []},
            "tree": {"title": "Simulations", "empty": "No simulations yet", "nodes": [
                {"id": "s1", "kind": "simulation", "label": "Flight Simulation 001", "icon": "flight",
                 "headline": {"text": "10%", "tone": "good"}, "rename": true, "delete": true,
                 "delete_ask": {"title": "Delete Flight Simulation 001 and its report?",
                                "text": "Its analyses, their settings and their reports go with it.",
                                "warning": "Its Wind Tunnel is running, and will be stopped."},
                 "children": [
                    {"id": "a1", "kind": "analysis", "label": "Wind Tunnel", "icon": "tunnel",
                     "summary": "Coarse",
                     "run": {"state": "running", "fraction": 0.34, "step": "Solving"},
                     "children": [
                        {"id": "r1", "kind": "report", "label": "Report · 13:40",
                         "headline": {"text": "drag 1.44 N"}}]},
                    {"id": "a2", "kind": "analysis", "label": "Flight Analysis",
                     "run": {"state": "waiting"}}]}]},
            "selected": "a1",
            "settings": {"node": "a1", "title": "Wind Tunnel", "subtitle": "in Flight Simulation 001",
                "sections": [{"title": "Flow", "controls": [
                    {"type": "number", "id": "speed", "label": "Speed", "value": 20, "unit": "m/s"},
                    {"type": "number", "id": "area", "label": "Reference area", "value": null,
                     "placeholder": 0.0123, "unit": "m²", "decimals": 4},
                    {"type": "choice", "id": "mesh", "label": "Mesh", "value": "coarse",
                     "options": [{"value": "coarse", "label": "Coarse"}, {"value": "fine", "label": "Fine"}]},
                    {"type": "select", "id": "role:Loft001", "label": "Wing", "value": "wing",
                     "options": [{"value": "wing", "label": "Wing"}, {"value": "out", "label": "Left out"}]},
                    {"type": "switch", "id": "ground", "label": "Ground", "value": false},
                    {"type": "slider", "id": "count", "label": "Lines", "value": 100, "min": 10, "max": 300}
                ]}],
                "advanced": [{"title": "Solving", "controls": [
                    {"type": "number", "id": "cores", "label": "Cores", "value": null, "placeholder": 4}]}],
                "foot": [{"type": "button", "action": "run", "label": "Run Wind Tunnel", "primary": true}]},
            "pane": {"node": "a1", "title": "Wind Tunnel · running",
                "actions": [{"action": "stop", "label": "Stop"}],
                "sections": [{"controls": [
                    {"type": "progress", "label": "Solving", "fraction": 0.4},
                    {"type": "steps", "steps": [{"label": "Mesh round the part", "detail": "289,831 cells",
                                                 "state": "done"},
                                                {"label": "Solve", "state": "running"}]},
                    {"type": "values", "rows": [{"label": "Cd", "value": "0.312", "strong": true}]},
                    {"type": "cards", "cards": [{"label": "Drag", "value": "1.44", "unit": "N"},
                                                {"label": "Static margin", "value": "10%", "tone": "good"}]},
                    {"type": "bars", "rows": [{"label": "Wing", "value": 0.45, "text": "0.453 N"}]},
                    {"type": "chart", "id": "residuals", "log_y": true,
                     "series": [{"label": "p", "points": [[1, 1.0], [2, 0.5]]}]},
                    {"type": "table", "columns": ["Body", "Drag"], "rows": [["Wing", "1.2 N"]],
                     "align": ["left", "right"]},
                    {"type": "note", "text": "Not run yet", "tone": "muted"}
                ]}]},
            "progress": {"node": "a1", "label": "Wind Tunnel", "step": "Solving", "fraction": 0.34,
                         "left": "3:10 left"},
            "bar": {"tab": "flight", "tabs": [
                {"id": "general", "label": "General", "new": {"kind": "general", "label": "New Simulation"},
                 "add": [{"kind": "wind_tunnel", "label": "Wind Tunnel", "icon": "tunnel"}]},
                {"id": "flight", "label": "Flight", "adds_to": "Flight Simulation 001",
                 "new": {"kind": "flight", "label": "New Simulation"},
                 "add": [{"kind": "flight_analysis", "label": "Flight Analysis", "disabled": true}],
                 "items": [{"action": "pressure", "label": "Pressure", "active": true, "size": "small"},
                           {"separator": true}]},
                {"id": "water", "label": "Water", "disabled": true}]},
            "part": "faded",
            "bodies": {"Pad": "ghost"},
            "pick": {"Loft001": "Leave Wing out of the simulation"},
            "layers": [{"id": "pressure", "label": "Pressure", "visible": true,
                        "legend": {"title": "Pressure coefficient", "min": -1.5, "max": 1.0,
                                   "palette": "diverging"}}],
            "banner": {"text": "The part changed since this run", "tone": "warning"}
        }))
        .unwrap();
        // the tree: found anywhere by id, its runs and results
        let tunnel = view.node("a1").unwrap();
        let run = tunnel.run.as_ref().unwrap();
        assert_eq!((run.state, run.fraction), (Phase::Running, Some(0.34)));
        assert_eq!(
            view.node("a2").unwrap().run.as_ref().unwrap().state,
            Phase::Waiting
        );
        let report = view.node("r1").unwrap();
        assert_eq!(report.headline.as_ref().unwrap().tone, Tone::Info);
        assert!(!report.rename && !report.delete, "only when it says so");
        let sim = view.node("s1").unwrap();
        assert_eq!(sim.headline.as_ref().unwrap().tone, Tone::Good);
        let ask = sim.delete_ask.as_ref().unwrap();
        assert!(ask.title.ends_with("its report?") && ask.warning.is_some());
        assert!(report.delete_ask.is_none(), "the host's own question then");
        // what runs or waits to, in tree order: closing asks first
        assert_eq!(
            view.runs().map(|n| n.id.as_str()).collect::<Vec<_>>(),
            ["a1", "a2"]
        );
        assert!(view.node("nope").is_none());
        // the panels: both levels and the foot are found, the level shown
        let settings = view.settings.as_ref().unwrap();
        assert_eq!(settings.level(false).len(), 1);
        assert_eq!(settings.level(true)[0].title.as_deref(), Some("Solving"));
        assert_eq!(view.controls().filter(|c| c.id().is_some()).count(), 8);
        let area = view.controls().find(|c| c.id() == Some("area")).unwrap();
        let Control::Number(area) = area else {
            panic!()
        };
        assert_eq!((area.value, area.placeholder), (None, Some(0.0123)));
        assert!(matches!(
            view.controls().find(|c| c.id() == Some("role:Loft001")),
            Some(Control::Select(_))
        ));
        let pane = view.pane.as_ref().unwrap();
        assert_eq!(pane.actions[0].action, "stop");
        assert!(pane.controls().any(|c| matches!(c, Control::Steps(s)
            if s.steps[0].state == StepState::Done && s.steps[1].state == StepState::Running)));
        assert!(
            pane.controls()
                .any(|c| matches!(c, Control::Cards(k) if k.cards[1].tone == Tone::Good))
        );
        // the bar: tabs with New and Add, small items, the one to show
        assert_eq!(view.bar.tab.as_deref(), Some("flight"));
        let flight = view.bar_tab("flight").unwrap();
        assert_eq!(flight.new.as_ref().unwrap().kind, "flight");
        assert!(flight.add[0].disabled);
        let Item::Button(pressure) = &flight.items[0] else {
            panic!("a button")
        };
        assert_eq!(pressure.size, Size::Small);
        assert!(matches!(
            flight.items[1],
            Item::Separator { separator: true }
        ));
        assert!(view.bar_tab("water").unwrap().disabled);
        assert_eq!(
            view.progress.as_ref().unwrap().left.as_deref(),
            Some("3:10 left")
        );
        assert_eq!(view.part, PartLook::Faded);
        assert_eq!(view.bodies["Pad"], PartLook::Ghost);
        assert_eq!(view.pick["Loft001"], "Leave Wing out of the simulation");
        let legend = view.layer("pressure").unwrap().legend.as_ref().unwrap();
        assert_eq!(legend.palette, PaletteName::Diverging);
        assert!(view.layer("pressure").unwrap().show_legend);
        assert_eq!(view.banner.unwrap().tone, Tone::Warning);
        assert_eq!(view.forward, None, "the standard views as they are");
        let v: View = serde_json::from_value(json!({"forward": [0, -1, 0]})).unwrap();
        assert_eq!(v.forward, Some([0.0, -1.0, 0.0]));
    }

    /// Plots: rows under a report, the one showing, a
    /// report's sections linked to them, a section headed by a switch, a
    /// motion's playback bound in a panel, a layer's key and what of its
    /// motion it leaves out.
    #[test]
    fn plots_their_sections_and_their_settings_on_the_wire() {
        let view: View = serde_json::from_value(json!({
            "tree": {"nodes": [{"id": "a1", "kind": "analysis", "label": "Flight Analysis", "children": [
                {"id": "r1", "kind": "report", "label": "Report · 14:02", "children": [
                    {"id": "r1/balance", "kind": "plot", "label": "Balance", "icon": "balance"},
                    {"id": "r1/speed_range", "kind": "plot", "label": "Speed Range"}]},
                {"id": "r0", "kind": "report", "label": "Report · 11:18", "folded": true, "children": [
                    {"id": "r0/balance", "kind": "plot", "label": "Balance"}]}]}]},
            "selected": "r1/speed_range",
            "settings": {"node": "r1/speed_range", "title": "Speed Range", "sections": [
                {"controls": [{"type": "playback", "layer": "speeds"}]},
                {"title": "Also show", "controls": [
                    {"type": "switch", "id": "markers", "label": "CG and neutral point", "value": true}]},
                {"switch": {"id": "pressure", "label": "Pressure", "value": true}, "controls": [
                    {"type": "range", "label": "Range",
                     "from": {"id": "cp_min", "label": "From", "value": -1},
                     "to": {"id": "cp_max", "label": "To", "value": null, "placeholder": 1}}]}]},
            "pane": {"node": "r1", "title": "Report", "sections": [
                {"title": "Balance", "plot": "r1/balance"},
                {"title": "Speed Range", "plot": "r1/speed_range", "shown": true}]},
            "layers": [{"id": "speeds", "visible": true, "hide": ["surfaces"],
                        "key": [{"symbol": "cg", "label": "CG", "tone": "info"},
                                {"symbol": "arrow_up", "label": "Lift", "tone": "good"}]}]
        }))
        .unwrap();
        let sel = view.selected.as_deref();
        assert_eq!(view.showing_plot(sel).unwrap().label, "Speed Range");
        assert_eq!(
            view.showing_plot(Some("r1")).unwrap().id,
            "r1/balance",
            "a report's row shows its first plot"
        );
        assert!(view.showing_plot(Some("a1")).is_none());
        assert_eq!(view.ancestors("r1/balance"), ["r1", "a1"]);
        assert_eq!(view.parent_of("r0").unwrap().id, "a1");
        assert!(view.node("r0").unwrap().folded && !view.node("r1").unwrap().folded);
        let settings = view.settings.as_ref().unwrap();
        assert!(matches!(&settings.sections[0].controls[0],
            Control::Playback(p) if p.layer == "speeds"));
        let sw = settings.sections[2].switch.as_ref().unwrap();
        assert_eq!((sw.id.as_str(), sw.value), ("pressure", true));
        let range = &settings.sections[2].controls[0];
        let ids: Vec<&str> = range.numbers().iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, ["cp_min", "cp_max"]);
        assert_eq!(range.numbers()[1].placeholder, Some(1.0));
        let pane = view.pane.as_ref().unwrap();
        assert_eq!(pane.sections[1].plot.as_deref(), Some("r1/speed_range"));
        assert!(pane.sections[1].shown && !pane.sections[0].shown);
        let speeds = view.layer("speeds").unwrap();
        assert!(!speeds.shows(MotionPart::Surfaces) && speeds.shows(MotionPart::Markers));
        assert_eq!(speeds.key[1].symbol, KeySymbol::ArrowUp);
        assert_eq!(speeds.key[1].tone, Some(Tone::Good));
    }

    #[test]
    fn a_bare_view_is_empty_not_an_error() {
        let view: View = serde_json::from_value(json!({})).unwrap();
        assert_eq!(view, View::default());
        assert_eq!(view.part, PartLook::Shown);
        assert!(view.bodies.is_empty() && view.tree.nodes.is_empty());
        assert!(view.settings.is_none() && view.pane.is_none());
    }

    /// A refusal: in the view
    /// answered, naming the button it answers; the tool pane's warning
    /// row a note with a title; the modes a list with Play.
    #[test]
    fn a_refusal_names_what_it_answers() {
        let view: View = serde_json::from_value(json!({
            "selected": "r1/flight_modes",
            "settings": {"node": "r1/flight_modes", "title": "Flight Modes", "sections": [
                {"controls": [
                    {"type": "note", "tone": "warning", "title": "The modes can't play",
                     "text": "This report is from before Flow could play its flight."},
                    {"type": "list", "rows": [
                        {"label": "Short period", "button": {"action": "play_mode",
                         "args": {"mode": "short_period"}, "label": "Play Short period", "icon": "play"}},
                        {"label": "Phugoid", "selected": true, "button": {"action": "play_mode",
                         "args": {"mode": "phugoid"}, "label": "Play Phugoid", "icon": "play"}}]}]}],
                "foot": [{"type": "button", "action": "fly", "label": "Fly Again"}]},
            "refusal": {"title": "Can't play the phugoid",
                        "reason": "This report is from before Flow could play its flight.",
                        "todo": "Run the Flight Analysis again: its new report plays.",
                        "on": {"node": "r1/flight_modes", "action": "play_mode",
                               "args": {"mode": "phugoid"}}}
        }))
        .unwrap();
        let r = view.refusal.as_ref().unwrap();
        assert_eq!(r.title, "Can't play the phugoid");
        assert!(r.todo.is_some());
        let on = r.on.as_ref().unwrap();
        let p = view.settings.as_ref().unwrap();
        let Control::Note(n) = &p.sections[0].controls[0] else {
            panic!("a note")
        };
        assert_eq!(n.title.as_deref(), Some("The modes can't play"));
        let Control::List(l) = &p.sections[0].controls[1] else {
            panic!("a list")
        };
        assert!(l.rows[1].selected && !l.rows[0].selected);
        let asked = p.asked(false);
        let named: Vec<&Asked> = asked.iter().filter(|a| on.names(a)).collect();
        assert_eq!(named.len(), 1, "the phugoid's Play, not the short period's");
        assert_eq!(named[0].args, json!({"mode": "phugoid"}));
        assert!(asked.contains(&Asked::action(Some("r1/flight_modes"), "fly", &Value::Null)));
        // a refusal naming no args names every button of that action; one
        // naming a row is not a button
        let any = Asked::action(Some("r1/flight_modes"), "play_mode", &Value::Null);
        assert_eq!(asked.iter().filter(|a| any.names(a)).count(), 2);
        assert!(!Asked::row("r1/flight_modes").names(named[0]));
        // a view without one has none
        let bare: View = serde_json::from_value(json!({})).unwrap();
        assert!(bare.refusal.is_none());
    }

    /// A panel without an advanced level shows its sections at both.
    #[test]
    fn a_panel_without_an_advanced_level_shows_the_same_at_both() {
        let p: Panel = serde_json::from_value(json!({"node": "r1", "title": "Report",
            "sections": [{"title": "Drag"}]}))
        .unwrap();
        assert_eq!(p.level(true), p.level(false));
    }

    /// The verbs' params on the wire.
    #[test]
    fn verbs_on_the_wire() {
        let v = serde_json::to_value(NodeParams {
            session: 2,
            node: "a1".into(),
        })
        .unwrap();
        assert_eq!(v, json!({"session": 2, "node": "a1"}));
        let v = serde_json::to_value(RenameParams {
            session: 2,
            node: "s1".into(),
            label: "Glide".into(),
        })
        .unwrap();
        assert_eq!(v, json!({"session": 2, "node": "s1", "label": "Glide"}));
        let k: KindParams =
            serde_json::from_value(json!({"session": 2, "kind": "wind_tunnel", "node": "s1"}))
                .unwrap();
        assert_eq!(
            (k.kind.as_str(), k.node.as_deref()),
            ("wind_tunnel", Some("s1"))
        );
        let k: KindParams =
            serde_json::from_value(json!({"session": 2, "kind": "flight"})).unwrap();
        assert_eq!(k.node, None);
        let i: InputParams =
            serde_json::from_value(json!({"session": 1, "id": "speed", "value": 30})).unwrap();
        assert_eq!(i.node, None, "a view-wide input names no node");
        let r: Replaced = serde_json::from_value(json!({"replaced": [
            {"mode": "study", "state": {"setup": {"speed": 20}}}, {"mode": "study"}]}))
        .unwrap();
        assert_eq!(r.replaced.len(), 2);
        assert_eq!(r.replaced[1].state, Value::Null);
    }

    /// An example of `part.mass` parses, and every field
    /// goes back out, nulls too.
    #[test]
    fn the_documented_part_mass_parses() {
        let doc = json!({"revision": 3,
         "bodies": [
           {"id": "Loft001", "name": "Wing", "kind": "solid", "material": "PLA",
            "density": 1240.0, "volume": 412000.0, "area": 96500.0, "mass": 0.51088,
            "centre": [0.0, 112.0, 18.0],
            "inertia": [[0.0021, 0.0, 0.0], [0.0, 0.0193, 0.0], [0.0, 0.0, 0.0212]],
            "note": null, "overridden": false},
           {"id": "Pad", "name": "Battery", "kind": "solid", "material": null,
            "density": null, "volume": 98000.0, "area": 13300.0, "mass": 0.18,
            "centre": [0.0, 60.0, 10.0],
            "inertia": [[0.00002, 0.0, 0.0], [0.0, 0.00012, 0.0], [0.0, 0.0, 0.00013]],
            "note": null, "overridden": true},
           {"id": "Pad001", "name": "Camera", "kind": "solid", "material": null,
            "density": null, "volume": 14500.0, "area": 3900.0, "mass": null,
            "centre": [0.0, -205.0, 51.0], "inertia": null,
            "note": "Camera does not have a material", "overridden": false},
           {"id": "Loft002", "name": "Skin", "kind": "surface", "material": null,
            "density": null, "volume": null, "area": 41000.0, "mass": null,
            "centre": [0.0, 110.0, 20.0], "inertia": null,
            "note": "Skin is a surface. It does not have a thickness, so it does not have a mass.",
            "overridden": false}],
         "mass": 0.69088, "centre": [0.0, 98.4, 15.9],
         "inertia": [[0.0028, 0.0, 0.0], [0.0, 0.0201, 0.0], [0.0, 0.0, 0.0220]],
         "unweighed": ["Pad001"]});
        let r: MassResult = serde_json::from_value(doc.clone()).unwrap();
        assert_eq!(r.bodies[0].material.as_deref(), Some("PLA"));
        assert_eq!(r.bodies[1].mass, Some(0.18));
        assert!(r.bodies[1].overridden, "its weight typed");
        assert_eq!(r.bodies[2].mass, None);
        assert_eq!(r.unweighed, ["Pad001"]);
        assert_eq!(serde_json::to_value(&r).unwrap(), doc, "nulls written out");
        let p: MassParams = serde_json::from_value(json!({"session": 2})).unwrap();
        assert_eq!(p.bodies, None, "every body");
    }

    /// An example of `part.sections`.
    #[test]
    fn the_documented_part_sections_parses() {
        let p: SectionsParams = serde_json::from_value(json!({
            "session": 2, "bodies": ["Loft001", "Loft002"], "span": [-1, 0, 0], "stations": null
        }))
        .unwrap();
        assert_eq!(p.span, Some([-1.0, 0.0, 0.0]));
        assert_eq!(p.stations, None, "the engine's spacing");
        let doc = json!({"revision": 3, "span": [-1.0, 0.0, 0.0], "extent": [-450.0, 450.0],
            "kinks": [-410.0, -110.0, 110.0, 410.0],
            "stations": [{"at": 0.0, "outlines": [{"body": "Loft001", "closed": true,
                "points": [[0.0, 150.0, 0.33], [0.0, -170.0, 0.0], [0.0, 150.0, -0.33]]}]}]});
        let r: SectionsResult = serde_json::from_value(doc.clone()).unwrap();
        assert_eq!(r.revision, 3);
        assert_eq!(r.cut.stations[0].outlines[0].body.as_str(), "Loft001");
        assert_eq!(serde_json::to_value(&r).unwrap(), doc);
    }

    /// A layer's tone and marks, a scale, a chart's
    /// dots, range, marks and shade.
    #[test]
    fn marks_scales_and_chart_marks_parse() {
        let l: Layer = serde_json::from_value(json!({
            "id": "balance", "visible": true, "tone": "good", "input": "cg_handle",
            "handles": [{"id": "cg", "at": [0, 4, 4], "along": [0, 1, 0]}],
            "marks": [{"id": "cg", "at": [0, 4, 4], "symbol": "cg", "label": "CG 174 mm",
                       "tone": "info", "handle": "cg"},
                      {"id": "np", "at": [0, 28, 4], "symbol": "diamond"}]
        }))
        .unwrap();
        assert_eq!(l.tone, Some(Tone::Good));
        assert_eq!(l.marks[0].symbol, MarkSymbol::Cg);
        assert_eq!(l.marks[0].handle.as_deref(), Some("cg"));
        assert_eq!((l.marks[1].tone, l.marks[1].label.as_deref()), (None, None));
        let c: Control = serde_json::from_value(json!({
            "type": "scale", "label": "Static margin 10%", "verdict": "Stable", "tone": "good",
            "min": -0.05, "max": 0.25, "value": 0.10,
            "zones": [{"from": -0.05, "to": 0.0, "tone": "error"}, {"from": 0.0, "to": 0.05, "tone": "warning"},
                      {"from": 0.05, "to": 0.15, "tone": "good"}, {"from": 0.15, "to": 0.25, "tone": "warning"}],
            "detail": "Neutral point 198 mm · CG range 163–186 mm"
        }))
        .unwrap();
        let Control::Scale(sc) = c else {
            panic!("a scale")
        };
        assert_eq!(
            (sc.zones.len(), sc.value, sc.tone),
            (4, Some(0.10), Tone::Good)
        );
        assert_eq!(sc.unit, None, "no ends");
        // A speed bar, its ticks toned, its ends written
        let c: Control = serde_json::from_value(json!({
            "type": "scale", "min": 0, "max": 25, "unit": "m/s",
            "zones": [{"from": 0, "to": 9.1, "tone": "error"}, {"from": 9.1, "to": 13.7, "tone": "good"}],
            "marks": [{"at": 9.1, "label": "Stall 9.1", "tone": "error"}, {"at": 12.2, "label": "Trim 12.2"}]
        }))
        .unwrap();
        let Control::Scale(sc) = c else {
            panic!("a scale")
        };
        assert_eq!(sc.unit.as_deref(), Some("m/s"));
        assert_eq!(
            (sc.marks[0].tone, sc.marks[1].tone),
            (Some(Tone::Error), None)
        );
        // Verdicts, with a word on a badge or a dot
        let c: Control = serde_json::from_value(json!({
            "type": "verdicts", "rows": [
                {"label": "Pitch", "verdict": "Stable", "tone": "good",
                 "text": "the nose comes back after a bump", "tip": "The static margin: 10%"},
                {"label": "Phugoid", "tone": "warning", "text": "the swoop grows, doubling in 152 s"}]
        }))
        .unwrap();
        let Control::Verdicts(v) = c else {
            panic!("verdicts")
        };
        assert_eq!(v.rows[0].verdict.as_deref(), Some("Stable"));
        assert!(v.rows[0].button.is_none());
        assert_eq!(
            (v.rows[1].verdict.as_deref(), v.rows[1].tone),
            (None, Tone::Warning)
        );
        // A mode's Play at its row's end; the speed
        // bar's thumb and a trace's line bound to a motion's playhead
        let r: VerdictRow = serde_json::from_value(json!({
            "label": "Phugoid", "tone": "good", "text": "a slow swoop",
            "button": {"action": "play_mode", "args": {"mode": "phugoid"}, "label": "Play Phugoid",
                       "icon": "play"}}))
        .unwrap();
        let b = r.button.unwrap();
        assert_eq!(
            (b.action.as_str(), b.args["mode"].as_str()),
            ("play_mode", Some("phugoid"))
        );
        let sc: ScaleControl =
            serde_json::from_value(json!({"min": 0, "max": 25, "playhead": "speeds"})).unwrap();
        assert_eq!(sc.playhead.as_deref(), Some("speeds"));
        let ch: ChartControl = serde_json::from_value(json!({
            "id": "roll", "playhead": "motion",
            "series": [{"label": "001", "points": [[0, 0]]}, {"label": "002", "points": [[0, 0]], "dash": true}]
        }))
        .unwrap();
        assert_eq!(
            (ch.playhead.as_deref(), ch.series[0].dash, ch.series[1].dash),
            (Some("motion"), false, true)
        );
        let ch: ChartControl = serde_json::from_value(json!({
            "id": "lift", "x_range": [-4, 12],
            "series": [{"label": "Lift", "points": [[-4, -0.2]], "dots": true}],
            "marks": [{"x": 6.2, "label": "trim 6.2°"}],
            "shade": [{"from": 8, "to": 9, "tone": "error", "label": "stall"}]
        }))
        .unwrap();
        assert!(ch.series[0].dots);
        assert_eq!(ch.x_range, Some([-4.0, 12.0]));
        assert_eq!((ch.marks[0].x, ch.shade[0].tone), (6.2, Tone::Error));
    }

    #[test]
    fn a_pick_on_the_wire() {
        let p = PickParams {
            session: 3,
            body: "Loft001".into(),
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v, json!({"session": 3, "body": "Loft001"}));
        assert_eq!(serde_json::from_value::<PickParams>(v).unwrap(), p);
    }

    #[test]
    fn handles_say_how_they_move_and_where_their_drags_go() {
        let l: Layer = serde_json::from_value(json!({
            "id": "seeds", "visible": true, "input": "seeds",
            "handles": [
                {"id": "z+", "at": [0, 0, 60], "along": [0, 0, 1], "tip": "Drag the top"},
                {"id": "a", "at": [-500, -400, 40], "plane": [0, 1, 0]},
                {"id": "c", "at": [0, 0, 0]}
            ]
        }))
        .unwrap();
        assert_eq!(l.input_id(), "seeds");
        assert_eq!(l.handles[0].motion(), HandleMotion::Along([0.0, 0.0, 1.0]));
        assert_eq!(l.handles[0].tip, "Drag the top");
        assert_eq!(
            l.handles[1].motion(),
            HandleMotion::InPlane([0.0, 1.0, 0.0])
        );
        assert_eq!(l.handles[2].motion(), HandleMotion::FacingView);
        // without handles or an input: none, and drags would go to its id
        let plain: Layer = serde_json::from_value(json!({"id": "tunnel"})).unwrap();
        assert!(plain.handles.is_empty());
        assert_eq!(plain.input_id(), "tunnel");
        let m = HandleMove {
            handle: "z+".into(),
            at: [0.0, 0.0, 75.5],
            done: true,
        };
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(
            v,
            json!({"handle": "z+", "at": [0.0, 0.0, 75.5], "done": true})
        );
        assert_eq!(serde_json::from_value::<HandleMove>(v).unwrap(), m);
    }

    #[test]
    fn layer_data_kinds() {
        let l: LayerData = serde_json::from_value(
            json!({"id": "tunnel", "kind": "box", "min": [0, 0, 0], "max": [1, 2, 3]}),
        )
        .unwrap();
        assert_eq!(l.kind, LayerKind::Box);
        assert_eq!(l.max, Some([1.0, 2.0, 3.0]));
        let l: LayerData = serde_json::from_value(json!({"id": "x", "kind": "none"})).unwrap();
        assert_eq!(l.kind, LayerKind::None);
    }

    /// An axis control and picks parse, and a pick goes
    /// back out as the doc shows it.
    #[test]
    fn an_axis_control_and_its_picks_on_the_wire() {
        let c: Control = serde_json::from_value(json!({
            "type": "axis", "id": "hinge:Loft002", "label": "Elevon R", "value": null,
            "picks": ["edge", "axis"], "empty": "Select a hinge",
            "hint": "Click Elevon R's hinge: a straight edge or an axis", "waiting": true}))
        .unwrap();
        let Control::Axis(a) = &c else {
            panic!("an axis control")
        };
        assert_eq!(c.id(), Some("hinge:Loft002"));
        assert!(a.waiting && a.value.is_none());
        assert!(a.takes(AxisKind::Edge) && a.takes(AxisKind::Axis));
        assert_eq!(a.empty.as_deref(), Some("Select a hinge"));
        // without `picks`: edges and axes; edges only when it says so
        let a: AxisControl = serde_json::from_value(json!({"id": "h", "label": "Hinge"})).unwrap();
        assert_eq!(a.picks, [AxisKind::Edge, AxisKind::Axis]);
        assert!(!a.waiting);
        let a: AxisControl =
            serde_json::from_value(json!({"id": "h", "label": "Hinge", "picks": ["edge"]}))
                .unwrap();
        assert!(!a.takes(AxisKind::Axis));
        // an edge picked: its ends, its element and body; nothing else
        let edge = AxisPick {
            from: [110.0, 102.8, 14.0],
            to: [410.0, 214.5, 25.4],
            edge: Some("Edge57".into()),
            body: Some("Loft002".into()),
            axis: None,
            label: "Edge · 320 mm".into(),
        };
        let v = serde_json::to_value(&edge).unwrap();
        assert_eq!(
            v,
            json!({"from": [110.0, 102.8, 14.0], "to": [410.0, 214.5, 25.4], "edge": "Edge57",
                   "body": "Loft002", "label": "Edge · 320 mm"})
        );
        assert_eq!(serde_json::from_value::<AxisPick>(v).unwrap(), edge);
        let (dir, len) = edge.direction().unwrap();
        assert!((len - 320.0).abs() < 1.0, "{len}");
        assert!((dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2] - 1.0).abs() < 1e-12);
        // an axis picked: its name
        let axis: AxisPick = serde_json::from_value(json!({
            "from": [0, -40, 0], "to": [0, 40, 0], "axis": "Axis001", "label": "Axis1"}))
        .unwrap();
        assert_eq!(
            (axis.axis.as_deref(), axis.edge.as_deref()),
            (Some("Axis001"), None)
        );
        assert!(
            AxisPick {
                to: axis.from,
                ..axis.clone()
            }
            .direction()
            .is_none(),
            "a point is no line"
        );
        // as the input's value, and inside a control's value
        let i: InputParams = serde_json::from_value(json!({"session": 1, "node": "a1",
            "id": "hinge:Loft002", "value": serde_json::to_value(&axis).unwrap()}))
        .unwrap();
        assert_eq!(serde_json::from_value::<AxisPick>(i.value).unwrap(), axis);
        let c = Control::Axis(AxisControl {
            id: "hinge:Loft002".into(),
            label: "Elevon R".into(),
            value: Some(axis.clone()),
            picks: vec![AxisKind::Axis],
            ..Default::default()
        });
        let back: Control = serde_json::from_value(serde_json::to_value(&c).unwrap()).unwrap();
        assert_eq!(back, c);
    }

    /// The part's axes ride in `PartInfo`; a dashed layer says so.
    #[test]
    fn part_axes_and_dashed_layers() {
        let p: PartInfo = serde_json::from_value(json!({
            "label": "Flying Wing", "revision": 3, "units": "mm", "bodies": [],
            "axes": [{"name": "Axis001", "label": "Axis1", "origin": [0, 0, 0],
                      "direction": [1, 0, 0]}]}))
        .unwrap();
        assert_eq!(p.axes[0].label, "Axis1");
        assert_eq!(p.axes[0].direction, [1.0, 0.0, 0.0]);
        let back: PartInfo = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
        assert_eq!(back, p);
        // an earlier host's part: no axes
        let old: PartInfo = serde_json::from_value(
            json!({"label": "P", "revision": 1, "units": "mm", "bodies": []}),
        )
        .unwrap();
        assert!(old.axes.is_empty());
        let l: Layer = serde_json::from_value(json!({"id": "hinges_to_pick", "visible": true,
            "dash": true, "over": true, "width": 2.0}))
        .unwrap();
        assert!(l.dash && l.over);
        let plain: Layer = serde_json::from_value(json!({"id": "hinges"})).unwrap();
        assert!(!plain.dash && !plain.over);
    }
}
