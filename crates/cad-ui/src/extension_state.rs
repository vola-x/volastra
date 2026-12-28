//! Extensions in the application state: their commands in the
//! registry, their mode tabs beside the parts they read, the requests and
//! answers (`mode.*` out, views, layers, `part.mesh` and `part.mass` in:
//! the mass asks the engine first), following a
//! part's changes, saving a tab's state with its part, and a stopped
//! extension's tabs. No GPUI: the views are `extension_views`, the host
//! itself `cad-extension`.
//!
//! A tab is like a drawing's: opened from a part with a
//! command the extension's manifest declares, shown next to the part's
//! tab, one per part and mode, following the part as it changes, reading
//! it only. Its view (protocol 2) is whatever the
//! extension last sent: a tree of nodes in the left pane (a flow tab's
//! simulations, analyses and reports), the selected node's settings
//! floating in the view, a report or a run in the right pane, a run's
//! progress in a pill, the command bar's tabs, layers. The host draws it
//! and turns every click into a command: the tree's verbs (select, run,
//! stop, new, add, rename, delete) are `extension.<verb>`. What is only
//! the host's (which rows are folded, the settings' level, the bar's tab,
//! a name being typed) stays here.
//!
//! A layer's handles (a seed box's faces) drag in the view: each move is
//! the command `extension.input` with the handle's new place, the
//! extension answers with the layer moved, and the dragged handle shows
//! where the pointer took it meanwhile.

use crate::app_state::{AppState, CameraAnim, KernelReply, OpenDocument, SNAP_DURATION, block};
use crate::text_field::{KeyMods, TextField};
use cad_commands::{Category, CommandId, CommandSpec, When};
use cad_core::ids::{DocId, ObjectName};
use cad_extension::connection::{CallError, Incoming, Outgoing, Reply};
use cad_extension::geometry::{LayerGeometry, PartMesh};
use cad_extension::manifest::Verb;
use cad_extension::protocol::{
    self, ActionParams, BarTab, BodyInfo, Control, Handle, HandleMotion, HandleMove, InputParams,
    KindParams, LayerEvent, LogEvent, MassParams, MeshParams, Node, NodeParams, OpenParams,
    PartInfo, PartLook, PartParams, PickParams, RenameParams, ReplacedTab, ReplayParams, Session,
    SessionParams, View, ViewEvent, method,
};
use cad_extension::{Host, HostEvent, StartOptions};
use cad_protocol::attachments::TessellatedShape;
use cad_protocol::envelope::ErrorCode;
use cad_protocol::evaluate::MassPropertiesResult;
use cad_render::camera::{Camera, StandardView, ease};
use cad_render::scene::{DataSurface, Highlight, LineSet, Scene, Shading};
use cad_theme::Theme;
use cad_theme::data::{self, Palette};
use cad_words::ui::extension_state as words;
use futures::FutureExt as _;
use futures::future::BoxFuture;
use glam::DVec3;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// The file section a part's extension tabs are saved in
/// (`files::section`).
pub const SECTION: &str = "extensions";

/// What is being typed in a tab.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// A number field of a panel: the node whose panel it is, its id.
    Field { node: Option<String>, id: String },
    /// A node's new name, in its row (F2, a double-click, Rename).
    Rename(String),
}

/// A number or a name being typed into one of a tab's fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Typing {
    pub target: Target,
    pub buf: TextField,
}

impl Typing {
    /// Whether this is the number field `id` (of the panel of `node`).
    pub fn is_field(&self, node: &str, id: &str) -> bool {
        matches!(&self.target, Target::Field { node: n, id: i }
            if i == id && n.as_deref().is_none_or(|n| n == node))
    }

    /// The node being renamed.
    pub fn renaming(&self) -> Option<&str> {
        match &self.target {
            Target::Rename(n) => Some(n),
            Target::Field { .. } => None,
        }
    }
}

/// A view's tree as rows: each node, then its children unless it is
/// folded (`collapsed`).
pub fn tree_rows<'a>(view: &'a View, collapsed: &BTreeSet<String>) -> Vec<TreeRow<'a>> {
    fn walk<'a>(
        nodes: &'a [Node],
        collapsed: &BTreeSet<String>,
        depth: usize,
        parent: Option<&'a str>,
        out: &mut Vec<TreeRow<'a>>,
    ) {
        for n in nodes {
            let open = (!n.children.is_empty()).then(|| !collapsed.contains(&n.id));
            out.push(TreeRow {
                node: n,
                depth,
                parent,
                open,
            });
            if open == Some(true) {
                walk(&n.children, collapsed, depth + 1, Some(&n.id), out);
            }
        }
    }
    let mut out = Vec::new();
    walk(&view.tree.nodes, collapsed, 0, None, &mut out);
    out
}

/// One row of the tree as the left pane shows it: a node, how deep, and
/// whether its children show.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeRow<'a> {
    pub node: &'a Node,
    pub depth: usize,
    /// Its parent's id (the tree's top: none).
    pub parent: Option<&'a str>,
    /// Has children: whether they show.
    pub open: Option<bool>,
}

/// What a tab's scene was built from: layer and part revisions, the
/// theme, each layer's legend and visibility, the part's look.
type BuiltFrom = (u64, u64, String, Vec<(String, bool)>, String);

/// How near a handle the pointer grabs it, in view pixels (the feature
/// tools' handles take the same).
pub const HANDLE_GRAB_PX: f64 = 14.0;

/// A layer's handle being dragged (`Layer::handles`).
#[derive(Clone, Debug, PartialEq)]
pub struct HandleDrag {
    pub layer: String,
    pub handle: String,
    /// The input its moves go to (`Layer::input_id`).
    pub input: String,
    /// Where the handle was when pressed.
    start: DVec3,
    /// How the pointer moves it, settled at the press.
    motion: DragMotion,
    /// Where it is now.
    pub at: DVec3,
}

/// A handle's motion as the pointer drives it: along an axis (the
/// distance along it at the press), in a plane (the pointer's point in it
/// at the press), or in the plane facing the view, kept in a plane when
/// the handle's plane is seen edge-on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum DragMotion {
    Along { axis: DVec3, from: f64 },
    InPlane { normal: DVec3, from: DVec3 },
    FacingView { keep_in: Option<DVec3>, from: DVec3 },
}

impl HandleDrag {
    /// Starts a drag of `handle` from the pointer's ray; `None` when the
    /// ray runs along the handle's axis (no distance to read).
    fn begin(
        layer: &protocol::Layer,
        handle: &Handle,
        at: DVec3,
        o: DVec3,
        d: DVec3,
    ) -> Option<Self> {
        use cad_render::manipulator::{axis_param, plane_point, view_plane_point};
        let motion = match handle.motion() {
            HandleMotion::Along(a) => {
                let axis = DVec3::from_array(a).normalize_or_zero();
                DragMotion::Along {
                    axis,
                    from: axis_param(o, d, at, axis)?,
                }
            }
            HandleMotion::InPlane(n) => {
                let normal = DVec3::from_array(n);
                match plane_point(o, d, at, normal) {
                    Some(from) => DragMotion::InPlane { normal, from },
                    None => DragMotion::FacingView {
                        keep_in: Some(normal),
                        from: view_plane_point(o, d, at, Some(normal)),
                    },
                }
            }
            HandleMotion::FacingView => DragMotion::FacingView {
                keep_in: None,
                from: view_plane_point(o, d, at, None),
            },
        };
        Some(Self {
            layer: layer.id.clone(),
            handle: handle.id.clone(),
            input: layer.input_id().to_owned(),
            start: at,
            motion,
            at,
        })
    }

    /// Follows the pointer's ray; false when this ray gives no place.
    fn to(&mut self, o: DVec3, d: DVec3) -> bool {
        use cad_render::manipulator::{axis_param, plane_point, view_plane_point};
        let at = match self.motion {
            DragMotion::Along { axis, from } => {
                let Some(t) = axis_param(o, d, self.start, axis) else {
                    return false;
                };
                self.start + axis * (t - from)
            }
            DragMotion::InPlane { normal, from } => {
                let Some(p) = plane_point(o, d, self.start, normal) else {
                    return false;
                };
                self.start + (p - from)
            }
            DragMotion::FacingView { keep_in, from } => {
                self.start + (view_plane_point(o, d, self.start, keep_in) - from)
            }
        };
        if !at.is_finite() {
            return false;
        }
        self.at = at;
        true
    }

    /// The input's value for this move.
    fn value(&self, done: bool) -> Value {
        serde_json::to_value(HandleMove {
            handle: self.handle.clone(),
            at: self.at.to_array(),
            done,
        })
        .unwrap_or_default()
    }
}

/// One open tab of an extension's mode.
pub struct ExtTab {
    pub session: Session,
    pub extension: String,
    pub mode: String,
    /// The part it reads.
    pub part: DocId,
    /// The part's units: lengths it says of the part read in them
    /// (kept in step by `AppState::sync_variables`).
    pub units: cad_core::units::Units,
    /// Its number among this part's tabs of the mode: 1 (one per part
    /// since protocol 2; kept in the file for earlier ones).
    pub number: u32,
    /// The part's name, for the tab's.
    pub part_label: String,
    /// What the extension last sent.
    pub view: View,
    /// Nodes whose children are folded away (the host's alone).
    pub collapsed: BTreeSet<String>,
    /// Nodes seen in a view: a node that starts folded (`Node::folded`)
    /// folds only the first time.
    known: BTreeSet<String>,
    /// Where the right pane scrolls to at its next draw: a plot (its
    /// section to the top) or its report (the top); set when the
    /// extension's selection changes.
    pub pane_scroll: std::rc::Rc<std::cell::RefCell<Option<String>>>,
    /// The settings show their advanced level (Simple | Advanced).
    pub advanced: bool,
    /// The command-bar tab chosen (`BarTab::id`).
    pub bar_tab: Option<String>,
    /// The app's View tab shows in the bar, after the extension's own
    /// (Fit, the standard views).
    pub view_tab: bool,
    /// The view's display, as a part's (left of the navigator): bodies
    /// in their materials, else the modelling look; it opens as the part
    /// shows. Edges are `scene.hide_edges`, Shadows and
    /// Ambient Occlusion `scene.shadows` and `scene.occlusion`, Perspective
    /// the camera's.
    pub render: bool,
    pub matcap: cad_render::looks::Matcap,
    /// The looks menu under Render is open.
    pub looks_open: bool,
    /// What lights the Render look, as a part's, and
    /// whether its menu is open.
    pub environment: Option<cad_render::environment::Preset>,
    pub environments_open: bool,
    /// The extension's `bar.tab` last seen: the bar follows it when it
    /// changes (a Flight simulation selected shows Flight).
    bar_hint: Option<String>,
    /// A node clicked whose `mode.select` is not answered yet: it shows
    /// selected meanwhile.
    pub selecting: Option<String>,
    pub layers: BTreeMap<String, LayerGeometry>,
    /// Bumped when a layer's geometry arrives (the scene rebuilds).
    layers_version: u64,
    pub scene: Scene,
    pub camera: Camera,
    pub anim: Option<CameraAnim>,
    /// The part's shape as last sent: a revision and a fingerprint.
    pub revision: u64,
    fingerprint: u64,
    /// The tessellations the revision was taken from, shared with the
    /// part's scene: one made again the same (a material, a rename) is
    /// no new revision.
    kept: Vec<(ObjectName, std::sync::Arc<TessellatedShape>)>,
    /// The part's axes as last taken in (`extension_axis::axes_print`).
    axes_print: u64,
    /// A new revision not cut into the tab's scene yet: a tab in the
    /// background cuts when it shows.
    cut_pending: bool,
    /// Its last `part.mesh`, welded off the UI thread ([`MeshCache`]).
    mesh_cache: MeshCache,
    /// What the tab last took in of its part, and what its extension was
    /// last told of it (`mode.open`, `mode.part`), as [`part_print`]s: the shape and everything else it reads.
    seen: u64,
    told: u64,
    /// `mode.open` answered: inputs and actions may go.
    pub opened: bool,
    opening: bool,
    /// The state to open with (a file, a restart), then the latest sent.
    pub state: Value,
    /// The state as the part's file has it (unsaved changes).
    pub saved_state: Value,
    /// Why its extension is not running, when it is not.
    pub stopped: Option<cad_words::Text>,
    /// The stopped card's Details are open (`extension.why_details`).
    pub stopped_details: bool,
    /// Opened from the part's file: the first state the extension sends
    /// is what the file holds (in the extension's words), not a change.
    adopt: bool,
    pub typing: Option<Typing>,
    /// Where the field being typed in is drawn (window px: x, y, w, h).
    pub edit_box: std::rc::Rc<std::cell::Cell<Option<[f32; 4]>>>,
    /// The panels' number fields as drawn, for Tab (`tab_order`).
    pub tab_order: crate::tab_order::TabOrder<Target>,
    /// A slider's value while it is dragged (its id), before the
    /// extension answers.
    pub slider: Option<(String, f64)>,
    /// What the scene was last built from.
    built: Option<BuiltFrom>,
    /// Fit the view once the part's shape is in.
    fit: bool,
    /// The scene's objects that are one body each, and the body's id
    /// (`BodyInfo::id`): each body draws as its own object, so it takes
    /// its own look (`View::bodies`) and picks and lights whole.
    pub(crate) bodies: BTreeMap<ObjectName, String>,
    /// The body under the pointer that the pane showing picks.
    pub hover_body: Option<String>,
    /// The handle under the pointer: its layer and id.
    pub hover_handle: Option<(String, String)>,
    /// The handle being dragged.
    pub handle_drag: Option<HandleDrag>,
    /// Where the handle last dragged shows until the extension has
    /// answered its last move: layer, handle, place.
    pub handle_at: Option<(String, String, DVec3)>,
    /// How many of the scene's overlays are the layers' (the handles'
    /// arrows follow, made each frame for the camera).
    layer_overlays: usize,
    /// Each layer's geometry's arrival, to keep what did not change.
    pub(crate) layer_versions: BTreeMap<String, u64>,
    /// An axis picked in the view (a hinge): the part's edges and axes,
    /// what the pointer is on (`extension_axis`).
    pub axis_pick: crate::extension_axis::AxisPicking,
    /// Its motion layers played (`extension_motion`).
    pub motion: crate::extension_motion::Motion,
    /// The control a click pressed, set just before its command runs: the
    /// request that command sends carries it (`extension_refusal`).
    pub press: Option<crate::extension_refusal::Press>,
    /// A refusal showing, by the control that asked.
    pub refused: Option<crate::extension_refusal::Refused>,
    /// Delete's question, asked about this node: nothing
    /// an extension makes comes back once deleted.
    pub deleting: Option<String>,
}

impl ExtTab {
    /// The mode's title ("Flow").
    pub fn mode_title(&self, host: &Host) -> String {
        host.manifest(&self.extension)
            .and_then(|m| m.mode(&self.mode))
            .map(|m| m.title.clone())
            .unwrap_or_else(|| self.mode.clone())
    }

    /// The tab's title: the extension's, or the mode's and the part's
    /// ("Flow · Surface Showcase").
    pub fn label(&self, host: &Host) -> String {
        if !self.view.title.is_empty() {
            return self.view.title.clone();
        }
        let mode = self.mode_title(host);
        if self.part_label.is_empty() {
            mode
        } else {
            cad_words::app::clauses(&mode, &self.part_label).to_string()
        }
    }

    pub fn icon(&self, host: &Host) -> String {
        let icon = host
            .manifest(&self.extension)
            .and_then(|m| m.mode(&self.mode))
            .and_then(|m| m.icon.clone());
        icon.map(|i| icon_path(&self.extension, &i))
            .unwrap_or_else(|| "icons/part.svg".into())
    }

    /// The node selected: the one clicked while its answer is on its
    /// way, else the extension's.
    pub fn selected(&self) -> Option<&str> {
        self.selecting
            .as_deref()
            .or(self.view.selected.as_deref())
            .filter(|n| self.view.node(n).is_some())
    }

    /// What runs or waits to in the tab, each named with what it is in
    /// ("Wind Tunnel in General Simulation 001") and whether it runs (not
    /// waits), those running first: what closing it stops. None while its extension is not running.
    pub fn runs(&self) -> Vec<(String, bool)> {
        if self.stopped.is_some() {
            return Vec::new();
        }
        let mut out: Vec<(String, bool)> = self
            .view
            .runs()
            .map(|n| {
                let name = match self.view.parent_of(&n.id) {
                    Some(p) => words::label_in_label2(&n.label, &p.label).to_string(),
                    None => n.label.clone(),
                };
                let running = n
                    .run
                    .as_ref()
                    .is_some_and(|r| r.state == protocol::Phase::Running);
                (name, running)
            })
            .collect();
        out.sort_by_key(|(_, running)| !running);
        out
    }

    /// [`Self::runs`] in words: "Wind Tunnel in General Simulation 001
    /// is running"; none while nothing runs.
    pub fn running_words(&self) -> Option<Running> {
        runs_in_words(&self.runs())
    }

    /// The tree's rows as they show: each node, then its children unless
    /// folded.
    pub fn rows(&self) -> Vec<TreeRow<'_>> {
        tree_rows(&self.view, &self.collapsed)
    }

    /// The command-bar tab showing: the one chosen, else the one the
    /// selection belongs to, else the first that is not greyed.
    pub fn bar_tab(&self) -> Option<&BarTab> {
        let bar = &self.view.bar;
        self.bar_tab
            .as_deref()
            .and_then(|id| self.view.bar_tab(id))
            .or_else(|| bar.tab.as_deref().and_then(|id| self.view.bar_tab(id)))
            .or_else(|| bar.tabs.iter().find(|t| !t.disabled))
    }

    /// What a click on the hovered body does, as the view says.
    pub fn pick_hint(&self) -> Option<&str> {
        let body = self.hover_body.as_ref()?;
        self.view.pick.get(body).map(String::as_str)
    }

    /// The handles of the layers showing, each where it shows (a dragged
    /// one where the pointer took it).
    pub fn handles(&self) -> Vec<(&protocol::Layer, &Handle, DVec3)> {
        let mut out = Vec::new();
        for l in self
            .view
            .layers
            .iter()
            // a layer of marks alone has no geometry to wait for
            .filter(|l| l.visible && (self.layers.contains_key(&l.id) || !l.marks.is_empty()))
        {
            for h in &l.handles {
                let moved = self
                    .handle_at
                    .as_ref()
                    .filter(|(layer, id, _)| *layer == l.id && *id == h.id)
                    .map(|(_, _, at)| *at);
                out.push((l, h, moved.unwrap_or_else(|| DVec3::from_array(h.at))));
            }
        }
        out
    }

    /// The handle within grabbing reach of a view point, the nearest.
    pub fn handle_near(&self, px: f64, py: f64, w: f64, h: f64) -> Option<(String, String)> {
        self.handles()
            .into_iter()
            .filter_map(|(l, hd, at)| {
                let (x, y) = self.camera.project(at, w, h)?;
                let d = (x - px).hypot(y - py);
                (d <= HANDLE_GRAB_PX).then(|| (d, l.id.clone(), hd.id.clone()))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, l, h)| (l, h))
    }

    /// What dragging the handle under the pointer does.
    pub fn handle_hint(&self) -> Option<&str> {
        let (layer, id) = self
            .handle_drag
            .as_ref()
            .map(|d| (&d.layer, &d.handle))
            .or(self.hover_handle.as_ref().map(|(l, h)| (l, h)))?;
        self.view
            .layer(layer)?
            .handles
            .iter()
            .find(|h| h.id == *id)
            .map(|h| h.tip.as_str())
            .filter(|t| !t.is_empty())
    }

    /// Whether a click in the view takes `body` now.
    fn picks(&self, body: &str) -> bool {
        self.view.pick.contains_key(body)
    }

    /// Whether a window point is inside the field being typed in.
    pub fn in_edit_box(&self, x: f32, y: f32) -> bool {
        self.typing.is_some()
            && self
                .edit_box
                .get()
                .is_some_and(|b| x >= b[0] && y >= b[1] && x <= b[0] + b[2] && y <= b[1] + b[3])
    }

    fn step_animation(&mut self, now: Instant) -> bool {
        let Some(anim) = self.anim else {
            return false;
        };
        let t = now.saturating_duration_since(anim.start).as_secs_f64()
            / anim.duration.as_secs_f64().max(1e-6);
        if t >= 1.0 {
            self.camera = anim.to;
            self.anim = None;
        } else {
            self.camera = Camera::lerp(&anim.from, &anim.to, ease(t));
        }
        true
    }

    fn animate_to(&mut self, to: Camera, now: Instant) {
        self.anim = Some(CameraAnim {
            from: self.camera,
            to,
            start: now,
            duration: SNAP_DURATION,
        });
    }

    /// The box round the part (shown or not: a pressure map hides it)
    /// and the flow arrow, for fitting the view. Slices and the tunnel
    /// reach far past the part and are left out. While a motion shows,
    /// the part where it flies, as drawn (posed, drawn larger), without
    /// its copies or the arrow left where it was modelled.
    fn bounds(&self) -> Option<(DVec3, DVec3)> {
        let posed = self.motion.showing.is_some();
        let mut b: Option<(DVec3, DVec3)> = None;
        let mut grow = |p: DVec3| {
            b = Some(match b {
                Some((lo, hi)) => (lo.min(p), hi.max(p)),
                None => (p, p),
            });
        };
        for o in self
            .scene
            .objects
            .iter()
            .filter(|o| !o.mesh.positions.is_empty())
            .filter(|o| !posed || self.bodies.contains_key(&o.name))
        {
            let m = glam::DMat4::from_cols_array_2d(&o.transform.map(|c| c.map(f64::from)));
            let [lo, hi] = o.mesh.bbox.map(|v| DVec3::from_array(v.map(f64::from)));
            for k in 0..8 {
                let corner = DVec3::new(
                    if k & 1 == 0 { lo.x } else { hi.x },
                    if k & 2 == 0 { lo.y } else { hi.y },
                    if k & 4 == 0 { lo.z } else { hi.z },
                );
                grow(m.transform_point3(corner));
            }
        }
        if posed {
            return b;
        }
        for l in self.view.layers.iter().filter(|l| l.visible) {
            match self.layers.get(&l.id) {
                Some(LayerGeometry::Box { min, max }) => {
                    // the tunnel is far bigger than the part: fit the part
                    let _ = (min, max);
                }
                Some(LayerGeometry::Arrow { from, to }) => {
                    grow(DVec3::from_array(*from));
                    grow(DVec3::from_array(*to));
                }
                _ => {}
            }
        }
        b
    }
}

/// An answer the app waits for.
struct Pending {
    session: Session,
    what: &'static str,
    future: BoxFuture<'static, Result<Reply, CallError>>,
    /// The control pressed for it: its refusal shows there.
    press: Option<crate::extension_refusal::Press>,
}

/// A request waiting for the one before it of its tab to be answered: the
/// view it answers with is what the next one acts on.
struct Queued {
    /// Inputs of the same field replace each other (a dragged slider
    /// sends many: only the latest waits).
    key: Option<String>,
    what: &'static str,
    method: &'static str,
    params: Value,
    press: Option<crate::extension_refusal::Press>,
}

/// A tab closed while its part stays open: what it held
/// is still the part's, saved with it, and the command that opens its
/// mode (Evaluate › Flow) shows it again as it was.
#[derive(Clone, Debug, PartialEq)]
pub struct ClosedTab {
    pub part: DocId,
    pub extension: String,
    pub mode: String,
    pub number: u32,
    /// What the extension last sent, and what the part's file has.
    pub state: Value,
    pub saved_state: Value,
    /// It came from the part's file and never showed: what its extension
    /// sends first, once it shows, is still the file's.
    adopt: bool,
}

/// Every extension the app knows, and their tabs.
pub struct Extensions {
    pub host: Host,
    /// Recorded runs instead of live ones (the harness, tests).
    pub replay: bool,
    /// Where extensions keep their data: `<root>/<id>`.
    data_root: std::path::PathBuf,
    pub tabs: Vec<ExtTab>,
    next_session: Session,
    pending: Vec<Pending>,
    /// Requests waiting for the one before them to be answered, by tab.
    queued: BTreeMap<Session, Vec<Queued>>,
    /// Tabs a part's file has of extensions that are not here: kept, and
    /// saved back as they were.
    foreign: Vec<(DocId, String, Value)>,
    /// Tabs closed while their part stays open: kept and saved with it.
    pub closed: Vec<ClosedTab>,
    /// A tab's close question, asked while something runs in it: its
    /// session (`file.close {"ext"}`).
    pub confirm_close: Option<Session>,
    /// What the user told each extension in Settings, as the variables
    /// it starts with (`Manifest::settings`), by extension id.
    env: BTreeMap<String, Vec<(String, String)>>,
    /// Extensions to start again for what Settings now say, once nothing
    /// runs in them (a run is never stopped for it).
    restart: BTreeSet<String>,
    /// The commands that open a mode on a part, for the part's command
    /// bar (Evaluate): command id, icon path, label. Made once with the
    /// registry's commands.
    pub openers: Vec<(&'static str, &'static str, &'static str)>,
    /// A test asked replays to hold part way (`extension.replay`): a run
    /// going is then no reason to wait. Sent again to an extension that
    /// starts later.
    pub replay_hold: bool,
    replay_pause: Option<f64>,
}

impl Extensions {
    /// Finds the extensions; nothing starts until a tab needs one.
    pub fn new(replay: bool, data_root: std::path::PathBuf) -> Self {
        Self::with_host(
            Host::discover(&cad_extension::host::default_dirs()),
            replay,
            data_root,
        )
    }

    pub fn with_host(host: Host, replay: bool, data_root: std::path::PathBuf) -> Self {
        Self {
            host,
            replay,
            data_root,
            tabs: Vec::new(),
            next_session: 1,
            pending: Vec::new(),
            queued: BTreeMap::new(),
            foreign: Vec::new(),
            closed: Vec::new(),
            confirm_close: None,
            env: BTreeMap::new(),
            restart: BTreeSet::new(),
            openers: Vec::new(),
            replay_hold: false,
            replay_pause: None,
        }
    }

    pub fn options(&self, id: &str) -> StartOptions {
        StartOptions {
            data_dir: self.data_root.join(id),
            replay: self.replay,
            app_version: cad_brand::VERSION.into(),
            env: self.env.get(id).cloned().unwrap_or_default(),
        }
    }

    /// What Settings say for each extension (`Settings::extensions`), as
    /// the variables it starts with. One whose variables change and that
    /// runs starts again for them once nothing runs in it (`restart`).
    pub fn set_env(&mut self, settings: &BTreeMap<String, BTreeMap<String, String>>) {
        let mut env = BTreeMap::new();
        for m in self.host.manifests() {
            let mine = settings.get(&m.id);
            let vars: Vec<(String, String)> = m
                .settings
                .iter()
                .filter_map(|d| {
                    let v = mine.and_then(|s| s.get(&d.id)).filter(|v| !v.is_empty())?;
                    Some((d.env.clone(), v.clone()))
                })
                .collect();
            env.insert(m.id.clone(), vars);
        }
        for (id, vars) in &env {
            let old = self.env.get(id).map(Vec::as_slice).unwrap_or_default();
            if old != vars.as_slice() && self.host.running(id) {
                self.restart.insert(id.clone());
            }
        }
        self.env = env;
    }

    /// Whether `extension` is waiting to start again for new settings
    /// while something runs in it.
    pub fn restart_waits(&self, extension: &str) -> bool {
        self.restart.contains(extension)
    }

    /// Starts again, for what Settings now say, each extension waiting to
    /// once nothing runs in it: its tabs open again from their state.
    fn restart_settled(&mut self) {
        let ready: Vec<String> = self
            .restart
            .iter()
            .filter(|id| {
                !self
                    .tabs
                    .iter()
                    .any(|t| &t.extension == *id && t.view.runs().next().is_some())
            })
            .cloned()
            .collect();
        for id in ready {
            self.restart.remove(&id);
            if !self.host.running(&id) {
                continue;
            }
            let tabs: BTreeSet<Session> = self
                .tabs
                .iter()
                .filter(|t| t.extension == id)
                .map(|t| t.session)
                .collect();
            self.pending.retain(|p| !tabs.contains(&p.session));
            for t in self.tabs.iter_mut().filter(|t| t.extension == id) {
                t.opened = false;
                t.opening = false;
            }
            let options = self.options(&id);
            self.host.restart(&id, &options);
        }
    }

    /// Requests waiting for answers, starts, tabs opening and runs going
    /// (unless a test holds replays part way): the harness and the ticker
    /// wait for them.
    pub fn busy(&self) -> bool {
        !self.pending.is_empty()
            || self.host.in_flight() > 0
            || self.host.has_messages()
            || self.tabs.iter().any(|t| t.opening)
            || self.queued.values().any(|q| !q.is_empty())
            || (!self.replay_hold && self.tabs.iter().any(|t| t.view.busy && t.stopped.is_none()))
    }

    pub fn tab(&self, session: Session) -> Option<&ExtTab> {
        self.tabs.iter().find(|t| t.session == session)
    }

    fn tab_mut(&mut self, session: Session) -> Option<&mut ExtTab> {
        self.tabs.iter_mut().find(|t| t.session == session)
    }

    /// Registers every extension's commands: ids, titles and
    /// keys from the manifests. Leaked once, as the registry's are static.
    pub fn register(&mut self, registry: &mut cad_commands::CommandRegistry) {
        let mut openers = Vec::new();
        for m in self.host.manifests() {
            for c in &m.adds.commands {
                if registry.get(&c.id).is_some() {
                    log::warn!("extension {}: command {} is taken", m.id, c.id);
                    continue;
                }
                let leak = |s: &str| -> &'static str { Box::leak(s.to_owned().into_boxed_str()) };
                let keywords: Vec<&'static str> = c.keywords.iter().map(|k| leak(k)).collect();
                let keys: Vec<&'static str> = c.keys.iter().map(|k| leak(k)).collect();
                if c.opens.is_some() {
                    let icon = c
                        .icon
                        .as_deref()
                        .map(|i| icon_path(&m.id, i))
                        .unwrap_or_else(|| "part".into());
                    openers.push((
                        leak(&c.id),
                        leak(&icon),
                        leak(c.label.as_deref().unwrap_or(&c.title)),
                    ));
                }
                registry.register(CommandSpec {
                    id: CommandId(leak(&c.id)),
                    extension_title: Some(leak(&c.title)),
                    category: Category::Extension,
                    extension_keywords: Box::leak(keywords.into_boxed_slice()),
                    default_keys: Box::leak(keys.into_boxed_slice()),
                    when: if c.opens.is_some() {
                        When::PartModel
                    } else {
                        When::ExtensionActive
                    },
                });
            }
        }
        self.openers = openers;
    }

    fn send(
        &mut self,
        tab: Session,
        what: &'static str,
        method: &str,
        params: Value,
        press: Option<crate::extension_refusal::Press>,
    ) {
        let Some(t) = self.tab(tab) else { return };
        let Some(c) = self.host.connection(&t.extension) else {
            return;
        };
        let future = c.call(method, params).boxed();
        self.pending.push(Pending {
            session: tab,
            what,
            future,
            press,
        });
    }

    /// Tells a running extension how far replays go (`extension.replay`).
    fn send_replay(&mut self, id: &str) {
        let pause_at = self.replay_pause;
        if let Some(c) = self.host.connection(id) {
            let future = c.call(method::REPLAY, ReplayParams { pause_at }).boxed();
            self.pending.push(Pending {
                session: 0,
                what: "replay",
                future,
                press: None,
            });
        }
    }

    /// Whether a request of this tab that answers with a view waits for
    /// its answer (the part's changes and closing do not hold others up).
    fn tab_waiting(&self, tab: Session) -> bool {
        self.tab(tab).is_some_and(|t| !t.opened)
            || self
                .pending
                .iter()
                .any(|p| p.session == tab && !matches!(p.what, "part" | "close" | "replay"))
    }

    /// Sends a request of a tab now, or queues it behind the tab's opening
    /// or its answer pending (`key`: the latest of that key waits alone).
    /// It carries the control pressed for it, if a click pressed one
    /// (`ExtTab::press`): its refusal shows there.
    fn send_or_queue(
        &mut self,
        session: Session,
        what: &'static str,
        method: &'static str,
        params: Value,
        key: Option<String>,
    ) {
        let press = self.tab_mut(session).and_then(|t| t.press.take());
        if self.tab_waiting(session) {
            let q = self.queued.entry(session).or_default();
            if let Some(k) = &key {
                q.retain(|x| x.key.as_ref() != Some(k));
            }
            q.push(Queued {
                key,
                what,
                method,
                params,
                press,
            });
            return;
        }
        self.send(session, what, method, params, press);
    }

    /// Parts got new ids (the kernel started again): the tabs follow.
    pub(crate) fn remap_parts(&mut self, to: &dyn Fn(DocId) -> DocId) {
        for t in &mut self.tabs {
            t.part = to(t.part);
        }
        for f in &mut self.foreign {
            f.0 = to(f.0);
        }
        for c in &mut self.closed {
            c.part = to(c.part);
        }
    }

    /// Stops every extension (quitting).
    pub fn stop_all(&mut self) {
        self.host.stop_all();
    }
}

/// What runs, in words for a question: "Wind Tunnel in
/// General Simulation 001 is running", "… is waiting to run", "… and 2
/// more are running"; none when nothing does.
pub fn runs_in_words(runs: &[(String, bool)]) -> Option<Running> {
    let (name, running) = runs.first()?;
    Some(match runs.len() {
        1 if *running => Running::one(words::name_is_running(&name).to_string()),
        1 => Running::one(words::name_is_waiting_to_run(&name).to_string()),
        n => Running {
            said: words::name_and_n_more_are_running(&(n - 1), &name).to_string(),
            several: true,
        },
    })
}

/// What runs, as a question says it, and whether it is several: a question
/// says "stop it" or "stop them" by the count, never by the sentence's words,
/// which are another language's as often as English.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub said: String,
    pub several: bool,
}

impl Running {
    pub fn one(said: String) -> Running {
        Running {
            said,
            several: false,
        }
    }

    /// A message's choice between "it" and "them": `yes` where several run.
    pub fn choice(&self) -> &'static str {
        if self.several { "yes" } else { "no" }
    }
}

/// An icon's asset path: the extension's own (`icons/<name>.svg` in its
/// folder, served by `assets` as `ext/<id>/<name>.svg`) or the app's.
pub fn icon_path(extension: &str, name: &str) -> String {
    format!("ext/{extension}/{name}.svg")
}

/// A part's shapes that have bodies (the part as it shows), and a
/// fingerprint of them: what a tab reads.
fn part_shapes(d: &OpenDocument) -> Vec<(&ObjectName, &TessellatedShape)> {
    let preview = ObjectName::from(crate::app_state::PREVIEW_OBJECT);
    d.scene
        .objects
        .iter()
        .filter(|o| o.name != preview)
        .filter_map(|o| d.scene.source(&o.name).map(|s| (&o.name, s)))
        .collect()
}

/// The part's shapes as a number that changes with any new tessellation:
/// each object's name and its shape's revision in the scene
/// (`Scene::source_version`), not a sample of its points, which a part
/// reshaped with the same counts and samples passed.
/// Hiding a body changes no shape, so it is no new revision.
fn fingerprint(d: &OpenDocument, shapes: &[(&ObjectName, &TessellatedShape)]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (name, _) in shapes {
        name.as_str().hash(&mut h);
        d.scene.source_version(name).hash(&mut h);
    }
    h.finish()
}

/// Everything an extension reads of a part, as a number that changes
/// with any of it: `PartInfo` whole (the shape's
/// revision, the part's name, its bodies' names, kinds and visibility,
/// its box and axes) and what `part.mass` weighs the bodies by, which
/// `PartInfo` does not carry (each body's material, that material's
/// density in the library, a typed mass and centre). A change of it is a
/// `mode.part`, whether or not the revision rose.
fn part_print(part: &PartInfo, d: &OpenDocument) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(part).unwrap_or_default().hash(&mut h);
    for b in d.bodies() {
        b.name.as_str().hash(&mut h);
        b.material.hash(&mut h);
        b.material
            .as_deref()
            .and_then(|m| d.library.material(m))
            .map(|m| (m.density.to_bits(), format!("{:?}", m.fill)))
            .hash(&mut h);
        serde_json::to_string(&b.mass)
            .unwrap_or_default()
            .hash(&mut h);
    }
    h.finish()
}

/// Whether two sets of tessellations are the same shape: the same
/// objects, each the same points, triangles and faces' bodies (one made
/// again for a material or a name is; compared only when a shape's
/// revision rose, a few ms on a big part).
fn same_shapes(
    a: &[(ObjectName, std::sync::Arc<TessellatedShape>)],
    b: &[(ObjectName, std::sync::Arc<TessellatedShape>)],
) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|((n, x), (m, y))| {
            n == m
                && (std::sync::Arc::ptr_eq(x, y)
                    || (x.positions == y.positions
                        && x.indices == y.indices
                        && x.result.faces.len() == y.result.faces.len()
                        && x.result.faces.iter().zip(&y.result.faces).all(|(f, g)| {
                            f.body == g.body && f.start == g.start && f.count == g.count
                        })))
        })
}

/// The box round the part's shapes, mm.
fn shapes_bbox(shapes: &[(&ObjectName, &TessellatedShape)]) -> Option<[[f64; 3]; 2]> {
    let mut bbox: Option<[[f64; 3]; 2]> = None;
    for (_, s) in shapes {
        let b = s.result.bbox;
        bbox = Some(match bbox {
            None => b,
            Some(o) => [
                [0, 1, 2].map(|i| o[0][i].min(b[0][i])),
                [0, 1, 2].map(|i| o[1][i].max(b[1][i])),
            ],
        });
    }
    bbox
}

/// The part as an extension sees it.
fn part_info(d: &OpenDocument, revision: u64) -> PartInfo {
    let shapes = part_shapes(d);
    let bbox = shapes_bbox(&shapes);
    PartInfo {
        label: d.state.label.clone(),
        revision,
        units: "mm".into(),
        bodies: d
            .bodies()
            .iter()
            .map(|b| BodyInfo {
                id: b.name.to_string(),
                name: b.label.clone(),
                kind: match b.kind {
                    cad_core::document::BodyKind::Solid => "solid".into(),
                    _ => "surface".into(),
                },
                visible: b.visible,
            })
            .collect(),
        bbox,
        axes: crate::extension_axis::part_axes(d),
    }
}

/// The part's tessellations, shared, to weld off the UI thread.
type Sources = Vec<(String, std::sync::Arc<TessellatedShape>)>;

/// The bodies' mesh for `part.mesh` (`bodies`: none means every one).
fn part_mesh(sources: &Sources, bodies: Option<&[String]>) -> PartMesh {
    let mut mesh = PartMesh::default();
    for (name, shape) in sources {
        mesh.add(shape, name, &|b| {
            bodies.is_none_or(|list| list.iter().any(|x| x == b))
        });
    }
    mesh
}

/// A tab's last `part.mesh`: the part's shape revisions and the bodies
/// asked (`fingerprint`, `MeshParams::bodies`), and the mesh welded for
/// them. An extension asking again for the same (Flow's cut and its
/// balance) gets it at once.
type MeshCache =
    std::sync::Arc<std::sync::Mutex<Option<(u64, Option<Vec<String>>, std::sync::Arc<PartMesh>)>>>;

/// Answers a `part.mesh` off the UI thread (welding a
/// big part and writing ~17 MB to the extension held the window): the
/// tessellations are shared, the weld kept per shape and bodies, and the
/// answer written from the thread (the connection's writer is locked per
/// frame, so it never interleaves with the UI's).
#[allow(clippy::too_many_arguments)]
fn answer_part_mesh(
    c: cad_extension::connection::Connection,
    rid: u64,
    revision: u64,
    key: u64,
    sources: Sources,
    labels: BTreeMap<String, String>,
    bodies: Option<Vec<String>>,
    cache: MeshCache,
) {
    let job = move || {
        let mesh = {
            let mut kept = cache
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            match kept.as_ref() {
                Some((k, b, m)) if *k == key && *b == bodies => m.clone(),
                _ => {
                    let m = std::sync::Arc::new(part_mesh(&sources, bodies.as_deref()));
                    *kept = Some((key, bodies.clone(), m.clone()));
                    m
                }
            }
        };
        let counts = mesh.counts();
        let answer: Vec<protocol::MeshBody> = mesh
            .bodies
            .iter()
            .zip(counts)
            .map(|(b, n)| protocol::MeshBody {
                id: b.clone(),
                name: labels.get(b).cloned().unwrap_or_else(|| b.clone()),
                triangles: n,
            })
            .collect();
        let _ = c.respond(
            rid,
            protocol::MeshResult {
                revision,
                bodies: answer,
            },
            &[
                Outgoing::f32s("positions", &mesh.positions, 3),
                Outgoing::u32s("triangles", &mesh.triangles, 3),
                Outgoing::u32s("bodies", &mesh.body_of_triangle, 1),
            ],
        );
    };
    if let Err(e) = std::thread::Builder::new()
        .name("cad-part-mesh".into())
        .spawn(job)
    {
        log::warn!("part.mesh: no thread to weld on: {e}");
    }
}

/// A `part.mass` waiting for the engine: who asked, and about what.
#[derive(Clone, Debug)]
pub struct MassAsked {
    pub extension: String,
    /// The extension's request id, to answer.
    pub request: u64,
    pub session: Session,
    /// The bodies asked about (none: every one).
    pub bodies: Option<Vec<String>>,
}

/// Mass Properties as `part.mass` says them: kg·mm² become kg·m² here,
/// at the protocol's edge, and a body without a mass says why.
fn mass_answer(m: &crate::evaluate::PartMass, revision: u64) -> protocol::MassResult {
    use cad_core::mass::to_kg_m2;
    let bodies = m
        .bodies
        .iter()
        .map(|b| {
            let solid = b.kind == cad_core::document::BodyKind::Solid;
            let note = match &b.material {
                _ if b.mass.is_some() => None,
                _ if !solid => Some(words::label_is_a_surface_it_has(&b.label).to_string()),
                None => Some(words::label_has_no_material(&b.label).to_string()),
                Some(name) => Some(words::name_is_not_in_the_material(&name).to_string()),
            };
            protocol::MassBody {
                id: b.body.to_string(),
                name: b.label.clone(),
                kind: if solid { "solid" } else { "surface" }.into(),
                material: b.material.clone(),
                density: b.density,
                volume: b.volume,
                area: b.area,
                mass: b.mass,
                centre: b.centre,
                inertia: b.inertia.as_ref().map(to_kg_m2),
                note,
                overridden: b.typed.is_some() && b.mass.is_some(),
            }
        })
        .collect();
    let weighed = m.inertia.is_some();
    protocol::MassResult {
        revision,
        bodies,
        mass: m.mass,
        centre: m.centre.filter(|_| weighed),
        inertia: m.inertia.as_ref().map(to_kg_m2),
        unweighed: m
            .bodies
            .iter()
            .filter(|b| b.volume.is_some() && b.mass.is_none())
            .map(|b| b.body.to_string())
            .collect(),
    }
}

fn arg_usize(args: &Value, key: &str) -> Option<usize> {
    args.get(key).and_then(Value::as_u64).map(|n| n as usize)
}

/// A tree row's menu: Run or Stop when it runs, Rename and Delete when it
/// can be; each a command on the node (`extension.<verb> {node}`).
pub fn node_menu(n: &Node) -> Vec<crate::menus::MenuEntry> {
    use crate::menus::{MenuEntry, MenuItem};
    let args = json!({ "node": n.id });
    let mut out: Vec<MenuEntry> = Vec::new();
    if let Some(run) = &n.run {
        // the app's icons only (a menu draws no extension's)
        let mut item = match run.state {
            protocol::Phase::Idle => MenuItem::new(
                words::RUN.text(),
                "chevron-right",
                "extension.run",
                args.clone(),
            ),
            protocol::Phase::Running => {
                MenuItem::new(words::STOP.text(), "x", "extension.stop", args.clone())
            }
            protocol::Phase::Waiting => {
                MenuItem::new(words::DONT_RUN.text(), "x", "extension.stop", args.clone())
            }
        };
        item.enabled = !(run.state == protocol::Phase::Idle && run.disabled);
        out.push(item.into());
    }
    if n.rename || n.delete {
        if !out.is_empty() {
            out.push(MenuEntry::Separator);
        }
        if n.rename {
            out.push(
                MenuItem::new(
                    words::RENAME.text(),
                    "edit",
                    "extension.rename",
                    args.clone(),
                )
                .into(),
            );
        }
        if n.delete {
            let mut del = MenuItem::new(
                words::DELETE.text(),
                "trash",
                "extension.delete",
                args.clone(),
            );
            del.danger = true;
            out.push(del.into());
        }
    }
    out
}

/// A pop-up choice's options as a menu: the current one ticked, each one
/// a command that sets it (`extension.input`).
pub fn select_menu(
    node: Option<&str>,
    sel: &protocol::SelectControl,
) -> Vec<crate::menus::MenuEntry> {
    use crate::menus::MenuItem;
    sel.options
        .iter()
        .map(|o| {
            MenuItem {
                label: o.label.clone(),
                icon: None,
                command: Some((
                    "extension.input",
                    json!({ "id": sel.id, "value": o.value, "node": node }),
                )),
                key_for: None,
                keys: None,
                enabled: true,
                note: None,
                danger: false,
                checked: sel.value.as_deref() == Some(o.value.as_str()),
                children: vec![],
                many: false,
                views: None,
            }
            .into()
        })
        .collect()
}

impl AppState {
    /// The extension tab showing, if one is.
    pub fn ext_tab(&self) -> Option<&ExtTab> {
        let i = self.active_ext.filter(|_| !self.start_page)?;
        self.extensions.tabs.get(i)
    }

    pub fn ext_tab_mut(&mut self) -> Option<&mut ExtTab> {
        let i = self.active_ext.filter(|_| !self.start_page)?;
        self.extensions.tabs.get_mut(i)
    }

    /// Whether tab `index` is the one showing.
    fn ext_showing(&self, index: usize) -> bool {
        self.active_ext == Some(index) && !self.start_page
    }

    /// The body under a point of the showing tab's view, when a click
    /// takes it now (`View::pick`): its id.
    pub fn ext_body_at(&self, px: f64, py: f64, w: f64, h: f64) -> Option<String> {
        let t = self.ext_tab()?;
        if t.view.pick.is_empty() || t.axis_field().is_some() {
            return None;
        }
        let hit = cad_render::raypick::pick_object(&t.scene, &t.camera, px, py, w, h)?;
        let body = t.bodies.get(t.scene.name_for(hit.id.slot)?)?;
        t.picks(body).then(|| body.clone())
    }

    /// Hovers the handle or else the body under a point of the showing
    /// tab's view (lit, and its hint in the status bar). True when that
    /// changed.
    pub fn ext_hover_at(&mut self, px: f64, py: f64, w: f64, h: f64) -> bool {
        if self.ext_axis_picking() {
            return self.ext_axis_hover_at(px, py, w, h);
        }
        let handle = self.ext_tab().and_then(|t| t.handle_near(px, py, w, h));
        let body = if handle.is_some() {
            None
        } else {
            self.ext_body_at(px, py, w, h)
        };
        let Some(t) = self.ext_tab_mut() else {
            return false;
        };
        if t.hover_body == body && t.hover_handle == handle {
            return false;
        }
        t.hover_body = body;
        t.hover_handle = handle;
        true
    }

    /// Starts dragging the handle under a press in the showing tab's view.
    pub fn ext_handle_drag_begin(&mut self, px: f64, py: f64, w: f64, h: f64) -> bool {
        let Some(t) = self.ext_tab_mut() else {
            return false;
        };
        if t.stopped.is_some() {
            return false;
        }
        let Some((layer, id)) = t.handle_near(px, py, w, h) else {
            return false;
        };
        let (o, d) = t.camera.ray(px, py, w, h);
        let drag = t
            .handles()
            .into_iter()
            .find(|(l, hd, _)| l.id == layer && hd.id == id)
            .and_then(|(l, hd, at)| HandleDrag::begin(l, hd, at, o, d));
        let Some(drag) = drag else {
            return false;
        };
        t.handle_drag = Some(drag);
        true
    }

    /// Drags the handle to the pointer: the handle shows there at once,
    /// and the move goes to the extension as an input (a command), which
    /// answers with the layer moved.
    pub fn ext_handle_drag_to(&mut self, px: f64, py: f64, w: f64, h: f64) {
        let Some(t) = self.ext_tab_mut() else { return };
        let (o, d) = t.camera.ray(px, py, w, h);
        let Some(drag) = t.handle_drag.as_mut() else {
            return;
        };
        if !drag.to(o, d) {
            return;
        }
        let (input, value) = (drag.input.clone(), drag.value(false));
        t.handle_at = Some((drag.layer.clone(), drag.handle.clone(), drag.at));
        let node = t.selected().map(str::to_owned);
        self.run(
            "extension.input",
            json!({ "id": input, "value": value, "node": node }),
        );
    }

    /// Lets the handle go: its last place goes once more, done.
    pub fn ext_handle_drag_end(&mut self) {
        let Some(t) = self.ext_tab_mut() else { return };
        let Some(drag) = t.handle_drag.take() else {
            return;
        };
        if drag.at == drag.start {
            return;
        }
        let node = t.selected().map(str::to_owned);
        self.run(
            "extension.input",
            json!({ "id": drag.input, "value": drag.value(true), "node": node }),
        );
    }

    pub fn ext_handle_dragging(&self) -> bool {
        self.ext_tab().is_some_and(|t| t.handle_drag.is_some())
    }

    /// What runs in the extensions' tabs of `part` (of every part:
    /// none), in words for the close and quit questions: closing the
    /// part or quitting stops it.
    pub fn ext_running(&self, part: Option<DocId>) -> Option<Running> {
        let runs: Vec<(String, bool)> = self
            .extensions
            .tabs
            .iter()
            .filter(|t| part.is_none_or(|p| t.part == p))
            .flat_map(ExtTab::runs)
            .collect();
        let mut runs = runs;
        runs.sort_by_key(|(_, running)| !running);
        runs_in_words(&runs)
    }

    /// Delete's question showing (the tab showing's), and the node it is
    /// about.
    pub fn ext_deleting(&self) -> Option<(&ExtTab, &Node)> {
        let t = self.ext_tab()?;
        let n = t.view.node(t.deleting.as_deref()?)?;
        Some((t, n))
    }

    /// Keys while Delete's question is up: Enter deletes, Esc does not;
    /// nothing else reaches the tab behind it. Whether the key was taken.
    pub(crate) fn ext_question_key(&mut self, key: &str) -> bool {
        if self.ext_deleting().is_none() {
            return false;
        }
        match key {
            "enter" => self.run("extension.delete", json!({ "confirm": true })),
            "escape" => self.run("extension.delete", json!({ "cancel": true })),
            _ => {}
        }
        true
    }

    /// The tabs reading a part, in the order they opened.
    pub fn ext_tabs_of(&self, part: DocId) -> Vec<usize> {
        self.extensions
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, t)| t.part == part)
            .map(|(i, _)| i)
            .collect()
    }

    pub fn show_ext(&mut self, index: usize) {
        if let Some(t) = self.extensions.tabs.get(index) {
            let part = t.part;
            self.start_page = false;
            self.active_drawing = None;
            self.active_ext = Some(index);
            if let Some(i) = self.documents.iter().position(|d| d.id == part) {
                self.active_document = Some(i);
            }
            // what changed while it was behind is cut in now, before it
            // draws
            self.sync_ext_shape(index);
        }
    }

    /// Opens a new tab of `mode` on a part (the active one, or `part`):
    /// the extension starts if it is not running; the tab shows at once
    /// and fills in when the extension answers. One not shown (a part's
    /// file bringing it back) opens when it first shows.
    pub(crate) fn open_ext_tab(
        &mut self,
        extension: &str,
        mode: &str,
        part: Option<DocId>,
        state: Value,
        show: bool,
    ) -> Result<usize, cad_words::Text> {
        let manifest = self
            .extensions
            .host
            .manifest(extension)
            .ok_or_else(|| words::no_extension_extension(&extension))?;
        let title = manifest
            .mode(mode)
            .map(|m| m.title.clone())
            .ok_or_else(|| words::name_has_no_mode(&mode, &manifest.name))?;
        let d = match part {
            Some(id) => self.doc(id),
            None => self.active(),
        }
        .ok_or_else(|| words::open_a_part_to_start_a(&title))?;
        if d.state.assembly.is_some() {
            return Err(words::a_title_reads_a_part_not(&title));
        }
        let part = d.id;
        let camera = d.camera;
        // the part's display carried over: Render, its look, Edges, Shadows
        // and Ambient Occlusion (and Perspective, with the camera)
        let (render, matcap, edges, environment) = (d.render, d.matcap, d.edges, d.environment);
        let (shadows, occlusion, ground) = (d.shadows, d.occlusion, d.ground);
        let part_label = d.state.label.clone();
        // one tab per part and mode: its tree holds as many things as the
        // user makes (protocol 2)
        if let Some(i) = self
            .extensions
            .tabs
            .iter()
            .position(|t| t.part == part && t.extension == extension && t.mode == mode)
        {
            if show {
                self.show_ext(i);
            }
            return Ok(i);
        }
        // a tab closed on this part comes back as it was: its state is
        // the part's still
        let closed = self
            .extensions
            .closed
            .iter()
            .position(|c| c.part == part && c.extension == extension && c.mode == mode)
            .map(|i| self.extensions.closed.remove(i));
        let (number, state, saved_state, adopt) = match closed {
            // saved as it is: what it sends first is the file's, in its
            // words, not a change
            Some(c) => {
                let adopt = c.adopt || c.state == c.saved_state;
                (c.number, c.state, c.saved_state, adopt)
            }
            None => (1, state.clone(), state, false),
        };
        let session = self.extensions.next_session;
        self.extensions.next_session += 1;
        let mut scene = Scene::new();
        scene.shading = Shading::Plain;
        scene.hide_edges = !edges;
        scene.shadows = shadows;
        scene.occlusion = occlusion;
        scene.ground = ground;
        let units = self.units_of(part);
        self.extensions.tabs.push(ExtTab {
            units,
            session,
            extension: extension.to_owned(),
            mode: mode.to_owned(),
            part,
            number,
            part_label,
            view: View::default(),
            collapsed: BTreeSet::new(),
            known: BTreeSet::new(),
            pane_scroll: Default::default(),
            advanced: false,
            bar_tab: None,
            view_tab: false,
            render,
            matcap,
            looks_open: false,
            environment,
            environments_open: false,
            bar_hint: None,
            selecting: None,
            layers: BTreeMap::new(),
            layers_version: 0,
            scene,
            camera,
            anim: None,
            revision: 0,
            fingerprint: 0,
            kept: Vec::new(),
            axes_print: 0,
            cut_pending: false,
            mesh_cache: Default::default(),
            seen: 0,
            told: 0,
            opened: false,
            opening: false,
            saved_state,
            state,
            stopped: None,
            stopped_details: false,
            adopt,
            typing: None,
            edit_box: Default::default(),
            tab_order: Default::default(),
            slider: None,
            built: None,
            fit: true,
            bodies: BTreeMap::new(),
            hover_body: None,
            hover_handle: None,
            handle_drag: None,
            handle_at: None,
            layer_overlays: 0,
            layer_versions: BTreeMap::new(),
            axis_pick: Default::default(),
            motion: Default::default(),
            press: None,
            refused: None,
            deleting: None,
        });
        let index = self.extensions.tabs.len() - 1;
        let options = self.extensions.options(extension);
        self.extensions.host.ensure(extension, &options, false);
        if let Some(why) = self.extensions.host.stopped(extension) {
            self.extensions.tabs[index].stopped = Some(why.clone());
        }
        self.sync_ext_part(index);
        if show {
            self.show_ext(index);
        }
        self.open_ext_session(index);
        Ok(index)
    }

    /// Sends `mode.open` for a tab whose extension runs, once the tab
    /// shows: one in the background opens when it is first clicked, as
    /// what an extension does with the part waits in the engine's queue
    /// ([`Self::sync_ext_part`]).
    fn open_ext_session(&mut self, index: usize) {
        if !self.ext_showing(index) {
            return;
        }
        let Some(t) = self.extensions.tabs.get(index) else {
            return;
        };
        if t.opened || t.opening || !self.extensions.host.running(&t.extension) {
            return;
        }
        let Some(d) = self.doc(t.part) else { return };
        let params = OpenParams {
            session: t.session,
            mode: t.mode.clone(),
            part: part_info(d, t.revision),
            saved: t.state.clone(),
        };
        // what changes from here goes as `mode.part` once it is open
        let told = part_print(&params.part, d);
        let session = t.session;
        let params = serde_json::to_value(params).unwrap_or_default();
        let t = &mut self.extensions.tabs[index];
        t.opening = true;
        t.told = told;
        self.extensions
            .send(session, "open", method::OPEN, params, None);
    }

    /// Follows a tab's part, each tick. A new shape or a
    /// moved axis is copied into the tab's view and raises its revision;
    /// anything the extension reads that changed (`part_print`: the shape,
    /// or a body renamed, hidden, given a material or a typed mass) goes
    /// to it as one `mode.part` at once. While the tab opens, `mode.open`
    /// has what it had: a change since goes as soon as it is open (the
    /// tick its answer lands in), never taken as told. Told only while
    /// the tab shows: what an extension does with a
    /// change (Flow's flight cuts the wing and weighs the part) waits in
    /// the engine's queue, which does one thing at a time, so a tab in
    /// the background working on every change, previews too, held up the
    /// modelling (on a real aircraft, a Delete Face waited 20 s on each
    /// pick). In the background what changes waits, and goes as one
    /// `mode.part` the moment the tab shows. True when anything changed.
    fn sync_ext_part(&mut self, index: usize) -> bool {
        let reshaped = self.sync_ext_shape(index);
        let Some(t) = self.extensions.tabs.get(index) else {
            return reshaped;
        };
        let Some(d) = self.documents.iter().find(|d| d.id == t.part) else {
            return reshaped;
        };
        let part = part_info(d, t.revision);
        let print = part_print(&part, d);
        let fresh = print != t.seen;
        if fresh {
            let names = d
                .bodies()
                .iter()
                .map(|b| (b.name.to_string(), b.label.clone()))
                .collect();
            let t = &mut self.extensions.tabs[index];
            t.seen = print;
            t.part_label = part.label.clone();
            t.axis_pick.body_names = names;
        }
        let showing = self.ext_showing(index);
        let t = &mut self.extensions.tabs[index];
        if t.opened && showing && print != t.told {
            t.told = print;
            let session = t.session;
            let params = serde_json::to_value(PartParams { session, part }).unwrap_or_default();
            self.extensions
                .send(session, "part", method::PART, params, None);
        }
        reshaped || fresh
    }

    /// Follows the part's shape for a tab: a new shape raises the tab's
    /// revision, and is cut into its view (each body an object, the edges
    /// and axes a pick takes) when the tab shows. True when it changed.
    ///
    /// Cheap while nothing changed: the shapes' revisions in the part's
    /// scene ([`fingerprint`]). A tessellation made again the same (a
    /// material or a name changed, so the kernel sent the part again) is
    /// told by comparing it with the one kept, and is no new revision. A
    /// tab in the background only raises its revision: cutting a big part
    /// (~30 ms for ~900k triangles) on every change, for every tab, held
    /// the window while modelling; it cuts when it
    /// shows, before the change is told (`sync_ext_part`).
    fn sync_ext_shape(&mut self, index: usize) -> bool {
        let showing = self.ext_showing(index);
        let Some(t) = self.extensions.tabs.get(index) else {
            return false;
        };
        let Some(d) = self.documents.iter().find(|d| d.id == t.part) else {
            return false;
        };
        let shapes = part_shapes(d);
        let print = fingerprint(d, &shapes);
        // a moved axis is a change of the part too (`PartInfo::axes`)
        let axes = crate::extension_axis::axes_print(&crate::extension_axis::part_axes(d));
        let mut changed = false;
        if print != t.fingerprint || axes != t.axes_print || t.revision == 0 {
            let kept: Vec<(ObjectName, std::sync::Arc<TessellatedShape>)> = shapes
                .iter()
                .filter_map(|(n, _)| d.scene.source_shared(n).map(|s| ((*n).clone(), s)))
                .collect();
            let same = t.revision > 0 && axes == t.axes_print && same_shapes(&t.kept, &kept);
            let t = &mut self.extensions.tabs[index];
            t.fingerprint = print;
            t.axes_print = axes;
            t.kept = kept;
            if !same {
                t.revision += 1;
                t.cut_pending = true;
                changed = true;
            }
        }
        if showing && self.extensions.tabs[index].cut_pending {
            self.cut_ext_shape(index);
            changed = true;
        }
        changed
    }

    /// Cuts the part's shape into a tab's view: each body its own object
    /// (`Shape/Body`), a shape's all cut out of it in one pass
    /// (one at a time, each read the whole part, seconds on
    /// a real aircraft); a shape without bodies whole.
    fn cut_ext_shape(&mut self, index: usize) {
        let Some(t) = self.extensions.tabs.get(index) else {
            return;
        };
        let Some(d) = self.documents.iter().find(|d| d.id == t.part) else {
            return;
        };
        let shapes = part_shapes(d);
        enum Object<'a> {
            Body(Box<cad_render::MeshData>, ObjectName),
            Whole(&'a TessellatedShape),
        }
        let mut objects: Vec<(ObjectName, Object)> = Vec::new();
        for (name, shape) in &shapes {
            let bodies = &shape.result.bodies;
            if !bodies.is_empty() && bodies.iter().all(|b| b.body.is_some()) {
                objects.extend(
                    cad_render::MeshData::bodies(shape)
                        .into_iter()
                        .map(|(b, mesh)| {
                            (
                                ObjectName(format!("{name}/{b}")),
                                Object::Body(Box::new(mesh), b),
                            )
                        }),
                );
            } else {
                objects.push(((*name).clone(), Object::Whole(shape)));
            }
        }
        let edges = crate::extension_axis::part_edges(&shapes);
        let axes = crate::extension_axis::pick_axes(d, shapes_bbox(&shapes));
        let names = d
            .bodies()
            .iter()
            .map(|b| (b.name.to_string(), b.label.clone()))
            .collect();
        let t = &mut self.extensions.tabs[index];
        t.axis_pick.edges = edges;
        t.axis_pick.axes = axes;
        t.axis_pick.body_names = names;
        t.axis_pick.hover = None;
        let stale: Vec<ObjectName> = t
            .scene
            .objects
            .iter()
            .map(|o| o.name.clone())
            .filter(|n| !objects.iter().any(|(m, _)| m == n))
            .collect();
        for n in stale {
            t.scene.remove(&n);
        }
        t.bodies.clear();
        for (name, object) in objects {
            match object {
                Object::Body(mesh, b) => {
                    t.scene.upsert_whole(&name, *mesh);
                    t.bodies.insert(name, b.to_string());
                }
                Object::Whole(shape) => {
                    t.scene.upsert(&name, shape);
                }
            }
        }
        t.cut_pending = false;
        t.built = None;
    }

    /// Polls the host, applies answers, events and the extension's
    /// requests, and follows the parts. True when anything changed.
    pub(crate) fn extensions_tick(&mut self, now: Instant) -> bool {
        let mut changed = false;
        // the host: starts, stops, messages
        let replay = self.extensions.replay;
        let root = self.extensions.data_root.clone();
        let env = self.extensions.env.clone();
        let events = self.extensions.host.poll(&|id: &str| StartOptions {
            data_dir: root.join(id),
            replay,
            app_version: cad_brand::VERSION.into(),
            env: env.get(id).cloned().unwrap_or_default(),
        });
        // new settings: started again once nothing runs
        if !self.extensions.restart.is_empty() {
            self.extensions.restart_settled();
        }
        for e in events {
            changed = true;
            match e {
                HostEvent::Started(id) => {
                    if self.extensions.replay_pause.is_some() {
                        self.extensions.send_replay(&id);
                    }
                    for i in 0..self.extensions.tabs.len() {
                        if self.extensions.tabs[i].extension == id {
                            let t = &mut self.extensions.tabs[i];
                            t.stopped = None;
                            t.opened = false;
                            t.opening = false;
                            self.open_ext_session(i);
                        }
                    }
                }
                HostEvent::Stopped(id, why) => {
                    self.extensions
                        .pending
                        .retain(|p| !self_tab_of(&self.extensions.tabs, p.session, &id));
                    for t in self
                        .extensions
                        .tabs
                        .iter_mut()
                        .filter(|t| t.extension == id)
                    {
                        t.stopped = Some(why.clone());
                        t.opened = false;
                        t.opening = false;
                        t.view.busy = false;
                    }
                    self.say_status(why, true);
                }
                HostEvent::Message(id, m) => self.ext_message(&id, m),
            }
        }
        // answers
        let mut done = Vec::new();
        let mut i = 0;
        while i < self.extensions.pending.len() {
            match self.extensions.pending[i].future.as_mut().now_or_never() {
                Some(result) => {
                    let p = self.extensions.pending.remove(i);
                    done.push((p.session, p.what, result, p.press));
                }
                None => i += 1,
            }
        }
        for (session, what, result, press) in done {
            changed = true;
            match result {
                Ok(reply) => match reply.parse::<View>() {
                    Ok(mut view) if what != "close" && what != "replay" => {
                        if let Some(t) = self.extensions.tab_mut(session) {
                            if what == "open" {
                                t.opened = true;
                                t.opening = false;
                            }
                            // the selection is the extension's again
                            if what == "select" {
                                t.selecting = None;
                            }
                        }
                        // what was asked cannot be done: said by the control
                        // that asked, not in the status bar
                        let refusal = view.refusal.take();
                        self.apply_view(session, view);
                        if let Some(r) = refusal
                            && let Some(t) = self.extensions.tab_mut(session)
                        {
                            t.refuse(r, press);
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        // its words for the log; plain ones for the user
                        log::warn!("an extension's answer to {what} does not parse: {e}");
                        self.say_status(words::THE_EXTENSIONS_ANSWER_COULD_NOT_BE, true);
                    }
                },
                Err(e) => {
                    if let Some(t) = self.extensions.tab_mut(session) {
                        if what == "open" {
                            t.opening = false;
                        }
                        if what == "select" {
                            t.selecting = None;
                        }
                    }
                    if !matches!(e, CallError::Closed(_)) {
                        // a sentence; what Python or the pipe said behind
                        // the status bar's Details
                        self.say_with_detail(e.human(), e.detail());
                    }
                }
            }
            // the next queued request of that tab
            if !self.extensions.tab_waiting(session)
                && let Some(q) = self.extensions.queued.get_mut(&session)
                && !q.is_empty()
            {
                let next = q.remove(0);
                self.extensions
                    .send(session, next.what, next.method, next.params, next.press);
            }
        }
        // the parts: what changed goes to their tabs, after the answers
        // (a tab just open hears what changed while it opened); a tab
        // showing for the first time opens
        for i in 0..self.extensions.tabs.len() {
            self.open_ext_session(i);
            changed |= self.sync_ext_part(i);
        }
        for t in &mut self.extensions.tabs {
            changed |= t.step_animation(now);
        }
        changed
    }

    /// `part.mass`: the engine measures the part (`part.mass_properties`,
    /// in the kernel's queue), then [`Self::answer_ext_mass`] weighs it by
    /// the bodies' materials as Mass Properties does. The app goes on
    /// meanwhile; the extension waits for its answer.
    fn ask_ext_mass(
        &mut self,
        id: &str,
        c: &cad_extension::connection::Connection,
        rid: u64,
        params: Value,
    ) {
        let p: MassParams = match serde_json::from_value(params) {
            Ok(p) => p,
            Err(e) => {
                let _ = c.respond_error(
                    rid,
                    ErrorCode::InvalidParams,
                    cad_words::Text::verbatim(e.to_string()),
                );
                return;
            }
        };
        let Some(t) = self.extensions.tab(p.session).filter(|t| t.extension == id) else {
            let _ = c.respond_error(rid, ErrorCode::InvalidParams, words::NO_SUCH_TAB);
            return;
        };
        let doc = t.part;
        if self.doc(doc).is_none() {
            let _ = c.respond_error(rid, ErrorCode::DocumentNotFound, words::THE_PART_IS_CLOSED);
            return;
        }
        if crate::recovery::reopening(doc) {
            // the kernel stopped: the part is not in the new one yet
            let why = words::engine_name_stopped_and_is_opening(self.engine_name());
            let _ = c.respond_error(rid, ErrorCode::KernelError, why);
            return;
        }
        let asked = MassAsked {
            extension: id.to_owned(),
            request: rid,
            session: p.session,
            bodies: p.bodies,
        };
        let params = self.mass_params(doc);
        // the extension's question: it shows its own progress
        self.worker
            .submit_as(crate::busy::Task::Background, move |k| {
                let result = block(k.part_mass_properties(params))
                    .map_err(|e| crate::app_state::human_text(&e));
                KernelReply::ExtMass { asked, result }
            });
    }

    /// The engine's mass properties for a `part.mass` came back: weighed
    /// and sent.
    pub(crate) fn answer_ext_mass(
        &mut self,
        asked: MassAsked,
        result: Result<MassPropertiesResult, cad_words::Text>,
    ) {
        let Some(c) = self.extensions.host.connection(&asked.extension).cloned() else {
            return;
        };
        let rid = asked.request;
        let Some(t) = self
            .extensions
            .tab(asked.session)
            .filter(|t| t.extension == asked.extension)
        else {
            let _ = c.respond_error(rid, ErrorCode::InvalidParams, words::THE_TAB_IS_CLOSED);
            return;
        };
        let revision = t.revision;
        let Some(d) = self.doc(t.part) else {
            let _ = c.respond_error(rid, ErrorCode::DocumentNotFound, words::THE_PART_IS_CLOSED);
            return;
        };
        match result {
            Ok(mut r) => {
                if let Some(ids) = &asked.bodies {
                    r.bodies
                        .retain(|b| ids.iter().any(|x| x == b.body.as_str()));
                }
                let m = crate::evaluate::part_mass(d, &r, &d.library);
                let _ = c.respond(rid, mass_answer(&m, revision), &[]);
            }
            Err(e) => {
                let _ = c.respond_error(rid, ErrorCode::KernelError, e);
            }
        }
    }

    /// A request or an event from an extension.
    fn ext_message(&mut self, id: &str, m: Incoming) {
        match m {
            Incoming::Request {
                id: rid,
                method: name,
                params,
            } => {
                let Some(c) = self.extensions.host.connection(id).cloned() else {
                    return;
                };
                if name == method::PART_MASS {
                    self.ask_ext_mass(id, &c, rid, params);
                    return;
                }
                if name == method::PART_SECTIONS {
                    self.ask_ext_sections(id, &c, rid, params);
                    return;
                }
                if name != method::PART_MESH {
                    let _ = c.respond_error(
                        rid,
                        ErrorCode::MethodNotFound,
                        words::volastra_does_not_know_name(&name),
                    );
                    return;
                }
                let p: MeshParams = match serde_json::from_value(params) {
                    Ok(p) => p,
                    Err(e) => {
                        let _ = c.respond_error(
                            rid,
                            ErrorCode::InvalidParams,
                            cad_words::Text::verbatim(e.to_string()),
                        );
                        return;
                    }
                };
                let Some(t) = self.extensions.tab(p.session).filter(|t| t.extension == id) else {
                    let _ = c.respond_error(rid, ErrorCode::InvalidParams, words::NO_SUCH_TAB);
                    return;
                };
                let revision = t.revision;
                let cache = t.mesh_cache.clone();
                let Some(d) = self.doc(t.part) else {
                    let _ = c.respond_error(
                        rid,
                        ErrorCode::DocumentNotFound,
                        words::THE_PART_IS_CLOSED,
                    );
                    return;
                };
                let shapes = part_shapes(d);
                let key = fingerprint(d, &shapes);
                let sources: Sources = shapes
                    .iter()
                    .filter_map(|(n, _)| d.scene.source_shared(n).map(|s| (n.to_string(), s)))
                    .collect();
                let labels = d
                    .bodies()
                    .iter()
                    .map(|b| (b.name.to_string(), b.label.clone()))
                    .collect();
                answer_part_mesh(c, rid, revision, key, sources, labels, p.bodies, cache);
            }
            Incoming::Event {
                event,
                params,
                metas,
                attachments,
            } => match event.as_str() {
                method::VIEW => match serde_json::from_value::<ViewEvent>(params) {
                    Ok(v) => {
                        if self
                            .extensions
                            .tab(v.session)
                            .is_some_and(|t| t.extension == id)
                        {
                            self.apply_view(v.session, v.view);
                        }
                    }
                    Err(e) => log::warn!("extension {id}: a view that does not parse: {e}"),
                },
                method::LAYER => match serde_json::from_value::<LayerEvent>(params) {
                    Ok(l) => match LayerGeometry::decode(&l.layer, &metas, &attachments) {
                        Ok(g) => {
                            if let Some(t) = self
                                .extensions
                                .tab_mut(l.session)
                                .filter(|t| t.extension == id)
                            {
                                // a motion sent again as it was keeps its
                                // playhead (`extension_motion`)
                                if matches!(g, LayerGeometry::Motion(_))
                                    && t.layers.get(&l.layer.id) == Some(&g)
                                {
                                    return;
                                }
                                if g == LayerGeometry::None {
                                    t.layers.remove(&l.layer.id);
                                } else {
                                    t.layers.insert(l.layer.id.clone(), g);
                                }
                                t.layers_version += 1;
                                let v = t.layers_version;
                                t.layer_versions.insert(l.layer.id.clone(), v);
                            }
                        }
                        Err(e) => log::warn!("extension {id}: {e}"),
                    },
                    Err(e) => log::warn!("extension {id}: a layer that does not parse: {e}"),
                },
                method::LOG => {
                    if let Ok(l) = serde_json::from_value::<LogEvent>(params) {
                        log::info!(target: "cad::extension", "{id}: {}", l.message);
                    }
                }
                other => log::debug!("extension {id}: event {other}"),
            },
            Incoming::Closed(_) => {}
        }
    }

    fn apply_view(&mut self, session: Session, view: View) {
        // an input of the tab still to be answered, sent or queued behind
        // one: a slider dragged keeps showing where it was dragged until the
        // last is answered
        let inputs_pending = self.extensions.tab_waiting(session)
            || self.extensions.queued.get(&session).is_some_and(|q| {
                q.iter()
                    .any(|x| x.key.as_deref().is_some_and(|k| k.starts_with("input:")))
            });
        let Some(t) = self.extensions.tab_mut(session) else {
            return;
        };
        if !view.state.is_null() {
            t.state = view.state.clone();
            if std::mem::take(&mut t.adopt) {
                t.saved_state = t.state.clone();
            }
        }
        // the bar goes to the selection's tab when that changes
        if view.bar.tab != t.bar_hint {
            t.bar_hint = view.bar.tab.clone();
            if view.bar.tab.is_some() {
                t.bar_tab = view.bar.tab.clone();
                t.view_tab = false;
            }
        }
        // a name being typed for a node that went stops
        if let Some(n) = t.typing.as_ref().and_then(Typing::renaming)
            && view.node(n).is_none()
        {
            t.typing = None;
        }
        // and Delete's question about it
        if t.deleting
            .as_deref()
            .is_some_and(|n| view.node(n).is_none())
        {
            t.deleting = None;
        }
        // a row that starts folded folds the first time it shows; the
        // selection, when the extension moves it, shows: the rows it is
        // under unfold, and the right pane goes to it
        fn first_sight(
            nodes: &[Node],
            known: &mut BTreeSet<String>,
            collapsed: &mut BTreeSet<String>,
        ) {
            for n in nodes {
                if known.insert(n.id.clone()) && n.folded {
                    collapsed.insert(n.id.clone());
                }
                first_sight(&n.children, known, collapsed);
            }
        }
        first_sight(&view.tree.nodes, &mut t.known, &mut t.collapsed);
        if view.selected != t.view.selected
            && let Some(sel) = view.selected.as_deref()
            && let Some(n) = view.node(sel)
        {
            for up in view.ancestors(sel) {
                t.collapsed.remove(&up);
            }
            if n.is_plot() || n.children.iter().any(Node::is_plot) {
                *t.pane_scroll.borrow_mut() = Some(sel.to_owned());
            }
        }
        // a slider's value lets go once the extension has answered its last
        // input: an answer to an earlier one, while the drag goes on, threw
        // the knob back to where it had been
        if let Some((id, _)) = &t.slider {
            let id = id.clone();
            let settled = !inputs_pending
                && view.controls().any(|c| match c {
                    Control::Slider(s) => s.id == id,
                    _ => false,
                });
            if settled {
                t.slider = None;
            }
        }
        t.axis_pick.follow(&view);
        t.view = view;
        t.built = None;
        t.follow_refusal();
        // a dragged handle stays where the pointer left it until the
        // extension has had its last move
        if t.handle_drag.is_none()
            && let Some((layer, _, _)) = &t.handle_at
        {
            let input = t
                .view
                .layer(layer)
                .map(|l| l.input_id().to_owned())
                .unwrap_or_default();
            let key = format!("input:{input}");
            let waiting = self
                .extensions
                .queued
                .get(&session)
                .is_some_and(|q| q.iter().any(|x| x.key.as_deref() == Some(key.as_str())));
            if !waiting && let Some(t) = self.extensions.tab_mut(session) {
                t.handle_at = None;
            }
        }
    }

    /// Sends an input of a node's panel (or the view's), queued behind the
    /// tab's answers pending; only a field's latest value waits.
    fn send_ext_input(&mut self, session: Session, node: Option<String>, id: String, value: Value) {
        let key = format!("input:{id}");
        let params = serde_json::to_value(InputParams {
            session,
            node,
            id,
            value,
        })
        .unwrap_or_default();
        self.extensions
            .send_or_queue(session, "input", method::INPUT, params, Some(key));
    }

    /// Sends an action (a button of a panel or the bar).
    fn send_ext_action(
        &mut self,
        session: Session,
        node: Option<String>,
        action: String,
        args: Value,
    ) {
        let params = serde_json::to_value(ActionParams {
            session,
            node,
            action,
            args,
        })
        .unwrap_or_default();
        self.extensions
            .send_or_queue(session, "action", method::ACTION, params, None);
    }

    /// Commits what is being typed in the showing tab: a number goes as
    /// `mode.input` (empty: back to the computed default), a name as
    /// `mode.rename`. False when nothing was typed.
    pub(crate) fn commit_ext_typing(&mut self) -> bool {
        let Some(t) = self.ext_tab_mut() else {
            return false;
        };
        let Some(typing) = t.typing.take() else {
            return false;
        };
        let session = t.session;
        let text = typing.buf.text.trim().to_owned();
        // the field's own unit: what is typed is read into it; and what it
        // opened with
        let (unit, was) = match &typing.target {
            Target::Field { id, .. } => t
                .view
                .panels()
                .flat_map(|p| p.controls())
                .flat_map(Control::numbers)
                .find(|n| &n.id == id)
                .map(|n| (n.unit.clone(), opens_with(n)))
                .unwrap_or_default(),
            Target::Rename(_) => Default::default(),
        };
        match typing.target {
            Target::Rename(node) => {
                let unchanged = t.view.node(&node).is_none_or(|n| n.label == text);
                if text.is_empty() || unchanged {
                    return true;
                }
                let params = serde_json::to_value(RenameParams {
                    session,
                    node,
                    label: text,
                })
                .unwrap_or_default();
                self.extensions
                    .send_or_queue(session, "rename", method::RENAME, params, None);
            }
            // clicked into or gone past with Tab and left as it was: not
            // sent, which would round the value to what the field shows
            Target::Field { .. } if text == was => {}
            Target::Field { node, id } => {
                let value = if text.is_empty() {
                    Value::Null
                } else {
                    match crate::value_field::read_in_unit(&text, &unit) {
                        Ok(v) => json!(v),
                        Err(e) => {
                            self.say_status(e, true);
                            return true;
                        }
                    }
                };
                self.send_ext_input(session, node, id, value);
            }
        }
        true
    }

    /// A key while a tab's field or a node's name is being typed in.
    pub(crate) fn ext_typing_key(&mut self, key: &str, ch: Option<char>, m: KeyMods) -> bool {
        let Some(t) = self.ext_tab_mut() else {
            return false;
        };
        let Some(typing) = t.typing.as_mut() else {
            return false;
        };
        match key {
            "enter" | "tab" => {
                let next = (key == "tab")
                    .then(|| t.tab_order.next(&typing.target, m.shift))
                    .flatten();
                self.commit_ext_typing();
                if let Some((cmd, args)) = next {
                    // it opens with all of it selected
                    self.run(cmd, args);
                    self.field_presses.show_opened();
                }
            }
            "escape" => t.typing = None,
            _ => {
                typing.buf.key(key, ch, m);
            }
        }
        true
    }

    /// A tree row right-clicked: it is selected, and its menu opens (Run or
    /// Stop, Rename, Delete), each row a command.
    pub fn open_ext_menu(&mut self, node: &str, at: (f32, f32)) {
        self.run("extension.select", json!({ "node": node }));
        let Some(n) = self.ext_tab().and_then(|t| t.view.node(node)) else {
            return;
        };
        let entries = node_menu(n);
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// A pop-up choice clicked (`Control::Select`): its options in a menu
    /// at the pointer, the current one ticked; each sets it.
    pub fn open_ext_select(&mut self, node: Option<&str>, id: &str, at: (f32, f32)) {
        let Some(t) = self.ext_tab() else { return };
        let Some(Control::Select(sel)) = t.view.controls().find(|c| c.id() == Some(id)) else {
            return;
        };
        if sel.disabled {
            return;
        }
        let entries = select_menu(node, sel);
        self.commit_ext_typing();
        self.menu = Some(crate::menus::OpenMenu::new(at, entries));
    }

    /// A tree verb on a node (the selected one when `args` names none),
    /// or New and Add by kind: the commands `extension.<verb>` and the
    /// manifest's commands that name one.
    fn ext_verb(&mut self, verb: Verb, args: &Value) -> Result<(), cad_words::Text> {
        let Some(t) = self.ext_tab() else {
            return Err(words::NO_EXTENSION_TAB_IS_SHOWING.into());
        };
        let session = t.session;
        let node = args
            .get("node")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| t.selected().map(str::to_owned));
        let found = node.as_deref().and_then(|n| t.view.node(n)).cloned();
        let node_params = |n: &str| {
            serde_json::to_value(NodeParams {
                session,
                node: n.to_owned(),
            })
            .unwrap_or_default()
        };
        match verb {
            Verb::Run | Verb::Stop => {
                let Some(n) = found.as_ref() else {
                    return Err(words::SELECT_WHAT_TO_RUN_FIRST.into());
                };
                let (what, m) = if verb == Verb::Run {
                    ("run", method::RUN)
                } else {
                    ("stop", method::STOP)
                };
                let params = node_params(&n.id);
                self.commit_ext_typing();
                self.extensions
                    .send_or_queue(session, what, m, params, None);
            }
            // asked first, always: what goes with it and a run it stops,
            // in the extension's words (`Node::delete_ask`); `{"confirm":
            // true}` deletes, `{"cancel": true}` puts the question away
            Verb::Delete => {
                let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
                if flag("cancel") {
                    if let Some(t) = self.ext_tab_mut() {
                        t.deleting = None;
                    }
                    return Ok(());
                }
                let node = if flag("confirm") && args.get("node").is_none() {
                    t.deleting
                        .as_deref()
                        .and_then(|n| t.view.node(n))
                        .cloned()
                        .or(found)
                } else {
                    found
                };
                let Some(n) = node.as_ref().filter(|n| n.delete) else {
                    return Err(words::NOTHING_SELECTED_THAT_CAN_BE_DELETED.into());
                };
                self.commit_ext_typing();
                if !flag("confirm") {
                    if let Some(t) = self.ext_tab_mut() {
                        t.deleting = Some(n.id.clone());
                    }
                    return Ok(());
                }
                if let Some(t) = self.ext_tab_mut() {
                    t.deleting = None;
                }
                let params = node_params(&n.id);
                self.extensions
                    .send_or_queue(session, "delete", method::DELETE, params, None);
            }
            Verb::Rename => {
                let Some(n) = found.as_ref().filter(|n| n.rename) else {
                    return Err(words::NOTHING_SELECTED_THAT_CAN_BE_RENAMED.into());
                };
                if let Some(label) = args.get("label").and_then(Value::as_str) {
                    let params = serde_json::to_value(RenameParams {
                        session,
                        node: n.id.clone(),
                        label: label.to_owned(),
                    })
                    .unwrap_or_default();
                    self.extensions
                        .send_or_queue(session, "rename", method::RENAME, params, None);
                } else {
                    self.commit_ext_typing();
                    if let Some(t) = self.ext_tab_mut() {
                        t.typing = Some(Typing {
                            target: Target::Rename(n.id.clone()),
                            buf: TextField::new(n.label.clone(), true),
                        });
                    }
                }
            }
            Verb::New | Verb::Add => {
                let kind = args
                    .get("kind")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| {
                        // New: the bar tab's showing
                        (verb == Verb::New)
                            .then(|| t.bar_tab().and_then(|b| b.new.as_ref()))
                            .flatten()
                            .map(|k| k.kind.clone())
                    });
                let Some(kind) = kind else {
                    return Err(if verb == Verb::New {
                        words::NOTHING_TO_MAKE_HERE.into()
                    } else {
                        words::ADD_WHAT_A_KIND.into()
                    });
                };
                let (what, m, node) = if verb == Verb::New {
                    ("new", method::NEW, None)
                } else {
                    ("add", method::ADD, node)
                };
                let params = serde_json::to_value(KindParams {
                    session,
                    kind,
                    node,
                })
                .unwrap_or_default();
                self.commit_ext_typing();
                self.extensions
                    .send_or_queue(session, what, m, params, None);
            }
        }
        Ok(())
    }

    /// Selects a node: it shows selected at once, the extension answers
    /// with its view.
    fn ext_select(&mut self, node: &str) -> Result<(), cad_words::Text> {
        let Some(t) = self.ext_tab_mut() else {
            return Err(words::NO_EXTENSION_TAB_IS_SHOWING.into());
        };
        if t.view.node(node).is_none() {
            return Err(words::NO_SUCH_ROW.into());
        }
        let session = t.session;
        t.selecting = Some(node.to_owned());
        let params = serde_json::to_value(NodeParams {
            session,
            node: node.to_owned(),
        })
        .unwrap_or_default();
        self.commit_ext_typing();
        self.extensions.send_or_queue(
            session,
            "select",
            method::SELECT,
            params,
            Some("select".into()),
        );
        Ok(())
    }

    /// ↑ ↓: the row above or below the selection; ← folds the selection
    /// (or goes to its parent), → unfolds it (or goes to its first child).
    fn ext_tree_key(&mut self, id: &str) -> Result<(), cad_words::Text> {
        let Some(t) = self.ext_tab() else {
            return Err(words::NO_EXTENSION_TAB_IS_SHOWING.into());
        };
        let rows = t.rows();
        if rows.is_empty() {
            return Ok(());
        }
        let at = t
            .selected()
            .and_then(|s| rows.iter().position(|r| r.node.id == s));
        let target: Option<String> = match (id, at) {
            ("extension.select_next", None) => Some(rows[0].node.id.clone()),
            ("extension.select_previous", None) => Some(rows[rows.len() - 1].node.id.clone()),
            ("extension.select_next", Some(i)) => rows.get(i + 1).map(|r| r.node.id.clone()),
            ("extension.select_previous", Some(i)) => {
                i.checked_sub(1).map(|j| rows[j].node.id.clone())
            }
            ("extension.collapse", Some(i)) => {
                let r = &rows[i];
                if r.open == Some(true) {
                    let n = r.node.id.clone();
                    if let Some(t) = self.ext_tab_mut() {
                        t.collapsed.insert(n);
                    }
                    return Ok(());
                }
                r.parent.map(str::to_owned)
            }
            ("extension.expand", Some(i)) => {
                let r = &rows[i];
                match r.open {
                    Some(false) => {
                        let n = r.node.id.clone();
                        if let Some(t) = self.ext_tab_mut() {
                            t.collapsed.remove(&n);
                        }
                        return Ok(());
                    }
                    Some(true) => r.node.children.first().map(|c| c.id.clone()),
                    None => None,
                }
            }
            _ => None,
        };
        match target {
            Some(n) => self.ext_select(&n),
            None => Ok(()),
        }
    }

    /// The commands of extensions and their tabs; `None` for the others.
    pub(crate) fn extension_command(
        &mut self,
        id: &str,
        args: &Value,
        now: Instant,
    ) -> Option<Result<(), cad_words::Text>> {
        // what any tab answers to, wherever the app is
        match id {
            "window.show_tab" if args.get("ext").is_some() => {
                let i = arg_usize(args, "ext").unwrap_or(0);
                if i >= self.extensions.tabs.len() {
                    return Some(Err(words::NO_SUCH_TAB.into()));
                }
                self.show_ext(i);
                return Some(Ok(()));
            }
            "file.close" if args.get("ext").is_some() => {
                let i = arg_usize(args, "ext").unwrap_or(0);
                return Some(self.close_ext_command(i, args));
            }
            "extension.replay" => {
                let pause_at = args.get("pause_at").and_then(Value::as_f64);
                self.extensions.replay_hold = pause_at.is_some();
                self.extensions.replay_pause = pause_at;
                let ids: Vec<String> = self
                    .extensions
                    .host
                    .manifests()
                    .map(|m| m.id.clone())
                    .collect();
                for id in ids {
                    self.extensions.send_replay(&id);
                }
                return Some(Ok(()));
            }
            _ => {}
        }
        // a command that opens a mode on the part showing (or shows it)
        let opens = self.extensions.host.manifests().find_map(|m| {
            m.adds
                .commands
                .iter()
                .find(|c| c.id == id)
                .and_then(|c| c.opens.clone())
                .map(|mode| (m.id.clone(), mode))
        });
        if let Some((ext, mode)) = opens {
            let part = arg_usize(args, "part")
                .and_then(|i| self.documents.get(i))
                .map(|d| d.id)
                .or_else(|| self.ext_tab().map(|t| t.part));
            return Some(
                self.open_ext_tab(&ext, &mode, part, Value::Null, true)
                    .map(|_| ()),
            );
        }
        // a part the PDM holds read-only here: what would change what is
        // saved with it is refused as a tool is, its lock offered; looking (selecting, plots, playing) is not
        if let Some(why) = self.ext_change_refused(id, args) {
            return Some(Err(why.into()));
        }
        // an axis picked in the view (`extension_axis`)
        if let Some(r) = self.ext_axis_command(id, args) {
            return Some(r);
        }
        let t = self.ext_tab()?;
        let session = t.session;
        let extension = t.extension.clone();
        let stopped = t.stopped.is_some();
        let selected = t.selected().map(str::to_owned);
        let not_running = || {
            Err(words::clone_is_not_running_start_again(
                &(self
                    .extensions
                    .host
                    .manifest(&extension)
                    .map(|m| m.name.clone())
                    .unwrap_or_else(|| extension.clone())),
            ))
        };
        // the manifest's commands: an action, or a verb with its arguments
        let declared = self
            .extensions
            .host
            .manifest(&extension)
            .and_then(|m| m.adds.commands.iter().find(|c| c.id == id))
            .cloned();
        let merged = |base: &Value| {
            let mut out = base.as_object().cloned().unwrap_or_default();
            if let Some(a) = args.as_object() {
                out.extend(a.clone());
            }
            Value::Object(out)
        };
        let verb = match id {
            "extension.run" => Some((Verb::Run, args.clone())),
            "extension.stop" => Some((Verb::Stop, args.clone())),
            "extension.new" => Some((Verb::New, args.clone())),
            "extension.add" => Some((Verb::Add, args.clone())),
            "extension.rename" => Some((Verb::Rename, args.clone())),
            "extension.delete" | "edit.delete" => Some((Verb::Delete, args.clone())),
            _ => declared
                .as_ref()
                .and_then(|c| c.verb.map(|v| (v, merged(&c.args)))),
        };
        if let Some((verb, args)) = verb {
            // Delete's question goes away whatever happened meanwhile
            let cancel = args.get("cancel").and_then(Value::as_bool) == Some(true);
            if stopped && !(verb == Verb::Delete && cancel) {
                return Some(not_running());
            }
            return Some(self.ext_verb(verb, &args));
        }
        let action = match id {
            "extension.action" => args.get("action").and_then(Value::as_str).map(|a| {
                (
                    a.to_owned(),
                    args.get("args").cloned().unwrap_or(Value::Null),
                )
            }),
            _ => declared
                .as_ref()
                .and_then(|c| c.action.clone().map(|a| (a, merged(&c.args)))),
        };
        if let Some((action, action_args)) = action {
            if stopped {
                return Some(not_running());
            }
            self.commit_ext_typing();
            let node = args.get("node").and_then(Value::as_str).map(str::to_owned);
            let action_args = if action_args.is_object()
                && action_args.as_object().is_some_and(|o| o.is_empty())
            {
                Value::Null
            } else {
                action_args
            };
            self.send_ext_action(session, node, action, action_args);
            return Some(Ok(()));
        }
        let r = match id {
            "extension.select" => {
                // a node by its id, or (scripts) the row showing at an index
                let node = match (
                    args.get("node").and_then(Value::as_str),
                    arg_usize(args, "row"),
                ) {
                    (Some(n), _) => n.to_owned(),
                    (None, Some(i)) => match self
                        .ext_tab()
                        .and_then(|t| t.rows().get(i).map(|r| r.node.id.clone()))
                    {
                        Some(n) => n,
                        None => return Some(Err(words::no_row_i(&i))),
                    },
                    (None, None) => {
                        return Some(Err(words::EXTENSION_SELECT_NEEDS_A_NODE_OR.into()));
                    }
                };
                self.ext_select(&node)
            }
            "extension.select_next"
            | "extension.select_previous"
            | "extension.expand"
            | "extension.collapse"
                if args.get("node").is_none() =>
            {
                self.ext_tree_key(id)
            }
            "extension.expand" | "extension.collapse" => {
                let node = args
                    .get("node")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned();
                let open = id == "extension.expand";
                if let Some(t) = self.ext_tab_mut() {
                    if open {
                        t.collapsed.remove(&node);
                    } else {
                        t.collapsed.insert(node);
                    }
                }
                Ok(())
            }
            "extension.detail" => {
                let advanced = args.get("level").and_then(Value::as_str) == Some("advanced");
                self.commit_ext_typing();
                if let Some(t) = self.ext_tab_mut() {
                    t.advanced = advanced;
                }
                Ok(())
            }
            // {tab}: one of the extension's, or `view`, the app's View
            // tab after them; none, the extension's again
            "extension.bar_tab" => {
                let tab = args.get("tab").and_then(Value::as_str);
                let Some(t) = self.ext_tab_mut() else {
                    return Some(Ok(()));
                };
                let Some(tab) = tab else {
                    t.view_tab = false;
                    return Some(Ok(()));
                };
                if tab == crate::bar_layout::BarTab::View.id() {
                    t.view_tab = true;
                    return Some(Ok(()));
                }
                match t.view.bar_tab(tab) {
                    Some(b) if b.disabled => Err(b
                        .tip
                        .clone()
                        .map(cad_words::Text::verbatim)
                        .unwrap_or_else(|| words::label_is_not_here_yet(&b.label))),
                    Some(_) => {
                        t.bar_tab = Some(tab.to_owned());
                        t.view_tab = false;
                        Ok(())
                    }
                    None => Err(words::NO_SUCH_TAB.into()),
                }
            }
            "extension.input" => {
                if stopped {
                    return Some(not_running());
                }
                let Some(input) = args.get("id").and_then(Value::as_str) else {
                    return Some(Err(words::EXTENSION_INPUT_NEEDS_AN_ID.into()));
                };
                let value = args.get("value").cloned().unwrap_or(Value::Null);
                let node = args
                    .get("node")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| {
                        // the panel the control is in
                        self.ext_tab().and_then(|t| {
                            t.view
                                .panels()
                                .find(|p| p.controls().any(|c| c.id() == Some(input)))
                                .map(|p| p.node.clone())
                        })
                    })
                    .or(selected);
                // a slider shows where it is dragged before the answer; a
                // move that stays on the step just sent sends nothing (each
                // pointer move came here, and every one asked the extension
                // again: a sweep's angle traced its streamlines anew)
                if let Some(t) = self.ext_tab_mut()
                    && let Some(v) = value.as_f64()
                    && t.view
                        .controls()
                        .any(|c| matches!(c, Control::Slider(s) if s.id == input))
                {
                    if t.slider
                        .as_ref()
                        .is_some_and(|(id, was)| id == input && *was == v)
                    {
                        return Some(Ok(()));
                    }
                    t.slider = Some((input.to_owned(), v));
                }
                self.send_ext_input(session, node, input.to_owned(), value);
                Ok(())
            }
            "extension.edit" => {
                let Some(field) = args.get("id").and_then(Value::as_str) else {
                    return Some(Err(words::EXTENSION_EDIT_NEEDS_AN_ID.into()));
                };
                let node = args.get("node").and_then(Value::as_str).map(str::to_owned);
                let Some(t) = self.ext_tab_mut() else {
                    return Some(Ok(()));
                };
                let found = t.view.panels().find_map(|p| {
                    p.controls()
                        .flat_map(Control::numbers)
                        .find(|n| n.id == field)
                        .map(|n| (p.node.clone(), n))
                });
                let Some((owner, n)) = found else {
                    return Some(Err(words::no_field_field_here(&field)));
                };
                let text = opens_with(n);
                t.typing = Some(Typing {
                    target: Target::Field {
                        node: node.or(Some(owner)),
                        id: field.to_owned(),
                    },
                    buf: TextField::number(text, true),
                });
                Ok(())
            }
            "extension.pick" => {
                if stopped {
                    return Some(not_running());
                }
                let Some(body) = args.get("body").and_then(Value::as_str) else {
                    return Some(Err(words::EXTENSION_PICK_NEEDS_A_BODY.into()));
                };
                if !t.picks(body) {
                    return Some(Err(words::NOTHING_HERE_TAKES_A_CLICK_ON.into()));
                }
                self.commit_ext_typing();
                let params = serde_json::to_value(PickParams {
                    session,
                    body: body.to_owned(),
                })
                .unwrap_or_default();
                self.extensions
                    .send_or_queue(session, "pick", method::PICK, params, None);
                Ok(())
            }
            "extension.why_details" => {
                if let Some(t) = self.ext_tab_mut() {
                    t.stopped_details = !t.stopped_details;
                }
                Ok(())
            }
            "extension.restart" => {
                let options = self.extensions.options(&extension);
                self.extensions.host.ensure(&extension, &options, true);
                Ok(())
            }
            "view.fit" => {
                if let Some(t) = self.ext_tab_mut()
                    && let Some((lo, hi)) = t.bounds()
                {
                    let mut to = t.camera;
                    to.fit(lo, hi);
                    t.animate_to(to, now);
                }
                Ok(())
            }
            "view.isometric" | "view.front" | "view.back" | "view.left" | "view.right"
            | "view.top" | "view.bottom" => {
                let view = StandardView::ALL
                    .into_iter()
                    .find(|v| v.name().eq_ignore_ascii_case(&id[5..]))
                    .unwrap_or(StandardView::Isometric);
                if let Some(t) = self.ext_tab_mut() {
                    let mut to = t.camera;
                    // an aircraft from above, its nose up the screen
                    // (`View::forward`)
                    match t.view.forward {
                        Some(f) => to.set_view_facing(view, DVec3::from_array(f)),
                        None => to.set_view(view),
                    }
                    t.animate_to(to, now);
                }
                Ok(())
            }
            "view.toggle_perspective" => {
                if let Some(t) = self.ext_tab_mut() {
                    t.camera.projection = match t.camera.projection {
                        cad_render::camera::Projection::Orthographic => {
                            cad_render::camera::Projection::Perspective { fov_deg: 40.0 }
                        }
                        cad_render::camera::Projection::Perspective { .. } => {
                            cad_render::camera::Projection::Orthographic
                        }
                    };
                }
                Ok(())
            }
            "view.toggle_edges" => {
                if let Some(t) = self.ext_tab_mut() {
                    t.scene.hide_edges = !t.scene.hide_edges;
                }
                Ok(())
            }
            "view.toggle_shadows" => {
                if let Some(t) = self.ext_tab_mut() {
                    t.scene.shadows = !t.scene.shadows;
                }
                Ok(())
            }
            "view.toggle_occlusion" => {
                if let Some(t) = self.ext_tab_mut() {
                    t.scene.occlusion = !t.scene.occlusion;
                }
                Ok(())
            }
            "view.toggle_ground" => {
                if let Some(t) = self.ext_tab_mut() {
                    t.scene.ground = !t.scene.ground;
                }
                Ok(())
            }
            // the bodies in their materials, or a modelling look, as the
            // part's view has them
            "view.toggle_render" => {
                if let Some(t) = self.ext_tab_mut() {
                    t.render = !t.render;
                }
                Ok(())
            }
            "view.environment" => {
                let pick = match crate::app_state::environment_arg(args) {
                    Ok(p) => p,
                    Err(e) => return Some(Err(e.into())),
                };
                if let Some(t) = self.ext_tab_mut() {
                    match pick {
                        Some(p) => {
                            t.environment = p;
                            t.render = true;
                            t.environments_open = false;
                        }
                        None => {
                            t.environments_open = true;
                            t.looks_open = false;
                        }
                    }
                }
                Ok(())
            }
            "view.matcap" if args.get("matcap").is_none() => {
                if let Some(t) = self.ext_tab_mut() {
                    t.looks_open = true;
                    t.environments_open = false;
                }
                Ok(())
            }
            "view.matcap" => {
                let Some(m) = args
                    .get("matcap")
                    .and_then(Value::as_str)
                    .and_then(cad_render::looks::Matcap::parse)
                else {
                    return Some(Err(words::WHICH_MATCAP.into()));
                };
                if let Some(t) = self.ext_tab_mut() {
                    t.matcap = m;
                    t.render = false;
                }
                Ok(())
            }
            // the part's file holds the tab: saving the tab saves it
            "file.save" | "file.save_as" => {
                let part = self.ext_tab().map(|t| t.part);
                let Some(i) = part.and_then(|p| self.documents.iter().position(|d| d.id == p))
                else {
                    return Some(Err(words::THE_PART_IS_CLOSED.into()));
                };
                self.active_ext = None;
                self.active_document = Some(i);
                let r = self
                    .file_command(id, args)
                    .unwrap_or_else(|| Err(words::SAVE_IS_NOT_AVAILABLE_HERE.into()));
                if let Some(j) = self
                    .extensions
                    .tabs
                    .iter()
                    .position(|t| t.session == session)
                {
                    self.show_ext(j);
                }
                r
            }
            "edit.undo" | "edit.redo" => Err(words::nothing_to_id_here_undo_works(&(&id[5..]))),
            _ => return None,
        };
        Some(r)
    }

    /// `file.close {"ext": index}`: closes the tab, after asking when
    /// something runs in it (closing stops it).
    /// `{"stop": true}` closes all the same (the question's Stop and
    /// Close), `{"cancel": true}` puts the question away.
    pub(crate) fn close_ext_command(
        &mut self,
        index: usize,
        args: &Value,
    ) -> Result<(), cad_words::Text> {
        let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
        if flag("cancel") {
            self.extensions.confirm_close = None;
            self.windows.stop_closing();
            return Ok(());
        }
        let Some(t) = self.extensions.tabs.get(index) else {
            return Err(words::NO_SUCH_TAB.into());
        };
        if !flag("stop") && !flag("force") && t.running_words().is_some() {
            self.extensions.confirm_close = Some(t.session);
            self.show_ext(index);
            return Ok(());
        }
        self.extensions.confirm_close = None;
        self.close_ext_tab(index)
    }

    /// Closes a tab (its extension forgets it, stopping what runs in it).
    /// What it held stays the part's: saved with it, and
    /// shown again as it was by the command that opens its mode.
    pub(crate) fn close_ext_tab(&mut self, index: usize) -> Result<(), cad_words::Text> {
        let Some(t) = self.extensions.tabs.get(index) else {
            return Err(words::NO_SUCH_TAB.into());
        };
        self.extensions.closed.push(ClosedTab {
            part: t.part,
            extension: t.extension.clone(),
            mode: t.mode.clone(),
            number: t.number,
            state: t.state.clone(),
            saved_state: t.saved_state.clone(),
            adopt: t.adopt,
        });
        self.drop_ext_tab(index)
    }

    /// Takes a tab away: its extension forgets it.
    fn drop_ext_tab(&mut self, index: usize) -> Result<(), cad_words::Text> {
        if index >= self.extensions.tabs.len() {
            return Err(words::NO_SUCH_TAB.into());
        }
        let t = self.extensions.tabs.remove(index);
        if self.extensions.confirm_close == Some(t.session) {
            self.extensions.confirm_close = None;
        }
        if t.opened
            && let Some(c) = self.extensions.host.connection(&t.extension)
        {
            let future = c
                .call(method::CLOSE, SessionParams { session: t.session })
                .boxed();
            self.extensions.pending.push(Pending {
                session: t.session,
                what: "close",
                future,
                press: None,
            });
        }
        self.extensions.queued.remove(&t.session);
        self.active_ext = match self.active_ext {
            Some(a) if a == index => None,
            Some(a) if a > index => Some(a - 1),
            other => other,
        };
        Ok(())
    }

    /// A part closed: its tabs go with it, open or closed.
    pub(crate) fn ext_part_closed(&mut self, part: DocId) {
        self.extensions.foreign.retain(|f| f.0 != part);
        self.extensions.closed.retain(|c| c.part != part);
        while let Some(i) = self.extensions.tabs.iter().position(|t| t.part == part) {
            let _ = self.drop_ext_tab(i);
        }
    }

    /// The part's tabs as its file keeps them (`extensions` section):
    /// per extension, its tabs' modes and states, a tab closed with
    /// `"closed": true` (it stays closed when the part opens again).
    pub(crate) fn ext_section(&self, part: DocId) -> Option<Value> {
        let mut out = serde_json::Map::new();
        for (_, ext, tabs) in self.extensions.foreign.iter().filter(|f| f.0 == part) {
            out.insert(ext.clone(), tabs.clone());
        }
        let open = self
            .extensions
            .tabs
            .iter()
            .filter(|t| t.part == part)
            .map(|t| {
                (
                    &t.extension,
                    json!({ "mode": t.mode, "number": t.number, "state": t.state }),
                )
            });
        let closed = self
            .extensions
            .closed
            .iter()
            .filter(|c| c.part == part)
            .map(|c| {
                (
                    &c.extension,
                    json!({ "mode": c.mode, "number": c.number, "state": c.state, "closed": true }),
                )
            });
        for (ext, entry) in open.chain(closed) {
            let list = out
                .entry(ext.clone())
                .or_insert_with(|| Value::Array(vec![]));
            if let Value::Array(a) = list {
                a.push(entry);
            }
        }
        (!out.is_empty()).then_some(Value::Object(out))
    }

    /// A part's file opened: its saved tabs open again, behind the part.
    pub(crate) fn restore_ext_tabs(&mut self, part: DocId, section: &Value) {
        let Some(map) = section.as_object() else {
            return;
        };
        for (ext, tabs) in map {
            if self.extensions.host.manifest(ext).is_none() {
                log::info!("the part has tabs of extension {ext}, which is not here");
                self.extensions
                    .foreign
                    .push((part, ext.clone(), tabs.clone()));
                continue;
            }
            // the file's are what the part holds now
            self.extensions
                .closed
                .retain(|c| !(c.part == part && &c.extension == ext));
            // one tab per mode: a mode's own saved tab, or the tabs of the
            // modes it replaces (an earlier version's, several per part)
            let mut groups: Vec<(String, Vec<ReplacedTab>)> = Vec::new();
            for t in tabs.as_array().into_iter().flatten() {
                let mode = t.get("mode").and_then(Value::as_str).unwrap_or_default();
                let state = t.get("state").cloned().unwrap_or(Value::Null);
                // closed when saved: kept closed, shown again by its
                // mode's command
                if t.get("closed").and_then(Value::as_bool) == Some(true)
                    && self
                        .extensions
                        .host
                        .manifest(ext)
                        .is_some_and(|m| m.mode(mode).is_some())
                {
                    self.extensions.closed.push(ClosedTab {
                        part,
                        extension: ext.clone(),
                        mode: mode.to_owned(),
                        number: t.get("number").and_then(Value::as_u64).unwrap_or(1) as u32,
                        saved_state: state.clone(),
                        state,
                        adopt: true,
                    });
                    continue;
                }
                let Some(target) = self
                    .extensions
                    .host
                    .manifest(ext)
                    .and_then(|m| m.mode_for(mode))
                    .map(|m| m.id.clone())
                else {
                    log::warn!("a saved tab of {ext} has a mode it does not know: {mode}");
                    continue;
                };
                let entry = ReplacedTab {
                    mode: mode.to_owned(),
                    state,
                };
                match groups.iter_mut().find(|g| g.0 == target) {
                    Some(g) => g.1.push(entry),
                    None => groups.push((target, vec![entry])),
                }
            }
            for (mode, mut entries) in groups {
                let saved = if entries.len() == 1 && entries[0].mode == mode {
                    entries.remove(0).state
                } else {
                    serde_json::to_value(protocol::Replaced { replaced: entries })
                        .unwrap_or_default()
                };
                match self.open_ext_tab(ext, &mode, Some(part), saved, false) {
                    // what it sends first is what the file holds, in its
                    // words: not an unsaved change
                    Ok(i) => self.extensions.tabs[i].adopt = true,
                    Err(e) => log::warn!("a saved tab did not open: {e}"),
                }
            }
        }
    }

    /// The part's tabs were saved with it.
    pub(crate) fn ext_saved(&mut self, part: DocId) {
        for t in self.extensions.tabs.iter_mut().filter(|t| t.part == part) {
            t.saved_state = t.state.clone();
        }
        for c in self.extensions.closed.iter_mut().filter(|c| c.part == part) {
            c.saved_state = c.state.clone();
        }
    }

    /// Whether a tab of the part changed since its file was saved. A part
    /// the PDM holds read-only here keeps nothing an extension changes
    /// (only looking gets through, `ext_change_refused`): its plots' and
    /// players' settings are not asked to be saved where they cannot be.
    pub fn ext_unsaved(&self, part: DocId) -> bool {
        self.pdm_access(part).editable()
            && (self
                .extensions
                .tabs
                .iter()
                .any(|t| t.part == part && t.state != t.saved_state)
                || self
                    .extensions
                    .closed
                    .iter()
                    .any(|c| c.part == part && c.state != c.saved_state))
    }

    /// Why an extension command may not run on the showing tab's part:
    /// one that changes what is saved with it (a new, added, renamed or
    /// deleted node, a run, a body or axis picked, a setting of anything
    /// but a plot), when the PDM holds the part read-only here. Stop,
    /// selecting, plots and the extension's other actions only look.
    pub(crate) fn ext_change_refused(&mut self, id: &str, args: &Value) -> Option<cad_words::Text> {
        let t = self.ext_tab()?;
        let part = t.part;
        let plot = |node: Option<&str>| {
            node.or(t.selected())
                .and_then(|n| t.view.node(n))
                .is_some_and(Node::is_plot)
        };
        let node_arg = args.get("node").and_then(Value::as_str);
        let changes = match id {
            // putting Delete's question away changes nothing
            "extension.delete" | "edit.delete" => {
                args.get("cancel").and_then(Value::as_bool) != Some(true)
            }
            "extension.run"
            | "extension.new"
            | "extension.add"
            | "extension.rename"
            | "extension.pick"
            | "extension.pick_axis" => true,
            "extension.action" => args.get("action").and_then(Value::as_str) == Some("run"),
            "extension.input" | "extension.edit" => {
                // the panel the control is in, when not named
                let field = args.get("id").and_then(Value::as_str);
                let owner = node_arg.map(str::to_owned).or_else(|| {
                    t.view
                        .panels()
                        .find(|p| p.controls().any(|c| c.id().is_some() && c.id() == field))
                        .map(|p| p.node.clone())
                });
                !plot(owner.as_deref())
            }
            // the manifest's own commands (the palette's New Simulation,
            // Run): by their verb or action
            _ => self
                .extensions
                .host
                .manifest(&t.extension)
                .and_then(|m| m.adds.commands.iter().find(|c| c.id == id))
                .is_some_and(|c| {
                    c.verb.is_some_and(|v| v != Verb::Stop) || c.action.as_deref() == Some("run")
                }),
        };
        if !changes {
            return None;
        }
        self.pdm_refuse_change(part)
    }
}

fn self_tab_of(tabs: &[ExtTab], session: Session, extension: &str) -> bool {
    tabs.iter()
        .any(|t| t.session == session && t.extension == extension)
}

/// What a number's field opens with: its value as shown, empty without one.
fn opens_with(n: &cad_extension::protocol::NumberControl) -> String {
    n.value
        .map(|v| format_value(v, n.decimals).kept().to_owned())
        .unwrap_or_default()
}

/// A number as a field shows it: its decimals, no trailing zeros.
pub fn format_value(v: f64, decimals: u32) -> cad_words::Shown {
    let s = format!("{v:.*}", decimals as usize);
    cad_words::Shown::new(if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.')
    } else {
        &s
    })
}

/// Builds a tab's scene for the frame: the part as the view says, the
/// layers' geometry, coloured by their legends. Only rebuilt when the
/// view, a layer or the theme changed.
pub fn sync_scene(t: &mut ExtTab, theme: &Theme) {
    let key = (
        t.layers_version,
        t.revision,
        theme.name.clone(),
        t.view
            .layers
            .iter()
            .map(|l| {
                (
                    format!(
                        "{}{:?}{:?}{}",
                        l.id,
                        l.legend,
                        l.width,
                        l.handles.is_empty()
                    ),
                    l.visible,
                )
            })
            .collect::<Vec<_>>(),
        format!("{:?}{:?}", t.view.part, t.view.bodies),
    );
    // the hovered body lights whole: its object's one pick id
    t.scene.preselected = t
        .hover_body
        .as_ref()
        .filter(|b| t.picks(b))
        .and_then(|b| t.bodies.iter().find(|(_, id)| *id == b))
        .and_then(|(name, _)| t.scene.slot_of(name))
        .map(|slot| cad_render::pick::PickId::object(slot).encode());
    if t.built.as_ref() == Some(&key) {
        return;
    }
    t.built = Some(key);
    let variant = theme.variant;
    for o in &mut t.scene.objects {
        let look = t
            .bodies
            .get(&o.name)
            .and_then(|b| t.view.bodies.get(b))
            .copied()
            .unwrap_or(t.view.part);
        o.visible = look != PartLook::Hidden;
        o.highlight = match look {
            PartLook::Faded => Highlight::Preview,
            PartLook::Ghost => Highlight::Ghost,
            PartLook::Shown | PartLook::Hidden => Highlight::None,
        };
        // a ghost's edges faint too, or it reads as there
        let edges = if look == PartLook::Ghost {
            vec![theme.cad.base_edge; o.mesh.edges.segments.len()]
        } else {
            Vec::new()
        };
        if o.mesh.edges.colors != edges {
            let mesh = std::sync::Arc::make_mut(&mut o.mesh);
            mesh.unbatch();
            mesh.edges.colors = edges;
            o.mesh_version += 1;
        }
    }
    // a surface whose geometry and colours did not change is kept as it
    // was: its normals and upload cost the most (the pressure on a part)
    let mut previous: BTreeMap<String, DataSurface> = std::mem::take(&mut t.scene.data)
        .into_iter()
        .map(|d| (d.key.clone(), d))
        .collect();
    let mut data_surfaces = Vec::new();
    let mut lines = Vec::new();
    for l in t.view.layers.iter().filter(|l| l.visible) {
        let Some(g) = t.layers.get(&l.id) else {
            continue;
        };
        // dashed lines are cut for the camera each frame
        // (`extension_axis::sync`)
        if l.dash && matches!(g, LayerGeometry::Lines { .. }) {
            continue;
        }
        // what the layer's look was made from: its geometry's arrival, its
        // legend, the theme
        let version = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            t.layer_versions.get(&l.id).hash(&mut h);
            format!("{:?}", l.legend).hash(&mut h);
            theme.name.hash(&mut h);
            t.revision.hash(&mut h);
            h.finish()
        };
        // a layer the user moves draws in the handles' colour, unless it
        // has a tone of its own (a CG range's green)
        let plain = match l.tone {
            Some(tone) => Some(crate::extension_views::tone_color(theme, tone)),
            None if l.handles.is_empty() => None,
            None => Some(theme.cad.manipulator),
        };
        // lines are thin marks: their palette's end that sinks into the
        // background is cut (`data::map_marks`)
        let marks = matches!(g, LayerGeometry::Lines { .. });
        // a gizmo over the part (`Layer::over`): its lines on top
        let first_line = lines.len();
        let colour = |v: f32| -> cad_theme::Rgba {
            match &l.legend {
                Some(leg) => {
                    let p = match leg.palette {
                        protocol::PaletteName::Sequential => Palette::Sequential,
                        protocol::PaletteName::Diverging => Palette::Diverging,
                    };
                    let (lo, hi) = (leg.min as f32, leg.max as f32);
                    if marks {
                        data::map_marks(p, variant, v, lo, hi)
                    } else {
                        data::map(p, variant, v, lo, hi)
                    }
                }
                None => theme.cad.face,
            }
        };
        match g {
            LayerGeometry::Surface {
                positions,
                triangles,
                values,
            } => {
                if let Some(kept) = previous.remove(&l.id).filter(|d| d.version == version) {
                    data_surfaces.push(kept);
                    continue;
                }
                let colors = match values {
                    Some(v) => v.iter().map(|x| colour(*x)).collect(),
                    None => vec![theme.cad.face; positions.len()],
                };
                data_surfaces.push(DataSurface {
                    key: l.id.clone(),
                    version,
                    normals: DataSurface::smooth_normals(positions, triangles),
                    positions: positions.clone(),
                    colors,
                    indices: triangles.clone(),
                });
            }
            LayerGeometry::Lines {
                positions,
                counts,
                values,
            } => {
                // data along lines draws as lit tubes, wide enough to read
                // their colour; a plain line (a seed line) thin
                let width = l
                    .width
                    .map(|w| w.clamp(0.5, 8.0))
                    .unwrap_or(if values.is_some() { 2.0 } else { 1.6 });
                let mut set = LineSet::new(width);
                set.tube = values.is_some();
                let mut at = 0usize;
                for n in counts {
                    let n = *n as usize;
                    for k in at..(at + n).saturating_sub(1) {
                        let c = match values {
                            Some(v) => colour(0.5 * (v[k] + v[k + 1])),
                            None => plain.unwrap_or(theme.ui.accent),
                        };
                        set.push(positions[k], positions[k + 1], c);
                    }
                    at += n;
                }
                lines.push(set);
            }
            LayerGeometry::Box { min, max } => {
                let mut set = LineSet::new(1.2);
                let c = plain.unwrap_or(theme.cad.datum_plane_edge);
                let p = |i: usize| -> [f32; 3] {
                    [
                        if i & 1 == 0 { min[0] } else { max[0] } as f32,
                        if i & 2 == 0 { min[1] } else { max[1] } as f32,
                        if i & 4 == 0 { min[2] } else { max[2] } as f32,
                    ]
                };
                for (a, b) in [
                    (0, 1),
                    (2, 3),
                    (4, 5),
                    (6, 7),
                    (0, 2),
                    (1, 3),
                    (4, 6),
                    (5, 7),
                    (0, 4),
                    (1, 5),
                    (2, 6),
                    (3, 7),
                ] {
                    set.push(p(a), p(b), c);
                }
                lines.push(set);
            }
            LayerGeometry::Arrow { from, to } => {
                let mut set = LineSet::new(3.0);
                // a force's in its tone (Forces' drag and lift)
                let c = plain.unwrap_or(theme.ui.accent);
                let (a, b) = (DVec3::from_array(*from), DVec3::from_array(*to));
                let d = b - a;
                let len = d.length();
                if len > 0.0 {
                    let dir = d / len;
                    let side = if dir.z.abs() < 0.9 {
                        DVec3::Z
                    } else {
                        DVec3::X
                    };
                    let u = dir.cross(side).normalize();
                    let w = dir.cross(u).normalize();
                    let head = len * 0.18;
                    let f = |v: DVec3| v.as_vec3().to_array();
                    set.push(f(a), f(b), c);
                    for s in [u, -u, w, -w] {
                        set.push(f(b), f(b - dir * head + s * head * 0.45), c);
                    }
                }
                lines.push(set);
            }
            // played, not drawn as it is (`extension_motion::sync`)
            LayerGeometry::Motion(_) => {}
            LayerGeometry::None => {}
        }
        if l.over {
            for set in &mut lines[first_line..] {
                set.on_top = true;
            }
        }
    }
    t.scene.data = data_surfaces;
    t.layer_overlays = lines.len();
    t.scene.overlays = lines;
}

/// The handles' arrows, made each frame for the camera after the layers'
/// lines: a handle that moves along an axis shows it, both ways, a fixed
/// size on screen (the dot itself is drawn over the view,
/// `extension_views::handle_dots`).
pub fn sync_handles(t: &mut ExtTab, theme: &Theme, h: f64) {
    t.scene.overlays.truncate(t.layer_overlays);
    let per_px = t.camera.units_per_pixel(h);
    let (_, _, back) = t.camera.basis();
    let mut arrows = Vec::new();
    for (l, hd, at) in t.handles() {
        let HandleMotion::Along(a) = hd.motion() else {
            continue;
        };
        let axis = DVec3::from_array(a).normalize_or_zero();
        let hot = t
            .hover_handle
            .as_ref()
            .is_some_and(|(layer, id)| *layer == l.id && *id == hd.id)
            || t.handle_drag
                .as_ref()
                .is_some_and(|d| d.layer == l.id && d.handle == hd.id);
        let reach = per_px * if hot { 34.0 } else { 26.0 };
        let head = per_px * 7.0;
        let c = theme.cad.manipulator;
        for dir in [axis, -axis] {
            // from the dot's rim, out
            let from = at + dir * per_px * 9.0;
            let mut set = cad_render::manipulator::arrow(
                from,
                dir,
                reach - per_px * 9.0,
                head,
                back,
                c,
                if hot { 2.4 } else { 1.8 },
            );
            set.on_top = true;
            arrows.push(set);
        }
    }
    t.scene.overlays.extend(arrows);
}

impl AppState {
    /// The showing tab's shading as its Render and modelling look say,
    /// each body in its material and finish as the part has them now (as
    /// the part's view does, `part_state::sync_scene`).
    /// Before each frame.
    pub fn sync_ext_looks(&mut self) {
        use cad_render::looks::{LookParams, Matcap};
        let Some(i) = self.active_ext.filter(|_| !self.start_page) else {
            return;
        };
        let Some(part) = self.extensions.tabs.get(i).map(|t| t.part) else {
            return;
        };
        let Some(d) = self.documents.iter().find(|d| d.id == part) else {
            return;
        };
        let lib = d.library();
        let looks: Vec<(ObjectName, Option<LookParams>)> = d
            .bodies()
            .iter()
            .map(|b| {
                let look = lib.look(b.material.as_deref(), d.finish_of(b));
                (b.name.clone(), look.map(|l| LookParams::from_look(&l)))
            })
            .collect();
        let t = &mut self.extensions.tabs[i];
        t.scene.shading = match (t.render, t.matcap) {
            (true, _) => Shading::Materials,
            (false, Matcap::Studio) => Shading::Plain,
            (false, Matcap::Zebra) => Shading::Zebra,
            (false, _) => Shading::Matcap,
        };
        let bodies = &t.bodies;
        for o in t
            .scene
            .objects
            .iter_mut()
            .filter(|o| bodies.contains_key(&o.name))
        {
            o.group_looks = o
                .mesh
                .group_bodies
                .iter()
                .map(|g| {
                    g.as_ref()
                        .and_then(|g| looks.iter().find(|(n, _)| n == g))
                        .and_then(|(_, l)| *l)
                })
                .collect();
        }
    }
}

/// Fits a tab's view to its part once the part's shape is in.
pub(crate) fn fit_once(t: &mut ExtTab) {
    if !t.fit || t.scene.objects.is_empty() {
        return;
    }
    if let Some((lo, hi)) = t.bounds() {
        t.camera.fit(lo, hi);
        t.fit = false;
    }
}

#[cfg(test)]
mod tests {
    //! The Flow extension (the repository's `extensions/flow`) driven
    //! through the app state with the mock kernel, a 10 mm cube put into
    //! the part as its one body (the mock builds no solids), and runs
    //! replaying the cube's recording (tests replay). Needs
    //! `python3`; skipped with a line without it.

    use super::*;
    use crate::LaunchOptions;
    use cad_core::document::{Body, BodyKind};
    use cad_core::ids::{ElementKind, ElementName};
    use cad_protocol::methods::shape::{BodyElements, FaceRange};
    use std::time::Duration;

    fn python() -> bool {
        let ok = cad_extension::manifest::find_program("python3").is_some();
        if !ok {
            eprintln!("skipped: no python3");
        }
        ok
    }

    fn cube() -> TessellatedShape {
        let h = 5.0f32;
        let quads: [[[f32; 3]; 4]; 6] = [
            [[-h, -h, -h], [-h, -h, h], [-h, h, h], [-h, h, -h]],
            [[h, -h, -h], [h, h, -h], [h, h, h], [h, -h, h]],
            [[-h, -h, -h], [h, -h, -h], [h, -h, h], [-h, -h, h]],
            [[-h, h, -h], [-h, h, h], [h, h, h], [h, h, -h]],
            [[-h, -h, -h], [-h, h, -h], [h, h, -h], [h, -h, -h]],
            [[-h, -h, h], [h, -h, h], [h, h, h], [-h, h, h]],
        ];
        let mut s = TessellatedShape::default();
        for (i, q) in quads.iter().enumerate() {
            let base = s.positions.len() as u32;
            s.positions.extend_from_slice(q);
            s.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 4]);
            let start = s.indices.len() as u32;
            s.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            s.result.faces.push(FaceRange {
                element: ElementName::new(ElementKind::Face, i as u32 + 1),
                start,
                count: 6,
                made_by: None,
                opens: None,
                body: Some("Pad".into()),
                kind: None,
            });
        }
        s.result.bbox = [[-5.0; 3], [5.0; 3]];
        s.result.bodies = vec![BodyElements {
            body: Some("Pad".into()),
            faces: 6,
            edges: 0,
            vertices: 0,
        }];
        s
    }

    /// The app with a blank part made a 10 mm cube.
    fn with_cube() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        let d = s.active_mut().unwrap();
        d.state.part.as_mut().unwrap().bodies.push(Body {
            role: Default::default(),
            name: "Pad".into(),
            id: "Pad".into(),
            label: "Boss-Extrude1".into(),
            kind: BodyKind::Solid,
            visible: true,
            material: None,
            finish: None,
            mass: None,
            sheet: None,
            from: None,
            made: None,
        });
        d.scene.upsert(&"Part".into(), &cube());
        s
    }

    fn run(s: &mut AppState, id: &str, args: Value) {
        let spec = s.commands.get(id).unwrap_or_else(|| panic!("{id}")).id;
        s.execute_at(spec, args, Instant::now()).unwrap();
    }

    /// Ticks until `done` holds, or fails after 60 s.
    fn until(s: &mut AppState, what: &str, done: impl Fn(&AppState) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline {
            s.tick(Instant::now());
            if done(s) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for {what}");
    }

    /// A row's id by its label (the tree's ids are the extension's).
    fn row(s: &AppState, label: &str) -> String {
        let t = s.ext_tab().unwrap();
        t.rows()
            .iter()
            .find(|r| r.node.label == label)
            .unwrap_or_else(|| panic!("no row {label}"))
            .node
            .id
            .clone()
    }

    fn labels(s: &AppState) -> Vec<String> {
        s.ext_tab()
            .map(|t| t.rows().iter().map(|r| r.node.label.clone()).collect())
            .unwrap_or_default()
    }

    fn open_flow(s: &mut AppState) {
        run(s, "flow.open", Value::Null);
        until(s, "the Flow tab open", |s| {
            s.ext_tab()
                .is_some_and(|t| t.opened && !t.view.tree.nodes.is_empty())
        });
    }

    /// Flow opened on a part of many bodies answers within
    /// the budget, its tab there at once saying Starting…; each body cut
    /// out of the whole part alone held a real aircraft's window seconds.
    #[test]
    fn flow_on_a_part_of_many_bodies_opens_at_once() {
        if !python() {
            return;
        }
        let (bodies, faces) = (60u32, 1_000u32);
        let mut s = with_cube();
        let mut shape = TessellatedShape::default();
        for b in 0..bodies {
            for f in 0..faces {
                let base = shape.positions.len() as u32;
                let (x, y) = ((b * 20) as f32, f as f32 * 0.01);
                shape.positions.extend_from_slice(&[
                    [x, y, 0.0],
                    [x + 10.0, y, 0.0],
                    [x, y + 0.01, 1.0],
                ]);
                shape.normals.extend_from_slice(&[[0.0, 0.0, 1.0]; 3]);
                shape.indices.extend_from_slice(&[base, base + 1, base + 2]);
                shape.result.faces.push(FaceRange {
                    element: ElementName::new(ElementKind::Face, b * faces + f + 1),
                    start: base,
                    count: 3,
                    made_by: None,
                    opens: None,
                    body: Some(format!("B{b}").as_str().into()),
                    kind: None,
                });
            }
            shape.result.bodies.push(BodyElements {
                body: Some(format!("B{b}").as_str().into()),
                faces,
                edges: 0,
                vertices: 0,
            });
        }
        shape.result.bbox = [[0.0, 0.0, 0.0], [(bodies * 20) as f64, 10.0, 1.0]];
        let d = s.active_mut().unwrap();
        let part = d.state.part.as_mut().unwrap();
        let pad = part.bodies[0].clone();
        part.bodies = (0..bodies)
            .map(|b| Body {
                name: format!("B{b}").as_str().into(),
                id: format!("B{b}").as_str().into(),
                label: format!("Body {b}"),
                ..pad.clone()
            })
            .collect();
        d.scene.upsert(&"Part".into(), &shape);
        run(&mut s, "flow.open", Value::Null);
        assert!(
            s.perf.worst("flow.open") <= Some(crate::perf::TEST_BUDGET),
            "{:?}",
            s.perf.slow
        );
        let t = s.ext_tab().expect("the tab at once");
        assert_eq!(t.scene.objects.len(), bodies as usize, "a body an object");
        until(&mut s, "the Flow tab open", |s| {
            s.ext_tab().is_some_and(|t| t.opened)
        });
    }

    /// Selects a row and waits for the extension to have it.
    fn select(s: &mut AppState, label: &str) {
        let id = row(s, label);
        run(s, "extension.select", json!({ "node": id }));
        assert_eq!(
            s.ext_tab().unwrap().selected(),
            Some(id.as_str()),
            "selected at once"
        );
        until(s, "the selection answered", |s| {
            s.ext_tab()
                .is_some_and(|t| t.selecting.is_none() && t.view.selected.as_deref() == Some(&id))
        });
    }

    #[test]
    fn a_flow_tab_opens_beside_its_part_once() {
        if !python() {
            return;
        }
        let mut s = with_cube();
        assert!(s.commands.get("flow.open").is_some());
        assert!(
            s.extensions
                .openers
                .iter()
                .any(|(id, _, _)| *id == "flow.open")
        );
        open_flow(&mut s);
        assert!(s.active().is_none(), "part commands do not apply");
        let ctx = s.command_context();
        assert!(ctx.extension_active && ctx.document_open);
        assert_eq!(s.key_context(), "extension");
        let t = s.ext_tab().unwrap();
        assert_eq!(
            t.label(&s.extensions.host),
            format!("Flow · {}", s.documents[0].state.label)
        );
        // a General simulation and its wind tunnel, the simulation selected
        assert_eq!(labels(&s), ["General Simulation 001", "Wind Tunnel"]);
        assert_eq!(
            t.selected(),
            Some(row(&s, "General Simulation 001").as_str())
        );
        assert_eq!(
            t.view.settings.as_ref().unwrap().title,
            "General Simulation 001"
        );
        assert!(t.view.pane.is_none());
        assert_eq!(t.bar_tab().unwrap().id, "general");
        // one tab per part: Flow again shows it
        run(&mut s, "window.show_tab", json!({ "part": 0 }));
        assert!(s.active().is_some() && s.ext_tab().is_none());
        run(&mut s, "flow.open", Value::Null);
        assert_eq!(s.extensions.tabs.len(), 1);
        assert!(s.ext_tab().is_some());
        // view commands move its own camera
        let before = s.ext_tab().unwrap().camera;
        run(&mut s, "view.front", Value::Null);
        s.tick(Instant::now() + Duration::from_secs(5));
        assert_ne!(s.ext_tab().unwrap().camera.yaw, before.yaw);
    }

    /// The app's View tab after Flow's own: a command shows it, its tools are the part's View
    /// tab's that move this view, and Fit frames the part (not the tunnel)
    /// however far the view went; one of Flow's tabs, or none, leaves it.
    #[test]
    fn the_view_tab_comes_after_flows_and_fit_frames_the_part() {
        if !python() {
            return;
        }
        let mut s = with_cube();
        open_flow(&mut s);
        assert!(!s.ext_tab().unwrap().view_tab, "Flow's own tab first");
        run(&mut s, "extension.bar_tab", json!({ "tab": "view" }));
        let t = s.ext_tab().unwrap();
        assert!(t.view_tab);
        assert_eq!(
            t.bar_tab().unwrap().id,
            "general",
            "New still makes its kind"
        );
        let items = crate::command_bar::ext_view_items(&s, t);
        let commands: Vec<&str> = items
            .iter()
            .filter_map(crate::bar_layout::Item::command)
            .collect();
        assert_eq!(
            commands,
            [
                "view.fit",
                "view.isometric",
                "view.front",
                "view.top",
                "view.right",
                "view.toggle_edges",
                "view.toggle_perspective",
                "view.toggle_shadows",
                "view.toggle_occlusion"
            ]
        );
        // turned, moved and zoomed far away: Fit brings the cube back,
        // filling the view
        let (w, h) = (1600.0, 900.0);
        {
            let t = s.ext_tab_mut().unwrap();
            t.camera.set_view(StandardView::Front);
            t.camera.target = DVec3::new(900.0, -400.0, 300.0);
            t.camera.distance *= 30.0;
        }
        run(&mut s, "view.fit", Value::Null);
        s.tick(Instant::now() + Duration::from_secs(5));
        let cam = s.ext_tab().unwrap().camera;
        let corners: Vec<(f64, f64)> = (0..8)
            .map(|k| {
                let p = DVec3::new(
                    if k & 1 == 0 { -5.0 } else { 5.0 },
                    if k & 2 == 0 { -5.0 } else { 5.0 },
                    if k & 4 == 0 { -5.0 } else { 5.0 },
                );
                cam.project(p, w, h).unwrap()
            })
            .collect();
        assert!(
            corners
                .iter()
                .all(|(x, y)| (0.0..=w).contains(x) && (0.0..=h).contains(y)),
            "{corners:?}"
        );
        let span = corners.iter().map(|c| c.1).fold(f64::MIN, f64::max)
            - corners.iter().map(|c| c.1).fold(f64::MAX, f64::min);
        assert!(span > h * 0.1, "the cube fills the view: {span}");
        // Flow's own tab again, or none named
        run(&mut s, "extension.bar_tab", json!({ "tab": "flight" }));
        assert!(!s.ext_tab().unwrap().view_tab);
        run(&mut s, "extension.bar_tab", json!({ "tab": "view" }));
        run(&mut s, "extension.bar_tab", Value::Null);
        let t = s.ext_tab().unwrap();
        assert!(!t.view_tab);
        assert_eq!(t.bar_tab().unwrap().id, "flight");
    }

    /// Flow's view keeps the part's display: it opens as the part shows (materials, the
    /// modelling look, edges, perspective), Render and the looks work
    /// there as for the part, each body in its material; the part's own
    /// view keeps its choice.
    #[test]
    fn flows_view_keeps_the_parts_display() {
        use cad_render::looks::Matcap;
        use cad_render::scene::Shading;
        if !python() {
            return;
        }
        let mut s = with_cube();
        {
            let d = s.active_mut().unwrap();
            d.render = true;
            d.edges = false;
            d.camera.projection = cad_render::Projection::Perspective { fov_deg: 40.0 };
            d.state.part.as_mut().unwrap().bodies[0].material = Some("Steel".into());
        }
        open_flow(&mut s);
        s.sync_ext_looks();
        let t = s.ext_tab().unwrap();
        assert!(t.render && t.scene.hide_edges);
        assert!(matches!(
            t.camera.projection,
            cad_render::Projection::Perspective { .. }
        ));
        assert_eq!(t.scene.shading, Shading::Materials);
        let pad = t
            .scene
            .objects
            .iter()
            .find(|o| t.bodies.contains_key(&o.name))
            .unwrap();
        assert!(
            !pad.group_looks.is_empty() && pad.group_looks.iter().all(Option::is_some),
            "the body in its steel"
        );
        // a modelling look, then Render again, Edges back
        run(&mut s, "view.matcap", json!({ "matcap": "clay" }));
        s.sync_ext_looks();
        let t = s.ext_tab().unwrap();
        assert_eq!((t.render, t.matcap), (false, Matcap::Clay));
        assert_eq!(t.scene.shading, Shading::Matcap);
        run(&mut s, "view.toggle_render", Value::Null);
        run(&mut s, "view.toggle_edges", Value::Null);
        s.sync_ext_looks();
        let t = s.ext_tab().unwrap();
        assert_eq!(t.scene.shading, Shading::Materials);
        assert!(!t.scene.hide_edges);
        // the part's view as it was
        let d = &s.documents[0];
        assert!(d.render && !d.edges && d.matcap == Matcap::Studio);
    }

    /// The tree's verbs are commands: select, new, add, rename
    /// by typing, delete; folding and the keys are the host's.
    #[test]
    fn the_trees_verbs_are_commands() {
        if !python() {
            return;
        }
        let mut s = with_cube();
        open_flow(&mut s);
        select(&mut s, "Wind Tunnel");
        let t = s.ext_tab().unwrap();
        assert_eq!(t.view.settings.as_ref().unwrap().title, "Wind Tunnel");
        assert!(t.view.settings.as_ref().unwrap().advanced.is_some());
        // New takes the kind of the bar's tab; the bar follows the selection
        run(&mut s, "extension.bar_tab", json!({ "tab": "flight" }));
        assert_eq!(s.ext_tab().unwrap().bar_tab().unwrap().id, "flight");
        let water = s.commands.get("extension.bar_tab").unwrap().id;
        assert!(
            s.execute_at(water, json!({ "tab": "water" }), Instant::now())
                .is_err(),
            "Water is later"
        );
        run(&mut s, "extension.new", Value::Null);
        until(&mut s, "a flight simulation", |s| {
            labels(s).iter().any(|l| l == "Flight Simulation 001")
        });
        let flight = row(&s, "Flight Simulation 001");
        assert_eq!(s.ext_tab().unwrap().selected(), Some(flight.as_str()));
        run(&mut s, "extension.add", json!({ "kind": "wind_tunnel" }));
        until(&mut s, "a second tunnel", |s| {
            labels(s).iter().any(|l| l == "Wind Tunnel 2")
        });
        assert_eq!(
            labels(&s),
            [
                "General Simulation 001",
                "Wind Tunnel",
                "Flight Simulation 001",
                "Wind Tunnel",
                "Wind Tunnel 2"
            ]
        );
        // F2 types the name in its row; Enter sends it
        run(&mut s, "extension.select", json!({ "node": flight }));
        run(&mut s, "extension.rename", Value::Null);
        assert_eq!(
            s.ext_tab()
                .unwrap()
                .typing
                .as_ref()
                .and_then(Typing::renaming),
            Some(flight.as_str())
        );
        for ch in "Glide".chars() {
            s.text_input_chord(&ch.to_string(), Some(ch), &ch.to_string());
        }
        s.text_input_chord("enter", None, "enter");
        until(&mut s, "the new name", |s| {
            labels(s).iter().any(|l| l == "Glide")
        });
        // ← folds it, ↓ goes to the next row, Delete takes it away
        run(&mut s, "extension.select", json!({ "node": flight }));
        until(&mut s, "selected", |s| {
            s.ext_tab().is_some_and(|t| t.selecting.is_none())
        });
        run(&mut s, "extension.collapse", Value::Null);
        assert_eq!(
            labels(&s),
            ["General Simulation 001", "Wind Tunnel", "Glide"],
            "folded"
        );
        run(&mut s, "extension.expand", Value::Null);
        assert_eq!(labels(&s).len(), 5, "open again");
        run(&mut s, "extension.select_next", Value::Null);
        let tunnel = s.ext_tab().unwrap().rows()[3].node.id.clone();
        assert_eq!(s.ext_tab().unwrap().selected(), Some(tunnel.as_str()));
        // Delete asks first, in Flow's words; Esc keeps it, Enter deletes
        run(&mut s, "extension.delete", Value::Null);
        let (_, asked) = s.ext_deleting().expect("asked");
        assert_eq!(asked.id, tunnel);
        assert_eq!(
            asked.delete_ask.as_ref().unwrap().title,
            "Delete Wind Tunnel?"
        );
        assert!(
            s.file_question_key("x", "x"),
            "nothing else reaches the tab"
        );
        assert!(s.file_question_key("escape", "escape"));
        assert!(s.ext_deleting().is_none());
        for _ in 0..20 {
            s.tick(Instant::now());
        }
        assert_eq!(labels(&s).len(), 5, "kept");
        run(&mut s, "edit.delete", Value::Null);
        assert!(s.ext_deleting().is_some(), "X asks too");
        assert!(s.file_question_key("enter", "enter"));
        assert!(s.ext_deleting().is_none());
        until(&mut s, "the tunnel gone", |s| labels(s).len() == 4);
        // its menu: Run, Rename, Delete, each a command on it
        let t = s.ext_tab().unwrap();
        let n = t.view.node(&row(&s, "Wind Tunnel 2")).unwrap();
        let menu = node_menu(n);
        let commands: Vec<&str> = menu
            .iter()
            .filter_map(|e| match e {
                crate::menus::MenuEntry::Item(i) => i.command.as_ref().map(|c| c.0),
                _ => None,
            })
            .collect();
        assert_eq!(
            commands,
            ["extension.run", "extension.rename", "extension.delete"]
        );
    }

    /// On a part the PDM holds read-only here, what
    /// would change what is saved with it is refused as a tool is; looking
    /// passes, and nothing makes the part unsaved.
    #[test]
    fn a_read_only_part_refuses_flow_changes_but_not_looking() {
        if !python() {
            return;
        }
        let mut s = with_cube();
        open_flow(&mut s);
        let part = s.ext_tab().unwrap().part;
        s.pdm.link = crate::pdm_state::Link::Online;
        s.pdm.docs.links.insert(
            part,
            crate::pdm_docs::DocLink {
                item: pdm_protocol::ItemId::new(),
                line: crate::pdm_docs::Line::Version,
                version: pdm_protocol::VersionId::new(),
                editing: false,
            },
        );
        assert!(!s.pdm_access(part).editable());
        let spec = |s: &AppState, id: &str| s.commands.get(id).unwrap().id;
        for (id, args) in [
            ("extension.new", json!({ "kind": "general" })),
            ("extension.run", json!({})),
            ("flow.new_general", json!({})),
            ("extension.input", json!({ "id": "speed", "value": 30.0 })),
        ] {
            let why = s
                .execute_at(spec(&s, id), args, Instant::now())
                .unwrap_err();
            assert!(
                why.starts_with("This version cannot be changed."),
                "{id}: {why}"
            );
        }
        // selecting and folding look
        let first = row(&s, "Wind Tunnel");
        run(&mut s, "extension.select", json!({ "node": first }));
        // and what changed in the tab is not asked to be saved
        s.extensions.tabs[0].state = json!({ "looked": true });
        assert!(!s.ext_unsaved(part));
        s.pdm.docs.links.clear();
        assert!(s.ext_unsaved(part), "editable again: kept");
    }

    #[test]
    fn inputs_go_to_their_node_and_the_tab_saves_with_its_part() {
        if !python() {
            return;
        }
        let mut s = with_cube();
        open_flow(&mut s);
        select(&mut s, "Wind Tunnel");
        let tunnel = row(&s, "Wind Tunnel");
        // an input without a node goes to the panel the control is in
        run(
            &mut s,
            "extension.input",
            json!({ "id": "speed", "value": 30.0 }),
        );
        let speed = |s: &AppState| {
            s.ext_tab().unwrap().state["simulations"][0]["analyses"][0]["settings"]["speed"]
                .as_f64()
        };
        until(&mut s, "the new speed", |s| speed(s) == Some(30.0));
        // typed: a click opens the field, Enter sends it
        run(&mut s, "extension.edit", json!({ "id": "speed" }));
        assert!(
            s.ext_tab()
                .unwrap()
                .typing
                .as_ref()
                .is_some_and(|e| e.is_field(&tunnel, "speed"))
        );
        s.text_input_chord("a", Some('a'), "cmd-a");
        for ch in "12.5".chars() {
            s.text_input_chord(&ch.to_string(), Some(ch), &ch.to_string());
        }
        s.text_input_chord("enter", None, "enter");
        until(&mut s, "the typed speed", |s| speed(s) == Some(12.5));
        // Simple | Advanced is the host's: no round trip
        run(&mut s, "extension.detail", json!({ "level": "advanced" }));
        assert!(s.ext_tab().unwrap().advanced);
        // the part has unsaved work, and its file would keep the tab
        let part = s.ext_tab().unwrap().part;
        assert!(s.ext_unsaved(part));
        let section = s.ext_section(part).unwrap();
        assert_eq!(section["flow"][0]["mode"], "flow");
        assert_eq!(
            section["flow"][0]["state"]["simulations"][0]["analyses"][0]["settings"]["speed"],
            12.5
        );
        s.ext_saved(part);
        assert!(!s.ext_unsaved(part));
        // the part's file opened again: its tab comes back, behind it
        run(&mut s, "file.close", json!({ "ext": 0 }));
        assert!(s.extensions.tabs.is_empty());
        s.restore_ext_tabs(part, &section);
        assert_eq!(s.extensions.tabs.len(), 1);
        assert!(s.ext_tab().is_none(), "behind the part");
        // it opens when it first shows
        s.show_ext(0);
        until(&mut s, "the restored tab", |s| {
            s.extensions.tabs[0].opened && s.extensions.tabs[0].view.tree.nodes.len() == 1
        });
        assert!(!s.ext_unsaved(part), "what it sent first is the file's");
        run(&mut s, "file.close", json!({ "ext": 0 }));
        // a file of first Flow Studies: one Flow tab, a General simulation each
        let old = json!({ "flow": [
            { "mode": "study", "number": 1, "state": { "id": "s1", "setup": { "speed": 25.0 } } },
            { "mode": "study", "number": 2, "state": { "id": "s2", "setup": { "speed": 10.0 } } },
        ]});
        s.restore_ext_tabs(part, &old);
        assert_eq!(s.extensions.tabs.len(), 1);
        s.show_ext(0);
        until(&mut s, "the studies taken in", |s| {
            s.extensions.tabs[0].view.tree.nodes.len() == 2
        });
        let t = &s.extensions.tabs[0];
        assert_eq!(t.mode, "flow");
        assert_eq!(t.view.tree.nodes[1].label, "General Simulation 002");
        assert!(!s.ext_unsaved(part));
        // a tab of an extension not installed is kept for the file
        let mut foreign = section.clone();
        foreign["elsewhere"] = json!([{ "mode": "x", "state": {} }]);
        s.restore_ext_tabs(part, &foreign);
        assert!(s.ext_section(part).unwrap().get("elsewhere").is_some());
        // closing the part closes its tabs
        run(
            &mut s,
            "file.close",
            json!({ "doc": part.0, "force": true }),
        );
        assert!(s.extensions.tabs.is_empty());
    }

    /// Closing the Flow tab hides it; its simulations stay
    /// the part's, saved with it (closed, so it stays closed when the part
    /// opens again), and Evaluate › Flow shows them again as they were.
    #[test]
    fn a_closed_tab_keeps_its_simulations_with_the_part() {
        if !python() {
            return;
        }
        let mut s = with_cube();
        open_flow(&mut s);
        let part = s.ext_tab().unwrap().part;
        run(&mut s, "extension.new", json!({ "kind": "general" }));
        until(&mut s, "a second simulation", |s| {
            labels(s).iter().any(|l| l == "General Simulation 002")
        });
        s.ext_saved(part);
        run(&mut s, "extension.new", json!({ "kind": "general" }));
        until(&mut s, "a third simulation", |s| {
            labels(s).iter().any(|l| l == "General Simulation 003")
        });
        assert!(s.ext_unsaved(part));
        run(&mut s, "file.close", json!({ "ext": 0 }));
        assert!(s.extensions.tabs.is_empty(), "the tab goes");
        assert_eq!(s.extensions.closed.len(), 1, "what it held stays");
        assert!(s.ext_unsaved(part), "and is still not saved");
        // the part's file keeps it, closed
        let section = s.ext_section(part).unwrap();
        assert_eq!(section["flow"][0]["closed"], true);
        assert_eq!(
            section["flow"][0]["state"]["simulations"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        s.ext_saved(part);
        assert!(!s.ext_unsaved(part));
        // Evaluate › Flow shows it again as it was, nothing unsaved
        open_flow(&mut s);
        assert!(s.extensions.closed.is_empty());
        until(&mut s, "its simulations back", |s| {
            labels(s).iter().any(|l| l == "General Simulation 003")
        });
        for _ in 0..20 {
            s.tick(Instant::now());
        }
        assert!(!s.ext_unsaved(part), "what it sent first is what was saved");
        // the part's file opened again: a tab closed when saved stays
        // closed, and opens from the file
        run(&mut s, "file.close", json!({ "ext": 0 }));
        s.restore_ext_tabs(part, &section);
        assert!(s.extensions.tabs.is_empty(), "closed when saved");
        assert_eq!(s.extensions.closed.len(), 1);
        open_flow(&mut s);
        until(&mut s, "the file's simulations", |s| {
            labels(s).iter().any(|l| l == "General Simulation 003")
        });
        // the part closed: nothing of it is kept
        run(&mut s, "file.close", json!({ "ext": 0 }));
        run(
            &mut s,
            "file.close",
            json!({ "doc": part.0, "force": true }),
        );
        assert!(s.extensions.closed.is_empty() && s.extensions.tabs.is_empty());
    }

    /// Closing the Flow tab, its part or the app while a
    /// run goes asks first (closing stops it); Cancel keeps it running,
    /// Stop and Close closes.
    #[test]
    fn closing_or_quitting_with_a_run_asks_first() {
        if !python() || !recording() {
            return;
        }
        let mut s = with_cube();
        open_flow(&mut s);
        let part = s.ext_tab().unwrap().part;
        select(&mut s, "Wind Tunnel");
        run(&mut s, "extension.replay", json!({ "pause_at": 0.5 }));
        run(&mut s, "extension.run", Value::Null);
        until(&mut s, "running", |s| {
            s.ext_tab().is_some_and(|t| !t.runs().is_empty())
        });
        let said = "Wind Tunnel in General Simulation 001 is running";
        assert_eq!(
            s.ext_tab()
                .unwrap()
                .running_words()
                .map(|r| r.said)
                .as_deref(),
            Some(said)
        );
        assert_eq!(
            s.ext_running(Some(part)).map(|r| r.said).as_deref(),
            Some(said)
        );
        // the tab: ⌘W asks, Esc keeps it running
        let session = s.ext_tab().unwrap().session;
        run(&mut s, "file.close", Value::Null);
        assert_eq!(s.extensions.confirm_close, Some(session));
        assert_eq!(s.extensions.tabs.len(), 1);
        assert!(s.file_question_key("escape", "escape"));
        assert_eq!(s.extensions.confirm_close, None);
        assert!(!s.ext_tab().unwrap().runs().is_empty(), "still running");
        // the part asks too, with nothing else unsaved
        s.ext_saved(part);
        run(&mut s, "file.close", json!({ "doc": part.0 }));
        assert_eq!(s.confirm_close, Some(part));
        run(
            &mut s,
            "file.close",
            json!({ "doc": part.0, "cancel": true }),
        );
        assert!(s.doc(part).is_some());
        // and Quit
        run(&mut s, "file.quit", Value::Null);
        assert!(s.files.quitting.is_some());
        assert!(!s.take_quit());
        run(&mut s, "file.quit", json!({ "cancel": true }));
        // Stop and Close: the tab goes, the run with it
        run(&mut s, "file.close", json!({ "ext": 0 }));
        assert!(s.extensions.confirm_close.is_some());
        assert!(s.file_question_key("enter", "enter"));
        assert!(s.extensions.tabs.is_empty());
        assert_eq!(s.ext_running(None), None);
        run(&mut s, "extension.replay", json!({ "pause_at": null }));
    }

    /// Settings › Flow says where the programs it drives
    /// are; each is passed in its environment when it starts, and a
    /// running Flow starts again for a new one, its tab opening again.
    #[test]
    fn settings_tell_an_extension_where_its_programs_are() {
        if !python() {
            return;
        }
        let mut s = with_cube();
        let (index, decl) = s
            .extensions
            .host
            .manifests()
            .enumerate()
            .find(|(_, m)| m.id == "flow")
            .map(|(i, m)| (i, m.settings[0].clone()))
            .expect("Flow's settings");
        assert!(
            s.settings_pages()
                .contains(&(crate::settings::Page::Extension(index), "Flow".to_owned())),
            "Settings › Flow"
        );
        run(&mut s, "settings.page", json!({ "page": "Flow" }));
        assert_eq!(
            s.settings_view.as_ref().unwrap().page,
            crate::settings::Page::Extension(index)
        );
        let key = format!("ext.flow.{}", decl.id);
        let set = |s: &mut AppState, value: &str| {
            let id = s.commands.get("settings.set").unwrap().id;
            s.execute_at(id, json!({ "key": key, "value": value }), Instant::now())
        };
        assert!(
            set(&mut s, "/surely/not/here").is_err(),
            "a place that is there"
        );
        open_flow(&mut s);
        let program = std::env::current_exe().unwrap();
        let program = program.to_string_lossy().into_owned();
        set(&mut s, &program).unwrap();
        assert_eq!(s.settings.extensions["flow"][&decl.id], program);
        assert_eq!(
            s.extensions.options("flow").env,
            [(decl.env.clone(), program.clone())]
        );
        // running, it starts again for it, its tab opening again
        assert!(s.extensions.restart_waits("flow"));
        until(&mut s, "Flow started again", |s| {
            !s.extensions.restart_waits("flow") && s.ext_tab().is_some_and(|t| t.opened)
        });
        // cleared: not passed, Flow looks where it usually is
        set(&mut s, "").unwrap();
        assert!(!s.settings.extensions.contains_key("flow"));
        assert!(s.extensions.options("flow").env.is_empty());
    }

    #[test]
    fn what_runs_in_words() {
        assert_eq!(runs_in_words(&[]), None);
        let tunnel = ("Wind Tunnel in Glide".to_owned(), true);
        let waits = ("Flight Analysis in Glide".to_owned(), false);
        assert_eq!(
            runs_in_words(std::slice::from_ref(&tunnel)),
            Some(Running::one("Wind Tunnel in Glide is running".into()))
        );
        assert_eq!(
            runs_in_words(std::slice::from_ref(&waits)),
            Some(Running::one(
                "Flight Analysis in Glide is waiting to run".into()
            ))
        );
        let both = runs_in_words(&[tunnel, waits]).unwrap();
        assert_eq!(both.said, "Wind Tunnel in Glide and 1 more are running");
        assert_eq!(both.choice(), "yes");
    }

    /// A body under the pointer lights whole and says what a click does;
    /// the click takes it out of the simulation, a ghost.
    #[test]
    fn a_click_on_a_body_leaves_it_out_a_ghost() {
        if !python() {
            return;
        }
        let mut s = with_cube();
        open_flow(&mut s);
        let theme = s.theme.clone();
        let t = s.ext_tab_mut().unwrap();
        fit_once(t);
        sync_scene(t, &theme);
        let pad = ObjectName::from("Part/Pad");
        assert_eq!(t.bodies.get(&pad).map(String::as_str), Some("Pad"));
        let slot = t.scene.slot_of(&pad).unwrap();
        // hovered: lit whole, the hint in the status bar
        assert_eq!(
            s.ext_body_at(400.0, 300.0, 800.0, 600.0).as_deref(),
            Some("Pad")
        );
        assert_eq!(s.ext_body_at(2.0, 2.0, 800.0, 600.0), None);
        assert!(s.ext_hover_at(400.0, 300.0, 800.0, 600.0));
        assert_eq!(s.hint(), "Leave Boss-Extrude1 out of the simulation");
        let t = s.ext_tab_mut().unwrap();
        sync_scene(t, &theme);
        assert_eq!(
            t.scene.preselected,
            Some(cad_render::pick::PickId::object(slot).encode())
        );
        // clicked: out of the simulation, a ghost
        run(&mut s, "extension.pick", json!({ "body": "Pad" }));
        until(&mut s, "the body left out", |s| {
            s.ext_tab()
                .is_some_and(|t| t.view.bodies.get("Pad") == Some(&PartLook::Ghost))
        });
        let t = s.ext_tab_mut().unwrap();
        sync_scene(t, &theme);
        let o = t.scene.objects.iter().find(|o| o.name == pad).unwrap();
        assert_eq!(o.highlight, Highlight::Ghost);
        assert!(o.visible);
        assert!(
            o.mesh
                .edges
                .colors
                .iter()
                .all(|c| *c == theme.cad.base_edge)
        );
        assert!(t.view.controls().any(|c| matches!(
            c, Control::Switch(w) if w.id == "body:Pad" && !w.value
        )));
        assert_eq!(s.hint(), "Put Boss-Extrude1 back in the simulation");
        // an analysis selected picks nothing: no light, no hint, refused
        select(&mut s, "Wind Tunnel");
        assert_eq!(s.ext_body_at(400.0, 300.0, 800.0, 600.0), None);
        let t = s.ext_tab_mut().unwrap();
        sync_scene(t, &theme);
        assert_eq!(t.scene.preselected, None);
        let pick = s.commands.get("extension.pick").unwrap().id;
        assert!(
            s.execute_at(pick, json!({ "body": "Pad" }), Instant::now())
                .is_err()
        );
        // the pointer leaves the view: nothing hovered
        assert!(s.clear_view_hover());
        assert!(s.ext_tab().unwrap().hover_body.is_none());
    }

    fn recording() -> bool {
        let ok = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../extensions/flow/recordings/cube-10mm")
            .is_dir();
        if !ok {
            eprintln!("skipped: the cube's recording is not there");
        }
        ok
    }

    /// Runs the Wind Tunnel to its report (replayed).
    fn run_tunnel(s: &mut AppState) {
        select(s, "Wind Tunnel");
        run(s, "flow.run", Value::Null);
        until(s, "the report", |s| {
            s.ext_tab()
                .is_some_and(|t| !t.view.busy && t.rows().iter().any(|r| r.node.kind == "report"))
        });
    }

    #[test]
    fn a_run_shows_its_progress_then_its_report() {
        if !python() || !recording() {
            return;
        }
        let mut s = with_cube();
        open_flow(&mut s);
        select(&mut s, "Wind Tunnel");
        run(&mut s, "extension.replay", json!({ "pause_at": 0.5 }));
        run(&mut s, "extension.run", Value::Null);
        until(&mut s, "running half way", |s| {
            s.ext_tab().is_some_and(|t| {
                t.view
                    .progress
                    .as_ref()
                    .is_some_and(|p| p.fraction.unwrap_or(0.0) >= 0.45)
            })
        });
        let t = s.ext_tab().unwrap();
        // its row, the pill and the right pane say so
        let tunnel = t.view.node(&row(&s, "Wind Tunnel")).unwrap();
        assert_eq!(tunnel.run.as_ref().unwrap().state, protocol::Phase::Running);
        assert_eq!(t.view.progress.as_ref().unwrap().label, "Wind Tunnel");
        assert_eq!(t.view.pane.as_ref().unwrap().title, "Wind Tunnel · running");
        assert!(t.view.busy);
        run(&mut s, "extension.replay", json!({ "pause_at": null }));
        until(&mut s, "the report", |s| {
            s.ext_tab()
                .is_some_and(|t| !t.view.busy && t.rows().iter().any(|r| r.node.kind == "report"))
        });
        until(&mut s, "the pressure", |s| {
            s.ext_tab()
                .is_some_and(|t| t.layers.contains_key("pressure"))
        });
        let theme = s.theme.clone();
        let t = s.ext_tab_mut().unwrap();
        // the report selected: its pane and its data in the view
        let report = t
            .rows()
            .iter()
            .find(|r| r.node.kind == "report")
            .unwrap()
            .node
            .id
            .clone();
        assert_eq!(t.selected(), Some(report.as_str()));
        // its plots under it; its row shows its first, Flow, whose tool
        // pane floats in the view
        let plots: Vec<&str> = t
            .view
            .node(&report)
            .unwrap()
            .children
            .iter()
            .filter(|n| n.is_plot())
            .map(|n| n.label.as_str())
            .collect();
        assert_eq!(plots, ["Flow", "Forces"], "one body: no Drag by Body");
        let shows = t.view.showing_plot(t.selected()).unwrap().id.clone();
        assert_eq!(shows, format!("{report}/flow"));
        assert_eq!(t.view.settings.as_ref().unwrap().node, shows);
        assert!(t.view.pane.as_ref().unwrap().title.starts_with("Report · "));
        let Some(LayerGeometry::Surface {
            positions, values, ..
        }) = t.layers.get("pressure")
        else {
            panic!("a surface")
        };
        assert_eq!(values.as_ref().unwrap().len(), positions.len());
        sync_scene(t, &theme);
        assert!(t.scene.data.iter().any(|d| d.key == "pressure"));
        // the pressure covers the part, which hides under it
        assert!(t.scene.objects.iter().all(|o| !o.visible));
        let cd = t.state["simulations"][0]["analyses"][0]["reports"][0]["summary"]["coefficients"]
            ["Cd"]
            .as_f64()
            .unwrap();
        assert!(cd > 0.5 && cd < 2.0, "{cd}");
    }

    /// A layer's handle dragged in the view: the seed
    /// box's top, pulled down over the cube; each move is an input of the
    /// selected report, the handle shows where the pointer is, and the
    /// streamlines follow. The handles come with the streamlines in the
    /// report's Flow plot, its tool pane the `settings`.
    #[test]
    fn a_seed_handle_drags_and_the_streamlines_follow() {
        if !python() || !recording() {
            return;
        }
        let mut s = with_cube();
        open_flow(&mut s);
        run_tunnel(&mut s);
        let report = s
            .ext_tab()
            .unwrap()
            .rows()
            .iter()
            .find(|r| r.node.kind == "report")
            .unwrap()
            .node
            .id
            .clone();
        assert_eq!(s.ext_tab().unwrap().selected(), Some(report.as_str()));
        assert!(
            s.ext_tab().unwrap().handles().is_empty(),
            "no streamlines yet"
        );
        // the palette's Show Streamlines: the report's Flow plot selected,
        // its Streamlines switched on
        run(&mut s, "flow.show_streamlines", Value::Null);
        let flow = format!("{report}/flow");
        until(&mut s, "the streamlines, their seeds and their pane", |s| {
            s.ext_tab().is_some_and(|t| {
                t.layers.contains_key("streamlines")
                    && t.layers.contains_key("seeds")
                    && t.handles().len() == 6
                    && t.view.settings.as_ref().is_some_and(|p| {
                        p.title == "Flow"
                            && p.sections.iter().any(|sec| {
                                sec.switch
                                    .as_ref()
                                    .is_some_and(|sw| sw.id == "streamlines" && sw.value)
                            })
                    })
            })
        });
        let t = s.ext_tab().unwrap();
        assert_eq!(t.selected(), Some(flow.as_str()));
        let pane = t.view.settings.as_ref().unwrap();
        assert_eq!(pane.node, flow);
        assert!(t.view.pane.is_some(), "the report stays in the right pane");
        let ids: Vec<String> = pane
            .controls()
            .filter_map(|c| serde_json::to_value(c).ok())
            .filter_map(|v| v["id"].as_str().or(v["action"].as_str()).map(str::to_owned))
            .collect();
        assert_eq!(ids, ["seeding", "count", "colour", "reset_seeds"]);
        let top = |s: &AppState| {
            s.ext_tab()
                .unwrap()
                .handles()
                .into_iter()
                .find(|(_, h, _)| h.id == "z+")
                .map(|(_, _, at)| at)
                .unwrap()
        };
        let before = s.ext_tab().unwrap().layers["streamlines"].clone();
        let start = top(&s);
        // the view from the front, the cube filling it
        let (w, h) = (1000.0, 800.0);
        let t = s.ext_tab_mut().unwrap();
        t.camera.set_view(StandardView::Front);
        t.camera.fit(DVec3::splat(-8.0), DVec3::splat(8.0));
        let (x, y) = t.camera.project(start, w, h).unwrap();
        // hovered: it says what dragging it does
        assert!(s.ext_hover_at(x, y, w, h));
        let t = s.ext_tab().unwrap();
        assert_eq!(t.hover_handle, Some(("seeds".to_owned(), "z+".to_owned())));
        assert!(t.handle_hint().unwrap().contains("top"));
        // an arrow along its axis, each way, over the layers' lines
        let theme = s.theme.clone();
        let t = s.ext_tab_mut().unwrap();
        sync_scene(t, &theme);
        sync_handles(t, &theme, h);
        assert_eq!(t.scene.overlays.len() - t.layer_overlays, 2 * 6);
        // pressed and pulled down a quarter of the view: the handle is there at once
        assert!(s.ext_handle_drag_begin(x, y, w, h));
        s.ext_handle_drag_to(x, y + 200.0, w, h);
        let moved = s.ext_tab().unwrap().handle_at.as_ref().unwrap().2;
        assert!((moved.x - start.x).abs() < 1e-6 && (moved.y - start.y).abs() < 1e-6);
        assert!(moved.z < start.z - 1.0, "{moved} {start}");
        assert!(s.ext_handle_dragging());
        s.ext_handle_drag_end();
        assert!(!s.ext_handle_dragging());
        // the extension moves the box and traces from it
        until(&mut s, "the box moved", |s| {
            (top(s).z - moved.z).abs() < 1e-3
        });
        until(&mut s, "the lines followed", |s| {
            s.ext_tab().unwrap().layers["streamlines"] != before
        });
        until(&mut s, "the handle let go", |s| {
            s.ext_tab().unwrap().handle_at.is_none()
        });
        // kept with the report's plot, and as the analysis's for its next
        let state = &s.ext_tab().unwrap().state["simulations"][0]["analyses"][0];
        assert_eq!(
            state["reports"][0]["plots"]["flow"]["box"][1][2].as_f64(),
            Some(moved.z)
        );
        assert_eq!(state["streamlines"]["box"][1][2].as_f64(), Some(moved.z));
        // Streamlines off: the handles go, the plot's pane stays
        run(&mut s, "flow.show_streamlines", Value::Null);
        until(&mut s, "the handles gone", |s| {
            s.ext_tab().is_some_and(|t| {
                t.handles().is_empty()
                    && t.view.settings.as_ref().is_some_and(|p| p.title == "Flow")
            })
        });
    }

    fn echoed_mass(s: &AppState) -> Option<Value> {
        let t = s.ext_tab()?;
        let controls =
            serde_json::to_value(&t.view.pane.as_ref()?.sections.first()?.controls).ok()?;
        let row = controls[0]["rows"]
            .as_array()?
            .iter()
            .find(|r| r["label"] == "Mass")?
            .clone();
        serde_json::from_str(row["value"].as_str()?).ok()
    }

    /// An extension asks for the part's mass (`part.mass`): the host has the engine measure the part, the
    /// app going on meanwhile, and weighs it by the bodies' materials as
    /// Mass Properties does, in kg and kg·m²; a body without a material
    /// says so. cad-extension's echo fixture asks and shows the
    /// answer; the mock's part is one 10 mm cube, Pad.
    #[test]
    fn an_extension_asks_for_the_parts_mass() {
        if !python() {
            return;
        }
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/bracket.vola"))).unwrap();
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        s.settle();
        s.run(
            "look.apply",
            json!({ "kind": "material", "name": "Steel", "bodies": ["Pad"] }),
        );
        s.settle();
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../cad-extension/tests/fixtures");
        let data = std::env::temp_dir().join(format!("cad-ext-mass-{}", std::process::id()));
        s.extensions =
            Extensions::with_host(cad_extension::Host::discover(&[fixtures]), true, data);
        s.open_ext_tab("echo", "look", None, Value::Null, true)
            .unwrap();
        until(&mut s, "the look open", |s| {
            s.ext_tab().is_some_and(|t| t.opened)
        });
        run(&mut s, "extension.action", json!({ "action": "mass" }));
        until(&mut s, "the mass", |s| echoed_mass(s).is_some());
        let r: protocol::MassResult = serde_json::from_value(echoed_mass(&s).unwrap()).unwrap();
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-9 * b.abs();
        assert_eq!(r.bodies.len(), 1);
        let pad = &r.bodies[0];
        assert_eq!(
            (pad.id.as_str(), pad.name.as_str()),
            ("Pad", "Boss-Extrude1")
        );
        assert_eq!(pad.material.as_deref(), Some("Steel"));
        assert_eq!(
            (pad.density, pad.volume, pad.note.as_deref()),
            (Some(7850.0), Some(1000.0), None)
        );
        assert!(close(pad.mass.unwrap(), 0.00785));
        // m·a²/6 about its centre, a = 0.01 m
        let want = 0.00785 * 1e-4 / 6.0;
        let i = pad.inertia.unwrap();
        assert!(
            close(i[0][0], want) && close(i[2][2], want) && i[0][1] == 0.0,
            "{i:?}"
        );
        assert!(close(r.mass, 0.00785));
        assert_eq!(r.centre, Some([0.0; 3]));
        assert!(
            close(r.inertia.unwrap()[1][1], want),
            "one body: the part's is its own"
        );
        assert!(r.unweighed.is_empty());
        // no material: no mass, and it says so
        let part = s.ext_tab().unwrap().part;
        let index = s.documents.iter().position(|d| d.id == part).unwrap();
        run(&mut s, "window.show_tab", json!({ "part": index }));
        s.run(
            "look.apply",
            json!({ "kind": "material", "name": null, "bodies": ["Pad"] }),
        );
        s.settle();
        run(&mut s, "window.show_tab", json!({ "ext": 0 }));
        run(&mut s, "extension.action", json!({ "action": "mass" }));
        until(&mut s, "the mass again", |s| {
            echoed_mass(s).is_some_and(|m| m["mass"] == 0.0)
        });
        let r: protocol::MassResult = serde_json::from_value(echoed_mass(&s).unwrap()).unwrap();
        let pad = &r.bodies[0];
        assert_eq!(
            (pad.material.as_deref(), pad.mass, pad.inertia),
            (None, None, None)
        );
        assert_eq!(
            pad.note.as_deref(),
            Some("Boss-Extrude1 does not have a material")
        );
        assert!(!pad.overridden);
        assert_eq!((r.centre, r.inertia), (None, None));
        assert_eq!(r.unweighed, ["Pad"]);
        // a mass and centre typed over the material's: the
        // typed ones, said so, with no change to the extension
        run(&mut s, "window.show_tab", json!({ "part": index }));
        s.run(
            "look.apply",
            json!({ "kind": "material", "name": "Steel", "bodies": ["Pad"] }),
        );
        s.settle();
        s.run("evaluate.body_mass", json!({ "body": "Pad" }));
        for (key, ch) in [("1", '1'), ("8", '8'), ("0", '0')] {
            assert!(s.text_input_chord(key, Some(ch), key));
        }
        s.commit_typing();
        s.settle();
        s.run("evaluate.body_centre", json!({ "body": "Pad", "axis": 1 }));
        for (key, ch) in [("minus", '-'), ("1", '1'), ("3", '3')] {
            assert!(s.text_input_chord(key, Some(ch), key));
        }
        s.commit_typing();
        s.settle();
        run(&mut s, "window.show_tab", json!({ "ext": 0 }));
        run(&mut s, "extension.action", json!({ "action": "mass" }));
        until(&mut s, "the typed mass", |s| {
            echoed_mass(s).is_some_and(|m| m["mass"] == 0.18)
        });
        let r: protocol::MassResult = serde_json::from_value(echoed_mass(&s).unwrap()).unwrap();
        let pad = &r.bodies[0];
        assert!(pad.overridden);
        assert_eq!((pad.mass, pad.centre), (Some(0.18), [0.0, -13.0, 0.0]));
        assert_eq!(pad.density, Some(7850.0), "its material's all the same");
        let i = pad.inertia.unwrap();
        assert!(close(i[0][0], 0.18 * 1e-4 / 6.0), "{i:?}");
        assert_eq!(r.centre, Some([0.0, -13.0, 0.0]));
        // bodies it does not have: nothing
        run(
            &mut s,
            "extension.action",
            json!({ "action": "mass", "args": { "bodies": ["Nope"] } }),
        );
        until(&mut s, "nothing asked about", |s| {
            echoed_mass(s).is_some_and(|m| m["bodies"] == json!([]))
        });
    }

    fn echoed_sections(s: &AppState) -> Option<Value> {
        let t = s.ext_tab()?;
        let controls =
            serde_json::to_value(&t.view.pane.as_ref()?.sections.first()?.controls).ok()?;
        let row = controls[0]["rows"]
            .as_array()?
            .iter()
            .find(|r| r["label"] == "Sections")?
            .clone();
        serde_json::from_str(row["value"].as_str()?).ok()
    }

    /// An extension asks for the part cut across a span (`part.sections`): the host has the engine cut it in the
    /// kernel's queue and answers with the shape's revision. The mock
    /// cuts the surface showcase's wing as the first body asked; a body
    /// the part does not have is refused in words.
    #[test]
    fn an_extension_asks_for_the_parts_sections() {
        if !python() {
            return;
        }
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/bracket.vola"))).unwrap();
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        s.settle();
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../cad-extension/tests/fixtures");
        let data = std::env::temp_dir().join(format!("cad-ext-sections-{}", std::process::id()));
        s.extensions =
            Extensions::with_host(cad_extension::Host::discover(&[fixtures]), true, data);
        s.open_ext_tab("echo", "look", None, Value::Null, true)
            .unwrap();
        until(&mut s, "the look open", |s| {
            s.ext_tab().is_some_and(|t| t.opened)
        });
        run(
            &mut s,
            "extension.action",
            json!({ "action": "sections", "args": { "bodies": ["Pad"], "span": [-1, 0, 0], "stations": [0.0, -200.0, 600.0] } }),
        );
        until(&mut s, "the sections", |s| echoed_sections(s).is_some());
        let r: protocol::SectionsResult =
            serde_json::from_value(echoed_sections(&s).unwrap()).unwrap();
        assert_eq!(r.revision, s.ext_tab().unwrap().revision);
        assert_eq!(r.cut.span, [-1.0, 0.0, 0.0]);
        let at: Vec<f64> = r.cut.stations.iter().map(|x| x.at).collect();
        assert_eq!(at, [-200.0, 0.0, 600.0]);
        let o = &r.cut.stations[1].outlines[0];
        assert_eq!((o.body.as_str(), o.closed), ("Pad", true));
        assert!(r.cut.stations[2].outlines.is_empty(), "past the tip");
        // at -200 along -X: the part's x = 200
        assert!(
            r.cut.stations[0].outlines[0]
                .points
                .iter()
                .all(|p| p[0] == 200.0)
        );
        run(
            &mut s,
            "extension.action",
            json!({ "action": "sections", "args": { "bodies": ["Nope"] } }),
        );
        until(&mut s, "refused", |s| {
            echoed_sections(s).is_some_and(|v| v.get("message").is_some())
        });
        let e = echoed_sections(&s).unwrap();
        assert!(
            e["message"]
                .as_str()
                .unwrap()
                .contains("none of those bodies"),
            "{e}"
        );
    }

    /// The part as the echo extension last heard of it (`mode.open`, then
    /// each `mode.part`), and how many `mode.part` came.
    fn echoed_part(s: &AppState) -> Option<(PartInfo, u64)> {
        echoed_part_of(s.ext_tab()?)
    }

    /// [`echoed_part`] of a tab, showing or not.
    fn echoed_part_of(t: &ExtTab) -> Option<(PartInfo, u64)> {
        let controls =
            serde_json::to_value(&t.view.pane.as_ref()?.sections.first()?.controls).ok()?;
        let rows = controls[0]["rows"].as_array()?;
        let value = |label: &str| {
            rows.iter()
                .find(|r| r["label"] == label)
                .and_then(|r| r["value"].as_str().map(str::to_owned))
        };
        let part = serde_json::from_str(&value("Part")?).ok()?;
        Some((part, value("Part changes")?.parse().ok()?))
    }

    /// The cube with the echo extension (`cad-extension`'s fixture)
    /// in place of Flow.
    fn echo_on_cube(test: &str) -> AppState {
        let mut s = with_cube();
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../cad-extension/tests/fixtures");
        let data = std::env::temp_dir().join(format!("cad-ext-{test}-{}", std::process::id()));
        s.extensions =
            Extensions::with_host(cad_extension::Host::discover(&[fixtures]), true, data);
        s
    }

    /// ⌘S on an extension's tab saves its part, the tab
    /// with it (it said "Open a part or a drawing to save it").
    #[test]
    fn save_on_an_extension_tab_saves_its_part() {
        if !python() {
            return;
        }
        let mut s = echo_on_cube("save");
        s.open_ext_tab("echo", "look", None, Value::Null, true)
            .unwrap();
        let part = s.ext_tab().unwrap().part;
        assert_eq!(s.key_command("cmd-s").as_deref(), Some("file.save"));
        let dir = std::env::temp_dir().join(format!("cad-ext-save-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Cube.vola");
        run(&mut s, "file.save", json!({ "path": path }));
        until(&mut s, "the part saved", |s| {
            s.doc(part)
                .is_some_and(|d| d.state.path.as_deref() == Some(path.as_path()))
        });
        assert!(path.is_file());
        assert!(s.ext_tab().is_some(), "the tab still shows");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A report's plots: a
    /// row that starts folded folds the first time only; a report's row
    /// shows its first plot; a plot the extension selects shows, its rows
    /// unfolding, and the right pane goes to its section.
    #[test]
    fn plots_fold_once_show_and_take_the_pane_to_their_section() {
        if !python() {
            return;
        }
        let mut s = echo_on_cube("plots");
        s.open_ext_tab("echo", "look", None, Value::Null, true)
            .unwrap();
        until(&mut s, "the look open", |s| {
            s.ext_tab().is_some_and(|t| t.view.node("old").is_some())
        });
        let t = s.ext_tab().unwrap();
        assert!(t.collapsed.contains("old") && !t.collapsed.contains("looks"));
        let shown: Vec<&str> = t.rows().iter().map(|r| r.node.id.as_str()).collect();
        assert_eq!(shown, ["main", "looks", "looks/front", "looks/side", "old"]);
        assert!(
            t.view.showing_plot(t.selected()).is_none(),
            "Main is no report"
        );
        // the report's row: its first plot shows, the pane at its top
        run(&mut s, "extension.select", json!({ "node": "looks" }));
        until(&mut s, "the report", |s| {
            s.ext_tab()
                .is_some_and(|t| t.view.selected.as_deref() == Some("looks"))
        });
        let t = s.ext_tab().unwrap();
        assert_eq!(t.view.showing_plot(t.selected()).unwrap().id, "looks/front");
        assert_eq!(t.pane_scroll.borrow_mut().take().as_deref(), Some("looks"));
        assert_eq!(t.view.settings.as_ref().unwrap().node, "looks/front");
        // the older report's plot: its rows unfold, the pane goes to it
        run(&mut s, "extension.select", json!({ "node": "old/side" }));
        until(&mut s, "the plot", |s| {
            s.ext_tab()
                .is_some_and(|t| t.view.selected.as_deref() == Some("old/side"))
        });
        let t = s.ext_tab().unwrap();
        assert!(!t.collapsed.contains("old"), "the selection shows");
        assert_eq!(
            t.pane_scroll.borrow_mut().take().as_deref(),
            Some("old/side")
        );
        let pane = t.view.pane.as_ref().unwrap();
        assert!(pane.sections[1].shown && !pane.sections[0].shown);
        // folded by hand, it stays folded: only its first sight folds it
        run(&mut s, "extension.collapse", json!({ "node": "looks" }));
        run(&mut s, "extension.select", json!({ "node": "main" }));
        until(&mut s, "main", |s| {
            s.ext_tab()
                .is_some_and(|t| t.view.selected.as_deref() == Some("main"))
        });
        let t = s.ext_tab().unwrap();
        assert!(t.collapsed.contains("looks") && !t.collapsed.contains("old"));
        // a range's fields are numbers to type, each by its id
        run(&mut s, "extension.select", json!({ "node": "old/front" }));
        until(&mut s, "the plot", |s| {
            s.ext_tab()
                .is_some_and(|t| t.view.selected.as_deref() == Some("old/front"))
        });
        run(&mut s, "extension.edit", json!({ "id": "hi" }));
        let t = s.ext_tab().unwrap();
        assert!(t.typing.as_ref().unwrap().is_field("old/front", "hi"));
    }

    /// A refusal: shown
    /// by the control pressed, not in the status bar; beside the settings
    /// when nothing was pressed (the palette, a key); by another control
    /// when it names one; closed by a click anywhere, Esc or its ×; gone
    /// with what it stands by. The settings keep their warning row.
    #[test]
    fn a_refusal_shows_by_the_control_that_asked() {
        use crate::extension_refusal::{Place, Press};
        use cad_extension::protocol::Asked;
        if !python() {
            return;
        }
        let mut s = echo_on_cube("refusal");
        s.open_ext_tab("echo", "look", None, Value::Null, true)
            .unwrap();
        until(&mut s, "the look open", |s| {
            s.ext_tab().is_some_and(|t| t.opened)
        });
        run(&mut s, "extension.select", json!({ "node": "looks/front" }));
        until(&mut s, "the plot", |s| {
            s.ext_tab().is_some_and(|t| {
                t.view
                    .settings
                    .as_ref()
                    .is_some_and(|p| p.node == "looks/front")
            })
        });
        let refused = |s: &AppState| s.ext_tab().and_then(|t| t.refused.clone());
        // the settings' Refuse pressed: by it
        let button = Press::new(
            Place::Settings,
            Asked::action(Some("looks/front"), "refuse", &Value::Null),
        );
        s.status = None;
        s.ext_press(button.clone());
        run(
            &mut s,
            "extension.action",
            json!({ "action": "refuse", "node": "looks/front" }),
        );
        s.ext_press_done();
        until(&mut s, "the refusal", |s| refused(s).is_some());
        let r = refused(&s).unwrap();
        assert_eq!(r.refusal.title, "Can't refuse less");
        assert_eq!(r.refusal.todo.as_deref(), Some("Ask something else."));
        assert_eq!(r.at.as_ref(), Some(&button));
        let t = s.ext_tab().unwrap();
        assert!(t.refused_at(&button).is_some() && t.refused_beside_settings().is_none());
        assert!(s.status.is_none(), "not in the status bar: {:?}", s.status);
        // the warning row stays in the settings
        let warned =
            |s: &AppState| {
                s.ext_tab().unwrap().view.controls().any(
                    |c| matches!(c, Control::Note(n) if n.title.as_deref() == Some("It can't")),
                )
            };
        assert!(warned(&s));
        // a click anywhere closes it
        assert!(s.commit_typing_at(5.0, 5.0));
        assert!(refused(&s).is_none());
        // from the palette (nothing pressed): beside the settings; Esc
        run(
            &mut s,
            "extension.action",
            json!({ "action": "refuse", "node": "looks/front" }),
        );
        until(&mut s, "the refusal again", |s| refused(s).is_some());
        let t = s.ext_tab().unwrap();
        assert!(t.refused.as_ref().unwrap().at.is_none());
        assert!(t.refused_beside_settings().is_some() && t.refused_in_view().is_none());
        assert_eq!(
            s.keymap.resolve("escape", Some("extension")),
            Some("extension.cancel_pick")
        );
        run(&mut s, "extension.cancel_pick", Value::Null);
        assert!(refused(&s).is_none(), "Esc closes it");
        // naming another control that shows (the field to fill): by it
        s.ext_press(button.clone());
        run(
            &mut s,
            "extension.action",
            json!({ "action": "refuse", "node": "looks/front",
                    "args": {"on": {"node": "looks/front", "input": "hi"}} }),
        );
        s.ext_press_done();
        until(&mut s, "the refusal by the field", |s| refused(s).is_some());
        assert_eq!(
            refused(&s).unwrap().at,
            Some(Press::new(
                Place::Settings,
                Asked::input(Some("looks/front"), "hi")
            ))
        );
        // its ×
        run(&mut s, "extension.dismiss", Value::Null);
        assert!(refused(&s).is_none());
        // gone with what it stands by: another plot's settings
        s.ext_press(button.clone());
        run(
            &mut s,
            "extension.action",
            json!({ "action": "refuse", "node": "looks/front" }),
        );
        s.ext_press_done();
        until(&mut s, "the refusal", |s| refused(s).is_some());
        run(&mut s, "extension.select", json!({ "node": "looks/side" }));
        until(&mut s, "the other plot", |s| {
            s.ext_tab().is_some_and(|t| {
                t.view
                    .settings
                    .as_ref()
                    .is_some_and(|p| p.node == "looks/side")
            })
        });
        assert!(refused(&s).is_none(), "its button went with its plot");
        // a press that sent nothing does not stay for the next command
        s.ext_press(button);
        s.ext_press_done();
        assert!(s.ext_tab().unwrap().press.is_none());
    }

    /// The cube twice the size: another shape of the same body.
    fn big_cube() -> TessellatedShape {
        let mut c = cube();
        for p in &mut c.positions {
            for v in p.iter_mut() {
                *v *= 2.0;
            }
        }
        c.result.bbox = [[-10.0; 3], [10.0; 3]];
        c
    }

    fn the_body(s: &mut AppState) -> &mut Body {
        &mut s.documents[0].state.part.as_mut().unwrap().bodies[0]
    }

    /// Everything an extension reads of the part reaches it at once, each
    /// change once: a body renamed in the Outliner,
    /// hidden, given a material or a typed mass (the shape is the same:
    /// its revision stays), then a new shape (it rises). Only the shape
    /// was followed before: renames never reached Flow, and a material
    /// only when Flow next asked.
    #[test]
    fn every_change_of_the_part_reaches_its_extension() {
        if !python() {
            return;
        }
        let mut s = echo_on_cube("changes");
        s.open_ext_tab("echo", "look", None, Value::Null, true)
            .unwrap();
        until(&mut s, "the look open", |s| echoed_part(s).is_some());
        let (first, n) = echoed_part(&s).unwrap();
        assert_eq!((first.bodies[0].name.as_str(), n), ("Boss-Extrude1", 0));
        let revision = first.revision;
        let told = |n: u64| move |s: &AppState| echoed_part(s).is_some_and(|(_, m)| m == n);

        the_body(&mut s).label = "Wing".into();
        until(&mut s, "the new name", told(1));
        let (p, _) = echoed_part(&s).unwrap();
        assert_eq!(p.bodies[0].name, "Wing");
        assert_eq!(p.revision, revision, "the same shape");

        the_body(&mut s).visible = false;
        until(&mut s, "hidden", told(2));
        assert!(!echoed_part(&s).unwrap().0.bodies[0].visible);

        // what part.mass weighs by, which PartInfo does not carry
        the_body(&mut s).material = Some("Steel".into());
        until(&mut s, "the material", told(3));
        the_body(&mut s).mass = Some(cad_core::mass::MassOverride {
            mass: Some(0.2),
            centre: [None; 3],
            ..Default::default()
        });
        until(&mut s, "the typed mass", told(4));
        assert_eq!(echoed_part(&s).unwrap().0.revision, revision);

        // nothing changed: nothing more is said
        until(&mut s, "quiet", |s| !s.extensions.busy());
        for _ in 0..5 {
            s.tick(Instant::now());
        }
        assert_eq!(echoed_part(&s).unwrap().1, 4);

        s.documents[0].scene.upsert(&"Part".into(), &big_cube());
        until(&mut s, "the new shape", told(5));
        let (p, _) = echoed_part(&s).unwrap();
        assert_eq!(p.revision, revision + 1);
        assert_eq!(p.bbox, Some([[-10.0; 3], [10.0; 3]]));
        assert_eq!(p.bodies[0].name, "Wing");
    }

    /// A change while the tab opens (`mode.open` sent, its answer not in)
    /// reaches the extension once the tab is open: it
    /// was taken as told before, and lost.
    #[test]
    fn a_change_while_the_tab_opens_follows_the_opening() {
        if !python() {
            return;
        }
        let mut s = echo_on_cube("opening");
        let options = s.extensions.options("echo");
        s.extensions.host.ensure("echo", &options, false);
        until(&mut s, "echo running", |s| {
            s.extensions.host.running("echo")
        });
        s.open_ext_tab("echo", "look", None, Value::Null, true)
            .unwrap();
        let t = s.ext_tab().unwrap();
        assert!(t.opening && !t.opened, "mode.open sent, not answered");
        let revision = t.revision;
        the_body(&mut s).label = "Wing".into();
        s.documents[0].scene.upsert(&"Part".into(), &big_cube());
        assert!(s.sync_ext_part(0));
        until(&mut s, "the change told", |s| {
            echoed_part(s).is_some_and(|(p, _)| p.revision == revision + 1)
        });
        let (p, n) = echoed_part(&s).unwrap();
        assert_eq!((p.bodies[0].name.as_str(), n), ("Wing", 1), "once");
    }

    /// A tab in the background: one a part's file brings
    /// back opens when it first shows, and one open hears nothing of the
    /// part while another tab shows, then what changed meanwhile as one
    /// `mode.part` when it shows again. Told of every change, Flow cut a
    /// real aircraft's wing in the engine's queue after each pick of a
    /// Delete Face in the part's tab.
    #[test]
    fn a_tab_in_the_background_hears_of_the_part_when_it_shows() {
        if !python() {
            return;
        }
        let mut s = echo_on_cube("background");
        let i = s
            .open_ext_tab("echo", "look", None, Value::Null, false)
            .unwrap();
        until(&mut s, "echo running", |s| {
            s.extensions.host.running("echo")
        });
        for _ in 0..5 {
            s.tick(Instant::now());
        }
        let t = &s.extensions.tabs[i];
        assert!(!t.opening && !t.opened, "not opened in the background");
        s.show_ext(i);
        until(&mut s, "the look open", |s| echoed_part(s).is_some());
        assert_eq!(echoed_part(&s).unwrap().1, 0);

        // the part's own tab shows: its changes wait
        s.active_ext = None;
        the_body(&mut s).label = "Wing".into();
        for _ in 0..5 {
            s.tick(Instant::now());
        }
        let (revision, cut) = (
            s.extensions.tabs[i].revision,
            s.extensions.tabs[i].scene.objects[0].mesh_version,
        );
        s.documents[0].scene.upsert(&"Part".into(), &big_cube());
        until(&mut s, "quiet", |s| !s.extensions.busy());
        for _ in 0..5 {
            s.tick(Instant::now());
        }
        let (p, n) = echoed_part_of(&s.extensions.tabs[i]).unwrap();
        assert_eq!((p.bodies[0].name.as_str(), n), ("Boss-Extrude1", 0));
        // a new shape is a new revision, cut into the tab's view only when
        // it shows
        let t = &s.extensions.tabs[i];
        assert_eq!(t.revision, revision + 1);
        assert!(t.cut_pending);
        assert_eq!(t.scene.objects[0].mesh_version, cut, "not cut behind");
        // the same shape tessellated again (a material, a name) is none;
        // one reshaped with the same counts is
        s.documents[0].scene.upsert(&"Part".into(), &big_cube());
        s.tick(Instant::now());
        assert_eq!(
            s.extensions.tabs[i].revision,
            revision + 1,
            "the same shape"
        );
        let mut moved = big_cube();
        moved.positions[0][0] += 0.5;
        s.documents[0].scene.upsert(&"Part".into(), &moved);
        s.tick(Instant::now());
        assert_eq!(s.extensions.tabs[i].revision, revision + 2, "reshaped");
        s.documents[0].scene.upsert(&"Part".into(), &big_cube());
        s.tick(Instant::now());
        assert_eq!(s.extensions.tabs[i].revision, revision + 3);

        // shown again: cut at once, and what changed meanwhile told once
        s.show_ext(i);
        let t = &s.extensions.tabs[i];
        assert!(!t.cut_pending && t.scene.objects[0].mesh_version > cut);
        until(&mut s, "the changes told", |s| {
            echoed_part(s).is_some_and(|(_, n)| n == 1)
        });
        let (p, _) = echoed_part(&s).unwrap();
        assert_eq!(p.bodies[0].name, "Wing");
        assert_eq!(p.bbox, Some([[-10.0; 3], [10.0; 3]]));
        for _ in 0..5 {
            s.tick(Instant::now());
        }
        assert_eq!(echoed_part(&s).unwrap().1, 1, "once");
    }

    /// The settings' scale (the static margin on its band), when shown.
    fn margin(s: &AppState) -> Option<String> {
        let t = s.ext_tab()?;
        t.view.settings.as_ref()?.sections.iter().find_map(|sec| {
            sec.controls.iter().find_map(|c| match c {
                protocol::Control::Scale(sc) => Some(sc.label.clone()),
                _ => None,
            })
        })
    }

    /// The mock's wing as the mesh of the body "Pad", the part's shape in
    /// the view: its sections (`part.sections`, the mock's answer for any
    /// part, as FreeCAD cuts the surface showcase's wing) joined station
    /// to station and closed at both ends. Flow cuts the part's mesh for
    /// a balance, and the mock meshes every body as a
    /// cube.
    fn mock_wing_as_mesh(s: &mut AppState) {
        use cad_protocol::evaluate::SectionsParams;
        let doc = s.active().unwrap().id;
        let (tx, rx) = std::sync::mpsc::channel();
        s.worker.submit(move |k| {
            let _ = tx.send(block(k.part_sections(SectionsParams {
                doc,
                bodies: Some(vec!["Pad".into()]),
                span: Some([1.0, 0.0, 0.0]),
                stations: None,
            })));
            KernelReply::Closed
        });
        s.settle();
        let cut = rx.recv().unwrap().expect("the mock's wing");
        let rings: Vec<Vec<[f32; 3]>> = cut
            .stations
            .iter()
            .filter_map(|st| st.outlines.first())
            .map(|o| o.points.iter().map(|p| p.map(|c| c as f32)).collect())
            .collect();
        let n = rings[0].len() as u32;
        assert!(rings.len() > 2 && rings.iter().all(|r| r.len() as u32 == n));
        let mut shape = TessellatedShape::default();
        for r in &rings {
            shape.positions.extend_from_slice(r);
        }
        shape.normals = vec![[0.0, 0.0, 1.0]; shape.positions.len()].into();
        for i in 0..rings.len() as u32 - 1 {
            let (a, b) = (i * n, (i + 1) * n);
            for j in 0..n {
                let k = (j + 1) % n;
                shape
                    .indices
                    .extend_from_slice(&[a + j, a + k, b + k, a + j, b + k, b + j]);
            }
        }
        let last = (rings.len() as u32 - 1) * n;
        for j in 1..n - 1 {
            shape.indices.extend_from_slice(&[0, j + 1, j]);
            shape
                .indices
                .extend_from_slice(&[last, last + j, last + j + 1]);
        }
        shape.result.faces.push(FaceRange {
            element: ElementName::new(ElementKind::Face, 1),
            start: 0,
            count: shape.indices.len() as u32,
            made_by: None,
            opens: None,
            body: Some("Pad".into()),
            kind: None,
        });
        shape.result.bodies = vec![BodyElements {
            body: Some("Pad".into()),
            faces: 1,
            edges: 0,
            vertices: 0,
        }];
        let d = s.active_mut().unwrap();
        let part = d.state.part.as_ref().unwrap().name.clone();
        d.scene.upsert(&part, &shape);
    }

    /// A Flight simulation's balance through the app:
    /// Flow cuts the wing (the mock's showcase wing, the mesh of the body
    /// given the Wing role: `mock_wing_as_mesh`) and weighs the part (the
    /// mock's steel cube at the origin: 170 mm behind the root's leading
    /// edge), and shows the static margin; the view draws the CG and the
    /// neutral point as marks, the CG's mark the look of its handle; the
    /// handle dragged along the root moves the margin.
    #[test]
    fn a_flight_simulations_cg_drags_along_the_root() {
        if !python() {
            return;
        }
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.worker.submit(|k| {
            let info = block(k.doc_open(std::path::Path::new("/tmp/bracket.vola"))).unwrap();
            KernelReply::ShowcaseBuilt {
                tree: block(k.doc_tree(info.id)).unwrap(),
                problem: None,
            }
        });
        s.settle();
        s.run(
            "look.apply",
            json!({ "kind": "material", "name": "Steel", "bodies": ["Pad"] }),
        );
        s.settle();
        mock_wing_as_mesh(&mut s);
        open_flow(&mut s);
        run(&mut s, "flow.new_flight", Value::Null);
        until(&mut s, "the flight simulation", |s| {
            labels(s).iter().any(|l| l == "Flight Simulation 001")
        });
        let sim = row(&s, "Flight Simulation 001");
        run(
            &mut s,
            "extension.input",
            json!({ "id": "role:Pad", "value": "wing", "node": sim }),
        );
        until(&mut s, "the margin", |s| margin(s).is_some());
        assert_eq!(margin(&s).as_deref(), Some("Static margin 12%"));
        until(&mut s, "the balance's lines", |s| {
            s.ext_tab()
                .is_some_and(|t| t.layers.contains_key("cg_range") && t.handles().len() == 1)
        });
        let t = s.ext_tab().unwrap();
        let bal = t.view.layers.iter().find(|l| l.id == "balance").unwrap();
        let labels: Vec<_> = bal.marks.iter().filter_map(|m| m.label.clone()).collect();
        assert_eq!(labels, ["CG 170 mm", "Neutral point 197 mm"]);
        // from above, the root along the screen's height
        let (w, h) = (1000.0, 800.0);
        let t = s.ext_tab_mut().unwrap();
        t.camera.set_view(StandardView::Top);
        t.camera.fit(
            DVec3::new(-450.0, -200.0, -10.0),
            DVec3::new(450.0, 200.0, 30.0),
        );
        let at = t.handles()[0].2;
        let (x, y) = t.camera.project(at, w, h).unwrap();
        let theme = s.theme.clone();
        let t = s.ext_tab().unwrap();
        assert_eq!(
            crate::extension_views::layer_marks(&theme, t, w, h).len(),
            4,
            "two symbols and their labels"
        );
        assert!(
            crate::extension_views::handle_dots(&theme, t, w, h).is_empty(),
            "the CG's mark is its handle's look"
        );
        assert!(s.ext_hover_at(x, y, w, h));
        assert!(s.ext_handle_drag_begin(x, y, w, h));
        // back along the root (+Y, the screen's up from above)
        let back = s
            .ext_tab()
            .unwrap()
            .camera
            .project(at + DVec3::Y * 20.0, w, h)
            .unwrap();
        s.ext_handle_drag_to(back.0, back.1, w, h);
        s.ext_handle_drag_end();
        // 20 mm back: the margin 9% of the mean chord less
        until(&mut s, "the margin followed", |s| {
            margin(s).as_deref() == Some("Static margin 3%")
        });
        let t = s.ext_tab().unwrap();
        let bal = t.view.layers.iter().find(|l| l.id == "balance").unwrap();
        assert_eq!(bal.marks[0].label.as_deref(), Some("CG 190 mm"));
        assert_eq!(
            t.state["simulations"][1]["settings"]["cg"].as_f64(),
            Some(190.0)
        );
    }

    #[test]
    fn a_crashed_extension_comes_back_and_reopens_its_tab() {
        if !python() {
            return;
        }
        let mut s = with_cube();
        open_flow(&mut s);
        select(&mut s, "Wind Tunnel");
        run(
            &mut s,
            "extension.input",
            json!({ "id": "speed", "value": 33.0 }),
        );
        let speed = |s: &AppState| {
            s.ext_tab().unwrap().state["simulations"][0]["analyses"][0]["settings"]["speed"]
                .as_f64()
        };
        until(&mut s, "the new speed", |s| speed(s) == Some(33.0));
        s.extensions.host.kill("flow");
        until(&mut s, "the stop seen", |s| {
            s.ext_tab().is_some_and(|t| t.stopped.is_some())
        });
        // started again by itself, the tab open again with its state
        until(&mut s, "reopened", |s| {
            s.ext_tab().is_some_and(|t| t.stopped.is_none() && t.opened)
        });
        assert_eq!(speed(&s), Some(33.0));
    }

    // ------------------------------------------------ axis picks

    /// `cube()` with its twelve edges (Edge1 to Edge12, straight) and an
    /// arc on its top (Edge13): what the view's edges pick from.
    fn edged_cube() -> TessellatedShape {
        use cad_protocol::methods::shape::EdgeRange;
        let mut s = cube();
        let h = 5.0f32;
        let corner = |i: usize| -> [f32; 3] {
            [
                if i & 1 == 0 { -h } else { h },
                if i & 2 == 0 { -h } else { h },
                if i & 4 == 0 { -h } else { h },
            ]
        };
        let pairs = [
            (0, 1),
            (2, 3),
            (4, 5),
            (6, 7),
            (0, 2),
            (1, 3),
            (4, 6),
            (5, 7),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ];
        let mut lines: Vec<Vec<[f32; 3]>> = pairs
            .iter()
            .map(|(a, b)| vec![corner(*a), corner(*b)])
            .collect();
        lines.push(
            (0..=8)
                .map(|k| {
                    let a = std::f32::consts::FRAC_PI_2 * k as f32 / 8.0;
                    [3.0 * a.cos(), 3.0 * a.sin(), h]
                })
                .collect(),
        );
        for (i, l) in lines.iter().enumerate() {
            s.result.edges.push(EdgeRange {
                element: ElementName::new(ElementKind::Edge, i as u32 + 1),
                start: s.edge_positions.len() as u32,
                count: l.len() as u32,
                made_by: None,
                kind: None,
            });
            s.edge_positions.extend_from_slice(l);
        }
        s.result.bodies[0].edges = lines.len() as u32;
        s
    }

    /// The app with the edged cube, Flow open on it, a Flight simulation
    /// whose one body is a control surface, and its Flight Analysis
    /// added (replay: the harness's door) and
    /// selected, the view from the corner.
    fn flight_analysis_on_a_cube() -> AppState {
        let mut s = with_cube();
        s.active_mut()
            .unwrap()
            .scene
            .upsert(&"Part".into(), &edged_cube());
        // an Axis feature
        s.active_mut()
            .unwrap()
            .state
            .part
            .as_mut()
            .unwrap()
            .axes
            .push(cad_core::document::RefAxis {
                name: "Axis001".into(),
                kept_label: "Axis1".into(),
                origin: [0.0, -8.0, 0.0],
                direction: [1.0, 0.0, 0.0],
                standard: false,
            });
        open_flow(&mut s);
        run(&mut s, "flow.new_flight", Value::Null);
        until(&mut s, "a flight simulation", |s| {
            labels(s).iter().any(|l| l == "Flight Simulation 001")
        });
        let sim = row(&s, "Flight Simulation 001");
        run(
            &mut s,
            "extension.input",
            json!({ "id": "role:Pad", "value": "control", "node": sim }),
        );
        until(&mut s, "a control surface", |s| {
            s.ext_tab()
                .is_some_and(|t| t.state["simulations"][1]["settings"]["roles"]["Pad"] == "control")
        });
        run(
            &mut s,
            "extension.add",
            json!({ "kind": "flight_analysis" }),
        );
        until(&mut s, "the Flight Analysis", |s| {
            s.ext_tab().is_some_and(|t| {
                t.view
                    .settings
                    .as_ref()
                    .is_some_and(|p| p.title == "Flight Analysis")
            })
        });
        let t = s.ext_tab_mut().unwrap();
        t.camera.set_view(StandardView::Isometric);
        t.camera.fit(DVec3::splat(-6.0), DVec3::splat(6.0));
        s
    }

    fn hinge_value(s: &AppState) -> Value {
        let t = s.ext_tab().unwrap();
        let fa = t.state["simulations"][1]["analyses"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["kind"] == "flight_analysis")
            .unwrap()
            .clone();
        fa["settings"]["hinges"]["Pad"].clone()
    }

    /// A Flight Analysis waits for its hinge: the view picks the part's
    /// edges (not those behind a face), the one under the pointer lights
    /// and the status bar says what a click does; a click takes it, sent
    /// to the extension as two points and what it is.
    #[test]
    fn an_edge_picked_in_the_view_is_the_hinge() {
        if !python() {
            return;
        }
        let mut s = flight_analysis_on_a_cube();
        let (w, h) = (800.0, 600.0);
        let t = s.ext_tab().unwrap();
        let (node, control) = t.axis_field().expect("waiting for the hinge");
        assert_eq!(control.id, "hinge:Pad");
        assert!(control.waiting && control.value.is_none());
        assert_eq!(Some(node), t.view.selected.as_deref());
        assert_eq!(t.axis_pick.edges.len(), 13);
        assert_eq!(
            t.axis_pick.edges.iter().filter(|e| e.straight).count(),
            12,
            "the arc is curved"
        );
        assert!(
            t.axis_pick
                .edges
                .iter()
                .all(|e| e.body.as_deref() == Some("Pad"))
        );
        // the origin's X, Y and Z, then the Axis feature
        let names: Vec<&str> = t
            .axis_pick
            .axes
            .iter()
            .map(|a| a.info.name.as_str())
            .collect();
        assert_eq!(names, ["X_Axis", "Y_Axis", "Z_Axis", "Axis001"]);
        assert_eq!(
            s.hint(),
            "Select the hinge of Boss-Extrude1 in the view: a straight edge or an axis"
        );
        // from the corner: six edges round the outline and three from the
        // near corner pick at their middles, the three behind do not
        let mids: Vec<(String, (f64, f64))> = t
            .axis_pick
            .edges
            .iter()
            .filter(|e| e.straight)
            .map(|e| {
                let (a, b) = e.ends();
                (
                    e.element.to_string(),
                    t.camera.project(a.lerp(b, 0.5), w, h).unwrap(),
                )
            })
            .collect();
        let found: Vec<&String> = mids
            .iter()
            .filter(|(edge, (x, y))| {
                s.ext_axis_click(*x, *y, w, h) == Some(json!({ "edge": edge }))
            })
            .map(|(e, _)| e)
            .collect();
        assert_eq!(found.len(), 9, "{found:?}");
        let edge = found[0].clone();
        let (x, y) = mids.iter().find(|(e, _)| *e == edge).unwrap().1;
        // hovered: lit, and the status bar says what a click does
        assert!(s.ext_hover_at(x, y, w, h));
        assert_eq!(
            s.hint(),
            "Edge of Boss-Extrude1 · 10 mm: click to select it"
        );
        let theme = s.theme.clone();
        let t = s.ext_tab_mut().unwrap();
        sync_scene(t, &theme);
        sync_handles(t, &theme, h);
        let before = t.scene.overlays.len();
        crate::extension_axis::sync(t, &theme, h);
        let lit = &t.scene.overlays[before..];
        assert!(
            lit.iter()
                .any(|l| l.on_top && l.colors.iter().all(|c| *c == theme.cad.edge_preselected)),
            "the edge lit"
        );
        assert!(
            lit.iter().any(|l| l.colors.contains(&theme.cad.datum_axis)),
            "the axis drawn to pick"
        );
        // clicked: its ends go to the extension, kept in the analysis
        run(&mut s, "extension.pick", json!({ "edge": edge }));
        until(&mut s, "the hinge kept", |s| hinge_value(s).is_object());
        let hinge = hinge_value(&s);
        let picked = s
            .ext_tab()
            .unwrap()
            .axis_pick
            .edges
            .iter()
            .find(|e| e.element.as_str() == edge)
            .unwrap()
            .clone();
        let (a, b) = picked.ends();
        assert_eq!(hinge["from"], json!(a.to_array()));
        assert_eq!(hinge["to"], json!(b.to_array()));
        assert_eq!(hinge["edge"], json!(edge));
        assert_eq!(hinge["body"], "Pad");
        assert_eq!(hinge["label"], "Edge · 10 mm");
        // nothing waits now: the view picks nothing, the row shows it
        let t = s.ext_tab().unwrap();
        assert!(t.axis_field().is_none());
        assert_eq!(s.ext_axis_click(x, y, w, h), None);
        let row = t
            .view
            .controls()
            .find_map(|c| match c {
                Control::Axis(a) => Some(a.clone()),
                _ => None,
            })
            .unwrap();
        assert_eq!(row.value.unwrap().label, "Edge · 10 mm");
        // its row clicked: the view picks for it again; an axis this time
        run(&mut s, "extension.pick_axis", json!({ "id": "hinge:Pad" }));
        assert!(s.ext_axis_picking());
        run(&mut s, "extension.pick", json!({ "axis": "Axis001" }));
        until(&mut s, "the axis kept", |s| {
            hinge_value(s)["axis"] == "Axis001"
        });
        let hinge = hinge_value(&s);
        assert_eq!(hinge["from"], json!([-40.0, -8.0, 0.0]));
        assert_eq!(hinge["to"], json!([40.0, -8.0, 0.0]));
        assert_eq!(hinge["label"], "Axis1");
        assert!(!s.ext_axis_picking());
    }

    /// A curved edge is no hinge: hovered it does not light and the status
    /// bar says so; clicked, it is refused and nothing is sent.
    #[test]
    fn a_curved_edge_is_refused() {
        if !python() {
            return;
        }
        let mut s = flight_analysis_on_a_cube();
        let (w, h) = (800.0, 600.0);
        let t = s.ext_tab_mut().unwrap();
        t.camera.set_view(StandardView::Top);
        t.camera.fit(DVec3::splat(-6.0), DVec3::splat(6.0));
        let arc = t
            .axis_pick
            .edges
            .iter()
            .find(|e| !e.straight)
            .unwrap()
            .clone();
        assert_eq!(arc.element.as_str(), "Edge13");
        let (x, y) = t.camera.project(arc.points[4], w, h).unwrap();
        assert_eq!(
            s.ext_axis_click(x, y, w, h),
            Some(json!({ "edge": "Edge13" }))
        );
        assert!(s.ext_hover_at(x, y, w, h));
        assert_eq!(
            s.hint(),
            "That edge is curved. Select a straight edge or an axis."
        );
        let theme = s.theme.clone();
        let t = s.ext_tab_mut().unwrap();
        sync_scene(t, &theme);
        sync_handles(t, &theme, h);
        let before = t.scene.overlays.len();
        crate::extension_axis::sync(t, &theme, h);
        assert!(
            !t.scene.overlays[before..]
                .iter()
                .any(|l| l.colors.contains(&theme.cad.edge_preselected)),
            "not lit"
        );
        // the pointer leaves the view: nothing hovered, the hint again
        assert!(s.clear_view_hover());
        assert!(s.ext_tab().unwrap().axis_pick.hover.is_none());
        assert!(s.hint().starts_with("Select the hinge of Boss-Extrude1"));
        let pick = s.commands.get("extension.pick").unwrap().id;
        let err = s
            .execute_at(pick, json!({ "edge": "Edge13" }), Instant::now())
            .unwrap_err();
        assert!(err.to_string().contains("curved"), "{err}");
        s.settle();
        assert!(hinge_value(&s).is_null(), "nothing sent");
        assert!(s.ext_axis_picking(), "still waiting");
    }

    /// The origin's X, Y and Z pick while a hinge waits, as the Axis
    /// features do (only edges picked): drawn
    /// through the part in the triad's colours, over it; under the
    /// pointer one lights and the status bar names it; a click takes it,
    /// sent as its stretch across the part and its name.
    #[test]
    fn the_origin_axes_pick_as_the_axis_features_do() {
        if !python() {
            return;
        }
        let mut s = flight_analysis_on_a_cube();
        let (w, h) = (800.0, 600.0);
        let t = s.ext_tab_mut().unwrap();
        t.camera.set_view(StandardView::Top);
        t.camera.fit(DVec3::splat(-8.0), DVec3::splat(8.0));
        let t = s.ext_tab().unwrap();
        use crate::extension_axis::AxisTone;
        let tones: Vec<(AxisTone, f64)> =
            t.axis_pick.axes.iter().map(|a| (a.tone, a.half)).collect();
        assert_eq!(
            tones,
            [
                (AxisTone::X, 40.0),
                (AxisTone::Y, 40.0),
                (AxisTone::Z, 40.0),
                (AxisTone::Datum, 40.0)
            ],
            "a 10 mm cube: the origin's as long as an Axis feature, no shorter"
        );
        // past the cube along X, from above: the X axis, not an edge
        let (x, y) = t.camera.project(DVec3::new(6.5, 0.0, 0.0), w, h).unwrap();
        assert_eq!(
            s.ext_axis_click(x, y, w, h),
            Some(json!({ "axis": "X_Axis" }))
        );
        assert!(s.ext_hover_at(x, y, w, h));
        assert_eq!(s.hint(), "X Axis: click to select it");
        let theme = s.theme.clone();
        let t = s.ext_tab_mut().unwrap();
        sync_scene(t, &theme);
        sync_handles(t, &theme, h);
        let before = t.scene.overlays.len();
        crate::extension_axis::sync(t, &theme, h);
        let drawn = &t.scene.overlays[before..];
        assert!(
            drawn
                .iter()
                .any(|l| l.on_top && l.colors.iter().all(|c| *c == theme.cad.edge_preselected)),
            "the X axis lit"
        );
        for c in [theme.cad.axis_y, theme.cad.axis_z, theme.cad.datum_axis] {
            assert!(
                drawn.iter().any(|l| l.on_top && l.colors.contains(&c)),
                "the others drawn over the part, each in its colour"
            );
        }
        run(&mut s, "extension.pick", json!({ "axis": "X_Axis" }));
        until(&mut s, "the origin's axis kept", |s| {
            hinge_value(s)["axis"] == "X_Axis"
        });
        let hinge = hinge_value(&s);
        assert_eq!(hinge["from"], json!([-40.0, 0.0, 0.0]));
        assert_eq!(hinge["to"], json!([40.0, 0.0, 0.0]));
        assert_eq!(hinge["label"], "X Axis");
        // the extension is told of them as of the Axis features
        let d = s.doc(s.ext_tab().unwrap().part).unwrap();
        let info = crate::extension_axis::part_axes(d);
        assert_eq!(info.len(), 4);
        assert_eq!(
            (info[1].label.as_str(), info[1].direction),
            ("Y Axis", [0.0, 1.0, 0.0])
        );
    }

    /// The origin's axes run through the part past its box, so they pick
    /// anywhere along a large part: an aircraft's span.
    #[test]
    fn the_origin_axes_run_through_a_large_part() {
        let s = with_cube();
        let d = s.active().unwrap();
        let axes = crate::extension_axis::pick_axes(
            d,
            Some([[-450.0, -170.0, -8.0], [450.0, 330.0, 60.0]]),
        );
        let half = |n: &str| axes.iter().find(|a| a.info.name == n).unwrap().half;
        assert!((half("X_Axis") - 450.0 * 1.15).abs() < 1e-9);
        assert!(
            (half("Y_Axis") - 330.0 * 1.15).abs() < 1e-9,
            "the farther end"
        );
        assert!((half("Z_Axis") - 60.0 * 1.15).abs() < 1e-9);
        let x = axes.iter().find(|a| a.info.name == "X_Axis").unwrap();
        let (a, b) = crate::extension_axis::axis_segment(x);
        assert_eq!((a.x, b.x), (-517.5, 517.5));
    }

    /// Esc stops picking: the view picks nothing and the status bar no
    /// longer asks; a click on the row picks again.
    #[test]
    fn esc_stops_picking_and_the_row_picks_again() {
        if !python() {
            return;
        }
        let mut s = flight_analysis_on_a_cube();
        assert!(s.ext_axis_picking());
        assert_eq!(s.key_context(), "extension");
        assert_eq!(
            s.keymap.resolve("escape", Some("extension")),
            Some("extension.cancel_pick")
        );
        run(&mut s, "extension.cancel_pick", Value::Null);
        assert!(!s.ext_axis_picking());
        assert!(!s.hint().contains("hinge"), "{}", s.hint());
        let t = s.ext_tab().unwrap();
        let (x, y) = t
            .camera
            .project(DVec3::new(0.0, -5.0, 5.0), 800.0, 600.0)
            .unwrap();
        assert_eq!(s.ext_axis_click(x, y, 800.0, 600.0), None);
        let pick = s.commands.get("extension.pick").unwrap().id;
        assert!(
            s.execute_at(pick, json!({ "edge": "Edge3" }), Instant::now())
                .is_err()
        );
        // a new view of the same selection keeps it put away
        run(
            &mut s,
            "extension.input",
            json!({ "id": "travel", "value": 20.0 }),
        );
        until(&mut s, "the travel", |s| {
            s.ext_tab().is_some_and(|t| {
                t.state["simulations"][1]["analyses"][1]["settings"]["travel"] == 20.0
            })
        });
        assert!(!s.ext_axis_picking());
        // a row that is not there: refused
        let pick_axis = s.commands.get("extension.pick_axis").unwrap().id;
        assert!(
            s.execute_at(pick_axis, json!({ "id": "hinge:Nope" }), Instant::now())
                .is_err()
        );
        // the row clicked: picking again
        run(&mut s, "extension.pick_axis", json!({ "id": "hinge:Pad" }));
        assert!(s.ext_axis_picking());
        assert!(s.hint().contains("hinge"));
        let t = s.ext_tab().unwrap();
        let fa = t.selected().unwrap().to_owned();
        assert!(t.axis_picking(&fa, "hinge:Pad"));
        // another selection, and back: the extension's wait again
        select(&mut s, "Flight Simulation 001");
        assert!(!s.ext_axis_picking());
        select(&mut s, "Flight Analysis");
        assert!(s.ext_axis_picking());
    }

    /// The hinge saves with the part and comes back with it.
    #[test]
    fn a_hinge_saves_with_the_part_and_reopens() {
        if !python() {
            return;
        }
        let mut s = flight_analysis_on_a_cube();
        run(&mut s, "extension.pick", json!({ "edge": "Edge3" }));
        until(&mut s, "the hinge kept", |s| hinge_value(s).is_object());
        let part = s.ext_tab().unwrap().part;
        assert!(s.ext_unsaved(part));
        let section = s.ext_section(part).unwrap();
        s.ext_saved(part);
        run(&mut s, "file.close", json!({ "ext": 0 }));
        s.restore_ext_tabs(part, &section);
        s.show_ext(0);
        until(&mut s, "the restored tab", |s| {
            s.extensions.tabs[0].opened
                && s.extensions.tabs[0]
                    .view
                    .settings
                    .as_ref()
                    .is_some_and(|p| p.title == "Flight Analysis")
        });
        run(&mut s, "window.show_tab", json!({ "ext": 0 }));
        let t = s.ext_tab().unwrap();
        let row = t
            .view
            .controls()
            .find_map(|c| match c {
                Control::Axis(a) => Some(a.clone()),
                _ => None,
            })
            .unwrap();
        let v = row.value.expect("picked");
        assert_eq!(v.edge.as_deref(), Some("Edge3"));
        assert_eq!(v.from, [-5.0, -5.0, 5.0]);
        assert_eq!(v.to, [5.0, -5.0, 5.0]);
        assert!(!row.waiting);
        assert!(t.axis_field().is_none(), "nothing to pick");
        assert!(!s.ext_unsaved(part));
    }

    /// The rows the tree shows: children under an open node only.
    #[test]
    fn rows_fold_under_their_parent() {
        let view: View = serde_json::from_value(json!({"tree": {"nodes": [
            {"id": "s", "label": "S", "children": [
                {"id": "a", "label": "A", "children": [{"id": "r", "label": "R"}]}]},
            {"id": "t", "label": "T"}]}}))
        .unwrap();
        let rows = |folded: &[&str]| -> Vec<(String, usize, Option<bool>, Option<String>)> {
            let collapsed: BTreeSet<String> = folded.iter().map(|s| s.to_string()).collect();
            tree_rows(&view, &collapsed)
                .into_iter()
                .map(|r| {
                    (
                        r.node.id.clone(),
                        r.depth,
                        r.open,
                        r.parent.map(str::to_owned),
                    )
                })
                .collect()
        };
        assert_eq!(
            rows(&[]),
            [
                ("s".into(), 0, Some(true), None),
                ("a".into(), 1, Some(true), Some("s".into())),
                ("r".into(), 2, None, Some("a".into())),
                ("t".into(), 0, None, None)
            ]
        );
        assert_eq!(
            rows(&["a"]),
            [
                ("s".into(), 0, Some(true), None),
                ("a".into(), 1, Some(false), Some("s".into())),
                ("t".into(), 0, None, None)
            ]
        );
    }
}
