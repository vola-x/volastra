//! Files: Open, Save, Save As and Open Recent for parts,
//! the question when a tab closes or the app quits with unsaved changes,
//! and what of the app's own state goes into a file. No GPUI: the native
//! dialogs are asked for here ([`FileDialog`]) and shown by the window
//! (`file_views::pump`); every command also takes its path as an
//! argument, as scripts and the harness give it.
//!
//! A document is saved as the engine's file, with its kind's extension
//! ([`extension_of`]: a part's `.volapart`, an assembly's `.volaasm`, a
//! drawing's `.voladraw`), and so is
//! every file the app names for one (Save As, autosaves, a drawing's);
//! Imbrex's items keep their store's name (`item.vola`). A file opens by
//! what it holds, never by its extension: a part named `.voladraw` opens
//! as the part it is. One of FreeCAD's (`.FCStd`) opens as a new part made of it, and is never written. What the
//! engine keeps as objects saves itself (the timeline, the bar, bodies'
//! names, materials and finishes, masses typed over the materials', planes, part variables). What the app
//! alone holds goes in as the app's *sections* (`doc.save`'s `data`), one place here:
//!
//! | section     | what                                                    |
//! |-------------|---------------------------------------------------------|
//! | `file`      | `{kind: "part" \| "drawing", version}`                 |
//! | `view`      | [`PartView`]: hidden and shown planes, sketches and bodies, the planes switch, the planes sized by hand, Render, Edges, the look, the camera, the tree's open rows and tab |
//! | `materials` | the entries the bodies use as the part sees them ([`used_materials`]), so the part opens with them on a machine whose library lacks them |
//! | `own_looks` | the part's own materials and finishes: changed in it, the library left as it was ([`own_from_file`]), or brought by an Import of another part, marked imported |
//! | `groups`    | a part's groups (`cad_core::groups`): each named, its parent, what it holds by lasting names |
//! | `folders`   | folders in a part's Features tree and an assembly's components and mates (`cad_core::folders`): each named, its tree, what it holds by lasting names |
//! | `reference_images` | a part's reference images (`cad_core::ref_images`): each on its plane by name, its edges, its picture's number |
//! | `reference_pictures` | the pictures they show, by number: each file's name and its bytes as base64 (`app_ref_images`) |
//! | `units`     | what a part's or an assembly's values read in (`cad_core::units::Units`); none: millimetres |
//! | `drawing`   | a drawing (`drawing_files.rs`)                          |
//! | `extensions` | the part's extension tabs: per extension, each tab's mode and the state it last sent, `closed` when its tab was closed (it stays the part's; `extension_state`) |
//!
//! A new kind of data is a new section: write it in [`AppState::part_sections`]
//! and read it in [`AppState::apply_part_file`].
//!
//! Nothing is written over without a word: an export whose
//! files are there already, and a Save over a file another program (or
//! another copy of the app) wrote since it was opened or last saved ([`OnDisk`]),
//! ask first ([`ReplaceQuestion`]: Replace, Save As…, Cancel); Save As
//! onto a file open in another tab is refused; a save that fails says why
//! (the engine's adapter words it, `cad_kernel::written`).

use crate::app_state::{AppState, KernelReply, OpenDocument, block, human_text};
use crate::busy::Task;
use crate::drawing_edit::DrawingId;
use cad_brand::{app, pdm};
use cad_core::document::DocumentState;
use cad_core::ids::{DocId, ObjectName};
use cad_core::materials::{Library, LookKind};
use cad_protocol::methods::doc::{DocInfo, MadeIn, NotMade, Recovered, SaveParams};
use cad_words::ui::files as words;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The sections the app keeps in a file.
pub mod section {
    pub const FILE: &str = "file";
    pub const VIEW: &str = "view";
    pub const MATERIALS: &str = "materials";
    pub const OWN_LOOKS: &str = "own_looks";
    /// A part's display states.
    pub const DISPLAY_STATES: &str = "display_states";
    /// A part's groups.
    pub const GROUPS: &str = "groups";
    /// Folders in a part's or an assembly's trees.
    pub const FOLDERS: &str = "folders";
    /// A part's or an assembly's units: what its values
    /// read in, `{"length": "in"}`; a file without them is in millimetres.
    pub const UNITS: &str = "units";
    pub const DRAWING: &str = "drawing";
    /// A drawing's views as they showed when it was saved.
    pub const DRAWING_VIEWS: &str = "drawing_views";
    pub const EXTENSIONS: &str = crate::extension_state::SECTION;
}

/// What a file is to the app (`file` section). `version` rises when a
/// section's meaning changes, so an older file can be read the old way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FileSection {
    pub kind: String,
    pub version: u32,
}

/// 2: a drawing's Precision sets its dimensions' decimals
/// and its tolerances are kept in millimetres; a drawing of 1 is read
/// the old way (`Drawing::upgrade_precision`).
pub const FILE_VERSION: u32 = 2;
pub const KIND_PART: &str = "part";
pub const KIND_DRAWING: &str = "drawing";
/// An assembly: opens as a part does, into a tab of its own.
pub const KIND_ASSEMBLY: &str = "assembly";
/// A sketch entity template: a part's document of one
/// sketch, saved as a `.volaset`.
pub const KIND_TEMPLATE: &str = "sketch_entity_template";
/// An algorithmic part: its file is its script alone.
pub const KIND_ALGO: &str = "algorithmic";

/// What an open document is, for its file's `file` section and Recent.
pub fn kind_of(d: &DocumentState) -> &'static str {
    if d.assembly.is_some() {
        KIND_ASSEMBLY
    } else if d.template {
        KIND_TEMPLATE
    } else if d.algo.is_some() {
        KIND_ALGO
    } else {
        KIND_PART
    }
}

/// The extension a document of `kind` saves with ([`KIND_PART`],
/// [`KIND_ASSEMBLY`], [`KIND_DRAWING`]; cad-brand's, one per kind).
pub fn extension_of(kind: &str) -> &'static str {
    if kind == KIND_TEMPLATE {
        return cad_brand::ENTITY_TEMPLATE_EXT;
    }
    cad_brand::ext_of(kind)
}

/// The extensions the engine saves with, as a sentence lists them:
/// `.volapart, .volaasm, .voladraw and .volascript`.
pub fn extensions_said() -> String {
    let [part, assembly, drawing, algo] = cad_brand::DOC_EXTS;
    words::part_assembly_drawing_and_algo(&algo, &assembly, &drawing, &part).to_string()
}

/// The extension of FreeCAD's files, which open as new parts and are never
/// written.
pub const FREECAD_EXTENSION: &str = "FCStd";

fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// Whether `path` is named as one of the engine's files are, in any case:
/// a kind's extension, or Imbrex's store's (`item.vola`, and every
/// document's before each kind had its own). What a file is comes from
/// what it holds; this is only its name.
pub fn is_document(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(cad_brand::is_doc_ext)
}

/// Whether `path` names a file of FreeCAD's, which opens as a new part or
/// assembly made from it rather than as a document of its own.
pub fn is_freecad(path: &Path) -> bool {
    has_extension(path, FREECAD_EXTENSION)
}

/// `stem` named as the engine's files of `kind` are: `Bracket.volapart`.
pub fn document_name(stem: &str, kind: &str) -> String {
    format!("{stem}.{}", extension_of(kind))
}

/// Why a version FreeCAD's engine wrote into Imbrex is not opened, in words
/// that say what is.
pub fn retired_words(path: &Path) -> cad_words::Text {
    words::path_was_saved_by_an_earlier(&extensions_said(), &file_name(path))
}

/// Why a file of FreeCAD's is not taken where one of the app's own is asked
/// for (a part to insert, a lost file found), in words that say what to do.
pub fn freecad_words(path: &Path) -> cad_words::Text {
    words::open_path_first(file_name(path))
}

/// Why `path`, a name of FreeCAD's files, is not saved to, as
/// the engine refuses it (`cad-engine`'s `files::target_of`): `kind`
/// is the document's.
pub fn saves_not_words(path: &Path, kind: &str) -> cad_words::Text {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    words::this_engine_saves_extensions_said_files(&extensions_said(), &document_name(&stem, kind))
}

/// Recent files kept, most recent first.
pub const RECENT_MAX: usize = 10;

/// A file opened or saved lately (Settings, start page, Open Recent).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RecentFile {
    pub path: String,
    /// `part` or `drawing`.
    pub kind: String,
    /// When it was opened or saved, in ms since the epoch: the start page's
    /// Recent puts the PDM's items opened among the files by it. 0 for one
    /// kept before it was said, which keeps its place in the list.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub at: i64,
}

impl RecentFile {
    /// Whether it is the file at `path`, which is absolute. The settings may
    /// hold a relative path: it stands for the file a click on it opens,
    /// looked for from the folder the app started in.
    fn is(&self, path: &Path) -> bool {
        absolute(PathBuf::from(&self.path)) == path
    }
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// One row of the start page's Recent: a file, or an item of the PDM's
/// opened (the PDM tab's Recent), most recent first among them.
#[derive(Clone, Copy, Debug)]
pub enum Recent<'a> {
    File(&'a RecentFile),
    Item(&'a pdm_protocol::ItemSummary),
}

/// Two lists, each most recent first, as one: by when, a file before an
/// item opened at the same moment (or neither said, as kept before).
fn merge_recent<'a>(
    files: impl IntoIterator<Item = &'a RecentFile>,
    items: impl IntoIterator<Item = (i64, &'a pdm_protocol::ItemSummary)>,
    max: usize,
) -> Vec<Recent<'a>> {
    let mut files = files.into_iter().peekable();
    let mut items = items.into_iter().peekable();
    let mut out = Vec::new();
    while out.len() < max {
        let item_first = match (files.peek(), items.peek()) {
            (None, None) => break,
            (Some(_), None) => false,
            (None, Some(_)) => true,
            (Some(f), Some((at, _))) => *at > f.at,
        };
        out.push(if item_first {
            Recent::Item(items.next().expect("peeked").1)
        } else {
            Recent::File(files.next().expect("peeked"))
        });
    }
    out
}

/// The camera as a file keeps it: the app's own orbit camera, exactly.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedCamera {
    pub target: [f64; 3],
    pub distance: f64,
    pub yaw: f64,
    pub pitch: f64,
    /// Field of view in degrees when perspective; orthographic without.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perspective: Option<f64>,
}

impl SavedCamera {
    pub fn of(c: &cad_render::camera::Camera) -> SavedCamera {
        use cad_render::camera::Projection;
        SavedCamera {
            target: c.target.to_array(),
            distance: c.distance,
            yaw: c.yaw,
            pitch: c.pitch,
            perspective: match c.projection {
                Projection::Perspective { fov_deg } => Some(fov_deg),
                Projection::Orthographic => None,
            },
        }
    }

    /// Where a blank part's starts, never moved since.
    fn untouched(&self) -> bool {
        let start = SavedCamera::of(&cad_render::camera::Camera::default());
        self.target == start.target
            && self.distance == start.distance
            && self.yaw == start.yaw
            && self.pitch == start.pitch
    }

    pub fn camera(&self) -> cad_render::camera::Camera {
        use cad_render::camera::{Camera, MAX_PITCH, Projection};
        let mut c = Camera::default();
        if self.target.iter().all(|v| v.is_finite()) {
            c.target = glam::DVec3::from_array(self.target);
        }
        if self.distance.is_finite() && self.distance > 0.0 {
            c.distance = self.distance;
            // a camera far back (a model metres across) sees all of it,
            // as `Camera::fit` made it
            c.far = c.far.max(3.0 * c.distance);
        }
        if self.yaw.is_finite() {
            c.yaw = self.yaw;
        }
        if self.pitch.is_finite() {
            c.pitch = self.pitch.clamp(-MAX_PITCH, MAX_PITCH);
        }
        c.projection = match self.perspective {
            Some(fov_deg) if fov_deg.is_finite() && fov_deg > 1.0 => {
                Projection::Perspective { fov_deg }
            }
            _ => Projection::Orthographic,
        };
        c
    }
}

/// How the part was being looked at (`view` section): saved with it:
/// what is hidden and the view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PartView {
    /// Planes and sketches hidden with Hide, bodies hidden in the
    /// Outliner (`body:<id>`), by their lasting names.
    pub hidden: Vec<String>,
    /// Shown with Show over what hides them otherwise.
    pub shown: Vec<String>,
    /// The planes switch (P).
    pub planes: bool,
    /// Planes whose corners were dragged: where each is drawn in its own
    /// axes, `[x0, y0, x1, y1]` mm; the others suit the
    /// part as it is when opened.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub plane_sizes: BTreeMap<String, [f64; 4]>,
    pub grid: bool,
    pub edges: bool,
    /// The Sketches switch; an older file, on.
    pub sketches: bool,
    /// The Reference Geometry switch; an older file, on.
    pub references: bool,
    /// Shown flat: as it was left, and no change to the part.
    #[serde(default)]
    pub flat: bool,
    /// Bodies in their materials (the Render switch).
    pub render: bool,
    /// The modelling look (`Matcap::id`).
    pub look: String,
    /// The Shadows and Ambient Occlusion switches.
    pub shadows: bool,
    pub occlusion: bool,
    /// The Ground switch.
    pub ground: bool,
    /// What lights the Render look (`Preset::id`); none,
    /// the studio.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<SavedCamera>,
    /// The tree's rows opened.
    pub expanded: Vec<String>,
    /// The left pane's tab: features, outliner or materials.
    pub tab: String,
    /// The display state showing, display-only as what is
    /// hidden is; none, the default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_state: Option<u32>,
}

impl Default for PartView {
    fn default() -> Self {
        PartView {
            hidden: Vec::new(),
            shown: Vec::new(),
            planes: true,
            plane_sizes: BTreeMap::new(),
            grid: true,
            edges: true,
            sketches: true,
            references: true,
            flat: false,
            render: false,
            look: cad_render::looks::Matcap::default().id().into(),
            shadows: false,
            occlusion: false,
            ground: false,
            environment: None,
            camera: None,
            expanded: Vec::new(),
            tab: "features".into(),
            display_state: None,
        }
    }
}

impl PartView {
    pub fn of(d: &OpenDocument) -> PartView {
        use crate::feature_tree::PartTab;
        PartView {
            hidden: d.hidden.iter().map(|n| n.to_string()).collect(),
            shown: d.shown.iter().map(|n| n.to_string()).collect(),
            planes: d.planes,
            plane_sizes: d
                .plane_rects
                .iter()
                .map(|(n, r)| (n.to_string(), *r))
                .collect(),
            grid: d.grid,
            edges: d.edges,
            sketches: d.sketch_switch,
            references: d.references,
            flat: d.flat,
            render: d.render,
            look: d.matcap.id().into(),
            shadows: d.shadows,
            occlusion: d.occlusion,
            ground: d.ground,
            environment: d.environment.map(|e| e.id().into()),
            camera: Some(SavedCamera::of(&d.camera)),
            expanded: d.expanded.iter().map(|n| n.to_string()).collect(),
            tab: match d.left_tab {
                PartTab::Features => "features",
                PartTab::Outliner => "outliner",
                PartTab::Materials => "materials",
                PartTab::Variables => "variables",
            }
            .into(),
            display_state: Some(d.showing),
        }
    }

    /// Puts the view back on a part just opened. Names the part no longer
    /// has are dropped.
    pub fn apply(&self, d: &mut OpenDocument) {
        use crate::feature_tree::PartTab;
        let known = |n: &String| {
            n.starts_with("body:")
                // a reference image hidden
                || n.starts_with("refimage:")
                // a curve of the Curves hidden by itself
                || n.starts_with("curve:")
                || d.state.objects.contains_key(&ObjectName::from(n.as_str()))
                || d.all_planes().iter().any(|p| p.name.as_str() == n)
                || crate::refgeom_view::all_axes(d).any(|a| a.name.as_str() == n)
        };
        let hidden: Vec<ObjectName> = self
            .hidden
            .iter()
            .filter(|n| known(n))
            .map(|n| ObjectName::from(n.as_str()))
            .collect();
        let shown: Vec<ObjectName> = self
            .shown
            .iter()
            .filter(|n| known(n))
            .map(|n| ObjectName::from(n.as_str()))
            .collect();
        let rects = self
            .plane_sizes
            .iter()
            .filter(|(n, r)| known(n) && crate::app_state::plane_size::sound(r))
            .map(|(n, r)| (ObjectName::from(n.as_str()), *r))
            .collect();
        d.hidden = hidden.into_iter().collect();
        d.shown = shown.into_iter().collect();
        d.planes = self.planes;
        d.plane_rects = rects;
        d.grid = self.grid;
        d.edges = self.edges;
        d.sketch_switch = self.sketches;
        d.references = self.references;
        d.flat = self.flat;
        d.render = self.render;
        d.matcap = cad_render::looks::Matcap::parse(&self.look).unwrap_or_default();
        d.shadows = self.shadows;
        d.occlusion = self.occlusion;
        d.ground = self.ground;
        d.environment = self
            .environment
            .as_deref()
            .and_then(cad_render::environment::Preset::parse);
        if let Some(c) = &self.camera {
            d.camera = c.camera();
            // one never moved from where a blank part starts was never
            // looked through (a part made without the view, by an agent):
            // it opens fitted, or a big part opens inside itself
            let model = !d.bodies().is_empty() || d.assembly.is_some();
            d.fit_on_load &= model && c.untouched();
        }
        if !self.expanded.is_empty() {
            d.expanded = self
                .expanded
                .iter()
                .map(|n| ObjectName::from(n.as_str()))
                .collect();
        }
        d.left_tab = match self.tab.as_str() {
            "outliner" => PartTab::Outliner,
            "materials" => PartTab::Materials,
            "variables" => PartTab::Variables,
            _ => PartTab::Features,
        };
        // checked against the states once they are read
        // (`AppState::apply_part_file`)
        d.showing = self.display_state.unwrap_or(0);
    }

    /// What of the view is the document's, so changing it is a change to
    /// save, in a file of its own: what is hidden or shown, the planes and
    /// their sizes. How it is looked at (the camera, Render, Shadows, the
    /// tree's rows) is not. In a part the PDM holds none of it is a change
    /// ([`AppState::part_model_unsaved`]).
    fn content(&self) -> ViewContent {
        (
            self.hidden.clone(),
            self.shown.clone(),
            self.planes,
            self.plane_sizes.clone(),
        )
    }
}

/// [`PartView::content`]: hidden, shown, the planes switch, their sizes.
type ViewContent = (Vec<String>, Vec<String>, bool, BTreeMap<String, [f64; 4]>);

/// The document as it was last saved or opened, to tell whether it has
/// changed since. Settled on the first tick after the document appears
/// (`None` until then: a showcase opens with its history and planes off).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedMark {
    history: Option<(Vec<String>, Vec<String>)>,
    /// [`DocumentState::undo_steps`] then.
    steps: Vec<u64>,
    /// An algorithmic part's script: unsaved is the
    /// script unlike this, whatever else its Undo holds.
    script: Option<String>,
    view: Option<ViewContent>,
    /// Saved with a sketch open: how far it had been
    /// drawn then. Cleared as the sketch closes.
    pub sketch: Option<SketchSaved>,
}

/// A sketch saved halfway through its edit: the file has it as drawn so
/// far, the edit going on (the engine's transaction stays open).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SketchSaved {
    /// `OpenDocument::sketch_edits` when the save was asked: drawn since
    /// once it has moved on.
    pub edits: u64,
    /// The file took something of the sketch: it was new, or drawn in.
    /// Discarded, the part then differs from its file.
    pub kept: bool,
}

impl SketchSaved {
    /// Where `d`'s open sketch is now, for a save asked now; `None` with
    /// no sketch open.
    pub fn of(d: &OpenDocument) -> Option<SketchSaved> {
        d.session().map(|s| SketchSaved {
            edits: d.sketch_edits,
            kept: s.changed || s.is_new,
        })
    }
}

/// The steps `names` that `of` takes, by number, newest first, and the newest
/// gone from the log: none where the engine gives no numbers
/// (`DocumentState::undo_steps`).
pub(crate) fn step_numbers(
    names: &[String],
    numbers: &[u64],
    of: impl Fn(&str) -> bool,
) -> Option<(Vec<u64>, u64)> {
    let (gone, steps) = numbers.split_last()?;
    if steps.len() != names.len() || steps.contains(&0) {
        return None;
    }
    let taken = names.iter().zip(steps).filter(|(n, _)| of(n));
    Some((taken.map(|(_, k)| *k).collect(), *gone))
}

/// The step a document stands at: its newest that `of` takes. Undo takes
/// steps from the end alone, so two states at the same step are the same.
pub(crate) fn step_at(names: &[String], numbers: &[u64], of: impl Fn(&str) -> bool) -> Option<u64> {
    let (steps, gone) = step_numbers(names, numbers, of)?;
    Some(steps.first().copied().unwrap_or(gone))
}

impl SavedMark {
    pub fn of(d: &OpenDocument) -> SavedMark {
        SavedMark {
            history: Some((d.state.undo.clone(), d.state.redo.clone())),
            steps: d.state.undo_steps.clone(),
            view: Some(PartView::of(d).content()),
            sketch: None,
            script: d.state.algo.as_ref().map(|a| a.script.clone()),
        }
    }

    /// Whether `d`'s undo steps, those `of` takes by name, are others than
    /// these: by their numbers, so a change undone is none, and one made in
    /// place of another is one. By their names and what Redo
    /// holds, from an engine that gives no numbers.
    fn moved(&self, d: &OpenDocument, of: impl Fn(&str) -> bool) -> bool {
        let Some((undo, redo)) = &self.history else {
            return false;
        };
        let now = &d.state;
        if let (Some(was), Some(is)) = (
            step_at(undo, &self.steps, &of),
            step_at(&now.undo, &now.undo_steps, &of),
        ) {
            return was != is;
        }
        let same =
            |v: &[String], w: &[String]| v.iter().filter(|s| of(s)).eq(w.iter().filter(|s| of(s)));
        !same(undo, &now.undo) || !same(redo, &now.redo)
    }

    fn settled(&self) -> bool {
        self.history.is_some()
    }
}

/// The entries of `library` (as the part sees it) a part uses, in every
/// configuration:
/// what the file keeps so the part opens with them where the library
/// lacks them.
pub fn used_materials(d: &OpenDocument, library: &Library) -> Library {
    let mut out = Library::default();
    for b in d.bodies() {
        // each once, by id
        if let Some(m) = b.material.as_deref().and_then(|n| library.material(n))
            && !out.materials.iter().any(|x| x.id == m.id)
        {
            out.materials.push(m.clone());
        }
        if let Some(f) = b.finish.as_deref().and_then(|n| library.finish(n))
            && !out.finishes.iter().any(|x| x.id == f.id)
        {
            out.finishes.push(f.clone());
        }
    }
    // the part's own, and those only a configuration not showing uses
    let part = d.state.part.as_ref();
    let named = part.and_then(|p| p.material.as_ref()).into_iter();
    for n in named.chain(part.into_iter().flat_map(|p| &p.configuration_materials)) {
        if let Some(m) = library.material(n)
            && !out.materials.iter().any(|x| x.id == m.id)
        {
            out.materials.push(m.clone());
        }
    }
    // and those its display states set
    // at every level
    for f in d.display.finishes_set() {
        if let Some(f) = library.finish(f)
            && !out.finishes.iter().any(|x| x.id == f.id)
        {
            out.finishes.push(f.clone());
        }
    }
    out
}

/// The materials and finishes the part file at `path` keeps: its own, then those its bodies use, each once by id.
/// What an Import of it brings those its bodies use from
/// (`Library::take_imported`); empty where it keeps none or is not read.
pub fn looks_in_file(path: &std::path::Path) -> Library {
    let Ok(read) = cad_files::read_results(path, &|_| true) else {
        return Library::default();
    };
    let lib = |v: Option<serde_json::Value>| {
        v.and_then(|v| serde_json::from_value::<Library>(v).ok())
            .unwrap_or_default()
    };
    let (own, used) = (lib(read.own_looks), lib(read.materials));
    let mut out = Library::default();
    for kind in [LookKind::Material, LookKind::Finish] {
        for from in [&own, &used] {
            for id in from.ids(kind) {
                out.take_copy(from, kind, &id);
            }
        }
    }
    out
}

/// The part's own materials and finishes as its file has them: its own section (`own`), and the entries its bodies
/// use (`used`) that neither it nor `library` has, from a machine whose
/// library had them or a part from before parts had their own, so the
/// part shows as it was saved. The library is left as it is: it is the
/// user's, and what a part brings is that part's.
pub fn own_from_file(library: &Library, own: Option<Library>, used: Option<&Library>) -> Library {
    let mut out = Library::default();
    let own = own.unwrap_or_default();
    // by id: an entry read from before ids was given the one its name
    // derives
    for kind in [LookKind::Material, LookKind::Finish] {
        for id in own.ids(kind) {
            out.take_copy(&own, kind, &id);
        }
        let Some(used) = used else {
            continue;
        };
        for id in used.ids(kind) {
            // or that the library has changed since: the part is as it was
            // saved until someone takes the library's
            if !library.has(kind, &id) || library.moved_on(used, kind, &id) {
                out.take_copy(used, kind, &id);
            }
        }
    }
    out
}

/// Where a document is, beside its name in the quit question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// An item's version in the PDM as its tab says it: a release's
    /// label, else `v4`, after someone's branch it carries on. The
    /// version is kept whole beside the name.
    Version {
        branch: Option<String>,
        version: String,
    },
    /// Its folder, or that it has none yet: gives way to the name.
    Folder(String),
}

/// Something with a file: a part or a drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Part(DocId),
    Drawing(DrawingId),
}

impl Target {
    /// From a command's arguments: `{"doc": id}` or `{"drawing": index}`;
    /// else what shows: a drawing, a part, or an extension's tab, whose
    /// part it is (the part's file keeps the tab).
    pub fn from_args(state: &AppState, args: &Value) -> Option<Target> {
        if let Some(n) = args.get("doc").and_then(Value::as_u64) {
            return Some(Target::Part(DocId(n as u32)));
        }
        if let Some(i) = args.get("drawing").and_then(Value::as_u64) {
            return state
                .drawings
                .get(i as usize)
                .map(|d| Target::Drawing(d.id));
        }
        if let Some(d) = state.drawing() {
            return Some(Target::Drawing(d.id));
        }
        if let Some(t) = state.ext_tab() {
            return Some(Target::Part(t.part));
        }
        state.active().map(|d| Target::Part(d.id))
    }

    pub fn args(self, state: &AppState) -> Value {
        match self {
            Target::Part(id) => json!({ "doc": id.0 }),
            Target::Drawing(id) => json!({
                "drawing": state.drawings.iter().position(|d| d.id == id)
            }),
        }
    }
}

/// What happens once a save lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Then {
    #[default]
    Nothing,
    /// The tab closes (its close question's Save).
    Close,
    /// Quitting goes on with the next unsaved document.
    Quit,
}

impl SaveParts {
    /// The `file.save` that answers the question with `parts`.
    pub fn answer(&self, parts: &str) -> Value {
        let mut a = json!({ "doc": self.assembly.0, "parts": parts });
        if let Some(p) = &self.path {
            a["path"] = json!(p);
        }
        a
    }
}

impl Then {
    pub fn arg(self) -> &'static str {
        match self {
            Then::Nothing => "",
            Then::Close => "close",
            Then::Quit => "quit",
        }
    }

    fn parse(args: &Value) -> Then {
        match args.get("then").and_then(Value::as_str) {
            Some("close") => Then::Close,
            Some("quit") => Then::Quit,
            _ => Then::Nothing,
        }
    }
}

/// A native dialog the window should show, and what to run with its
/// answer.
#[derive(Clone, Debug, PartialEq)]
pub enum FileDialog {
    /// Open: files to open (`file.open {"paths"}`).
    Open { dir: PathBuf },
    /// Save As: where (`file.save_as {.., "path"}`); cancelled, what was
    /// waiting on it stops (`then`).
    SaveAs {
        target: Value,
        dir: PathBuf,
        name: String,
        then: Then,
    },
    /// A part to add to the showing drawing (`drawing.add_model
    /// {"path"}`).
    AddModel { dir: PathBuf },
    /// Where a drawing's model's part is now (`drawing.locate_model
    /// {"model", "path"}`).
    Locate { dir: PathBuf, model: u32 },
    /// Where an export goes (`part.export_run {"path", "panel"}`: the
    /// panel asked before replacing it).
    Export { dir: PathBuf, name: String },
    /// Where a drawing's export goes (`drawing.export_run {"path",
    /// "panel"}`).
    DrawingExport { dir: PathBuf, name: String },
    /// A part file to insert into the showing assembly (`assembly.insert {"path"}`).
    InsertComponent { dir: PathBuf },
    /// Where an assembly's component's part is now, it not being found
    /// (`assembly.locate_part {"component", "path"}`).
    LocatePart { dir: PathBuf, component: String },
    /// A STEP file or a CAD part to import into the showing part
    /// (`feature.import {"path"}`); `prompt` the panel's
    /// button, saying which was asked for.
    Import { dir: PathBuf, prompt: &'static str },
    /// Where an Import's file is now, it being gone from where it was
    /// read (`import.update_from_file {"feature", "path"}`):
    /// `dir` its old folder (or the nearest still there), `name` its name.
    UpdateFrom {
        dir: PathBuf,
        feature: ObjectName,
        name: String,
    },
    /// A file to pick for a command (a sheet template to locate, a
    /// template's picture): the panel's button, and the
    /// command sent with `"path"` added to `args`.
    Pick {
        prompt: &'static str,
        command: &'static str,
        args: Value,
    },
    /// Where one of the part's own templates is written
    /// (`part_template.write {"uid", "path"}`).
    SaveTemplate {
        dir: PathBuf,
        name: String,
        uid: String,
    },
    /// A file shown in the Finder, selected (Show Log).
    Reveal { path: PathBuf },
    /// A file opened in the app the system opens its kind with (Show
    /// Licences).
    OpenWithSystem { path: PathBuf },
    /// A web page opened in the user's browser (Set Up in the Cloud's Open
    /// DigitalOcean); never under the harness or in tests.
    OpenUrl { url: String },
    /// A drawing's sheet to print (`file.print`): the
    /// system's print panel with it, or, with `to`, the job written there
    /// as a PDF by the print system, no panel.
    Print {
        pdf: Vec<u8>,
        size_mm: [f64; 2],
        title: String,
        to: Option<PathBuf>,
    },
}

/// A file as the app last read or wrote it: its time
/// and size at the open and after each save, so a Save notices another
/// program (or another copy of the app) wrote it since and asks first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnDisk {
    path: PathBuf,
    modified: Option<std::time::SystemTime>,
    len: u64,
    /// Read after a save (else as it opened): what the question says.
    pub saved: bool,
}

impl OnDisk {
    /// `path` as it is now; `None` when it is not there.
    pub fn read(path: &Path, saved: bool) -> Option<OnDisk> {
        let m = std::fs::metadata(path).ok()?;
        Some(OnDisk {
            path: path.to_owned(),
            modified: m.modified().ok(),
            len: m.len(),
            saved,
        })
    }

    /// Whether `path`, the file this was read of, is not as it was: written
    /// since. A file gone is not (a save writes it again, over nothing),
    /// nor one this was not read of (unknown: a recovered document's).
    pub fn changed(&self, path: &Path) -> bool {
        if !same_path(&self.path, path) {
            return false;
        }
        OnDisk::read(path, self.saved)
            .is_some_and(|now| now.modified != self.modified || now.len != self.len)
    }
}

/// What a question before writing over a file holds back:
/// the write, done again once answered.
#[derive(Clone, Debug, PartialEq)]
pub enum Writing {
    /// A part's or an assembly's Export to `path` (`part.export_run`).
    PartExport { path: PathBuf },
    /// A drawing's Export (`drawing.export_run`) to `path` as it was
    /// given (a file or a folder; `None`: Documents/Cad).
    DrawingExport {
        drawing: DrawingId,
        path: Option<PathBuf>,
    },
    /// A Save over the document's own file (`file.save`).
    Save {
        target: Target,
        path: Option<PathBuf>,
        as_new: bool,
        then: Then,
    },
}

/// Why it asks.
#[derive(Clone, Debug, PartialEq)]
pub enum Over {
    /// Files the export writes are there already.
    There(Vec<PathBuf>),
    /// The document's own file changed on disk since it was opened, or
    /// since it was last saved (`saved`).
    Changed { path: PathBuf, saved: bool },
}

/// "Knob.step is already there": Replace, Save As…, Cancel, in the close
/// question's words and order. Save As… is the answer
/// Enter gives: Enter never writes over a file; Replace is a click.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplaceQuestion {
    pub over: Over,
    pub writing: Writing,
}

impl ReplaceQuestion {
    pub fn title(&self) -> String {
        match &self.over {
            Over::There(files) => match files.as_slice() {
                [one] => words::one_is_already_there(&file_name(one)).to_string(),
                [first, rest @ ..] => {
                    words::first_and_count_more_are_already(&rest.len(), &file_name(first))
                        .to_string()
                }
                [] => words::THE_FILE_IS_ALREADY_THERE.text().into(),
            },
            Over::Changed { path, saved } => words::path_changed_on_disk_since_you(
                // the message's choice
                if *saved { "saved" } else { "opened" },
                &file_name(path),
            )
            .to_string(),
        }
    }

    /// What it says under the title: where, and what each answer does.
    pub fn sentence(&self) -> String {
        match &self.over {
            Over::There(files) => {
                let place = files
                    .first()
                    .and_then(|f| f.parent())
                    .map(crate::file_views::home_relative)
                    .unwrap_or_default();
                words::in_place_replace_writes_over_them(files.len(), &place).to_string()
            }
            Over::Changed { .. } => words::ANOTHER_PROGRAM_OR_ANOTHER_VOLASTRA_WROTE
                .text()
                .into(),
        }
    }
}

/// Why Save waits in the quit question while the engine is down.
pub const NOTHING_SAVED: cad_words::Msg = words::NOTHING_CAN_BE_SAVED_WHILE_THE;

/// Save on an assembly whose parts have changes their files lack:
/// asked whether they are saved too, so the assembly opens tomorrow as it
/// is now (a mate to a face that moved lands wrong or breaks).
#[derive(Clone, Debug, PartialEq)]
pub struct SaveParts {
    pub assembly: DocId,
    /// The changed parts it uses, in tab order.
    pub parts: Vec<DocId>,
    /// Where Save was asked to write the assembly, if it said.
    pub path: Option<PathBuf>,
}

/// The quit question, and Save All working through the documents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Quitting {
    /// Save All was chosen: each unsaved document is saved in turn, then
    /// the app quits.
    pub saving: bool,
}

/// Which of Recent's rows the start page shows while the PDM is on: all of them, the files on this computer, or
/// the PDM's items (`recent.show`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RecentShow {
    #[default]
    All,
    Computer,
    Pdm,
}

impl RecentShow {
    pub fn word(self) -> &'static str {
        match self {
            RecentShow::All => "all",
            RecentShow::Computer => "computer",
            RecentShow::Pdm => "pdm",
        }
    }

    pub fn parse(word: &str) -> Option<RecentShow> {
        [RecentShow::All, RecentShow::Computer, RecentShow::Pdm]
            .into_iter()
            .find(|s| s.word() == word)
    }

    /// Whether a row of `r`'s shows.
    pub fn shows(self, r: &Recent<'_>) -> bool {
        match (self, r) {
            (RecentShow::All, _) => true,
            (RecentShow::Computer, Recent::File(_)) => true,
            (RecentShow::Pdm, Recent::Item(_)) => true,
            _ => false,
        }
    }
}

/// The file side of the app's state.
#[derive(Debug, Default)]
pub struct Files {
    /// Native dialogs asked for, for the window to show.
    pub dialogs: Vec<FileDialog>,
    /// Quitting asked with unsaved work: the question shows.
    pub quitting: Option<Quitting>,
    /// Nothing is left unsaved: the window quits the app.
    pub quit_now: bool,
    /// A merge was cancelled to quit (`pdm_merge_leave`): Quit goes on
    /// once it is.
    pub(crate) quit_after_merge: Option<crate::pdm_merge_leave::QuitWaits>,
    /// Native dialogs can show (not under the harness or in tests, whose
    /// commands name their paths).
    pub native: bool,
    /// Where the last file was opened or saved: the next dialog starts
    /// there.
    pub last_dir: Option<PathBuf>,
    /// Parts with changes their file lacks that their history does not
    /// show: a drawing's references written into them (`drawing_files`),
    /// work recovered from an autosave (`recovery`).
    pub dirty: std::collections::BTreeSet<DocId>,
    /// The kernel is the in-process mock (a restart starts another).
    pub mock_kernel: bool,
    /// Autosaves and what recovery found (`recovery`).
    pub recovery: crate::recovery::Recovery,
    /// The Export dialog over a part (`export`).
    pub export: Option<crate::export::PartExport>,
    /// A drawing waiting for its part's first save: the part, and the
    /// drawing's save to run then (where, whether a Save As, a new document, and what after).
    pub after_part: BTreeMap<DocId, (DrawingId, Option<PathBuf>, bool, Then)>,
    /// An assembly waiting for a part's first save to insert it: the part, and the assembly it goes into once it
    /// has its file.
    pub insert_after: BTreeMap<DocId, DocId>,
    /// Parts being opened for a drawing: Add Model from a file (no model
    /// yet) or Locate (the model), by the file.
    pub pending_models: Vec<(DrawingId, Option<cad_drawing::model::ModelId>, PathBuf)>,
    /// Parts a drawing opened out of sight, a tab showing the same version
    /// already: closed with the drawing.
    pub drawn_behind: Vec<PathBuf>,
    /// Models whose part was looked for and not found.
    pub not_found: std::collections::BTreeSet<(DrawingId, cad_drawing::model::ModelId)>,
    /// Models being located where Imbrex found their parts:
    /// opening, not a change, so the drawing stays saved.
    pub found_models: std::collections::BTreeSet<(DrawingId, cad_drawing::model::ModelId)>,
    /// Clear Recent asked: the Start page's list asks first.
    pub ask_clear_recent: bool,
    /// Which of Recent's rows the start page shows.
    pub recent_show: RecentShow,
    /// Recent's pictures of the files here (`recent_pictures`).
    pub pictures: crate::recent_pictures::RecentPictures,
    /// Import asks where its bodies come from: a STEP file, a CAD
    /// part or a PDM part.
    pub import_from: bool,
    /// The last copy written (`FileReply::CopySaved`): where, and why not,
    /// for a script's doc.save copy=true to answer from.
    pub copied: Option<(PathBuf, Option<cad_words::Text>)>,
    /// Save on an assembly asks whether its changed parts are saved too.
    pub save_parts: Option<SaveParts>,
    /// Files being opened or imported: the view says
    /// Loading, and opening one again meanwhile waits for it (a second
    /// open of a part made a second tab of the one document, whose model
    /// then showed only in the first).
    pub opening: Vec<PathBuf>,
    /// Files whose tab was closed while the engine still read them: the document the engine opens for one is closed
    /// again, and no tab is made for it.
    pub closed_opening: Vec<PathBuf>,
    /// Files whose tab was closed while the engine still read them, the
    /// engine stopped for it (`AppState::stop_reading`): what the read
    /// answers is dropped.
    pub stopped_reads: Vec<PathBuf>,
    /// A part Go to Configurations opened from the Add dialog: its Configurations panel and table show once
    /// its file is read.
    pub configurations_after: Option<PathBuf>,
    /// A write held back until asked whether it may write over a file: over everything, Quit's question too.
    pub replace: Option<ReplaceQuestion>,
    /// What the virtual parts and sub-assemblies open wait for.
    pub(crate) virtuals: crate::virtual_docs::Virtuals,
}

/// Where a tab shown from the click is, its document not
/// opened yet.
#[derive(Clone, Debug, PartialEq)]
pub enum Opening {
    /// Imbrex is asked for the item's file, and sends it where this
    /// computer does not have it.
    Fetching(Fetch),
    /// The engine reads the file.
    Reading(PathBuf),
}

impl Opening {
    /// The file being read; none while Imbrex still sends it.
    pub fn path(&self) -> Option<&Path> {
        match self {
            Opening::Fetching(_) => None,
            Opening::Reading(p) => Some(p),
        }
    }

    pub fn fetch(&self) -> Option<&Fetch> {
        match self {
            Opening::Fetching(f) => Some(f),
            Opening::Reading(_) => None,
        }
    }
}

/// An open from Imbrex whose file is not here yet.
#[derive(Clone, Debug, PartialEq)]
pub struct Fetch {
    pub item: pdm_protocol::ItemId,
    /// The version or the line asked for; neither: the item alone.
    pub version: Option<pdm_protocol::VersionId>,
    pub line: Option<pdm_protocol::Follow>,
    /// The tab it was opened from, shown again if the file never comes;
    /// none: the Start page.
    pub from: Option<crate::windows::TabKey>,
    /// When it was asked: a download begun since that no open tab's item is
    /// in is this one's (an assembly here already, its parts not).
    pub asked: std::time::Instant,
    /// Stops its download, once the tab goes.
    pub stop: crate::pdm_link::Stop,
}

/// Where a file opens.
#[derive(Clone, Copy, Debug, PartialEq)]
enum OpenAs {
    /// In a tab, shown.
    Tab,
    /// In a tab, the one showing staying in front.
    Behind,
    /// Out of sight, with no tab.
    Hidden,
    /// In the tab that waited for Imbrex to send it.
    Fetched(crate::windows::TabKey),
}

/// What a file job reports back.
pub(crate) enum FileReply {
    Saved {
        target: Target,
        info: DocInfo,
        tree: Option<Box<DocumentState>>,
        then: Then,
        /// Saved with a sketch open: where it was then.
        sketch: Option<SketchSaved>,
    },
    SaveFailed {
        target: Target,
        message: cad_words::Text,
        then: Then,
    },
    OpenedPart {
        tree: Box<DocumentState>,
        sections: BTreeMap<String, Value>,
        path: PathBuf,
        /// Opened from an autosave, as this document.
        recovered: Option<Recovered>,
        /// What became of another program's file, which this open made a part
        /// of (`DocInfo::made_in`).
        made_in: Option<MadeIn>,
        /// Not all of the file could be read (`DocInfo::partly_read`).
        partly_read: bool,
        /// What it must still build, its open having left it for later
        /// (`DocInfo::rebuild`).
        due: Option<cad_protocol::methods::doc::RebuildDue>,
    },
    /// A part rebuilding as it opened has built (`doc.rebuild`): its tree, or why not.
    Rebuilt {
        doc: cad_core::ids::DocId,
        tree: Result<Box<DocumentState>, cad_words::Text>,
    },
    OpenedDrawing {
        info: DocInfo,
        sections: BTreeMap<String, Value>,
        path: PathBuf,
        recovered: Option<Recovered>,
    },
    /// A part made from a STEP file: a new part with
    /// an Import of it.
    Imported {
        tree: Box<DocumentState>,
        path: PathBuf,
    },
    /// A document copied away (`recovery`).
    Autosaved {
        target: Target,
        entry: crate::recovery::Autosave,
        marker: String,
    },
    AutosaveFailed {
        message: cad_words::Text,
        /// What the engine said, for the toast's Details.
        raw: Option<String>,
    },
    /// A part opened again after the kernel stopped; `changed`: from its
    /// autosave (or empty), so it has changes to save.
    Reopened {
        old: DocId,
        tree: Box<DocumentState>,
        changed: bool,
    },
    /// The engine started in place of one that stopped could not start.
    NotRestarted {
        failure: cad_kernel::launcher::StartFailure,
    },
    /// An autosave Recover could not open: it stays in
    /// its folder, offered again.
    RecoverFailed {
        copy: PathBuf,
        label: String,
        message: cad_words::Text,
        raw: Option<String>,
    },
    /// Every autosave Recover asked for has answered: the folders whose
    /// copies all opened are gone already, the rest are kept.
    RecoveryDone,
    Exported {
        result: cad_protocol::methods::part::ExportResult,
    },
    /// Save As of an item's document out of the cache, or a script's
    /// Save a Copy: a copy written (or why not), the document unchanged.
    CopySaved {
        path: PathBuf,
        kind: &'static str,
        failed: Option<cad_words::Text>,
        /// Of an Imbrex item's document, its tab still the item's.
        of_item: bool,
    },
    ExportFailed {
        message: cad_words::Text,
    },
    /// An export found files there already and wrote nothing: `path` as asked, `exists` the files there.
    ExportAsks {
        path: PathBuf,
        exists: Vec<PathBuf>,
    },
    OpenFailed {
        path: PathBuf,
        message: cad_words::Text,
        /// The file is not there (moved or deleted): it leaves Recent.
        gone: bool,
    },
}

impl FileReply {
    pub(crate) fn name(&self) -> &'static str {
        match self {
            FileReply::Saved { .. } => "saved",
            FileReply::SaveFailed { .. } => "save failed",
            FileReply::OpenedPart { .. } => "opened part",
            FileReply::Rebuilt { .. } => "rebuilt",
            FileReply::OpenedDrawing { .. } => "opened drawing",
            FileReply::Imported { .. } => "imported",
            FileReply::OpenFailed { .. } => "open failed",
            FileReply::Autosaved { .. } => "autosaved",
            FileReply::AutosaveFailed { .. } => "autosave failed",
            FileReply::Reopened { .. } => "reopened",
            FileReply::NotRestarted { .. } => "not restarted",
            FileReply::RecoverFailed { .. } => "recover failed",
            FileReply::RecoveryDone => "recovery done",
            FileReply::Exported { .. } => "exported",
            FileReply::CopySaved { .. } => "copy saved",
            FileReply::ExportFailed { .. } => "export failed",
            FileReply::ExportAsks { .. } => "export asks",
        }
    }
}

/// What the app says once as a file another program made opens, where not all of
/// it came: a toast's title, what is under it, and the lines of its Details (none
/// where the title says it all). None where all of it came. The title is what
/// matters most; the rest is in the Details, each under a title of its own.
pub fn made_elsewhere_note(
    made: &MadeIn,
    file: &str,
) -> Option<(cad_words::Text, cad_words::Text, String)> {
    /// A title, what is under it, and its lines.
    type Said = (cad_words::Text, cad_words::Text, Vec<cad_words::Text>);
    let mut said: Vec<Said> = vec![];
    let whole = made.assembly.as_ref();
    let named = |list: &[NotMade]| -> Vec<cad_words::Text> {
        list.iter()
            .map(|n| words::name_why(&n.name, n.why.clone()))
            .collect()
    };
    if !made.unlike.is_empty() {
        said.push((
            words::some_bodies_may_be_wrong(file),
            words::CHECK_THE_BODIES_LISTED.into(),
            made.unlike
                .iter()
                .map(|b| {
                    let line = words::body_does_not_match(&b.body);
                    match &b.part {
                        Some(part) => words::name_why(part, line),
                        None => line,
                    }
                })
                .collect(),
        ));
    }
    if let Some(a) = whole {
        if !a.left_out.is_empty() {
            said.push((
                words::failed_to_import_parts(a.left_out.len() as u32),
                words::THE_OTHER_PARTS_ARE_IN_PLACE.into(),
                named(&a.left_out),
            ));
        }
        if !a.joints_left_out.is_empty() {
            said.push((
                words::failed_to_import_joints(a.joints_left_out.len() as u32, a.joints),
                words::PARTS_ARE_IN_PLACE_BUT_SOME.into(),
                named(&a.joints_left_out),
            ));
        }
        if a.add_ons_relations {
            said.push((
                words::constraints_were_not_imported(file),
                words::PARTS_ARE_IN_PLACE_BUT_FREE.into(),
                vec![],
            ));
        }
        if !a.shapes.is_empty() {
            said.push((
                words::parts_are_geometry_only(a.shapes.len() as u32),
                words::they_have_no_features(a.shapes.len() as u32),
                named(&a.shapes),
            ));
        }
    }
    let failed = made.fixed.len() as u32;
    if failed > 0 {
        let missing = made.fixed.iter().filter(|f| f.row.is_none()).count() as u32;
        let detail = if missing == 0 {
            words::FEATURE_GEOMETRY_WAS_IMPORTED_BUT.into()
        } else if missing < failed {
            words::SOME_FEATURE_GEOMETRY_WAS_IMPORTED.into()
        } else {
            words::geometry_was_not_imported(missing)
        };
        let lines = made.fixed.iter().map(|f| {
            let line = match &f.row {
                Some(row) => words::row_step_why(row, &f.step, f.why.clone()),
                None => words::step_not_imported_because(&f.step, f.why.clone()),
            };
            match &f.part {
                Some(part) => words::name_why(part, line),
                None => line,
            }
        });
        said.push((
            words::failed_to_process_features(failed, made.steps),
            detail,
            lines.collect(),
        ));
    }
    if made.copies_left_out > 0 {
        said.push((
            words::failed_to_import_linked_copies(made.copies_left_out),
            words::SOME_LINKED_COPIES_ARE_NOT.into(),
            vec![],
        ));
    }
    if made.relations_left_out > 0 {
        said.push((
            words::failed_to_import_relations(made.relations_left_out),
            words::SKETCH_GEOMETRY_IS_CORRECT_BUT.into(),
            vec![],
        ));
    }
    let mut said = said.into_iter();
    let (title, detail, mut lines) = said.next()?;
    for (title, _, more) in said {
        // a list under each title, where there are lists
        if !lines.is_empty() && !more.is_empty() {
            lines.push(cad_words::Text::verbatim(String::new()));
        }
        lines.push(title);
        lines.extend(more);
    }
    let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
    Some((title, detail, lines.join("\n")))
}

/// What a file the engine could not read whole says (`DocInfo::partly_read`), as a toast's title and detail.
pub fn partly_read_note(file: &str) -> (cad_words::Text, cad_words::Text) {
    (
        words::not_all_of_file_could_be(&file),
        words::SOMETHING_IN_IT_DID_NOT_COME.into(),
    )
}

/// `path` with the extension a document of `kind` saves with: its own
/// stays, another kind's becomes its (a part typed as `Bracket.voladraw`
/// saves as `Bracket.volapart`), Imbrex's store's stays (a working copy's
/// `item.vola`), and so does one of FreeCAD's, refused before
/// the save (`AppState::saves_not`); any other name has it added.
pub fn with_extension(path: &Path, kind: &str) -> PathBuf {
    let ext = extension_of(kind);
    let own = path.extension().and_then(|e| e.to_str());
    match own {
        Some(x) if x.eq_ignore_ascii_case(cad_brand::STORE_EXT) || is_freecad(path) => {
            path.to_owned()
        }
        Some(x)
            if cad_brand::DOC_EXTS
                .iter()
                .chain([&cad_brand::ENTITY_TEMPLATE_EXT])
                .any(|e| x.eq_ignore_ascii_case(e)) =>
        {
            path.with_extension(ext)
        }
        _ => {
            let mut s = path.as_os_str().to_owned();
            s.push(".");
            s.push(ext);
            PathBuf::from(s)
        }
    }
}

/// Whether `path` is a STEP file, which opens as a new part made from it
/// rather than as a document of its own.
pub fn is_step(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("step") || e.eq_ignore_ascii_case("stp"))
}

/// A file's name as the user sees it: `Bracket.volapart`.
pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Where a dialog starts with nothing else to go on.
pub fn documents_dir() -> PathBuf {
    std::env::home_dir().unwrap_or_default().join("Documents")
}

/// Whether two paths name the same file (`/tmp` and `/private/tmp`).
pub fn same_path(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
    a == b || canon(a) == canon(b)
}

/// An Imbrex item's kind as a file's section says it.
fn kind_of_item(kind: pdm_protocol::ItemKind) -> &'static str {
    match kind {
        pdm_protocol::ItemKind::Part => KIND_PART,
        pdm_protocol::ItemKind::Assembly => KIND_ASSEMBLY,
        pdm_protocol::ItemKind::Drawing => KIND_DRAWING,
    }
}

/// Whether a tab's `opening` is the engine reading `path`.
pub(crate) fn reads(opening: &Option<Opening>, path: &Path) -> bool {
    opening
        .as_ref()
        .and_then(Opening::path)
        .is_some_and(|p| same_path(p, path))
}

/// A path as given, made absolute against where the app started
/// (scripts name files relative to the checkout).
pub fn absolute(p: PathBuf) -> PathBuf {
    if p.is_relative() {
        std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p)
    } else {
        p
    }
}

/// Whether `path` is where a script's scratch files go, which the harness's
/// commands that write or empty a folder are held to: the system's temporary
/// folder, `/tmp` or macOS's `/private/tmp`. On Windows a script's `/tmp/...`
/// is `\tmp` on the working folder's drive (`absolute` makes it `C:\tmp\...`),
/// so that is scratch too, whatever the drive.
pub fn is_scratch(path: &std::path::Path) -> bool {
    use std::path::Component;
    if path.starts_with(std::env::temp_dir()) {
        return true;
    }
    let mut parts = path
        .components()
        .skip_while(|c| matches!(c, Component::Prefix(_)));
    if parts.next() != Some(Component::RootDir) {
        return false;
    }
    match parts.next() {
        Some(Component::Normal(n)) if n == "tmp" => true,
        Some(Component::Normal(n)) if n == "private" => {
            matches!(parts.next(), Some(Component::Normal(t)) if t == "tmp")
        }
        _ => false,
    }
}

fn path_args(args: &Value) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = args
        .get("paths")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default();
    if let Some(p) = args.get("path").and_then(Value::as_str) {
        out.push(PathBuf::from(p));
    }
    // relative to where the app started (scripts name files that way)
    out.into_iter().map(absolute).collect()
}

/// SIGTERM, asked of this app by another (Quit Other Cads) or by
/// `kill`, is taken as Quit: unsaved work is asked
/// about in the window, as ⌘Q would, rather than lost. The handler only
/// sets a flag (all a signal handler may safely do); the window's tick
/// runs `file.quit` when it sees it ([`term_asked`]).
static TERM: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_term(_: libc::c_int) {
    TERM.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// Takes SIGTERM as Quit from now on (the windowed app only: the helpers
/// without a window keep the default, to stop at once).
pub fn quit_on_term() {
    #[cfg(unix)]
    // SAFETY: the handler is async-signal-safe (one atomic store), and the
    // sigaction struct is zeroed and then filled as sigaction(2) asks
    unsafe {
        let mut act: libc::sigaction = std::mem::zeroed();
        act.sa_sigaction = on_term as *const () as libc::sighandler_t;
        act.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut act.sa_mask);
        libc::sigaction(libc::SIGTERM, &act, std::ptr::null_mut());
    }
}

/// Whether SIGTERM came since last asked, or macOS asked the app to quit
/// (the Dock's Quit, logging out: [`ask_before_terminating`]).
pub fn term_asked() -> bool {
    TERM.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// The app quits of itself, having asked about unsaved work
/// ([`AppState::clean_exit`]): macOS may end it now.
static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// This app is quitting of itself, its work asked about: macOS's
/// question before it ends the app is answered yes.
pub fn quitting() {
    QUITTING.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// A quit macOS asks for (the Dock's Quit, logging out, shutting down) is
/// taken as Quit, unsaved work asked about in the window, rather than
/// lost: gpui-ce's app delegate answers only
/// `applicationWillTerminate:`, which cannot say no, so the answer to
/// `applicationShouldTerminate:` is added to its class at launch: not now
/// (`NSTerminateCancel`), the window's tick running `file.quit` as for
/// SIGTERM ([`term_asked`]); now (`NSTerminateNow`) once the app quits of
/// itself ([`quitting`]: gpui's own quit is `terminate:` too). The pinned
/// gpui-ce is left as it is. The windowed app only.
#[cfg(target_os = "macos")]
pub fn ask_before_terminating() {
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use std::sync::atomic::Ordering;

    /// `- (NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)sender`
    extern "C-unwind" fn should_terminate(
        _this: &AnyObject,
        _cmd: Sel,
        _app: *mut AnyObject,
    ) -> usize {
        const NOW: usize = 1;
        const CANCEL: usize = 0;
        if QUITTING.load(Ordering::SeqCst) {
            NOW
        } else {
            TERM.store(true, Ordering::SeqCst);
            CANCEL
        }
    }

    let Some(class) = AnyClass::get(c"GPUIApplicationDelegate") else {
        log::warn!(
            "no GPUIApplicationDelegate: a quit from the Dock will not ask about unsaved work"
        );
        return;
    };
    let f: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize = should_terminate;
    // SAFETY: the class is registered (gpui made the app's delegate of it),
    // the selector is AppKit's, and the type encoding (an NSUInteger
    // return, self, _cmd, an object) is the function's: class_addMethod
    // takes any function as an `Imp`, read by that encoding. It adds the
    // method only where the class has none of that name.
    let added = unsafe {
        let imp: Imp = std::mem::transmute::<
            extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize,
            Imp,
        >(f);
        objc2::ffi::class_addMethod(
            class as *const AnyClass as *mut AnyClass,
            objc2::sel!(applicationShouldTerminate:),
            imp,
            c"Q@:@".as_ptr(),
        )
    };
    if !added.as_bool() {
        log::warn!("the app's delegate already answers applicationShouldTerminate:");
    }
}

impl AppState {
    /// Where a part that was not found is now, for a drawing's model or an
    /// assembly's components (Locate…): the path given, else its file as
    /// last known when it is there again, else the Open dialog, whose
    /// answer runs the command again with a path (`Ok(None)` meanwhile).
    pub(crate) fn locate_file(
        &mut self,
        given: Option<&str>,
        known: Option<&std::path::Path>,
        dialog: impl FnOnce() -> FileDialog,
    ) -> Result<Option<PathBuf>, cad_words::Text> {
        if let Some(p) = given {
            let p = absolute(PathBuf::from(p));
            if let Some(why) = self.takes_not(&p) {
                return Err(why);
            }
            return Ok(Some(p));
        }
        if let Some(p) = known.filter(|p| p.is_file()) {
            return Ok(Some(p.to_owned()));
        }
        if !self.files.native {
            return Err(words::LOCATE_NEEDS_A_PATH_HERE.into());
        }
        self.files.dialogs.push(dialog());
        Ok(None)
    }

    /// `file.*` and `recent.*` commands; `None` when `id` is not one.
    pub(crate) fn file_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if let Some(r) = self.export_command(id, args) {
            return Some(r);
        }
        let r = match id {
            "file.open" => self.open_command(args),
            // macOS could not show a Save panel (its service gone): what
            // waited on it stopped as on Cancel; the status bar says so,
            // AppKit's words behind Details
            "file.panel_failed" => {
                let panel = args.get("panel").and_then(Value::as_str).unwrap_or("save");
                // the panel by its key, its name in the language showing
                let panel = if panel == "open" {
                    words::OPEN.text()
                } else {
                    words::SAVE.text()
                };
                self.say_with_detail(
                    words::the_panel_panel_did_not_open(&panel),
                    args.get("why").and_then(Value::as_str).map(str::to_owned),
                );
                Ok(())
            }
            "file.open_recent" => match path_args(args).into_iter().next() {
                Some(path) => self.open_path(path),
                // without a path: the recent files, on the start page
                None => {
                    self.start_page = true;
                    self.page_tab = crate::app_state::PageTab::Start;
                    Ok(())
                }
            },
            // a file (`path`), or an item of the PDM's (`item`), which goes
            // from the PDM tab's Recent too: one list
            "recent.remove" => {
                if let Some(p) = path_args(args).first() {
                    self.forget_recent(p);
                }
                if let Some(item) = args
                    .get("item")
                    .and_then(Value::as_str)
                    .and_then(|i| i.parse().ok())
                {
                    self.pdm_forget_recent(&[pdm_protocol::ItemId(item)]);
                }
                Ok(())
            }
            // the recent files forgotten, once asked:
            // without `"confirm": true` the Start page asks first,
            // `"cancel": true` drops the question
            "recent.show" => {
                let which = args.get("which").and_then(Value::as_str).unwrap_or("all");
                let Some(show) = RecentShow::parse(which) else {
                    return Some(Err(words::recent_shows_all_computer_or_pdm(&which)));
                };
                self.files.recent_show = show;
                Ok(())
            }
            "recent.clear" => {
                if args.get("cancel").and_then(Value::as_bool) == Some(true) {
                    self.files.ask_clear_recent = false;
                } else if args.get("confirm").and_then(Value::as_bool) == Some(true) {
                    self.files.ask_clear_recent = false;
                    // those listed: the other engine's files stay for it; while the PDM is on, its
                    // items go from its Recent too, the list being one
                    let shown: std::collections::BTreeSet<String> =
                        self.recent_files().map(|r| r.path.clone()).collect();
                    let items = if self.pdm.on() {
                        self.settings.pdm.recent.clone()
                    } else {
                        Vec::new()
                    };
                    self.settings.recent.retain(|r| !shown.contains(&r.path));
                    self.pdm_forget_recent(&items);
                    self.save_settings();
                } else if self.recent_listed().is_empty() {
                    self.say_status(words::THERE_ARE_NO_RECENT_FILES, false);
                } else {
                    // asked where the list is
                    self.files.ask_clear_recent = true;
                    self.start_page = true;
                    self.page_tab = crate::app_state::PageTab::Start;
                }
                Ok(())
            }
            // Save to Its Own File…'s panel answered
            "file.save_as" if args.get("virtual").is_some() => {
                if args.get("cancel").and_then(Value::as_bool) == Some(true) {
                    return Some(Ok(()));
                }
                let args = json!({ "component": args["virtual"], "path": args["path"] });
                self.run_result("assembly.save_out", args)
            }
            "file.save" | "file.save_as" => {
                let Some(target) = Target::from_args(self, args) else {
                    return Some(Err(words::OPEN_A_PART_OR_A_DRAWING.into()));
                };
                // a part's own template being edited is saved into its part, not a file
                if let Target::Part(doc) = target
                    && id == "file.save"
                    && self.doc(doc).is_some_and(|d| d.template_of.is_some())
                    && args.get("cancel").is_none()
                {
                    self.files.dialogs.clear();
                    return Some(self.keep_part_template(doc));
                }
                if let Target::Part(doc) = target {
                    self.pdm_note_shown_save(doc);
                }
                let mut path = path_args(args).into_iter().next();
                // a new sketch entity template goes into the templates
                // folder at its first ⌘S, never asking
                if id == "file.save"
                    && path.is_none()
                    && let Target::Part(doc) = target
                {
                    path = self.new_template_path(doc);
                }
                let then = Then::parse(args);
                if args.get("cancel").and_then(Value::as_bool) == Some(true) {
                    // the Save As dialog was cancelled
                    self.save_cancelled(target, then);
                    return Some(Ok(()));
                }
                // an assembly whose parts changed: are they saved too?
                // `parts`: "all", "none" (the assembly
                // only) or "cancel"; unsaid, asked
                if id == "file.save"
                    && let Target::Part(doc) = target
                    && self.doc(doc).is_some_and(|d| d.state.assembly.is_some())
                {
                    let answer = args.get("parts").and_then(Value::as_str);
                    if answer == Some("cancel") {
                        self.files.save_parts = None;
                        return Some(Ok(()));
                    }
                    let parts = self.changed_parts_of(doc);
                    if answer.is_none() && !parts.is_empty() {
                        self.files.save_parts = Some(SaveParts {
                            assembly: doc,
                            parts,
                            path,
                        });
                        return Some(Ok(()));
                    }
                    self.files.save_parts = None;
                    if answer == Some("all") {
                        for p in parts {
                            if let Err(e) =
                                self.save_target(Target::Part(p), None, false, Then::Nothing)
                            {
                                let what = self.target_name(Target::Part(p));
                                return Some(Err(words::what_was_not_saved_e(e, &what)));
                            }
                        }
                    }
                }
                if let Some(why) = path.as_deref().and_then(|p| {
                    self.saves_not(target, p)
                        .or_else(|| self.save_into_pdm_refused(target, p))
                        .or_else(|| self.save_onto_open_refused(target, p))
                }) {
                    // as cancelled: a quit or close waiting for it waits no more
                    self.save_cancelled(target, then);
                    return Some(Err(why.into()));
                }
                // {"copy": true}: a script's Save a Copy,
                // the document's file and name as they were
                if id == "file.save_as" && args.get("copy").and_then(Value::as_bool) == Some(true) {
                    let (Target::Part(doc), Some(to)) = (target, path) else {
                        return Some(Err(words::A_COPY_IS_OF_A_PART.into()));
                    };
                    let again = crate::virtual_docs::Next::Run("file.save_as", args.clone());
                    match self.keep_first(doc, again) {
                        Ok(Some(_)) => {}
                        Ok(None) => return Some(Ok(())),
                        Err(why) => return Some(Err(why)),
                    }
                    return Some(self.save_part_copy(doc, to, false));
                }
                // a working copy with only what shows changed is written
                // too, so it reopens as it was left: its hash noted, it is no work to commit
                // (`pdm_note_shown_save`), a part's as an assembly's
                self.save_target(target, path, id == "file.save_as", then)
            }
            "file.quit" => self.quit_command(args),
            "file.replace_answer" => self.replace_answer(args),
            "debug.touch_file" => self.harness_touch_file(args),
            "debug.update" => {
                self.debug_update(args);
                Ok(())
            }
            "debug.frame_times" => {
                let frames = args.get("frames").and_then(Value::as_u64).unwrap_or(60);
                self.time_frames = Some(crate::viewport::TimeFrames {
                    frames: frames.clamp(1, 1000) as u32,
                    window: args.get("window").and_then(Value::as_bool).unwrap_or(false),
                });
                Ok(())
            }
            "debug.script" => self.harness_script(args),
            // a part from a file joins the drawing
            "drawing.add_model"
                if args.get("path").is_some()
                    || args.get("from_file").and_then(Value::as_bool) == Some(true) =>
            {
                self.add_model_from_file(args)
            }
            "drawing.locate_model" => self.locate_model(args),
            "drawing.open_model" => self.open_view_model(args),
            "file.recover" => self.recover_command(args),
            "debug.recovery_root" | "debug.autosave" | "debug.kill_kernel" | "debug.engine" => {
                return self.recovery_debug(id, args);
            }
            "debug.pdm_server" => self.harness_pdm(args),
            "debug.pdm_mismatch" => self.harness_mismatch(args),
            "debug.pdm_transfers" => self.harness_transfers(args),
            "debug.pdm_queue" => self.harness_queue(args),
            "debug.pdm_cloud" => self.harness_cloud(args),
            "debug.pdm_here" => self.harness_here(args),
            "debug.pdm_drop_projects" => self.harness_drop_projects(),
            "debug.pdm_release_newest" => self.harness_release_newest(args),
            "debug.pdm_busy" => self.harness_busy(args),
            "debug.pdm_servers" => self.harness_servers(args),
            "debug.pdm_elsewhere" => self.harness_elsewhere(args),
            "debug.pdm_invited" => self.harness_invited(args),
            // `{"text"}`: what ⌘V pastes in a script (`script_clipboard`)
            "debug.clipboard" => {
                self.script_clipboard = args.get("text").and_then(Value::as_str).map(str::to_owned);
                Ok(())
            }
            // {"kind": "info" | "warning" | "error", "title"}
            "debug.toast" => {
                let kind = args.get("kind").and_then(Value::as_str).unwrap_or("info");
                // the harness's toast, its title as the script gives it
                let title = match args.get("title").and_then(Value::as_str) {
                    Some(title) => cad_words::Text::verbatim(title.to_owned()),
                    None => words::A_TOAST.into(),
                };
                self.toast(kind == "info", title, None, None);
                if kind == "warning"
                    && let Some(t) = self.toasts.last_mut()
                {
                    t.warning = true;
                }
                Ok(())
            }
            "debug.pdm_no_start" => self.harness_no_start(args),
            "debug.pdm_silent" => self.harness_silent(args),
            "debug.fresh_dir" => self.harness_fresh_dir(args),
            // the close question's Save: saved, then closed; an
            // assembly's changed parts saved with it, as the question
            // says
            "file.close" if args.get("save").and_then(Value::as_bool) == Some(true) => {
                match Target::from_args(self, args) {
                    Some(target) => {
                        if let Target::Part(doc) = target {
                            for p in self.changed_parts_of(doc) {
                                if let Err(e) =
                                    self.save_target(Target::Part(p), None, false, Then::Nothing)
                                {
                                    let what = self.target_name(Target::Part(p));
                                    return Some(Err(words::what_was_not_saved_e(e, &what)));
                                }
                            }
                        }
                        self.save_target(target, None, false, Then::Close)
                    }
                    None => Err(words::NOTHING_TO_SAVE.into()),
                }
            }
            _ => return None,
        };
        Some(r)
    }

    /// Keys while a file question is up: Esc cancels and Enter saves; the
    /// quit question takes every key. Whether the key was taken. ⌘ keys
    /// in Export and the recovery offer go as in every other dialog
    /// (`overlay_cmd_key`): ⌘Q quits, asking, and ⌘W
    /// closes the dialog as Esc does.
    pub fn file_question_key(&mut self, key: &str, chord: &str) -> bool {
        // drawn over the others (a ⌘Q from one of them): answered first
        if self.files.quitting.is_some() {
            match key {
                "escape" => self.run("file.quit", json!({ "cancel": true })),
                "enter" => self.run("file.quit", json!({ "save": true })),
                _ => {}
            }
            return true;
        }
        // over everything: Enter never writes over a file
        if self.files.replace.is_some() {
            match key {
                "escape" => self.run("file.replace_answer", json!({ "answer": "cancel" })),
                "enter" => self.run("file.replace_answer", json!({ "answer": "save_as" })),
                _ => {}
            }
            return true;
        }
        // an extension's Delete question
        if self.ext_question_key(key) {
            return true;
        }
        if self.files.export.is_some() {
            let close = |s: &mut Self| s.run("part.export_close", Value::Null);
            match key {
                _ if self.overlay_cmd_key(chord, &["file.export_part"], close) => {}
                "escape" => close(self),
                "enter" => self.run("part.export_run", Value::Null),
                _ => {}
            }
            return true;
        }
        if !self.files.recovery.offer.is_empty() {
            let later = |s: &mut Self| s.run("file.recover", json!({ "later": true }));
            match key {
                _ if self.overlay_cmd_key(chord, &[], later) => {}
                "escape" => later(self),
                "enter" => self.run("file.recover", Value::Null),
                _ => {}
            }
            return true;
        }
        // Save on an assembly with changed parts: Esc cancels, Enter
        // saves them all
        if let Some(q) = self.files.save_parts.clone() {
            match key {
                "escape" => self.run("file.save", q.answer("cancel")),
                "enter" => self.run("file.save", q.answer("all")),
                _ => {}
            }
            return true;
        }
        // Clear Recent's question, where it shows: Esc keeps them, Enter
        // clears
        if self.files.ask_clear_recent
            && self.start_page
            && self.page_tab == crate::app_state::PageTab::Start
            && matches!(key, "escape" | "enter")
        {
            let args = if key == "enter" {
                json!({ "confirm": true })
            } else {
                json!({ "cancel": true })
            };
            self.run("recent.clear", args);
            return true;
        }
        if let Some(i) = self
            .extensions
            .confirm_close
            .and_then(|s| self.extensions.tabs.iter().position(|t| t.session == s))
        {
            match key {
                "escape" => self.run("file.close", json!({ "ext": i, "cancel": true })),
                "enter" => self.run("file.close", json!({ "ext": i, "stop": true })),
                _ => return false,
            }
            return true;
        }
        if key != "enter" {
            return false;
        }
        if let Some(id) = self.confirm_close {
            // nothing unsaved, only a run it stops: Enter is Stop and Close
            let unsaved = self.doc(id).is_some_and(|d| self.has_unsaved_work(d));
            let answer = if unsaved { "save" } else { "force" };
            self.run("file.close", json!({ "doc": id.0, answer: true }));
            return true;
        }
        if let Some(i) = self
            .confirm_close_drawing
            .and_then(|id| self.drawings.iter().position(|d| d.id == id))
        {
            self.run("file.close", json!({ "drawing": i, "save": true }));
            return true;
        }
        false
    }

    /// The window's title, whether it shows unsaved changes, and its file.
    pub fn window_title(&self) -> (String, bool, Option<PathBuf>) {
        let (name, edited, path) = if self.start_page {
            return (app!().into(), false, None);
        } else if let Some(d) = self.drawing() {
            (d.label().to_owned(), d.modified, d.path.clone())
        } else if let Some(t) = self.ext_tab() {
            let part = self.doc(t.part);
            (
                cad_words::app::name_and_what(
                    &part.map(|d| d.state.label.clone()).unwrap_or_default(),
                    &t.mode_title(&self.extensions.host),
                )
                .to_string(),
                part.is_some_and(|d| self.has_unsaved_work(d)),
                part.and_then(|d| d.state.path.clone()),
            )
        } else if let Some(d) = self.active() {
            (
                d.state.label.clone(),
                self.has_unsaved_work(d),
                d.state.path.clone(),
            )
        } else {
            return (app!().into(), false, None);
        };
        let title = if edited {
            words::name_edited(&name).to_string()
        } else {
            name
        };
        (title, edited, path)
    }

    // -------------------------------------------------------------- open

    fn open_command(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let paths = path_args(args);
        if paths.is_empty() {
            if !self.files.native {
                return Err(words::OPEN_NEEDS_A_PATH_HERE.into());
            }
            let dir = self.files.last_dir.clone().unwrap_or_else(documents_dir);
            self.files.dialogs.push(FileDialog::Open { dir });
            return Ok(());
        }
        for path in paths {
            self.open_path(path)?;
        }
        Ok(())
    }

    /// Opens a part or a drawing, or makes a part of a STEP file; one
    /// already open shows instead (a STEP file's part while it has no file
    /// of its own).
    pub(crate) fn open_path(&mut self, path: PathBuf) -> Result<(), cad_words::Text> {
        self.open_path_as(path, OpenAs::Tab)
    }

    /// Opens a part or an assembly out of sight, with no tab: one the Add's tree adds with what uses it. Already
    /// open, or being read, nothing more is done.
    pub(crate) fn open_path_hidden(&mut self, path: PathBuf) -> Result<(), cad_words::Text> {
        self.open_path_as(path, OpenAs::Hidden)
    }

    /// Opens a part in a tab behind the one showing: one
    /// changed from an assembly, for the user to look at and save.
    pub(crate) fn open_path_behind(&mut self, path: PathBuf) -> Result<(), cad_words::Text> {
        self.open_path_as(path, OpenAs::Behind)
    }

    /// The file an item's tab waited for is here: the
    /// engine reads it in that tab, which is not shown again if the user
    /// went to another meanwhile. Open in a tab already, or refused, the
    /// tab that waited goes (it waits no more where the engine reads it).
    pub(crate) fn open_fetched(
        &mut self,
        tab: crate::windows::TabKey,
        path: PathBuf,
    ) -> Result<(), cad_words::Text> {
        let opened = self.open_path_as(path, OpenAs::Fetched(tab));
        self.drop_fetch(tab);
        opened
    }

    /// A document opened out of sight, opened by the user: it takes a tab
    /// and stays.
    pub(crate) fn unhide(&mut self, i: usize) {
        if let Some(d) = self.documents.get_mut(i) {
            d.background = false;
        }
    }

    fn open_path_as(&mut self, path: PathBuf, into: OpenAs) -> Result<(), cad_words::Text> {
        let hidden = into == OpenAs::Hidden;
        // a tab gone to while Imbrex sent the file stays in front
        let front = match into {
            OpenAs::Fetched(tab) => self.shown_tab() == Some(tab),
            OpenAs::Tab | OpenAs::Hidden => true,
            OpenAs::Behind => false,
        };
        if let Some(i) = self.documents.iter().position(|d| {
            d.state.path.as_deref().is_some_and(|p| same_path(p, &path))
                || (d.state.path.is_none()
                    && d.imported_from
                        .as_deref()
                        .is_some_and(|p| same_path(p, &path)))
        }) {
            if hidden {
                return Ok(());
            }
            self.unhide(i);
            if front {
                self.show_part(i);
            }
            return Ok(());
        }
        if let Some(i) = self
            .drawings
            .iter()
            .position(|d| d.path.as_deref().is_some_and(|p| same_path(p, &path)))
        {
            if front {
                self.show_drawing(i);
            }
            return Ok(());
        }
        if !path.is_file() {
            self.forget_recent(&path);
            let message = words::path_could_not_be_opened_it(
                &file_name(&path),
                &(path
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default()),
            );
            self.toast(false, words::NOT_FOUND, Some(message.clone()), None);
            return Err(message);
        }
        if self.files.opening.iter().any(|p| same_path(p, &path)) {
            if hidden {
                return Ok(());
            }
            // under way: its tab shows, made again if it was closed
            if let Some(i) = self.opening_tab(&path) {
                self.unhide(i);
                if front {
                    self.show_part(i);
                }
            } else if let Some(i) = self.opening_drawing(&path) {
                if front {
                    self.show_drawing(i);
                }
            } else if let Some(at) = self
                .files
                .closed_opening
                .iter()
                .position(|p| same_path(p, &path))
            {
                self.files.closed_opening.remove(at);
                self.open_tab_as(&path, into);
            }
            return Ok(());
        }
        if hidden
            && (is_step(&path)
                || is_freecad(&path)
                || path
                    .extension()
                    .is_some_and(|x| x == cad_drawing::format::file::TEMPLATE_EXTENSION))
        {
            return Err(words::name_is_not_a_part_or(&file_name(&path)));
        }
        // a sheet template opens in a tab of its own
        if path
            .extension()
            .is_some_and(|x| x == cad_drawing::format::file::TEMPLATE_EXTENSION)
        {
            return self
                .template_command(
                    "template.open",
                    &json!({ "path": path.display().to_string() }),
                )
                .unwrap_or(Ok(()));
        }
        // a version Imbrex keeps as FreeCAD's engine once wrote it is no file of
        // the user's to make a part of
        if is_freecad(&path) && self.kept_by_imbrex(&path) {
            self.open_refused(&path, retired_words(&path));
            return Ok(());
        }
        self.files.opening.push(path.clone());
        if !hidden {
            self.files.last_dir = path.parent().map(Path::to_owned);
        }
        if is_step(&path) {
            return self.import_step(path);
        }
        if !hidden {
            self.say_status(words::opening_path(&file_name(&path)), false);
        }
        // its tab at once, part or drawing, the Loading card in it, while
        // the engine reads the file: the open holds
        // nothing, its tab alone waiting (`AppState::part_opening`,
        // `drawing_opening`), and runs in a lane of its own, so files read
        // side by side and none waits behind another's
        let reading = self.open_tab_as(&path, into);
        let lane = std::mem::replace(&mut self.worker.lane, reading);
        self.worker.submit_as(Task::Background, move |k| {
            let opened = block(async {
                // a part that must rebuild answers before it does, its
                // tab opening on what its file kept
                let info = k.doc_open_later(&path).await?;
                let sections = k.doc_data(info.id).await?.sections;
                let kind = sections
                    .get(section::FILE)
                    .and_then(|f| f.get("kind"))
                    .and_then(Value::as_str)
                    .unwrap_or(KIND_PART)
                    .to_owned();
                if kind == KIND_DRAWING || sections.contains_key(section::DRAWING) {
                    // a drawing is the app's: its document is read, not kept
                    k.doc_close(info.id).await?;
                    return Ok(FileReply::OpenedDrawing {
                        info,
                        sections,
                        path: path.clone(),
                        recovered: None,
                    });
                }
                let tree = k.doc_tree(info.id).await?;
                Ok::<_, cad_kernel::KernelError>(FileReply::OpenedPart {
                    tree: Box::new(tree),
                    sections,
                    path: path.clone(),
                    recovered: None,
                    made_in: info.made_in,
                    partly_read: info.partly_read,
                    due: info.rebuild,
                })
            });
            KernelReply::Files(opened.unwrap_or_else(|e| FileReply::OpenFailed {
                path,
                message: human_text(&e),
                gone: false,
            }))
        });
        self.worker.lane = lane;
        Ok(())
    }

    /// The kind of document a file's name says it holds: a guess, for its
    /// tab while the engine reads it (a file opens by what it holds).
    pub fn kind_by_name(path: &Path) -> &'static str {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default();
        [KIND_ASSEMBLY, KIND_DRAWING, KIND_ALGO]
            .into_iter()
            .find(|k| ext.eq_ignore_ascii_case(extension_of(k)))
            .unwrap_or(KIND_PART)
    }

    /// The tab of a file the engine is still reading.
    pub(crate) fn opening_tab(&self, path: &Path) -> Option<usize> {
        self.documents.iter().position(|d| reads(&d.opening, path))
    }

    /// A file being opened that has no tab of its own (a STEP file's): the
    /// view it was opened from says Loading.
    pub(crate) fn opening_untabbed(&self) -> Option<&PathBuf> {
        self.files.opening.iter().rev().find(|p| {
            self.opening_tab(p).is_none()
                && self.opening_drawing(p).is_none()
                && !self.files.closed_opening.iter().any(|c| same_path(c, p))
        })
    }

    /// A tab for `path` shown from the click (a big part's open left the
    /// page it was opened from showing for seconds, with only the hold's
    /// pill): the part's interface with the Loading card, its document
    /// empty, under an id no engine gives (`recovery::reopening`), until
    /// the engine has read the file and its document takes the tab's place
    /// (`apply_part_file`). Nothing is asked of the engine about it. A
    /// drawing's file has a drawing's tab, empty, until its drawing is
    /// read (`open_drawing_tab`). The lane the file is read in.
    ///
    /// `OpenAs::Hidden`: the part's placeholder alone, out of sight and never
    /// shown. `OpenAs::Fetched`: the tab is there already,
    /// and says from now on that its file is read.
    fn open_tab_as(&mut self, path: &Path, into: OpenAs) -> u32 {
        if let OpenAs::Fetched(tab) = into
            && let Some(lane) = self.read_in_fetched(tab, path)
        {
            return lane;
        }
        let id = self.temporary_id();
        if matches!(into, OpenAs::Hidden | OpenAs::Behind) {
            let label = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| file_name(path));
            let index = self.push_part_tab(id, Opening::Reading(path.to_owned()), label);
            self.documents[index].background = into == OpenAs::Hidden;
            return crate::recovery::reading_lane(id);
        }
        // an item's file in the PDM's cache by the item's title, as its
        // document will be
        let item = self.cached_item(path);
        let kind = self.kind_to_show(path, item.map(|s| s.kind));
        let label = item
            .map(|s| s.title.clone())
            .or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .unwrap_or_else(|| file_name(path));
        if kind == KIND_DRAWING {
            self.open_drawing_tab(Opening::Reading(path.to_owned()), label);
        } else {
            let index = self.push_part_tab(id, Opening::Reading(path.to_owned()), label);
            self.show_part(index);
            self.command_tab = if kind == KIND_ASSEMBLY {
                crate::app_state::CommandTab::Assembly
            } else {
                crate::app_state::CommandTab::Solids
            };
        }
        crate::recovery::reading_lane(id)
    }

    /// A tab for an item opened from Imbrex, shown from the click while
    /// Imbrex is asked for its file and sends it (the page it was opened
    /// from stayed in front until the download was done). It is the tab its
    /// file is then read in ([`open_fetched`](Self::open_fetched)).
    pub(crate) fn open_fetch_tab(
        &mut self,
        fetch: Fetch,
        label: String,
        kind: pdm_protocol::ItemKind,
    ) -> crate::windows::TabKey {
        use crate::windows::TabKey;
        use pdm_protocol::ItemKind;
        let opening = Opening::Fetching(fetch);
        if kind == ItemKind::Drawing {
            self.open_drawing_tab(opening, label);
            return TabKey::Drawing(DrawingId(self.next_drawing));
        }
        let id = self.temporary_id();
        let index = self.push_part_tab(id, opening, label);
        if kind == ItemKind::Assembly {
            // an assembly's panes and tools from the click, not a part's
            // until its file says what it is
            let d = &mut self.documents[index];
            d.state.assembly = Some(Default::default());
            d.assembly = Some(Default::default());
        }
        self.show_part(index);
        self.command_tab = if kind == ItemKind::Assembly {
            crate::app_state::CommandTab::Assembly
        } else {
            crate::app_state::CommandTab::Solids
        };
        TabKey::Part(id)
    }

    /// The tab that waited for `path` from Imbrex says it is read now: the
    /// lane it is read in, or none if the tab is gone.
    fn read_in_fetched(&mut self, tab: crate::windows::TabKey, path: &Path) -> Option<u32> {
        use crate::windows::TabKey;
        self.fetch_of(tab)?;
        let reading = Some(Opening::Reading(path.to_owned()));
        match tab {
            TabKey::Part(id) => {
                let d = self.documents.iter_mut().find(|d| d.id == id)?;
                d.opening = reading;
                d.load_step
                    .set(words::reading_path(&file_name(path)).to_string());
                Some(crate::recovery::reading_lane(id))
            }
            TabKey::Drawing(id) => {
                self.drawings.iter_mut().find(|d| d.id == id)?.opening = reading;
                Some(crate::recovery::reading_lane(self.temporary_id()))
            }
            _ => None,
        }
    }

    /// What `tab` waits for from Imbrex; none once its file is here, and of
    /// any other tab.
    pub(crate) fn fetch_of(&self, tab: crate::windows::TabKey) -> Option<&Fetch> {
        self.opening_of(tab)?.fetch()
    }

    /// Where `tab` is while its document is not open yet.
    pub(crate) fn opening_of(&self, tab: crate::windows::TabKey) -> Option<&Opening> {
        use crate::windows::TabKey;
        match tab {
            TabKey::Part(id) => self.documents.iter().find(|d| d.id == id)?.opening.as_ref(),
            TabKey::Drawing(id) => self.drawings.iter().find(|d| d.id == id)?.opening.as_ref(),
            _ => None,
        }
    }

    /// The tabs whose document is not open yet, and where each is.
    pub(crate) fn tabs_opening(
        &self,
    ) -> impl Iterator<Item = (crate::windows::TabKey, &Opening)> + '_ {
        use crate::windows::TabKey;
        let parts = self
            .documents
            .iter()
            .filter_map(|d| Some((TabKey::Part(d.id), d.opening.as_ref()?)));
        let drawings = self
            .drawings
            .iter()
            .filter_map(|d| Some((TabKey::Drawing(d.id), d.opening.as_ref()?)));
        parts.chain(drawings)
    }

    /// Takes away a tab that waited for Imbrex to send its file: closed, or the file never came. If it was in
    /// front, what it was opened from is again, where Open can be clicked
    /// once more. The item opens no more, and its download stops; another tab's of the same files goes on.
    pub(crate) fn drop_fetch(&mut self, tab: crate::windows::TabKey) {
        use crate::windows::TabKey;
        let Some(fetch) = self.fetch_of(tab).cloned() else {
            return;
        };
        fetch.stop.stop();
        let front = self.shown_tab() == Some(tab);
        match tab {
            TabKey::Part(id) => {
                if let Some(i) = self.documents.iter().position(|d| d.id == id) {
                    self.drop_opening_tab(i);
                }
            }
            TabKey::Drawing(id) => {
                if let Some(i) = self.drawings.iter().position(|d| d.id == id) {
                    self.drop_opening_drawing(i);
                }
            }
            _ => return,
        }
        if !self
            .tabs_opening()
            .any(|(_, o)| o.fetch().is_some_and(|f| f.item == fetch.item))
        {
            self.pdm.docs.opening.remove(&fetch.item);
            self.pdm.docs.show_after.remove(&fetch.item);
        }
        if !front {
            return;
        }
        match fetch.from {
            None => {
                self.start_page = true;
                self.page_tab = crate::app_state::PageTab::Start;
            }
            Some(key) if self.windows.tabs(self.windows.current()).contains(&key) => {
                self.show_key(key)
            }
            // closed meanwhile, or in another window: what closing a tab shows
            Some(_) => {}
        }
    }

    /// Every tab still waiting for a file from Imbrex goes: signed out, or
    /// another organisation's server, nothing more comes for it.
    pub(crate) fn drop_fetches(&mut self) {
        let tabs: Vec<_> = self
            .tabs_opening()
            .filter(|(_, o)| o.fetch().is_some())
            .map(|(k, _)| k)
            .collect();
        for tab in tabs {
            self.drop_fetch(tab);
        }
    }

    /// The Imbrex item whose file in the cache `path` is, if it is one.
    fn cached_item(&self, path: &Path) -> Option<&pdm_protocol::ItemSummary> {
        self.pdm_cache_root()
            .and_then(|root| crate::pdm_docs::link_of(&root, path))
            .and_then(|l| self.pdm.summary(l.item))
    }

    /// What a tab whose document is not open yet shows it to be: its icon.
    pub(crate) fn opening_kind(&self, opening: &Opening) -> &'static str {
        match opening {
            Opening::Reading(path) => {
                self.kind_to_show(path, self.cached_item(path).map(|s| s.kind))
            }
            Opening::Fetching(f) => self
                .pdm
                .summary(f.item)
                .map_or(KIND_PART, |s| kind_of_item(s.kind)),
        }
    }

    /// What the tab of a file being read shows it to be:
    /// what its extension says where it is one kind's (`.voladraw`), else
    /// what Recent remembers it was or what its Imbrex item is, else a part.
    /// Only the engine reads a file, so this is a guess: a reply of another
    /// kind swaps the tab for one of its own (`apply_file`).
    fn kind_to_show(&self, path: &Path, item: Option<pdm_protocol::ItemKind>) -> &'static str {
        let named = Self::kind_by_name(path);
        let says = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(extension_of(named)));
        if says {
            return named;
        }
        let shown = path.display().to_string();
        let recent = self
            .settings
            .recent
            .iter()
            .find(|r| r.path == shown)
            .and_then(|r| {
                [KIND_PART, KIND_ASSEMBLY, KIND_DRAWING]
                    .into_iter()
                    .find(|k| *k == r.kind)
            });
        recent.or(item.map(kind_of_item)).unwrap_or(named)
    }

    /// The part's tab of a file being read, or that Imbrex is sending, under
    /// temporary id `id` (`AppState::temporary_id`), not shown: its index.
    pub(crate) fn push_part_tab(&mut self, id: DocId, opening: Opening, label: String) -> usize {
        let mut doc = OpenDocument::new(
            id,
            DocumentState {
                id,
                label,
                ..Default::default()
            },
        );
        if let Opening::Reading(path) = &opening {
            doc.load_step
                .set(words::reading_path(&file_name(path)).to_string());
        }
        doc.opening = Some(opening);
        doc.loading = true;
        doc.sketch_look = self.settings.sketch_look;
        doc.saved = SavedMark::of(&doc);
        self.documents.push(doc);
        self.documents.len() - 1
    }

    /// Takes away the tab of a file still being read,
    /// showing what closing a part's tab shows; the engine never had its
    /// id, so nothing is asked of it.
    pub(crate) fn drop_opening_tab(&mut self, index: usize) {
        if self
            .documents
            .get(index)
            .is_none_or(|d| d.opening.is_none())
        {
            return;
        }
        self.documents.remove(index);
        let active = self.active_document.unwrap_or(0);
        let next = match self.documents.len() {
            0 => None,
            _ if active > index => Some(active - 1),
            n => Some(active.min(n - 1)),
        };
        // never one opened out of sight, which has no tab
        let next = next.and_then(|i| self.nearest_shown(i));
        // (a page in front, the Imbrex page it was opened from, stays so)
        if next.is_none() && self.drawings.is_empty() && !self.start_page {
            self.start_page = true;
            self.page_tab = crate::app_state::PageTab::Start;
        }
        self.active_document = next;
    }

    /// Every tab of a file still being read goes: what the engine was
    /// reading never answers (it stopped, or could not start). One whose
    /// file Imbrex still sends asked nothing of the engine, and stays.
    pub(crate) fn drop_opening_tabs(&mut self) {
        let read = |o: &Option<Opening>| matches!(o, Some(Opening::Reading(_)));
        while let Some(i) = self.documents.iter().position(|d| read(&d.opening)) {
            self.drop_opening_tab(i);
        }
        while let Some(i) = self.drawings.iter().position(|d| read(&d.opening)) {
            self.drop_opening_drawing(i);
        }
        self.files.closed_opening.clear();
        self.files.stopped_reads.clear();
    }

    /// The tab of a file still being read, part or drawing,
    /// goes, as its open failed or answered with the other kind.
    pub(crate) fn drop_opening(&mut self, path: &Path) {
        if let Some(i) = self.opening_tab(path) {
            self.drop_opening_tab(i);
        }
        if let Some(i) = self.opening_drawing(path) {
            self.drop_opening_drawing(i);
        }
    }

    /// A tab whose file was still being read closed (its ×,
    /// or Stop on its Loading card): the read stops. The engine reading it
    /// goes when the pool started it for this file and it holds nothing of
    /// the app's, and what it answers is dropped (`files.stopped_reads`);
    /// else (one an open assembly has loaded the file in, or the first
    /// engine, the app's own, which reads a file only with one engine for
    /// everything or when no other could start) the read runs
    /// on and what it opens is closed as it comes (`files.closed_opening`).
    /// Its item opening from the PDM opens no more.
    pub(crate) fn stop_reading(&mut self, path: &Path) {
        self.pdm_open_failed(path);
        let engine = self.worker.pool.as_ref().and_then(|p| p.reading(path));
        let hosting = self.hosting_engines();
        if let (Some(pool), Some(n)) = (self.worker.pool.clone(), engine)
            && n != 0
            && !hosting.contains(&n)
            && pool.kills(n)
        {
            log::info!(
                "{}: its tab closed while it was read, its engine {n} stops",
                file_name(path)
            );
            pool.forget(n);
            pool.read_done(path);
            self.files.opening.retain(|p| !same_path(p, path));
            self.files.stopped_reads.push(path.to_owned());
            return;
        }
        let why = match engine {
            None => words::NOT_SENT_TO_AN_ENGINE_YET.text(),
            Some(0) => words::READ_IN_THE_FIRST_ENGINE_WHICH.text(),
            Some(n) if hosting.contains(&n) => words::ITS_ENGINE_HOLDS_OTHER_DOCUMENTS.text(),
            Some(_) => words::ITS_ENGINE_HAS_STOPPED_ALREADY.text(),
        };
        log::info!(
            "{}: its tab closed while it was read ({why}): what it opens is closed as it comes",
            file_name(path)
        );
        self.files.closed_opening.push(path.to_owned());
    }

    /// Whether `reply` answers a read whose engine was stopped for its
    /// closed tab (`stop_reading`), forgetting it: nothing of it is taken.
    pub(crate) fn stopped_read(&mut self, reply: &FileReply) -> bool {
        let path = match reply {
            FileReply::OpenedPart {
                path,
                recovered: None,
                ..
            }
            | FileReply::OpenedDrawing {
                path,
                recovered: None,
                ..
            }
            | FileReply::OpenFailed { path, .. } => path,
            _ => return false,
        };
        let at = self
            .files
            .stopped_reads
            .iter()
            .position(|p| same_path(p, path));
        at.map(|i| self.files.stopped_reads.remove(i)).is_some()
    }

    /// Whether the open of `path` was asked by a tab since closed, forgetting it: what comes of it is not shown.
    fn take_closed_opening(&mut self, path: &Path) -> bool {
        let at = self
            .files
            .closed_opening
            .iter()
            .position(|p| same_path(p, path));
        at.map(|i| self.files.closed_opening.remove(i)).is_some()
    }

    /// Whether `path` is an item's file in the PDM's cache.
    fn kept_by_imbrex(&self, path: &Path) -> bool {
        self.pdm_cache_root()
            .is_some_and(|root| crate::pdm_docs::link_of(&root, path).is_some())
    }

    /// A file not opened here, said as a failed open is: by its item's
    /// title when it is an item's file in the PDM's cache (its file's name
    /// means nothing), else by its file's name.
    fn open_refused(&mut self, path: &Path, message: cad_words::Text) {
        let name = self
            .pdm_cache_root()
            .and_then(|root| crate::pdm_docs::link_of(&root, path))
            .and_then(|l| self.pdm.summary(l.item))
            .map(|s| s.title.clone())
            .unwrap_or_else(|| file_name(path));
        self.pdm_open_failed(path);
        self.toast(
            false,
            words::name_could_not_be_opened(&name),
            Some(message.clone()),
            None,
        );
        self.say_status(
            words::name_could_not_be_opened_message(message, &name),
            true,
        );
    }

    /// A STEP file opened: a new part named after it, with
    /// an Import of it run as the command runs one, its panel saying how
    /// far the read is; read, it is kept by itself. The part has no file
    /// of its own, so Save asks where.
    fn import_step(&mut self, path: PathBuf) -> Result<(), cad_words::Text> {
        self.say_status(words::importing_path(&file_name(&path)), false);
        let label = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| words::IMPORTED.text().into());
        // what is not STEP opens no part (the engine says why it cannot
        // read one that is, in the Import's panel)
        let mut head = [0u8; 12];
        let step = std::fs::File::open(&path)
            .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head))
            .is_ok()
            && &head == b"ISO-10303-21";
        let task = Task::named(words::importing_path_2(&file_name(&path)).to_string());
        self.worker.submit_as(task, move |k| {
            if !step {
                return KernelReply::Files(FileReply::OpenFailed {
                    message: words::path_could_not_be_read_as(&file_name(&path)),
                    path,
                    gone: false,
                });
            }
            let opened = block(async {
                let info = k.doc_new(&label, true).await?;
                k.doc_tree(info.id).await
            });
            KernelReply::Files(match opened {
                Ok(tree) => FileReply::Imported {
                    tree: Box::new(tree),
                    path,
                },
                Err(e) => FileReply::OpenFailed {
                    path,
                    message: human_text(&e),
                    gone: false,
                },
            })
        });
        Ok(())
    }

    /// A STEP file's part is open: its tab, as an opened part's, without a
    /// file of its own (the STEP file joins Recent); then its Import runs.
    fn apply_import(&mut self, tree: DocumentState, path: PathBuf) {
        let id = tree.id;
        self.apply_part_file(tree, BTreeMap::new(), path.clone(), false, None);
        let units = self.default_units();
        if let Some(d) = self.documents.iter_mut().find(|d| d.id == id) {
            d.imported_from = Some(path.clone());
            // a new part made from a STEP: Settings' units, as any new one
            d.units = units;
        }
        if self.active().is_some_and(|d| d.id == id)
            && let Err(e) = self.start_import(path, true)
        {
            self.say_status(e, true);
        }
    }

    /// A part opened: its tab, and what the file kept of the view and the
    /// materials its bodies use; one made of another program's file (`made_in`)
    /// says what of it does not edit, once.
    fn apply_part_file(
        &mut self,
        tree: DocumentState,
        sections: BTreeMap<String, Value>,
        path: PathBuf,
        recovered: bool,
        made_in: Option<MadeIn>,
    ) {
        let id = tree.id;
        // read out of sight for the Add's tree: no tab,
        // nothing shown or said, not in Recent
        let hidden = !recovered
            && self
                .opening_tab(&path)
                .is_some_and(|i| self.documents[i].background);
        // the engine's document already has a tab (opened twice): that
        // tab, not a second one its model would never show in
        if self.documents.iter().any(|d| d.id == id) {
            // and the tab shown from the click goes
            if let Some(j) = self.opening_tab(&path).filter(|_| !recovered) {
                self.drop_opening_tab(j);
            }
            if let Some(i) = self.documents.iter().position(|d| d.id == id)
                && !hidden
            {
                self.show_part(i);
            }
            return;
        }
        let label = tree.label.clone();
        let kind = kind_of(&tree);
        let mut doc = OpenDocument::new(id, tree);
        doc.background = hidden;
        // its units, as it was saved; a file from before them, millimetres
        doc.units = sections
            .get(section::UNITS)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        doc.sketch_look = self.settings.sketch_look;
        doc.fit_on_load = true;
        // Loading until its first build's meshes are in
        doc.loading = true;
        // an algorithmic part's file is its script alone:
        // shown as a new one is, its planes hidden
        if doc.assembly.is_some() || doc.state.algo.is_some() {
            doc.planes = false;
        }
        if let Some(view) = sections
            .get(section::VIEW)
            .and_then(|v| serde_json::from_value::<PartView>(v.clone()).ok())
        {
            // what the file's view says shows: the engine keeps a sketch's
            // visibility as its feature left it and no other program opens
            // the file
            view.apply(&mut doc);
        } else if doc.bodies().iter().any(|b| b.material.is_some()) {
            // a part from before files kept the view: its materials show
            doc.render = true;
        }
        let read = |key: &str| {
            sections
                .get(key)
                .and_then(|v| serde_json::from_value::<Library>(v.clone()).ok())
        };
        let used = read(section::MATERIALS);
        doc.own_looks = own_from_file(&self.library, read(section::OWN_LOOKS), used.as_ref());
        // its display states; a part from before them gets
        // a Default hiding what its view hid, so it opens as it was
        doc.display = sections
            .get(section::DISPLAY_STATES)
            .and_then(|v| {
                serde_json::from_value::<cad_core::display_states::DisplayStates>(v.clone()).ok()
            })
            .map(cad_core::display_states::DisplayStates::tidy)
            .unwrap_or_else(|| match doc.state.assembly.as_ref() {
                // an assembly from before them: Default holding what shows
                Some(a) => OpenDocument::assembly_states_now(a),
                None => cad_core::display_states::DisplayStates::new(doc.hidden_bodies()),
            });
        doc.showing = doc.display.resolve(doc.showing).id;
        // its groups; none in a part from before them
        doc.groups = sections
            .get(section::GROUPS)
            .and_then(|v| serde_json::from_value::<cad_core::groups::Groups>(v.clone()).ok())
            .map(cad_core::groups::Groups::tidy)
            .unwrap_or_default();
        // its folders; none in a file from before them
        doc.folders = sections
            .get(section::FOLDERS)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        // its reference images, their pictures read after
        AppState::ref_images_from_file(&mut doc, &sections);
        // its kept sections; none in a file from before them
        AppState::section_views_from_file(&mut doc, &sections);
        // an assembly's exploded views
        AppState::exploded_from_file(&mut doc, &sections);
        let pictures = !doc.ref_pictures.is_empty();
        doc.take_library(&self.library);
        doc.saved = SavedMark::of(&doc);
        // its file as read (an autosave's is not: unknown, never asked)
        doc.on_disk = doc
            .state
            .path
            .as_deref()
            .filter(|_| !recovered)
            .and_then(|p| OnDisk::read(p, false));
        // the tab shown from the click takes it where it is, in whichever
        // window, and shows it only if that tab still
        // showed here: a tab gone to meanwhile stays in front
        let (index, shows) = match self.opening_tab(&path).filter(|_| !recovered) {
            Some(i) => {
                let was = self.documents[i].id;
                let shows = !hidden && self.shown_tab() == Some(crate::windows::TabKey::Part(was));
                self.remap_documents(&BTreeMap::from([(was, id)]));
                self.documents[i] = doc;
                // what its open asks next (its meshes, a rebuild) goes to
                // its own engine's lane, not the lane its file was read in
                self.worker.lane = crate::engines::engine_of(id);
                (i, shows)
            }
            None => {
                self.documents.push(doc);
                (self.documents.len() - 1, !hidden)
            }
        };
        // an assembly using it shows its states and looks as it has them
        self.refresh_linked_all();
        // what it is in the PDM, from its folder
        self.pdm_doc_opened(id, &path);
        self.pdm_doc_sections(id, &sections);
        if shows {
            self.active_document = Some(index);
            self.active_ext = None;
        }
        // its extension tabs open again behind it
        if !hidden && let Some(tabs) = sections.get(section::EXTENSIONS) {
            self.restore_ext_tabs(id, tabs);
        }
        // its reference images' pictures, each read on a thread of its own
        if pictures {
            self.ref_read_kept(id);
        }
        if shows {
            self.active_drawing = None;
            self.start_page = false;
            self.command_tab = if kind == KIND_ASSEMBLY {
                crate::app_state::CommandTab::Assembly
            } else {
                crate::app_state::CommandTab::Solids
            };
        }
        self.refresh_model(id);
        if hidden {
            self.drawings_part_opened(id);
            self.close_if_let_go(id);
            return;
        }
        if shows
            && self
                .files
                .configurations_after
                .take_if(|p| same_path(p, &path))
                .is_some()
        {
            self.show_configurations_for_numbers();
        }
        if recovered {
            self.say_status(words::recovered_label(&label), false);
        } else if self.pdm_link(id).is_some() || cad_core::assembly::kept_inside(&path) {
            // its file's name means nothing: its title does
            self.say_status(words::opened_label(&label), false);
        } else {
            self.remember_recent(&path, kind);
            // Recent's picture, once the model has come
            self.recent_picture_on_load(id);
            // one opened behind the drawing that shows it is not what the
            // user opened
            if shows {
                self.say_status(words::opened_path(&file_name(&path)), false);
            }
        }
        if let Some(made) = made_in {
            // it has no file of its own: Save asks where, beside the file it
            // was made from, which opened again shows this tab
            let units = self.default_units();
            if let Some(d) = self.documents.iter_mut().find(|d| d.id == id) {
                d.imported_from = Some(path.clone());
                d.units = units;
            }
            if let Some((title, detail, lines)) = made_elsewhere_note(&made, &file_name(&path)) {
                self.toast(false, title, Some(detail), None);
                if let Some(t) = self.toasts.last_mut() {
                    t.warning = true;
                    t.raw = (!lines.is_empty()).then_some(lines);
                }
            }
        }
        // an assembly whose parts were not all found says which
        self.missing_parts_toast(id);
        self.drawings_part_opened(id);
    }

    pub(crate) fn apply_file(&mut self, reply: FileReply) {
        // (one the harness held back comes after its tab closed)
        if self.stopped_read(&reply) {
            return;
        }
        if let FileReply::OpenedPart { path, .. }
        | FileReply::Imported { path, .. }
        | FileReply::OpenedDrawing { path, .. }
        | FileReply::OpenFailed { path, .. } = &reply
        {
            self.files.opening.retain(|p| !same_path(p, path));
            // (the engine it was read in is no longer its reader)
            if let Some(pool) = &self.worker.pool {
                pool.read_done(path);
            }
        }
        match reply {
            FileReply::Rebuilt { doc, tree } => self.open_rebuilt(doc, tree),
            FileReply::OpenedPart {
                tree,
                sections,
                path,
                recovered,
                made_in,
                partly_read,
                due,
            } => {
                let id = tree.id;
                let recovering = recovered.is_some();
                // its tab was closed while the engine read it: what the engine opened is closed again
                if !recovering && self.take_closed_opening(&path) {
                    log::info!("{}: read for a tab since closed, closed", file_name(&path));
                    let label = tree.label.clone();
                    self.worker.submit_as(Task::Background, move |k| {
                        match block(k.doc_close(id)) {
                            Ok(()) => KernelReply::Closed,
                            Err(e) => KernelReply::Failed {
                                doc: None,
                                what: words::close_label(&label),
                                message: human_text(&e),
                                leave_sketch: false,
                            },
                        }
                    });
                    return;
                }
                let copy = recovering.then(|| path.clone());
                let assembly = tree.assembly.is_some();
                if partly_read {
                    // a recovered copy by the name of what it copies
                    let name = recovered
                        .as_ref()
                        .map_or_else(|| file_name(&path), |r| r.label.clone());
                    let (title, detail) = partly_read_note(&name);
                    self.toast(false, title, Some(detail), None);
                }
                // a file shown as a drawing that holds a part:
                // its drawing's tab from the click becomes a part's, which
                // the part takes the place of, shown if that one was
                if !recovering && let Some(i) = self.opening_drawing(&path) {
                    let was = self.drawings[i].id;
                    let shown = self.shown_tab() == Some(crate::windows::TabKey::Drawing(was));
                    let label = self.drawings[i].drawing.name.clone();
                    self.drop_opening_drawing(i);
                    let id = self.temporary_id();
                    let index = self.push_part_tab(id, Opening::Reading(path.clone()), label);
                    if shown {
                        self.show_part(index);
                    }
                }
                let template = tree.template;
                let file = file_name(&path);
                self.apply_part_file(*tree, sections, path, recovering, made_in);
                // what its open left to build, built now with the tab
                // showing what the file kept
                if let Some(due) = due {
                    self.begin_open_rebuild(id, &due, &file);
                }
                // a template opens on its sketch
                if template {
                    self.template_opened(id);
                }
                // its parts open in other engines join it
                if assembly {
                    self.join_assembly_engine(id);
                    // a part whose file went, found in Imbrex
                    self.pdm_find_moved();
                }
                // the copy is open: it goes from its folder
                if let Some(copy) = copy {
                    self.recovery_opened(&copy);
                }
                if let Some(r) = &recovered {
                    self.recovered_part(id);
                    // what it is in the PDM: its own file's, not the
                    // autosave's it was read from
                    if let Some(f) = &r.file {
                        self.pdm_doc_opened(id, f);
                    }
                }
            }
            FileReply::Imported { tree, path } => self.apply_import(*tree, path),
            FileReply::OpenedDrawing {
                info,
                sections,
                path,
                recovered,
            } => {
                // closed while it was read: nothing (the
                // engine's document is closed already); a file shown as a
                // part that holds a drawing: its part's tab from the click
                // becomes a drawing's, which the drawing takes the place of,
                // shown if that one was
                if recovered.is_none() {
                    if self.take_closed_opening(&path) {
                        return;
                    }
                    if let Some(i) = self.opening_tab(&path) {
                        let was = self.documents[i].id;
                        let shown = self.shown_tab() == Some(crate::windows::TabKey::Part(was));
                        let label = self.documents[i].state.label.clone();
                        self.drop_opening_tab(i);
                        let index = self.push_drawing_tab(Opening::Reading(path.clone()), label);
                        if shown {
                            self.show_drawing(index);
                        }
                    }
                }
                let n = self.drawings.len();
                let copy = recovered.is_some().then(|| path.clone());
                if info.partly_read {
                    let name = recovered
                        .as_ref()
                        .map_or_else(|| file_name(&path), |r| r.label.clone());
                    let (title, detail) = partly_read_note(&name);
                    self.toast(false, title, Some(detail), None);
                }
                self.apply_drawing_file(info, sections, path, recovered.is_some());
                if let Some(copy) = copy {
                    self.recovery_opened(&copy);
                }
                if let Some(r) = recovered
                    && self.drawings.len() > n
                {
                    self.recovered_drawing(&r);
                }
            }
            FileReply::Autosaved {
                target,
                entry,
                marker,
            } => self.autosaved(target, entry, marker),
            FileReply::AutosaveFailed { message, raw } => self.autosave_failed(None, message, raw),
            FileReply::Reopened { old, tree, changed } => {
                let (new, assembly) = (tree.id, tree.assembly.is_some());
                self.reopened(old, *tree, changed);
                // reopened after its parts (an engine's restart, the PDM's
                // new versions): it joins their engine
                if assembly {
                    self.join_assembly_engine(new);
                }
            }
            FileReply::NotRestarted { failure } => self.not_restarted(&failure),
            FileReply::Exported { result } => self.exported(result),
            FileReply::ExportAsks { path, exists } => self.export_asks(path, exists),
            FileReply::CopySaved {
                path,
                kind,
                failed,
                of_item,
            } => {
                self.files.copied = Some((path.clone(), failed.clone()));
                match failed {
                    Some(why) => self.say_status(words::the_copy_was_not_saved_why(why), true),
                    None => {
                        self.remember_recent(&path, kind);
                        let file = file_name(&path);
                        self.say_status(
                            if of_item {
                                words::saved_a_copy_as_path_this(&file)
                            } else {
                                words::saved_a_copy_as_path(&file)
                            },
                            false,
                        )
                    }
                }
            }
            FileReply::ExportFailed { message } => self.export_failed(message),
            FileReply::RecoverFailed {
                copy,
                label,
                message,
                raw,
            } => self.recover_failed(copy, label, message, raw),
            FileReply::RecoveryDone => self.recovery_done(),
            FileReply::OpenFailed {
                path,
                message,
                gone,
            } => {
                if gone {
                    self.forget_recent(&path);
                }
                self.pdm_open_failed(&path);
                // its tab from the click goes; one closed
                // already wanted nothing more of it
                self.drop_opening(&path);
                if self.take_closed_opening(&path) {
                    log::info!("{} could not be opened: {message}", file_name(&path));
                    return;
                }
                self.toast(
                    false,
                    words::path_could_not_be_opened(&file_name(&path)),
                    Some(message.clone().into()),
                    None,
                );
                self.say_status(
                    words::path_could_not_be_opened_message(message, &file_name(&path)),
                    true,
                );
            }
            FileReply::Saved {
                target,
                info,
                tree,
                then,
                sketch,
            } => self.saved(target, info, tree.map(|t| *t), then, sketch),
            FileReply::SaveFailed {
                target,
                message,
                then,
            } => {
                match target {
                    Target::Part(id) => {
                        self.pdm_save_failed(id);
                        self.virtual_not_saved(id);
                    }
                    Target::Drawing(id) => self.pdm_save_failed(crate::pdm_docs::drawing_doc(id)),
                }
                let what = self.target_name(target);
                if then == Then::Quit {
                    self.files.quitting = None;
                }
                self.toast(
                    false,
                    words::what_was_not_saved(&what),
                    Some(message.clone().into()),
                    None,
                );
                // why, as the engine's adapter words it:
                // "Part1 was not saved: the folder ~/Parts is read-only"
                self.say_status(
                    words::what_was_not_saved_message(
                        &(cad_kernel::written::clause(&message.render())),
                        &what,
                    ),
                    true,
                );
            }
        }
    }

    // ------------------------------------------------------------ formats

    /// Why `path` is not taken where a file of the app's own is asked for: one
    /// of FreeCAD's, which only opens as a new part; none for any other file
    /// (the engine's to say).
    pub fn takes_not(&self, path: &Path) -> Option<cad_words::Text> {
        is_freecad(path).then(|| freecad_words(path))
    }

    /// Why a save of `target` to `path` is refused: a name of FreeCAD's
    /// files, as the engine refuses it (a name with no extension
    /// takes the engine's, [`with_extension`]).
    fn saves_not(&self, target: Target, path: &Path) -> Option<cad_words::Text> {
        is_freecad(path).then(|| saves_not_words(path, self.target_kind(target)))
    }

    /// The recent files.
    pub fn recent_files(&self) -> impl Iterator<Item = &RecentFile> {
        self.settings.recent.iter()
    }

    /// The start page's Recent: the files this engine opens and, while
    /// the PDM is on, the items opened from it whose summaries are here
    /// (`pdm_recent_needs` reads the rest), most recent first.
    pub fn recent_listed(&self) -> Vec<Recent<'_>> {
        let p = &self.pdm;
        let ps = &self.settings.pdm;
        let items = ps
            .recent
            .iter()
            .filter(|_| p.on())
            .filter_map(|i| Some((ps.recent_at.get(i).copied().unwrap_or(0), p.summary(*i)?)));
        merge_recent(self.recent_files(), items, RECENT_MAX)
    }

    // -------------------------------------------------------------- save

    /// What kind of document a target is ([`KIND_PART`], [`KIND_ASSEMBLY`],
    /// [`KIND_DRAWING`]): the extension its files take.
    pub fn target_kind(&self, target: Target) -> &'static str {
        match target {
            Target::Part(id) => self
                .documents
                .iter()
                .find(|d| d.id == id)
                .map_or(KIND_PART, |d| kind_of(&d.state)),
            Target::Drawing(_) => KIND_DRAWING,
        }
    }

    /// The name a target goes by: its file's, or its label until saved.
    pub fn target_name(&self, target: Target) -> String {
        match target {
            Target::Part(id) => self
                .documents
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.state.label.clone())
                .unwrap_or_default(),
            Target::Drawing(id) => self
                .drawings
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.label().to_owned())
                .unwrap_or_default(),
        }
    }

    /// Where a target is, beside its name in the quit question: its
    /// version when it is an item's file in the PDM, whose folders are
    /// ids, else its folder.
    pub fn target_place(&self, target: Target) -> Place {
        let doc = match target {
            Target::Part(id) => id,
            Target::Drawing(id) => crate::pdm_docs::drawing_doc(id),
        };
        if let Some(r) = self.pdm_revision(doc) {
            return Place::Version {
                branch: None,
                version: r.label,
            };
        }
        if let Some(n) = self.pdm_number(doc) {
            return Place::Version {
                branch: self.pdm_carried_on(doc),
                version: format!("v{n}"),
            };
        }
        Place::Folder(match self.target_path(target) {
            Some(p) => self.file_place(&p),
            None => words::NOT_SAVED_YET.text().into(),
        })
    }

    /// A file's folder as the user reads it; `PDM` for one in
    /// the PDM's folders, whose folders are ids (read before the PDM
    /// says the version, or signed out: the recovery question at launch).
    pub fn file_place(&self, path: &Path) -> String {
        if self.pdm_owns(path) {
            return pdm!().into();
        }
        if cad_core::assembly::kept_inside(path) {
            return cad_words::ui::virtual_docs::VIRTUAL.text().into();
        }
        path.parent()
            .map(crate::file_views::home_relative)
            .unwrap_or_default()
    }

    /// Refuses a Save As the user points into the PDM's own folders
    /// (`pdm_owns`), but to a document's own file,
    /// which is Save. The PDM's own saves there (a working copy, an
    /// item's first) do not come through here.
    fn save_into_pdm_refused(&self, target: Target, path: &Path) -> Option<cad_words::Text> {
        let path = with_extension(&absolute(path.to_owned()), self.target_kind(target));
        if !self.pdm_owns(&path)
            || self
                .target_path(target)
                .is_some_and(|own| same_path(&own, &path))
        {
            return None;
        }
        Some(words::ONLY_IMBREX_WRITES_IN_THAT_FOLDER.into())
    }

    /// Refuses a Save As onto the file of another document open in a tab: the two would write over each other. Its own file
    /// is Save.
    pub(crate) fn save_onto_open_refused(
        &self,
        target: Target,
        path: &Path,
    ) -> Option<cad_words::Text> {
        let path = with_extension(&absolute(path.to_owned()), self.target_kind(target));
        let parts = self
            .documents
            .iter()
            .filter(|d| target != Target::Part(d.id))
            .filter_map(|d| d.state.path.as_deref());
        let drawings = self
            .drawings
            .iter()
            .filter(|d| target != Target::Drawing(d.id))
            .filter_map(|d| d.path.as_deref());
        parts
            .chain(drawings)
            .any(|p| same_path(p, &path))
            .then(|| words::path_is_open_in_another_tab(&file_name(&path)))
    }

    /// Whether a save of `target` to `path` (`None`: where it is) would
    /// write over its own file that another program or another copy of the app
    /// wrote since it was opened or last saved. The PDM's
    /// folders are the PDM's to keep.
    fn changed_on_disk(&self, target: Target, path: Option<&Path>) -> Option<Over> {
        let own = self.target_path(target)?;
        if path.is_some_and(|p| !same_path(p, &own)) || self.pdm_owns(&own) {
            return None;
        }
        let disk = match target {
            Target::Part(id) => self.doc(id)?.on_disk.as_ref(),
            Target::Drawing(id) => self.drawings.iter().find(|d| d.id == id)?.on_disk.as_ref(),
        }?;
        disk.changed(&own).then(|| Over::Changed {
            path: own,
            saved: disk.saved,
        })
    }

    /// `file.replace_answer {"answer": "replace" | "save_as" | "cancel"}`:
    /// the question before writing over a file answered.
    /// Replace writes as asked; Save As… asks where; Cancel writes
    /// nothing, and a close or quit waiting on the save waits no more.
    fn replace_answer(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(q) = self.files.replace.take() else {
            return Ok(());
        };
        let answer = args
            .get("answer")
            .and_then(Value::as_str)
            .unwrap_or("cancel");
        match (answer, q.writing) {
            ("replace", Writing::PartExport { path }) => {
                self.export_run(&json!({ "path": path, "replace": true }))
            }
            ("replace", Writing::DrawingExport { drawing, path }) => {
                self.drawing_export_again(drawing, path, true)
            }
            (
                "replace",
                Writing::Save {
                    target,
                    path,
                    as_new,
                    then,
                },
            ) => self.save_target_over(target, path, as_new, then, true),
            ("save_as", Writing::PartExport { .. }) => self.export_run(&json!({ "save_as": true })),
            ("save_as", Writing::DrawingExport { drawing, .. }) => {
                self.drawing_export_save_as(drawing)
            }
            ("save_as", Writing::Save { target, then, .. }) => {
                let r = self.ask_save_as(target, then);
                if r.is_err() {
                    self.save_cancelled(target, then);
                }
                r
            }
            (_, Writing::Save { target, then, .. }) => {
                self.save_cancelled(target, then);
                self.say_status(
                    words::target_was_not_saved(&self.target_name(target)),
                    false,
                );
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// `debug.touch_file {"path"}`: a scratch file written by "another
    /// program" (its time moved on), for a script to see a save notice it. Only under the temporary folder.
    fn harness_touch_file(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let path = args
            .get("path")
            .and_then(Value::as_str)
            .map(|p| absolute(PathBuf::from(p)))
            .ok_or(cad_words::Text::from(words::DEBUG_TOUCH_FILE_NEEDS_A_PATH))?;
        if !is_scratch(&path) {
            return Err(words::path_is_not_a_scratch_file(&path.display()));
        }
        let file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .map_err(|e| cad_words::Text::verbatim(format!("{}: {e}", path.display())))?;
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(2);
        file.set_modified(later)
            .map_err(|e| cad_words::Text::verbatim(e.to_string()))
    }

    /// Where a dialog that writes starts: `dir`, else the last folder,
    /// else Documents, never one of the PDM's own folders.
    pub(crate) fn writable_dir(&self, dir: Option<PathBuf>) -> PathBuf {
        dir.filter(|d| !self.pdm_owns(d))
            .or_else(|| self.files.last_dir.clone().filter(|d| !self.pdm_owns(d)))
            .unwrap_or_else(documents_dir)
    }

    fn target_path(&self, target: Target) -> Option<PathBuf> {
        match target {
            Target::Part(id) => self
                .documents
                .iter()
                .find(|d| d.id == id)
                .and_then(|d| d.state.path.clone()),
            Target::Drawing(id) => self
                .drawings
                .iter()
                .find(|d| d.id == id)
                .and_then(|d| d.path.clone()),
        }
    }

    /// Whether a part has a tool open that keeps it from saving now: a
    /// feature tool or the Mate tool previewing, whose half-built feature
    /// or mate is no part of the document yet and cannot be left out of
    /// the file. A sketch open does not: the part saves with it as drawn
    /// so far.
    pub(crate) fn tool_open(d: &OpenDocument) -> bool {
        d.feature_tool.is_some()
            || d.assembly
                .as_ref()
                .and_then(|v| v.mate.as_ref())
                .is_some_and(|t| t.session)
    }

    /// Why `target` cannot be saved now, said before any Save As panel.
    fn save_blocked(&self, target: Target) -> Option<cad_words::Text> {
        match target {
            Target::Part(id) => self
                .documents
                .iter()
                .find(|d| d.id == id)
                .filter(|d| Self::tool_open(d))
                .map(|_| crate::app_state::FINISH_FIRST.into()),
            Target::Drawing(_) => None,
        }
    }

    /// The tab closes or the app quits: a tool open on the part is
    /// cancelled first, as leaving would, and the part saves as it was
    /// before it. Its tab shows, the tools being the
    /// showing part's.
    pub(crate) fn end_tool_to_leave(&mut self, target: Target) {
        let Target::Part(id) = target else { return };
        let Some(i) = self.documents.iter().position(|d| d.id == id) else {
            return;
        };
        if !Self::tool_open(&self.documents[i]) {
            return;
        }
        self.show_part(i);
        if self.documents[i].feature_tool.is_some() {
            self.feature_cancel();
        }
        if Self::tool_open(&self.documents[i]) {
            self.mate_close(id, false);
        }
    }

    /// Save (`as_new`: Save As) of a part or drawing; with no path where
    /// one is needed, the Save As dialog. What keeps it from saving is
    /// said first, before any dialog.
    pub(crate) fn save_target(
        &mut self,
        target: Target,
        path: Option<PathBuf>,
        as_new: bool,
        then: Then,
    ) -> Result<(), cad_words::Text> {
        self.save_target_over(target, path, as_new, then, false)
    }

    /// [`Self::save_target`]; `replace`: the question was answered Replace,
    /// so its own file is written over though it changed on disk.
    pub(crate) fn save_target_over(
        &mut self,
        target: Target,
        path: Option<PathBuf>,
        as_new: bool,
        then: Then,
        replace: bool,
    ) -> Result<(), cad_words::Text> {
        if then != Then::Nothing {
            self.end_tool_to_leave(target);
        }
        if let Some(why) = self.save_blocked(target) {
            return Err(why);
        }
        // a sheet template's own tab writes its own file, or the PDM's
        // next revision: no Save As, no engine
        if let Target::Drawing(id) = target
            && self
                .drawings
                .iter()
                .any(|d| d.id == id && d.template.is_some())
        {
            // Save As: a copy, named in New Sheet Template's dialog
            if as_new && path.is_none() {
                return self.open_template_save_as(id);
            }
            return self.save_drawing(id, path, as_new, then);
        }
        // a drawing's parts never saved come first, before its own Save As
        if let Target::Drawing(id) = target
            && self.drawing_waits_for_a_part(id)
        {
            return self.save_drawing(
                id,
                path.map(|p| with_extension(&p, KIND_DRAWING)),
                as_new,
                then,
            );
        }
        // a virtual one is saved into its assembly, which is then saved; Save As gives it a file of its own. One whose
        // assembly is not open has only that
        let current = self.target_path(target);
        let mut as_new = as_new;
        if let Target::Part(id) = target
            && current
                .as_deref()
                .is_some_and(cad_core::assembly::kept_inside)
        {
            if !as_new
                && path.is_none()
                && let Some(r) = self.save_virtual(id)
            {
                return r;
            }
            as_new = true;
        }
        let kind = self.target_kind(target);
        let path = match (path, current) {
            (Some(p), _) => Some(with_extension(&p, kind)),
            // Save: where it is
            (None, Some(_)) if !as_new => None,
            (None, _) => return self.ask_save_as(target, then),
        };
        // its file written since by someone else: asked first
        if !replace && let Some(over) = self.changed_on_disk(target, path.as_deref()) {
            self.say_status(
                words::target_changed_on_disk(&self.target_name(target)),
                false,
            );
            self.files.replace = Some(ReplaceQuestion {
                over,
                writing: Writing::Save {
                    target,
                    path,
                    as_new,
                    then,
                },
            });
            return Ok(());
        }
        // an assembly's own changes and those in its virtual ones' tabs: they
        // go first, as its file is made of them
        let (path, as_new, then) = match target {
            Target::Part(id) => {
                let save = crate::virtual_docs::Next::Save {
                    path,
                    as_new,
                    then,
                    replace,
                };
                match self.keep_first(id, save)? {
                    Some(crate::virtual_docs::Next::Save {
                        path, as_new, then, ..
                    }) => (path, as_new, then),
                    _ => return Ok(()),
                }
            }
            Target::Drawing(_) => (path, as_new, then),
        };
        match target {
            Target::Part(id) => {
                // an algorithmic part's script as typed runs first, on the
                // same lane: what is saved is what shows
                if self
                    .doc(id)
                    .is_some_and(|d| d.script.edited() && d.script.running.is_none())
                {
                    self.run_script(id)?;
                }
                self.virtual_leaves(id);
                self.save_part(id, path, as_new, then)
            }
            Target::Drawing(id) => self.save_drawing(id, path, as_new, then),
        }
    }

    /// The Save As dialog for `target` (or, where none can show, the
    /// error a script reads).
    pub(crate) fn ask_save_as(
        &mut self,
        target: Target,
        then: Then,
    ) -> Result<(), cad_words::Text> {
        if !self.files.native {
            return Err(words::SAVE_AS_NEEDS_A_PATH_HERE.into());
        }
        let dir = self.writable_dir(match target {
            Target::Drawing(id) => self.drawing_dir(id),
            // a part from a STEP file: beside it
            Target::Part(id) => self
                .doc(id)
                // a virtual one: beside its assembly
                .and_then(|d| match crate::virtual_docs::is_virtual(d) {
                    true => self.virtual_in(d)?.state.path.clone(),
                    false => d.state.path.clone(),
                })
                .or_else(|| {
                    self.documents
                        .iter()
                        .find(|d| d.id == id)
                        .and_then(|d| d.imported_from.clone())
                })
                .and_then(|p| p.parent().map(Path::to_owned)),
        });
        let name = document_name(&self.target_name(target), self.target_kind(target));
        self.files.dialogs.push(FileDialog::SaveAs {
            target: target.args(self),
            dir,
            name,
            then,
        });
        Ok(())
    }

    /// The app's sections for a part (the module's table).
    pub(crate) fn part_sections(&self, d: &OpenDocument) -> BTreeMap<String, Value> {
        let mut data = BTreeMap::new();
        data.insert(
            section::FILE.to_owned(),
            json!(FileSection {
                kind: kind_of(&d.state).into(),
                version: FILE_VERSION,
            }),
        );
        data.insert(section::VIEW.to_owned(), json!(PartView::of(d)));
        data.insert(
            section::MATERIALS.to_owned(),
            json!(used_materials(d, &d.library)),
        );
        let mut own = d.own_looks.clone();
        own.take_all(&d.own_in_library);
        if !own.is_empty() {
            data.insert(section::OWN_LOOKS.to_owned(), json!(own));
        }
        // a part's display states, or an assembly's
        data.insert(section::DISPLAY_STATES.to_owned(), json!(d.display));
        // the groups, and the bodies' order without any
        if !d.groups.is_unset() {
            data.insert(section::GROUPS.to_owned(), json!(d.groups));
        }
        if !d.folders.is_empty() {
            data.insert(section::FOLDERS.to_owned(), json!(d.folders));
        }
        data.insert(section::UNITS.to_owned(), json!(d.units));
        // its reference images and their pictures; none,
        // taken out of a file that had them
        if d.state.part.is_some() && d.state.algo.is_none() {
            for (key, value) in AppState::ref_image_sections(d) {
                data.insert(key.to_owned(), value);
            }
        }
        // its kept sections, a part's or an assembly's;
        // none, taken out of a file that had them
        if d.state.algo.is_none() {
            let (key, value) = AppState::section_views_data(d);
            data.insert(key.to_owned(), value);
        }
        if d.state.assembly.is_some() {
            let (key, value) = AppState::exploded_data(d);
            data.insert(key.to_owned(), value);
        }
        if let Some(tabs) = self.ext_section(d.id) {
            data.insert(section::EXTENSIONS.to_owned(), tabs);
        }
        // the PDM's: the part number and description, versioned with it,
        // the model's own: an app from before reads them
        if let Some(p) = self.pdm_props(d.id).filter(|p| p != &Default::default()) {
            data.insert(crate::pdm_docs::SECTION.to_owned(), json!(p));
        }
        data
    }

    /// `as_new`: Save As, whose file is a new document once the part had
    /// one (a new uid).
    /// A copy of part or assembly `id` written to `to`, the document left as
    /// it is: its file, its name, what is unsaved in it. A new document id in
    /// the copy, so Imbrex never takes it for the original.
    /// `of_item`: Save As of an Imbrex item's document out of the cache, a
    /// script's Save a Copy otherwise.
    fn save_part_copy(
        &mut self,
        id: DocId,
        to: PathBuf,
        of_item: bool,
    ) -> Result<(), cad_words::Text> {
        if let Some(why) = self.save_blocked(Target::Part(id)) {
            return Err(why);
        }
        let Some(d) = self.documents.iter().find(|d| d.id == id) else {
            return Err(words::THAT_PART_IS_NOT_OPEN.into());
        };
        // a mate previewed holds a step open the engine will not save
        // through
        if self.mate_previewing(id) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        let kind = kind_of(&d.state);
        let params = SaveParams {
            doc: id,
            path: Some(to.clone()),
            copy: true,
            keep_name: false,
            uid: Some(uuid::Uuid::now_v7().to_string()),
            data: self.part_sections(d),
        };
        self.say_status(words::saving_a_copy_as_to(&file_name(&to)), false);
        self.worker.submit_as(
            // the status bar says it; Quit waits for it
            Task::Saving(None),
            move |k| {
                let failed = block(k.doc_save_with(params)).err().map(|e| human_text(&e));
                KernelReply::Files(FileReply::CopySaved {
                    path: to,
                    kind,
                    failed,
                    of_item,
                })
            },
        );
        Ok(())
    }

    pub(crate) fn save_part(
        &mut self,
        id: DocId,
        path: Option<PathBuf>,
        as_new: bool,
        then: Then,
    ) -> Result<(), cad_words::Text> {
        // Save As of an item's document out of the cache: a copy, the tab
        // staying what it is (its file, its link, its name, what is unsaved
        // in it); a committed version may be copied so too
        let copy_out =
            self.pdm_link(id).is_some() && path.as_deref().is_some_and(|p| !self.pdm_in_cache(p));
        // a committed version never changes
        if !copy_out && let Some(why) = self.pdm_save_refused(id) {
            return Err(why);
        }
        // a working copy saves where it is, its name kept (every item's
        // file is `item.vola`, or `item.vola` of the app's engine;
        // its name is its title)
        let keep_name = path
            .as_deref()
            .or(self.pdm_save_path(id).as_deref())
            .is_some_and(|p| self.pdm_in_cache(p));
        let path = path.or_else(|| self.pdm_save_path(id));
        // one saved into its assembly is where it is
        let own = path.is_none() && self.doc(id).is_some_and(crate::virtual_docs::is_virtual);
        let keep_name = keep_name || own;
        if let Some(why) = self.save_blocked(Target::Part(id)) {
            return Err(why);
        }
        let Some(d) = self.documents.iter().find(|d| d.id == id) else {
            return Err(words::THAT_PART_IS_NOT_OPEN.into());
        };
        // a mate previewed holds a step open the engine will not save
        // through: said here, not in its words
        if self.mate_previewing(id) {
            return Err(crate::app_state::FINISH_FIRST.into());
        }
        // a sketch open saves as drawn so far, the edit going on: the
        // engine writes the document as it is
        let sketch = SketchSaved::of(d);
        let mut data = self.part_sections(d);
        if keep_name {
            // its name in the file: an item's file is `item.*`
            if let (Some(name), Some(file)) = (
                match own {
                    true => Some(d.state.label.clone()),
                    false => self.pdm_title(id),
                },
                data.get_mut(section::FILE).and_then(Value::as_object_mut),
            ) {
                file.insert("name".into(), json!(name));
            }
        }
        // a new document's uid: Save As of a part that had a file, or a
        // copy out of Imbrex, so Imbrex never takes it for the original
        if copy_out {
            return self.save_part_copy(id, path.unwrap_or_default(), true);
        }
        let new_uid = (as_new && d.state.path.is_some()).then(|| uuid::Uuid::now_v7().to_string());
        let params = SaveParams {
            doc: id,
            path: path.clone(),
            copy: false,
            keep_name,
            uid: new_uid,
            data,
        };
        let shown = if keep_name {
            d.state.label.clone()
        } else {
            path.as_deref()
                .map(file_name)
                .or_else(|| d.state.path.as_deref().map(file_name))
                .unwrap_or_else(|| d.state.label.clone())
        };
        self.say_status(words::saving_shown(&shown), false);
        let target = Target::Part(id);
        // the status bar says it and the tab's dot turns: nothing holds the
        // app for it, Quit waiting for it
        self.worker.submit_as(Task::Saving(Some(target)), move |k| {
            let saved = block(async {
                let info = k.doc_save_with(params).await?;
                let tree = k.doc_tree(id).await?;
                Ok::<_, cad_kernel::KernelError>((info, tree))
            });
            KernelReply::Files(match saved {
                Ok((info, tree)) => FileReply::Saved {
                    target,
                    info,
                    tree: Some(Box::new(tree)),
                    then,
                    sketch,
                },
                Err(e) => FileReply::SaveFailed {
                    target,
                    message: human_text(&e),
                    then,
                },
            })
        });
        Ok(())
    }

    fn saved(
        &mut self,
        target: Target,
        info: DocInfo,
        tree: Option<DocumentState>,
        then: Then,
        sketch: Option<SketchSaved>,
    ) {
        let path = info.path.clone();
        match target {
            Target::Part(id) => {
                if let Some(d) = self.documents.iter_mut().find(|d| d.id == id) {
                    match tree {
                        // with a sketch open the part stays as the session
                        // shows it: the engine's tree mid-edit lists the
                        // edit as done (its undo step) and the sketch new
                        Some(tree) if sketch.is_none() || d.session().is_none() => {
                            crate::assembly_state::keep_meshes(d, &tree);
                            d.state = tree;
                        }
                        _ => {
                            // named after a new file, its part with it
                            if d.state.label != info.label
                                && let Some(p) = d.state.part.as_mut()
                            {
                                p.label = info.label.clone();
                            }
                            d.state.label = info.label.clone();
                            d.state.path = info.path.clone();
                            d.state.uid = info.uid.clone();
                        }
                    }
                    d.saved = SavedMark::of(d);
                    d.wrote_file = true;
                    // what the sketch was when saved: drawn since is unsaved
                    d.saved.sketch = sketch.filter(|_| d.session().is_some());
                    // its file as written, to notice another's write
                    d.on_disk = d.state.path.as_deref().and_then(|p| OnDisk::read(p, true));
                }
                // what an assembly shows of a sub-assembly the save wrote is
                // under its file now
                if self.doc(id).is_some_and(|d| d.state.assembly.is_some()) {
                    self.refresh_linked_all();
                }
                // drawings of the part find it by its file now
                self.drawings_part_saved(id);
                // a configuration it does not show changed and saved: the
                // assemblies using it take it again, as only a change of the
                // one it shows sends it
                let apart: Vec<DocId> = self
                    .documents
                    .iter()
                    .filter(|a| a.state.assembly.is_some())
                    .map(|a| a.id)
                    .filter(|a| !self.configurations_drawn_apart(*a).is_empty())
                    .collect();
                if !apart.is_empty() && self.doc(id).is_some_and(|d| d.configurations().len() > 1) {
                    self.assemblies_part_changed_among(id, Some(&apart));
                }
                // an assembly waiting for its file inserts it now
                if let Some(asm) = self.files.insert_after.remove(&id)
                    && let Some(i) = self.part_index(id)
                    && let Err(e) = self.insert_component(asm, &serde_json::json!({ "part": i }))
                {
                    self.say_status(e, true);
                }
                self.ext_saved(id);
            }
            Target::Drawing(id) => self.drawing_saved(id, &info),
        }
        if let (Some(p), Target::Part(id)) = (&path, target)
            && cad_core::assembly::kept_inside(p)
            && let Some(d) = self.doc(id)
            && let Some(a) = self.virtual_in(d)
        {
            self.say_status(
                cad_words::ui::virtual_docs::kept_in(&a.state.label, &d.state.label),
                false,
            );
        } else if let Some(p) = &path
            && self.pdm_in_cache(p)
        {
            // the PDM's: its name, not its file's (`item.vola`)
            self.say_status(words::saved_target(&self.target_name(target)), false);
        } else if let Some(p) = &path {
            let kind = match target {
                Target::Part(id) => self
                    .documents
                    .iter()
                    .find(|d| d.id == id)
                    .map_or(KIND_PART, |d| kind_of(&d.state)),
                Target::Drawing(_) => KIND_DRAWING,
            };
            self.remember_recent(p, kind);
            self.files.last_dir = p.parent().map(Path::to_owned);
            // Recent's picture of it as saved
            let doc = match target {
                Target::Part(id) => id,
                Target::Drawing(id) => crate::pdm_docs::drawing_doc(id),
            };
            self.recent_picture_draw(doc, &p.clone());
            self.say_status(words::saved_p(&file_name(p)), false);
        }
        // what waited for the save (a commit) goes on
        match target {
            Target::Part(id) => {
                self.pdm_saved(id);
                self.virtual_saved(id);
            }
            Target::Drawing(id) => self.pdm_saved(crate::pdm_docs::drawing_doc(id)),
        }
        match then {
            Then::Nothing => {}
            Then::Close => {
                let r = match target {
                    Target::Part(id) => self.run_close(json!({ "doc": id.0, "force": true })),
                    Target::Drawing(id) => match self.drawings.iter().position(|d| d.id == id) {
                        Some(i) => self.run_close(json!({ "drawing": i, "force": true })),
                        None => Ok(()),
                    },
                };
                if let Err(e) = r {
                    self.say_status(e, true);
                }
            }
            Then::Quit => self.continue_quit(),
        }
    }

    pub(crate) fn run_close(&mut self, args: Value) -> Result<(), cad_words::Text> {
        use cad_commands::CommandHandler;
        let id = self
            .commands
            .get("file.close")
            .map(|s| s.id)
            .ok_or(cad_words::Text::from(words::NO_CLOSE))?;
        self.execute(id, args)
    }

    pub(crate) fn save_cancelled(&mut self, target: Target, then: Then) {
        // a drawing waiting for this part's first save waits no more, nor
        // an Add or Commit waiting for either (it never fired later, on
        // another save)
        let then = match target {
            Target::Part(doc) => {
                // an insert waiting for it waits no more
                self.files.insert_after.remove(&doc);
                self.pdm_save_failed(doc);
                self.virtual_not_saved(doc);
                match self.files.after_part.remove(&doc) {
                    Some((drawing, _, _, waiting)) => {
                        let d = crate::pdm_docs::drawing_doc(drawing);
                        if self.pdm.docs.committing.contains(&d) {
                            self.pdm_save_failed(d);
                            self.say_status(words::NOT_SENT_TO_IMBREX_ITS_PART, true);
                        }
                        waiting
                    }
                    None => then,
                }
            }
            Target::Drawing(id) => {
                self.pdm_save_failed(crate::pdm_docs::drawing_doc(id));
                then
            }
        };
        match then {
            Then::Quit => self.files.quitting = None,
            Then::Close => {
                self.confirm_close = None;
                self.confirm_close_drawing = None;
            }
            Then::Nothing => {}
        }
    }

    // ------------------------------------------------------------ unsaved

    /// The open parts and sub-assemblies the assembly `asm` uses, at any
    /// depth, that have changes their files lack, in tab order: by their file, else their uid (versions share a uid,
    /// so the file first, as `assemblies_part_changed` finds them).
    pub fn changed_parts_of(&self, asm: DocId) -> Vec<DocId> {
        let Some(a) = self.doc(asm).and_then(|d| d.state.assembly.as_ref()) else {
            return vec![];
        };
        self.documents
            .iter()
            .filter(|d| d.id != asm && (d.state.part.is_some() || d.state.assembly.is_some()))
            .filter(|d| {
                a.components.iter().any(|c| {
                    c.reaches(
                        &|l| match (&d.state.path, &l.path) {
                            (Some(a), Some(b)) => a == b,
                            _ => d.state.uid.is_some() && l.uid == d.state.uid,
                        },
                        &|_| false,
                    )
                })
            })
            // a virtual one goes with the assembly it is in, never asked about
            .filter(|d| !crate::virtual_docs::is_virtual(d) && self.has_unsaved_work(d))
            .map(|d| d.id)
            .collect()
    }

    /// The unsaved assemblies open that use part `part`, by name: what the
    /// quit question says beside it.
    pub fn assemblies_using(&self, part: DocId) -> Vec<String> {
        self.documents
            .iter()
            .filter(|d| d.state.assembly.is_some() && self.has_unsaved_work(d))
            .filter(|d| self.changed_parts_of(d.id).contains(&part))
            .map(|d| d.state.label.clone())
            .collect()
    }

    /// Whether a part has changes its file does not: an edit since it was
    /// last saved or opened (its undo history moved), something hidden or
    /// shown, or a sketch open with something drawn, moved or related in
    /// it since it opened or since a save made with it open. A sketch only opened and looked at changes
    /// nothing, as a feature tool running does not.
    pub fn part_unsaved(d: &OpenDocument) -> bool {
        // what shows is display-only in a part: Hide and Show, the display state showing, the
        // planes and their sizes are no change to save, in a file as in
        // the PDM
        if d.state.assembly.is_none() {
            return Self::part_model_unsaved(d);
        }
        if d.session().is_some_and(|s| s.changed)
            && d.saved.sketch.is_none_or(|m| m.edits != d.sketch_edits)
        {
            return true;
        }
        if !d.saved.settled() {
            return false;
        }
        let now = SavedMark::of(d);
        d.saved.moved(d, |_| true) || now.view != d.saved.view
    }

    /// [`Self::part_unsaved`] without what only shows, which in a part
    /// the PDM holds is display-only: what is
    /// hidden or shown, the planes and their sizes, and their steps of the
    /// part's Undo ([`crate::part_state::SHOWN_STEPS`]). What is left is a change to the part
    /// itself.
    pub fn part_model_unsaved(d: &OpenDocument) -> bool {
        // an algorithmic part's file is its script alone
        // what is typed and not run is unsaved too: Save
        // runs it first
        if let Some(algo) = &d.state.algo {
            // a merge under way is no change until it is finished: the script shown is the merge's
            let merge = d.merging.as_ref().and_then(|m| m.code.as_ref());
            let now = merge.map_or(&algo.script, |c| &c.before);
            return d.saved.settled()
                && (d.script.edited() || d.saved.script.as_ref() != Some(now));
        }
        if d.session().is_some_and(|s| s.changed)
            && d.saved.sketch.is_none_or(|m| m.edits != d.sketch_edits)
        {
            return true;
        }
        d.saved.moved(d, |s| !crate::part_state::is_shown_step(s))
    }

    /// Whether every change since the save has been undone. `less` steps, the
    /// newest, are left out.
    pub(crate) fn undone_to_saved(d: &OpenDocument, less: usize) -> bool {
        let of = |s: &str| !crate::part_state::is_shown_step(s);
        if let Some((undo, _)) = &d.saved.history
            && let (Some(names), Some(numbers)) =
                (d.state.undo.get(less..), d.state.undo_steps.get(less..))
            && let (Some(was), Some(is)) = (
                step_at(undo, &d.saved.steps, of),
                step_at(names, numbers, of),
            )
        {
            return was == is;
        }
        let steps = |v: &[String]| -> Vec<String> {
            v.iter()
                .filter(|x| !crate::part_state::is_shown_step(x))
                .cloned()
                .collect()
        };
        d.saved.history.as_ref().is_some_and(|(undo, _)| {
            steps(undo) == steps(d.state.undo.get(less..).unwrap_or_default())
        })
    }

    /// Whether an assembly's only changes since its last save are to what shows
    /// (its Hide and Show steps): worth saving so it reopens
    /// as it was left, and nothing the PDM commits.
    pub fn only_shown_changed(d: &OpenDocument) -> bool {
        use cad_core::assembly::is_view_step;
        d.state.assembly.is_some() && d.saved.settled() && !d.saved.moved(d, |s| !is_view_step(s))
    }

    /// Settles the saved mark of documents that just appeared (a new part,
    /// a showcase with its history): as they are now is as saved.
    pub(crate) fn settle_saved_marks(&mut self) {
        for d in &mut self.documents {
            if !d.saved.settled() {
                d.saved = SavedMark::of(d);
            }
        }
    }

    /// Everything with unsaved changes, parts first, in tab order. One the
    /// Add's tree opened out of sight is not asked about: nobody changed it
    /// but the tree, which saves it as it goes.
    /// Nor is a virtual one, whose assembly is asked about for it.
    pub fn unsaved_targets(&self) -> Vec<Target> {
        let mut out = self.targets_to_copy();
        out.retain(|t| match t {
            Target::Part(id) => self.doc(*id).is_none_or(|d| self.virtual_in(d).is_none()),
            Target::Drawing(_) => true,
        });
        out
    }

    /// What an autosave copies: [`Self::unsaved_targets`], and each virtual
    /// one with changes in its tab by itself.
    pub(crate) fn targets_to_copy(&self) -> Vec<Target> {
        let mut out: Vec<Target> = self
            .documents
            .iter()
            .filter(|d| !d.background && self.has_unsaved_work(d))
            .map(|d| Target::Part(d.id))
            .collect();
        out.extend(
            self.drawings
                .iter()
                .filter(|d| d.modified)
                .map(|d| Target::Drawing(d.id)),
        );
        out
    }

    // --------------------------------------------------------------- quit

    /// `file.quit`: quits, or asks first when anything is unsaved
    /// (Save Modified Documents: Save All, Don't Save,
    /// Cancel). `{"save": true}` saves each in turn, then quits;
    /// `{"discard": true}` quits without saving; `{"cancel": true}`
    /// stays. `{"update": true}` quits as Quit does and installs the update
    /// that is ready (`app_update`).
    fn quit_command(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
        if flag("cancel") {
            self.files.quitting = None;
            // a next Quit asks about outputs again
            self.pdm.queue.quit_ok = false;
            self.updates.after_quit = false;
            return Ok(());
        }
        if flag("discard") {
            self.files.quitting = None;
            self.files.quit_now = true;
            return Ok(());
        }
        if flag("save") {
            // nothing is written without the engine; its autosaves are
            // kept for the next launch instead
            if !self.kernel_status.running() {
                return Err(NOTHING_SAVED.into());
            }
            self.files.quitting = Some(Quitting { saving: true });
            self.continue_quit();
            return Ok(());
        }
        // a Quit begun says whether the update is installed after it: one
        // cancelled before leaves nothing for this one
        self.updates.after_quit = flag("update") && self.update_can_follow();
        // a release's outputs on their way: said first (the PDM)
        if self.pdm_quit_asks() {
            return Ok(());
        }
        // a merge with sides selected, which goes with the app
        if self.merge_asks_quitting() {
            return Ok(());
        }
        // unsaved work, or a run in an extension's tab that quitting
        // stops: asked first
        // a material's field still typed in counts
        let typed = self.pdm.view.field.as_ref();
        if typed.is_some_and(|f| f.key.starts_with("look.")) {
            self.pdm_commit_field();
        }
        if self.unsaved_targets().is_empty()
            && self.look_unsaved().is_none()
            && self.ext_running(None).is_none()
        {
            self.files.quit_now = true;
        } else {
            self.files.quitting = Some(Quitting::default());
        }
        Ok(())
    }

    /// Save All, one document at a time: the next unsaved one saves (its
    /// Save As dialog first if it has no file), and when none is left the
    /// app quits.
    pub(crate) fn continue_quit(&mut self) {
        if !self.files.quitting.as_ref().is_some_and(|q| q.saving) {
            return;
        }
        // a material changed in the Library first; `look_edit_saved` goes on
        // from here, the organisation's once its server has it
        if let Some(e) = self.look_unsaved() {
            if !e.saving {
                self.run("library.save", Value::Null);
            }
            return;
        }
        let Some(next) = self.unsaved_targets().into_iter().next() else {
            self.files.quitting = None;
            self.files.quit_now = true;
            return;
        };
        if let Err(e) = self.save_target(next, None, false, Then::Quit) {
            self.files.quitting = None;
            let what = self.target_name(next);
            self.toast(
                false,
                words::what_was_not_saved(&what),
                Some(e.clone().into()),
                None,
            );
            self.say_status(e, true);
        }
    }

    /// The window is closing: as Quit.
    pub fn window_should_close(&mut self) -> bool {
        let _ = self.quit_command(&Value::Null);
        self.take_quit()
    }

    /// Quit was asked and may go now: a save still out finishes first,
    /// the engine never stopped halfway through a file;
    /// asked again on the next tick until it has.
    pub(crate) fn take_quit(&mut self) -> bool {
        if self.merge_holds_quit() {
            return false;
        }
        if self.files.quit_now && self.worker.every_busy().any(|b| b.saving(None)) {
            return false;
        }
        let quit = std::mem::take(&mut self.files.quit_now) && self.update_leaves();
        if quit {
            self.pdm_keep_opened();
        }
        quit
    }

    /// Whether a save of `target` is out: its tab's dot turns.
    pub fn saving(&self, target: Target) -> bool {
        self.worker.every_busy().any(|b| b.saving(Some(target)))
    }

    // ------------------------------------------------------------- recent

    pub(crate) fn remember_recent(&mut self, path: &Path, kind: &str) {
        // one an assembly keeps in its file opens from it alone
        if cad_core::assembly::kept_inside(path) {
            return;
        }
        // whole, so that it is found from any folder the app starts in
        let p = absolute(path.to_owned());
        self.settings.recent.retain(|r| !r.is(&p));
        self.settings.recent.insert(
            0,
            RecentFile {
                path: p.display().to_string(),
                kind: kind.into(),
                at: crate::pdm_time::now_ms(),
            },
        );
        self.settings.recent.truncate(RECENT_MAX);
        self.save_settings();
    }

    pub(crate) fn forget_recent(&mut self, path: &Path) {
        let p = absolute(path.to_owned());
        let before = self.settings.recent.len();
        self.settings.recent.retain(|r| !r.is(&p));
        if self.settings.recent.len() != before {
            self.save_settings();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::LaunchOptions;
    use cad_brand::{app, pdm};
    use cad_core::document::OriginPlane;
    use cad_core::materials::Library;

    /// A state on the mock, which saves `.vola` alone as the engine does.
    pub(crate) fn state() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        settle(&mut s);
        s
    }

    pub(crate) fn settle(s: &mut AppState) {
        s.settle();
    }

    /// A script's `/tmp/...` is scratch on every system, made absolute as
    /// the harness makes it (on Windows, `\tmp` on the working drive), and
    /// the system's temporary folder is; nothing else is.
    #[test]
    fn scratch_is_tmp_and_the_temporary_folder() {
        assert!(is_scratch(&absolute(PathBuf::from(
            "/tmp/cad-visual/x.vola"
        ))));
        assert!(is_scratch(Path::new("/private/tmp/x")));
        assert!(is_scratch(&std::env::temp_dir().join("x")));
        assert!(!is_scratch(Path::new("/tmpfiles/x")));
        assert!(!is_scratch(Path::new("/home/tmp/x")));
        assert!(
            !is_scratch(&absolute(PathBuf::from("tmp/x"))) || {
                // a working folder that is itself scratch
                is_scratch(&std::env::current_dir().unwrap())
            }
        );
        #[cfg(windows)]
        assert!(is_scratch(Path::new(r"D:\tmp\x")));
    }

    pub(crate) fn run(s: &mut AppState, id: &str, args: Value) -> Result<(), cad_words::Text> {
        use cad_commands::CommandHandler;
        let spec = s.commands.get(id).unwrap().id;
        let r = s.execute(spec, args);
        settle(s);
        r
    }

    /// A folder of its own for a test's files.
    pub(crate) fn scratch(name: &str) -> PathBuf {
        // the clock moves in microseconds here: two tests starting together
        // got one folder (two stores in one), so a count makes each its own
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("cad-ui-{name}-{nanos}-{n}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A sketch made and kept: one undo step.
    fn new_sketch(s: &mut AppState) {
        let top = s
            .active()
            .unwrap()
            .plane_object(OriginPlane::Top)
            .unwrap()
            .to_string();
        run(s, "selection.set", json!({ "object": top })).unwrap();
        run(s, "sketch.new", Value::Null).unwrap();
        run(s, "sketch.exit", Value::Null).unwrap();
    }

    fn unsaved(s: &AppState) -> bool {
        AppState::part_unsaved(s.active().unwrap())
    }

    /// What only shows is no change to the part, and no
    /// change to save in a file of the user's own either: Hide and Show are display-only. A real
    /// change after it still is one.
    #[test]
    fn what_only_shows_is_no_change_to_the_part() {
        let mut s = state();
        let doc = s.active().unwrap().id;
        let top = s
            .active()
            .unwrap()
            .plane_object(OriginPlane::Top)
            .unwrap()
            .to_string();
        run(&mut s, "selection.hide", json!({ "object": top })).unwrap();
        s.settle();
        assert_eq!(s.active().unwrap().state.undo[0], "Hide");
        run(&mut s, "view.toggle_planes", Value::Null).unwrap();
        assert!(!unsaved(&s), "display-only");
        assert!(!s.has_unsaved_work(s.active().unwrap()));
        assert!(!AppState::part_model_unsaved(s.active().unwrap()));
        assert!(s.pdm_undo(doc).is_empty(), "no step to commit");
        new_sketch(&mut s);
        assert!(AppState::part_model_unsaved(s.active().unwrap()));
        assert!(unsaved(&s));
        assert_eq!(s.pdm_undo(doc).len(), 1);
    }

    /// A change undone is no change, whatever Redo holds, and a step made in
    /// place of one undone is one, though it is called the same: the save, the tab's dot and Imbrex's Commit alike.
    #[test]
    fn a_change_undone_is_none_and_another_in_its_place_is_one() {
        let mut s = state();
        let dir = scratch("undone-is-no-change");
        new_sketch(&mut s);
        let doc = s.active().unwrap().id;
        let path = dir.join("Undone.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        assert!(!unsaved(&s));
        let base = s.pdm_undo_base(doc);
        s.pdm.docs.undo_base.insert(doc, base);
        new_sketch(&mut s);
        assert!(unsaved(&s));
        assert!(!s.pdm_at_commit(doc));
        assert_eq!(s.pdm_changes(doc).len(), 1);
        run(&mut s, "edit.undo", Value::Null).unwrap();
        settle(&mut s);
        assert!(!unsaved(&s), "as it was saved");
        assert!(!s.has_unsaved_work(s.active().unwrap()));
        assert!(s.pdm_at_commit(doc), "as it was committed");
        // the saved step undone, and another of its name made
        run(&mut s, "edit.undo", Value::Null).unwrap();
        settle(&mut s);
        assert!(unsaved(&s), "without what the file has");
        new_sketch(&mut s);
        let d = s.active().unwrap();
        assert_eq!(d.state.undo.len(), 1);
        assert!(unsaved(&s), "another sketch than the file's");
        assert!(!s.pdm_at_commit(doc), "another than the version's");
        assert_eq!(s.pdm_changes(doc).len(), 1, "which is what changed");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A sketch opened on the Top plane, left open.
    pub(crate) fn open_sketch(s: &mut AppState) {
        let top = s
            .active()
            .unwrap()
            .plane_object(OriginPlane::Top)
            .unwrap()
            .to_string();
        run(s, "selection.set", json!({ "object": top })).unwrap();
        run(s, "sketch.new", Value::Null).unwrap();
    }

    /// A line drawn in the open sketch, clicked as a user would, the tool
    /// put down after.
    pub(crate) fn draw_line(s: &mut AppState, a: [f64; 2], b: [f64; 2]) {
        const W: f64 = 1200.0;
        const H: f64 = 900.0;
        run(s, "sketch.line", Value::Null).unwrap();
        for p in [a, b] {
            let d = s.active().unwrap();
            let (x, y) = d
                .camera
                .project(d.sketch_to_world(p).unwrap(), W, H)
                .unwrap();
            let m = crate::sketch_edit::Mods::default();
            s.sketch_pointer_move(x, y, W, H, m);
            s.sketch_click(x, y, W, H, m);
            settle(s);
        }
        run(s, "sketch.cancel", Value::Null).unwrap();
    }

    /// Save with a sketch open: the part is
    /// written with the sketch as drawn so far and the sketch stays open;
    /// drawn on, it is unsaved again; discarded after a save, the part
    /// differs from its file and says so.
    #[test]
    fn a_part_saves_with_its_sketch_open_and_the_sketch_goes_on() {
        let mut s = state();
        let dir = scratch("save-mid-sketch");
        open_sketch(&mut s);
        draw_line(&mut s, [0.0, 0.0], [20.0, 10.0]);
        assert!(unsaved(&s), "drawn in");
        let path = dir.join("Mid.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        let d = s.active().unwrap();
        assert!(d.session().is_some(), "the sketch is still open");
        assert_eq!(d.state.path.as_deref(), Some(path.as_path()));
        assert_eq!(d.state.label, "Mid");
        assert!(path.is_file());
        assert!(!unsaved(&s), "saved as drawn so far");
        // drawn on: unsaved, and Save writes where it is
        draw_line(&mut s, [0.0, 10.0], [20.0, 20.0]);
        assert!(unsaved(&s), "drawn since the save");
        run(&mut s, "file.save", Value::Null).unwrap();
        assert!(!unsaved(&s));
        assert!(s.active().unwrap().session().is_some());
        // discarded (its question answered: it changed):
        // the file keeps the sketch the part no longer has
        run(&mut s, "sketch.discard", json!({ "force": true })).unwrap();
        let d = s.active().unwrap();
        assert!(d.session().is_none());
        assert!(s.has_unsaved_work(d), "the file differs from the part");
        assert_eq!(d.state.label, "Mid", "its file's name stays");
        // saved again, then a sketch only opened and saved: nothing to say
        run(&mut s, "file.save", Value::Null).unwrap();
        assert!(!s.has_unsaved_work(s.active().unwrap()));
        open_sketch(&mut s);
        run(&mut s, "file.save", Value::Null).unwrap();
        run(&mut s, "sketch.discard", Value::Null).unwrap();
        // a new sketch saved is in the file: discarded, the part differs
        assert!(s.has_unsaved_work(s.active().unwrap()));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A feature tool open keeps the part from saving (its half-built
    /// feature is no part of it yet), said before any Save As panel; quitting cancels it and Save All saves the part as
    /// it was.
    #[test]
    fn a_tool_open_is_said_before_save_as_and_quitting_cancels_it() {
        let mut s = state();
        let dir = scratch("save-tool-open");
        new_sketch(&mut s);
        s.files.native = true;
        // the mock builds no solids; the tool's state is what is tested
        s.kernel_solids = true;
        run(&mut s, "feature.velar", Value::Null).unwrap();
        assert!(s.active().unwrap().feature_tool.is_some());
        assert_eq!(
            run(&mut s, "file.save", Value::Null),
            Err(cad_words::Text::from(crate::app_state::FINISH_FIRST))
        );
        assert!(s.files.dialogs.is_empty(), "no Save As panel first");
        s.files.native = false;
        // Quit › Save All: the tool goes, the part saves, the app quits
        let path = dir.join("Q.vola");
        run(&mut s, "file.save_as", json!({ "path": path })).unwrap_err();
        run(&mut s, "feature.cancel", Value::Null).unwrap();
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        new_sketch(&mut s);
        run(&mut s, "feature.velar", Value::Null).unwrap();
        run(&mut s, "file.quit", Value::Null).unwrap();
        assert!(s.files.quitting.is_some(), "asked");
        run(&mut s, "file.quit", json!({ "save": true })).unwrap();
        assert!(s.active().unwrap().feature_tool.is_none(), "cancelled");
        assert!(s.files.quit_now, "saved, then quit");
        assert!(s.unsaved_targets().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Quit › Save All with a sketch open saves the part with the sketch
    /// as drawn and quits (it stopped at "was not saved").
    #[test]
    fn quitting_saves_a_part_with_its_sketch_open() {
        let mut s = state();
        let dir = scratch("quit-mid-sketch");
        let path = dir.join("Q.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        open_sketch(&mut s);
        draw_line(&mut s, [0.0, 0.0], [20.0, 10.0]);
        run(&mut s, "file.quit", Value::Null).unwrap();
        assert!(s.files.quitting.is_some(), "asked");
        run(&mut s, "file.quit", json!({ "save": true })).unwrap();
        assert!(s.files.quit_now, "saved, then quit");
        assert!(s.toasts.is_empty(), "nothing said to be unsaved");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Save As onto the file another tab has open is
    /// refused (the two would write over each other); its own is Save.
    #[test]
    fn save_as_onto_a_file_open_in_another_tab_is_refused() {
        let mut s = state();
        let dir = scratch("open-elsewhere");
        run(
            &mut s,
            "file.save",
            json!({ "path": dir.join("Bracket.volapart") }),
        )
        .unwrap();
        run(&mut s, "file.new", Value::Null).unwrap();
        assert_eq!(
            run(
                &mut s,
                "file.save_as",
                json!({ "path": dir.join("Bracket") })
            ),
            Err(cad_words::Text::verbatim(
                "Bracket.volapart is open in another tab. Use another name, or close that tab first."
            ))
        );
        assert!(s.active().unwrap().state.path.is_none(), "not saved");
        let own = dir.join("Other.vola");
        run(&mut s, "file.save", json!({ "path": own })).unwrap();
        run(&mut s, "file.save_as", json!({ "path": own })).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    fn modified(path: &Path) -> std::time::SystemTime {
        std::fs::metadata(path).unwrap().modified().unwrap()
    }

    /// A file another program (or another copy of the app) wrote
    /// since it was opened or saved is asked about before Save writes over
    /// it: Cancel writes nothing, Replace writes, Save As elsewhere asks
    /// nothing, and Quit's Save All waits for the answer.
    #[test]
    fn a_file_changed_on_disk_is_asked_about_before_a_save() {
        let mut s = state();
        let dir = scratch("changed-on-disk");
        let path = dir.join("Part1.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        new_sketch(&mut s);
        run(&mut s, "debug.touch_file", json!({ "path": path })).unwrap();
        let theirs = modified(&path);
        run(&mut s, "file.save", Value::Null).unwrap();
        let q = s.files.replace.clone().expect("asked");
        assert_eq!(
            q.title(),
            "Part1.vola was changed by another program after you saved it"
        );
        assert_eq!(modified(&path), theirs, "nothing written");
        assert!(unsaved(&s));
        // Esc is Cancel: nothing written, asked again on the next Save
        assert!(s.file_question_key("escape", "escape"));
        assert!(s.files.replace.is_none());
        assert!(unsaved(&s));
        run(&mut s, "file.save", Value::Null).unwrap();
        assert!(s.files.replace.is_some(), "asked again");
        // Replace writes; the next save asks nothing
        run(
            &mut s,
            "file.replace_answer",
            json!({ "answer": "replace" }),
        )
        .unwrap();
        assert!(s.files.replace.is_none());
        assert!(!unsaved(&s));
        assert_ne!(modified(&path), theirs, "written");
        new_sketch(&mut s);
        run(&mut s, "file.save", Value::Null).unwrap();
        assert!(s.files.replace.is_none() && !unsaved(&s));
        // opened, then written by another: since you opened it
        run(&mut s, "file.close", Value::Null).unwrap();
        run(&mut s, "file.open", json!({ "path": path })).unwrap();
        run(&mut s, "debug.touch_file", json!({ "path": path })).unwrap();
        new_sketch(&mut s);
        run(&mut s, "file.save", Value::Null).unwrap();
        assert_eq!(
            s.files.replace.as_ref().map(|q| q.title()).as_deref(),
            Some("Part1.vola was changed by another program after you opened it")
        );
        run(&mut s, "file.replace_answer", json!({ "answer": "cancel" })).unwrap();
        // Quit's Save All waits for the answer; Cancel stops the quit
        run(&mut s, "file.quit", Value::Null).unwrap();
        run(&mut s, "file.quit", json!({ "save": true })).unwrap();
        assert!(s.files.replace.is_some() && !s.files.quit_now);
        run(&mut s, "file.replace_answer", json!({ "answer": "cancel" })).unwrap();
        assert!(s.files.quitting.is_none() && !s.files.quit_now);
        // Save As somewhere else writes over nothing of anyone's
        run(
            &mut s,
            "file.save_as",
            json!({ "path": dir.join("Copy.vola") }),
        )
        .unwrap();
        assert!(s.files.replace.is_none() && !unsaved(&s));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A save that cannot write says why, the engine's
    /// words (the mock's alike) in the toast and the status bar.
    #[cfg(unix)]
    #[test]
    fn a_save_that_cannot_write_says_why() {
        use std::os::unix::fs::PermissionsExt;
        let mut s = state();
        let dir = scratch("read-only");
        let ro = dir.join("ro");
        std::fs::create_dir(&ro).unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
        run(
            &mut s,
            "file.save",
            json!({ "path": ro.join("Bracket.vola") }),
        )
        .unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
        let t = s.toasts.last().expect("said");
        assert_eq!(t.title, "Part1 was not saved", "its name kept");
        let detail = t.detail.clone().unwrap();
        assert!(
            detail.starts_with("The folder ") && detail.ends_with("ro is read-only"),
            "{detail}"
        );
        assert!(
            s.active().unwrap().state.path.is_none(),
            "no file of its own"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_sketch_opened_and_looked_at_leaves_the_part_saved() {
        let mut s = state();
        new_sketch(&mut s);
        let dir = scratch("sketch-looked-at");
        let path = dir.join("part.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        assert!(!unsaved(&s));
        let sketch = s
            .active()
            .unwrap()
            .state
            .objects
            .iter()
            .find(|(_, o)| o.kind.is_sketch())
            .map(|(n, _)| n.to_string())
            .unwrap();
        run(&mut s, "sketch.edit", json!({ "sketch": sketch })).unwrap();
        assert!(
            s.active().unwrap().session().is_some(),
            "the sketch is open"
        );
        assert!(!unsaved(&s), "opening a sketch changes nothing");
        run(&mut s, "sketch.exit", Value::Null).unwrap();
        assert!(!unsaved(&s), "nor leaving it unchanged");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_part_saves_and_opens_with_its_view() {
        let mut s = state();
        let dir = scratch("save-open");
        assert!(!unsaved(&s), "a new part has nothing to save");
        new_sketch(&mut s);
        assert!(unsaved(&s));
        // nowhere to save it here (no dialog): Save asks for a path
        assert!(run(&mut s, "file.save", Value::Null).is_err());
        let path = dir.join("Bracket.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        let d = s.active().unwrap();
        assert_eq!(d.state.label, "Bracket");
        assert_eq!(d.state.path.as_deref(), Some(path.as_path()));
        assert!(!unsaved(&s));
        assert_eq!(s.window_title().0, "Bracket");
        assert_eq!(s.settings.recent[0].path, path.display().to_string());
        // what is hidden is display-only: no change to save, though a save keeps it
        let top = s
            .active()
            .unwrap()
            .plane_object(OriginPlane::Top)
            .unwrap()
            .clone();
        s.active_mut()
            .unwrap()
            .set_visible(std::slice::from_ref(&top), false);
        assert!(!unsaved(&s));
        assert!(!s.window_title().1, "not edited");
        s.active_mut().unwrap().render = true;
        s.active_mut().unwrap().camera.distance = 123.0;
        run(&mut s, "file.save", Value::Null).unwrap();
        assert!(!unsaved(&s));
        // rotating the view is not a change
        s.active_mut().unwrap().camera.yaw += 0.3;
        assert!(!unsaved(&s));
        run(&mut s, "file.close", Value::Null).unwrap();
        assert!(s.documents.is_empty(), "nothing to ask: it closed");

        run(&mut s, "file.open", json!({ "path": path })).unwrap();
        let d = s.active().unwrap();
        assert_eq!(d.state.label, "Bracket");
        assert_eq!(d.state.part.as_ref().unwrap().features.len(), 1);
        assert!(d.hidden.contains(&top), "hidden as it was saved");
        assert!(d.render);
        assert_eq!(d.camera.distance, 123.0);
        assert!(!unsaved(&s));
        // open again: the same tab
        run(&mut s, "file.open", json!({ "path": path })).unwrap();
        assert_eq!(s.documents.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A CAD file opens with what was hidden and shown as saved:
    /// its engine keeps each object's visibility as the model left it,
    /// which, followed, showed a hidden sketch again at every opening
    /// (and a sketch open picked it).
    #[test]
    fn a_cad_file_opens_with_its_sketch_hidden_as_saved() {
        let mut s = state();
        let dir = scratch("cad-visibility");
        new_sketch(&mut s);
        let sketch = s
            .active()
            .unwrap()
            .state
            .objects
            .iter()
            .find(|(_, o)| o.kind.is_sketch())
            .map(|(n, _)| n.clone())
            .unwrap();
        s.active_mut()
            .unwrap()
            .set_visible(std::slice::from_ref(&sketch), false);
        let path = dir.join("V.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        run(&mut s, "file.close", Value::Null).unwrap();
        // the file as the engine keeps it: the sketch as its model left it
        let mut file: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        file["tree"]["objects"][sketch.as_str()]["visible"] = json!(true);
        std::fs::write(&path, file.to_string()).unwrap();
        run(&mut s, "file.open", json!({ "path": path })).unwrap();
        let d = s.active().unwrap();
        assert!(!d.visible(&sketch), "hidden, as saved");
        assert!(!d.visible_sketches(None).contains(&sketch), "not picked");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The part's own X, Y and Z Axis are in its tree and show until hidden
    /// (hidden until shown before): a new
    /// part draws them, marking the origin; Hide hides one and is no change
    /// to save, though a save keeps it, and the file opens with it hidden;
    /// Show shows it again.
    #[test]
    fn the_parts_own_axes_show_until_hidden_and_saved_so() {
        let mut s = state();
        let dir = scratch("standard-axes");
        new_sketch(&mut s);
        let z = ObjectName::from("Z_Axis");
        let d = s.active().unwrap();
        assert!(
            crate::refgeom_view::is_standard_axis(d, &z),
            "the part's own Z Axis"
        );
        assert!(d.visible(&z), "shown");
        assert!(crate::refgeom_view::drawn(d, &z));
        let rows: Vec<String> = crate::feature_tree::rows(&s)
            .into_iter()
            .filter(|r| r.object.as_ref() == Some(&z))
            .map(|r| format!("{} {}", r.label, r.hidden))
            .collect();
        assert_eq!(rows, vec!["Z Axis false"], "its row");
        let path = dir.join("Axes.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        s.active_mut()
            .unwrap()
            .set_visible(std::slice::from_ref(&z), false);
        let d = s.active().unwrap();
        assert!(
            !d.visible(&z) && !crate::refgeom_view::drawn(d, &z),
            "hidden"
        );
        assert!(!unsaved(&s), "what shows is no change");
        run(&mut s, "file.save", Value::Null).unwrap();
        run(&mut s, "file.close", Value::Null).unwrap();
        run(&mut s, "file.open", json!({ "path": path })).unwrap();
        let d = s.active().unwrap();
        assert!(!d.visible(&z), "hidden, as saved");
        assert!(d.visible(&ObjectName::from("X_Axis")), "the others shown");
        assert!(!unsaved(&s));
        s.active_mut()
            .unwrap()
            .set_visible(std::slice::from_ref(&z), true);
        assert!(s.active().unwrap().visible(&z), "shown again");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn closing_with_changes_asks_and_save_then_closes() {
        let mut s = state();
        let dir = scratch("close");
        new_sketch(&mut s);
        let id = s.active().unwrap().id;
        run(&mut s, "file.close", Value::Null).unwrap();
        assert_eq!(s.confirm_close, Some(id), "asked");
        assert!(!s.file_question_key("x", "x"));
        // Cancel
        run(&mut s, "file.close", json!({ "doc": id.0, "cancel": true })).unwrap();
        assert_eq!(s.confirm_close, None);
        assert_eq!(s.documents.len(), 1);
        // Save with no file yet: Save As needs a path here
        assert!(run(&mut s, "file.close", json!({ "doc": id.0, "save": true })).is_err());
        // a Save As that lands closes the tab
        let path = dir.join("Lid.vola");
        run(
            &mut s,
            "file.save_as",
            json!({ "doc": id.0, "path": path, "then": "close" }),
        )
        .unwrap();
        assert!(s.documents.is_empty());
        assert!(path.is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn quitting_asks_about_unsaved_work() {
        let mut s = state();
        let dir = scratch("quit");
        // nothing unsaved: it quits
        run(&mut s, "file.quit", Value::Null).unwrap();
        assert!(std::mem::take(&mut s.files.quit_now));
        new_sketch(&mut s);
        run(&mut s, "file.quit", Value::Null).unwrap();
        assert!(!s.files.quit_now);
        assert!(s.files.quitting.is_some(), "asked");
        assert!(s.file_question_key("escape", "escape"));
        assert!(s.files.quitting.is_none(), "Esc stays");
        // Save All with a file: saved, then quit
        let path = dir.join("Q.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        new_sketch(&mut s);
        run(&mut s, "file.quit", Value::Null).unwrap();
        run(&mut s, "file.quit", json!({ "save": true })).unwrap();
        assert!(s.files.quit_now);
        assert!(s.unsaved_targets().is_empty());
        // Don't Save
        s.files.quit_now = false;
        new_sketch(&mut s);
        run(&mut s, "file.quit", Value::Null).unwrap();
        run(&mut s, "file.quit", json!({ "discard": true })).unwrap();
        assert!(s.files.quit_now);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// ⌘Q and ⌘W in Export and the recovery offer go as in
    /// every other dialog (`overlay_cmd_key`): ⌘W closes it, ⌘Q quits,
    /// asking over it, and its question takes the keys; another ⌘ key
    /// stays out of the part behind.
    #[test]
    fn quit_and_close_keys_work_in_export_and_recovery() {
        let mut s = state();
        let doc = s.active().unwrap().id;
        let export = |s: &mut AppState| {
            s.files.export = Some(crate::export::PartExport {
                doc,
                ..Default::default()
            })
        };
        // ⌘W closes Export; ⌘S does nothing behind it
        export(&mut s);
        assert!(s.file_question_key("s", "cmd-s"));
        assert!(s.files.export.is_some());
        assert!(s.file_question_key("w", "cmd-w"));
        assert!(s.files.export.is_none(), "closed");
        assert_eq!(s.documents.len(), 1, "the part stays open");
        // ⌘Q quits from it: at once, nothing unsaved
        export(&mut s);
        assert!(s.file_question_key("q", "cmd-q"));
        assert!(std::mem::take(&mut s.files.quit_now), "quit");
        // with unsaved work it asks, and the question takes Esc
        new_sketch(&mut s);
        assert!(s.file_question_key("q", "cmd-q"));
        assert!(s.files.quitting.is_some(), "asked over Export");
        assert!(s.file_question_key("escape", "escape"));
        assert!(s.files.quitting.is_none(), "the question had the Esc");
        assert!(s.files.export.is_some(), "Export still up under it");
        run(&mut s, "part.export_close", Value::Null).unwrap();
        // the recovery offer: ⌘W is Not Now, ⌘Q quits
        let offer = || {
            vec![(
                PathBuf::from("/nonexistent/session"),
                crate::recovery::Manifest::default(),
            )]
        };
        s.files.recovery.offer = offer();
        assert!(s.file_question_key("w", "cmd-w"));
        assert!(s.files.recovery.offer.is_empty(), "Not Now");
        s.files.recovery.offer = offer();
        assert!(s.file_question_key("q", "cmd-q"));
        assert!(s.files.quitting.is_some(), "Quit asks about the sketch");
    }

    /// Save on an assembly whose part has changes asks
    /// whether it is saved too: Cancel saves nothing, Save All saves both, Assembly
    /// Only the assembly; closing it saves the part with it; the quit
    /// question says which assembly a part is in.
    #[test]
    fn saving_an_assembly_offers_its_changed_parts() {
        let mut s = state();
        let dir = scratch("save-parts");
        let plate = dir.join("Plate.vola");
        run(&mut s, "file.save", json!({ "path": plate })).unwrap();
        run(&mut s, "file.new_assembly", Value::Null).unwrap();
        run(&mut s, "assembly.insert", json!({ "part": 0 })).unwrap();
        let asm = s.active().unwrap().id;
        let part = s
            .documents
            .iter()
            .find(|d| d.state.assembly.is_none())
            .unwrap()
            .id;
        let path = dir.join("Asm.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        assert!(
            s.files.save_parts.is_none(),
            "nothing changed: nothing asked"
        );
        // the part edited in its tab
        s.active_document = s.documents.iter().position(|d| d.id == part);
        new_sketch(&mut s);
        assert!(s.has_unsaved_work(s.doc(part).unwrap()));
        s.active_document = s.documents.iter().position(|d| d.id == asm);
        run(
            &mut s,
            "assembly.rename",
            json!({ "object": "Plate", "label": "Base" }),
        )
        .unwrap();
        assert_eq!(s.changed_parts_of(asm), vec![part]);
        assert_eq!(
            s.assemblies_using(part),
            vec![s.doc(asm).unwrap().state.label.clone()]
        );
        run(&mut s, "file.save", json!({ "doc": asm.0 })).unwrap();
        let q = s.files.save_parts.clone().expect("asked");
        assert_eq!((q.assembly, q.parts.clone()), (asm, vec![part]));
        // Esc: nothing saved
        assert!(s.file_question_key("escape", "escape"));
        settle(&mut s);
        assert!(s.files.save_parts.is_none());
        assert!(s.has_unsaved_work(s.doc(asm).unwrap()));
        // Save All: both
        run(&mut s, "file.save", json!({ "doc": asm.0 })).unwrap();
        assert!(s.file_question_key("enter", "enter"));
        settle(&mut s);
        assert!(!s.has_unsaved_work(s.doc(asm).unwrap()));
        assert!(
            !s.has_unsaved_work(s.doc(part).unwrap()),
            "the part saved with it"
        );
        // Assembly Only
        s.active_document = s.documents.iter().position(|d| d.id == part);
        new_sketch(&mut s);
        s.active_document = s.documents.iter().position(|d| d.id == asm);
        run(
            &mut s,
            "assembly.rename",
            json!({ "object": "Plate", "label": "Plate" }),
        )
        .unwrap();
        run(&mut s, "file.save", json!({ "doc": asm.0 })).unwrap();
        let none = s.files.save_parts.clone().unwrap().answer("none");
        run(&mut s, "file.save", none).unwrap();
        assert!(!s.has_unsaved_work(s.doc(asm).unwrap()));
        assert!(s.has_unsaved_work(s.doc(part).unwrap()), "left as it was");
        // closing the assembly with changes saves the part with it
        run(
            &mut s,
            "assembly.rename",
            json!({ "object": "Plate", "label": "Base" }),
        )
        .unwrap();
        run(&mut s, "file.close", json!({ "doc": asm.0 })).unwrap();
        assert_eq!(s.confirm_close, Some(asm));
        run(&mut s, "file.close", json!({ "doc": asm.0, "save": true })).unwrap();
        assert!(s.doc(asm).is_none(), "closed");
        assert!(!s.has_unsaved_work(s.doc(part).unwrap()), "its part saved");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The quit and recovery questions say where each document is: its
    /// folder, or the PDM for a file in the PDM's cache, whose folders
    /// are ids (its version, when the PDM says it: `pdm_tests`).
    #[test]
    fn a_document_s_place_is_its_folder_or_pdm() {
        let mut s = state();
        let cache = std::env::temp_dir().join("cad-place-cache");
        s.settings.pdm.cache = cache.display().to_string();
        let id = || uuid::Uuid::now_v7().to_string();
        let item = cache.join(id()).join(id()).join(id()).join("item.vola");
        assert_eq!(s.file_place(&item), pdm!());
        let local = std::env::temp_dir().join("Parts").join("Bracket.vola");
        assert_eq!(
            s.file_place(&local),
            crate::file_views::home_relative(local.parent().unwrap())
        );
        // the user's own file beside the stores is not the PDM's
        let own = cache.join("Parts").join("Bracket.vola");
        assert_eq!(
            s.file_place(&own),
            crate::file_views::home_relative(own.parent().unwrap())
        );
        // the setting as typed, with a space
        s.settings.pdm.cache = format!(" {} ", cache.display());
        assert_eq!(s.file_place(&item), pdm!());
        new_sketch(&mut s);
        let t = Target::Part(s.active().unwrap().id);
        assert_eq!(s.target_place(t), Place::Folder("Not saved yet".into()));
    }

    /// Only the PDM writes in its own folders: Save As
    /// and Export there are refused and their dialogs start elsewhere;
    /// an item's own file there still saves, as the PDM saves it.
    #[test]
    fn nothing_is_saved_or_exported_into_pdm_s_folders() {
        let mut s = state();
        let dir = scratch("pdm-folders");
        let cache = dir.join("cache");
        let store = dir.join("store");
        s.settings.pdm.cache = cache.display().to_string();
        s.settings.pdm.store = store.display().to_string();
        let id = || uuid::Uuid::now_v7().to_string();
        let branch = cache.join(id()).join(id()).join(id());
        std::fs::create_dir_all(&branch).unwrap();
        let mine = dir.join("Mine");
        std::fs::create_dir_all(&mine).unwrap();
        run(
            &mut s,
            "file.save",
            json!({ "path": mine.join("Plate.vola") }),
        )
        .unwrap();
        new_sketch(&mut s);
        let doc = s.active().unwrap().id;
        for p in [branch.join("Bracket.vola"), store.join("Bracket")] {
            let r = run(&mut s, "file.save_as", json!({ "doc": doc.0, "path": p }));
            assert!(
                r.unwrap_err().contains("Unable to save to this folder"),
                "{p:?}"
            );
            assert!(!with_extension(&p, KIND_PART).exists());
        }
        // the cache's folder beside its stores is the user's own
        let beside = cache.join("Parts");
        std::fs::create_dir_all(&beside).unwrap();
        run(
            &mut s,
            "file.save_as",
            json!({ "path": beside.join("Plate.vola") }),
        )
        .unwrap();
        // an item's file, saved there as the PDM saves it; Save As onto
        // it is Save
        let own = branch.join("item.vola");
        s.save_target(Target::Part(doc), Some(own.clone()), false, Then::Nothing)
            .unwrap();
        settle(&mut s);
        assert_eq!(s.active().unwrap().state.path.as_ref(), Some(&own));
        run(&mut s, "file.save_as", json!({ "path": own })).unwrap();
        // Save As starts in the last folder of the user's, not the item's
        s.files.last_dir = Some(mine.clone());
        s.files.native = true;
        run(&mut s, "file.save_as", Value::Null).unwrap();
        assert!(matches!(
            s.files.dialogs.last(),
            Some(FileDialog::SaveAs { dir, .. }) if *dir == mine
        ));
        // Export writes to Documents/Cad, never into the store
        let e = crate::export::PartExport {
            doc,
            ..Default::default()
        };
        assert_eq!(
            s.export_path(&e).parent(),
            Some(documents_dir().join(app!()).as_path())
        );
        s.files.export = Some(e);
        let r = run(
            &mut s,
            "part.export_run",
            json!({ "path": store.join("Plate.step") }),
        );
        assert!(r.unwrap_err().contains(concat!("reserved for ", pdm!())));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A STEP file opens as a new part made from it: no
    /// file of its own (Save asks where, beside the STEP file), the STEP
    /// file in Recent, opened again it shows the same tab until the part
    /// is saved.
    /// A camera saved far back (a model metres across)
    /// comes back seeing as far as it did, not to the 10 m default.
    #[test]
    fn a_camera_saved_far_back_sees_its_model() {
        let saved = SavedCamera {
            target: [6000.0, 1500.0, 1000.0],
            distance: 21_000.0,
            yaw: 0.3,
            pitch: 0.4,
            perspective: None,
        };
        let c = saved.camera();
        assert_eq!(c.distance, 21_000.0);
        assert!(c.far > c.distance * 2.0, "{}", c.far);
        let near = SavedCamera {
            distance: 300.0,
            ..saved
        };
        assert_eq!(near.camera().far, cad_render::camera::Camera::default().far);
    }

    /// A file opened again before its first open is in (a
    /// double click on Recent, Open again when nothing seemed to happen)
    /// opens once, in one tab its model shows in; the view says Loading
    /// from the click until the model is in, and while the harness holds
    /// the model back.
    #[test]
    fn a_file_opened_twice_while_opening_opens_once_and_says_loading() {
        use cad_commands::CommandHandler;
        let mut s = state();
        let path = scratch("open-twice").join("Bracket.vola");
        new_sketch(&mut s);
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        run(&mut s, "file.close", Value::Null).unwrap();
        assert!(s.documents.is_empty());
        assert!(!s.loading());
        let open = s.commands.get("file.open").unwrap().id;
        s.execute(open, json!({ "path": path })).unwrap();
        assert!(s.loading(), "Loading from the click");
        s.execute(open, json!({ "path": path })).unwrap();
        s.hold_loading(true);
        settle(&mut s);
        assert_eq!(s.documents.len(), 1, "one tab, not two of one document");
        assert!(s.files.opening.is_empty());
        assert!(s.active().unwrap().loading, "its first build held back");
        assert!(s.loading());
        assert!(s.active().unwrap().sketches.is_empty());
        s.hold_loading(false);
        assert!(!s.loading(), "Loading goes when the model is in");
        assert!(
            !s.active().unwrap().sketches.is_empty(),
            "the model shows in the tab"
        );
        // a part opened, not one being opened: nothing says Loading
        run(&mut s, "file.open", json!({ "path": path })).unwrap();
        assert_eq!(s.documents.len(), 1);
        assert!(!s.loading());
    }

    /// A file another program made of its own features opens as a part: the kernel made it one, its bodies one feature at
    /// the start of the timeline. The app says so once, in a toast; that
    /// feature has nothing to edit, and its menu offers no Edit Feature.
    #[test]
    fn a_file_another_program_made_says_so_once_and_has_nothing_to_edit() {
        use cad_core::document::{
            BodyKind, Feature, FeatureBody, FeatureKind, ObjectStatus, ObjectSummary,
        };
        let mut s = state();
        run(&mut s, "file.new", Value::Null).unwrap();
        // the kernel's document, its tab not yet open: as an open answers
        let mut tree = s.active().unwrap().state.clone();
        let id = tree.id;
        s.documents.retain(|d| d.id != id);
        s.active_document = None;
        let name = ObjectName::from("FromElsewhere");
        let part = tree.part.as_mut().unwrap();
        part.features.insert(
            0,
            Feature {
                uses: vec![],
                name: name.clone(),
                label: "From Elsewhere".into(),
                kind: FeatureKind::Foreign,
                status: ObjectStatus::Ok,
                suppressed: false,
                visible: true,
                children: vec![],
                bodies: vec![FeatureBody {
                    id: "Body001".into(),
                    label: "Bracket Body".into(),
                    kind: BodyKind::Solid,
                    ticked: true,
                    shape: None,
                }],
            },
        );
        part.tip = Some(name.clone());
        tree.objects.insert(
            name.clone(),
            ObjectSummary {
                name: name.clone(),
                label: "From Elsewhere".into(),
                kind: FeatureKind::Foreign,
                visible: true,
                status: ObjectStatus::Ok,
                feature: Some(name.clone()),
                shape: false,
            },
        );
        let dir = scratch("made-elsewhere");
        let path = dir.join("Bracket.vola");
        s.apply_file(FileReply::OpenedPart {
            tree: Box::new(tree.clone()),
            sections: BTreeMap::new(),
            path: path.clone(),
            recovered: None,
            made_in: Some(MadeIn {
                program: "OtherCAD".into(),
                steps: 3,
                fixed: vec![cad_protocol::methods::doc::FixedStep {
                    part: None,
                    step: "Hole002".into(),
                    row: Some("From Elsewhere".into()),
                    why: cad_words::Text::verbatim("its size is not one of ours"),
                }],
                ..Default::default()
            }),
            partly_read: false,
            due: None,
        });
        settle(&mut s);
        assert_eq!(s.active().unwrap().id, id);
        let said: Vec<_> = s
            .toasts
            .iter()
            .filter(|t| t.title == "Failed to process 1 of 3 features")
            .collect();
        assert_eq!(said.len(), 1, "said once");
        assert_eq!(
            said[0].raw.as_deref(),
            Some("From Elsewhere (“Hole002” in the original file): its size is not one of ours"),
            "its Details say which and why"
        );
        // it has no file of its own, and knows what it was made from
        let d = s.active().unwrap();
        assert_eq!(d.imported_from.as_deref(), Some(path.as_path()));
        assert!(!unsaved(&s), "opening it is not a change");
        // nothing to edit, on any engine
        run(
            &mut s,
            "selection.set",
            json!({ "object": "FromElsewhere" }),
        )
        .unwrap();
        assert_eq!(
            run(
                &mut s,
                "feature.edit",
                json!({ "feature": "FromElsewhere" })
            ),
            Err(crate::app_state::foreign_not_editable("From Elsewhere").into())
        );
        let menu = crate::menus::tree_row(s.active().unwrap(), &name);
        let labels: Vec<_> = menu
            .iter()
            .filter_map(|e| match e {
                crate::menus::MenuEntry::Item(i) => Some(i.label.as_str()),
                _ => None,
            })
            .collect();
        assert!(!labels.contains(&"Edit Feature"), "{labels:?}");
        assert!(labels.contains(&"Delete"), "{labels:?}");
        // one that came whole says nothing
        let whole = MadeIn {
            steps: 3,
            ..Default::default()
        };
        assert_eq!(made_elsewhere_note(&whole, "Bracket.FCStd"), None);
        // one with a body that is not the file's says so first
        let unlike = MadeIn {
            unlike: vec![cad_protocol::methods::doc::UnlikeBody {
                part: None,
                body: "Plate".into(),
            }],
            relations_left_out: 1,
            ..whole
        };
        let (title, _, lines) = made_elsewhere_note(&unlike, "Bracket.FCStd").unwrap();
        assert_eq!(title, "Some bodies in Bracket.FCStd may be wrong");
        assert!(lines.starts_with("Plate: the shape does not match the original file\n"));
        // it never says that geometry came which did not
        let step = |row: Option<&str>| cad_protocol::methods::doc::FixedStep {
            part: None,
            step: "Pocket".into(),
            row: row.map(Into::into),
            why: cad_words::Text::verbatim("it has no effect on the part"),
        };
        let said = |fixed| {
            let made = MadeIn {
                steps: 3,
                fixed,
                ..Default::default()
            };
            let (title, detail, lines) = made_elsewhere_note(&made, "Bracket.FCStd").unwrap();
            (title.to_string(), detail.to_string(), lines)
        };
        assert_eq!(
            said(vec![step(Some("Import1"))]).1,
            "Feature geometry was imported, but it is not editable."
        );
        assert_eq!(
            said(vec![step(Some("Import1")), step(None)]).1,
            "Some feature geometry was imported, but it is not editable. The rest was not imported."
        );
        let (title, detail, lines) = said(vec![step(None), step(None)]);
        assert_eq!(title, "Failed to process 2 of 3 features");
        assert_eq!(detail, "The features' geometry was not imported.");
        assert!(lines.starts_with("Pocket: not imported, because it has no effect on the part"));
        // an assembly: what matters most is the title, the rest in the Details
        let left = |name: &str, why: &str| NotMade {
            name: name.into(),
            why: cad_words::Text::verbatim(why.to_string()),
        };
        let assembly = MadeIn {
            steps: 3,
            fixed: vec![cad_protocol::methods::doc::FixedStep {
                part: Some("Lever".into()),
                ..step(None)
            }],
            assembly: Some(cad_protocol::methods::doc::AssemblyMadeIn {
                joints: 4,
                joints_left_out: vec![left("Hinge", "joints with limits are not supported")],
                ..Default::default()
            }),
            ..Default::default()
        };
        let (title, detail, lines) = made_elsewhere_note(&assembly, "Press.FCStd").unwrap();
        assert_eq!(title, "Failed to import 1 of 4 joints");
        assert_eq!(
            detail,
            "Parts are in their original positions, but some can move more freely."
        );
        assert_eq!(
            lines,
            "Hinge: joints with limits are not supported\n\n\
             Failed to process 1 of 3 features\n\
             Lever: Pocket: not imported, because it has no effect on the part"
        );
        // where the title says it all there is nothing behind it
        let relations = MadeIn {
            relations_left_out: 3,
            ..Default::default()
        };
        let (title, _, lines) = made_elsewhere_note(&relations, "Bracket.FCStd").unwrap();
        assert_eq!(title, "Failed to import 3 sketch relations or dimensions");
        assert_eq!(lines, "");
    }

    #[test]
    fn a_file_not_read_whole_says_so_and_opens() {
        // The engine could not read all of it
        let mut s = state();
        run(&mut s, "file.new", Value::Null).unwrap();
        let tree = s.active().unwrap().state.clone();
        let id = tree.id;
        s.documents.retain(|d| d.id != id);
        s.active_document = None;
        let path = scratch("partly-read").join("Held.vola");
        s.apply_file(FileReply::OpenedPart {
            tree: Box::new(tree),
            sections: BTreeMap::new(),
            path,
            recovered: None,
            made_in: None,
            partly_read: true,
            due: None,
        });
        settle(&mut s);
        assert_eq!(s.active().unwrap().id, id, "open all the same");
        let said: Vec<_> = s
            .toasts
            .iter()
            .filter(|t| t.title == "Some of Held.vola could not be read")
            .collect();
        assert_eq!(said.len(), 1, "said once");
        assert!(!unsaved(&s), "opening it is not a change");
    }

    #[test]
    fn a_step_file_opens_as_a_part_with_no_file_of_its_own() {
        let mut s = state();
        let dir = scratch("step-import");
        let step = dir.join("Kit Plane.step");
        std::fs::write(
            &step,
            "ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n",
        )
        .unwrap();
        let before = s.documents.len();
        run(&mut s, "file.open", json!({ "path": step })).unwrap();
        assert_eq!(s.documents.len(), before + 1);
        let d = s.active().unwrap();
        assert_eq!(d.state.label, "Kit Plane");
        assert_eq!(d.state.path, None);
        assert_eq!(d.imported_from.as_deref(), Some(step.as_path()));
        assert!(!unsaved(&s), "opening a file is not a change");
        assert_eq!(s.settings.recent[0].path, step.display().to_string());
        // open again: the same tab
        run(&mut s, "file.open", json!({ "path": step })).unwrap();
        assert_eq!(s.documents.len(), before + 1);
        // Save asks where: beside the STEP file, named after it
        assert!(
            run(&mut s, "file.save", Value::Null).is_err(),
            "no dialog here"
        );
        s.files.native = true;
        run(&mut s, "file.save", Value::Null).unwrap();
        s.files.native = false;
        match s.files.dialogs.pop() {
            Some(FileDialog::SaveAs { dir: at, name, .. }) => {
                assert_eq!(at, dir);
                // a part's own extension
                assert_eq!(name, "Kit Plane.volapart");
            }
            other => panic!("{other:?}"),
        }
        let path = dir.join("Kit.vola");
        run(&mut s, "file.save", json!({ "path": path })).unwrap();
        assert_eq!(
            s.active().unwrap().state.path.as_deref(),
            Some(path.as_path())
        );
        // saved, it is its own file: the STEP file makes another part
        run(&mut s, "file.open", json!({ "path": step })).unwrap();
        assert_eq!(s.documents.len(), before + 2);
        // what is not STEP says so
        let bad = dir.join("notes.stp");
        std::fs::write(&bad, "not a STEP file").unwrap();
        run(&mut s, "file.open", json!({ "path": bad })).unwrap();
        assert_eq!(s.documents.len(), before + 2);
        let toast = s.toasts.last().unwrap();
        assert_eq!(toast.title, "notes.stp could not be opened");
        assert!(
            toast
                .detail
                .as_ref()
                .map(ToString::to_string)
                .as_deref()
                .is_some_and(|d| d.contains("could not be read as STEP")),
            "{toast:?}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_recent_file_that_is_gone_leaves_the_list() {
        let mut s = state();
        let gone = std::env::temp_dir().join("cad-no-such-dir/Gone.vola");
        s.remember_recent(&gone, KIND_PART);
        assert_eq!(s.settings.recent.len(), 1);
        let r = run(&mut s, "file.open_recent", json!({ "path": gone }));
        assert!(r.unwrap_err().contains("moved or deleted"));
        assert!(s.settings.recent.is_empty());
        // ten at most, most recent first, no twice
        for i in 0..12 {
            s.remember_recent(Path::new(&format!("/x/{i}.vola")), KIND_PART);
        }
        s.remember_recent(Path::new("/x/5.vola"), KIND_PART);
        assert_eq!(s.settings.recent.len(), RECENT_MAX);
        assert_eq!(s.settings.recent[0].path, "/x/5.vola");
        assert_eq!(
            s.settings
                .recent
                .iter()
                .filter(|r| r.path == "/x/5.vola")
                .count(),
            1
        );
    }

    /// A file named by a relative path is kept whole, and one the settings
    /// hold by a relative path goes from the list as any other.
    #[test]
    fn a_recent_file_with_a_relative_path_leaves_the_list() {
        let mut s = state();
        let whole = absolute("no-such-dir/Hinge.vola".into());
        s.remember_recent(Path::new("no-such-dir/Hinge.vola"), KIND_PART);
        assert_eq!(s.settings.recent[0].path, whole.display().to_string());
        for id in ["recent.remove", "file.open_recent"] {
            s.settings.recent = vec![RecentFile {
                path: "no-such-dir/Hinge.vola".into(),
                kind: KIND_PART.into(),
                at: 0,
            }];
            let r = run(&mut s, id, json!({ "path": "no-such-dir/Hinge.vola" }));
            assert_eq!(r.is_ok(), id == "recent.remove");
            assert!(s.settings.recent.is_empty(), "{id}");
        }
        // opened again, the relative one is not a second row
        s.settings.recent = vec![RecentFile {
            path: "no-such-dir/Hinge.vola".into(),
            kind: KIND_PART.into(),
            at: 0,
        }];
        s.remember_recent(&whole, KIND_PART);
        assert_eq!(s.settings.recent.len(), 1);
    }

    /// A document is saved as a file of the engine's:
    /// Save As's panel offers its name so, a name typed with none takes
    /// it, and one of FreeCAD's is refused in
    /// the engine's words with nothing written, the document as it was.
    #[test]
    fn a_document_is_saved_as_a_file_of_the_engines() {
        let mut s = state();
        let dir = scratch("engine-files");
        new_sketch(&mut s);
        let doc = s.active().unwrap().id;
        // Save As's panel
        s.files.native = true;
        run(&mut s, "file.save_as", json!({ "doc": doc.0 })).unwrap();
        let Some(FileDialog::SaveAs { name, .. }) = s.files.dialogs.pop() else {
            panic!("Save As asks where");
        };
        assert_eq!(name, document_name("Part1", KIND_PART));
        s.files.native = false;
        // a name of FreeCAD's files
        let theirs = dir.join(format!("Bracket.{FREECAD_EXTENSION}"));
        let r = run(
            &mut s,
            "file.save_as",
            json!({ "doc": doc.0, "path": theirs }),
        );
        assert_eq!(
            r.unwrap_err(),
            "Files are saved as .volapart, .volaasm, .voladraw and .volascript. Name the file Bracket.volapart."
        );
        assert!(!theirs.exists());
        assert_eq!(s.active().unwrap().state.path, None);
        assert!(unsaved(&s));
        // a name with none
        run(
            &mut s,
            "file.save_as",
            json!({ "doc": doc.0, "path": dir.join("Bracket") }),
        )
        .unwrap();
        let path = dir.join(document_name("Bracket", KIND_PART));
        assert_eq!(
            s.active().unwrap().state.path.as_deref(),
            Some(path.as_path())
        );
        assert!(path.is_file() && !unsaved(&s));
        assert_eq!(s.settings.recent[0].path, path.display().to_string());
        // open in another tab, under its own name
        run(&mut s, "file.new", Value::Null).unwrap();
        let r = run(
            &mut s,
            "file.save_as",
            json!({ "path": dir.join("Bracket") }),
        );
        assert_eq!(
            r.unwrap_err(),
            format!(
                "{} is open in another tab. Use another name, or close that tab first.",
                document_name("Bracket", KIND_PART)
            )
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A file of FreeCAD's goes to the engine to be opened, and is refused
    /// where one of the app's own is asked for, saying what to do.
    #[test]
    fn a_file_of_freecads_opens_but_is_no_part_to_insert() {
        let mut s = state();
        let dir = scratch("freecad-file");
        let theirs = dir.join(format!("Bracket.{FREECAD_EXTENSION}"));
        std::fs::write(&theirs, b"another program's").unwrap();
        let jobs = s.worker.log.len();
        run(&mut s, "file.open", json!({ "path": theirs })).unwrap();
        assert!(s.worker.log.len() > jobs, "sent to the engine");
        assert_eq!(
            s.takes_not(&theirs),
            Some(freecad_words(&theirs)),
            "no part of its own"
        );
        assert_eq!(
            freecad_words(&theirs),
            "Unable to use Bracket.FCStd here. Open it and save it first, then use the saved file."
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The start page's Recent: the PDM's items among the files by when
    /// each was opened, those kept before times were (0) in their order.
    #[test]
    fn recent_items_go_among_the_files_by_when() {
        let file = |path: &str, at| RecentFile {
            path: path.into(),
            kind: KIND_PART.into(),
            at,
        };
        let summary = |title: &str| pdm_protocol::ItemSummary {
            id: pdm_protocol::ItemId::new(),
            project: pdm_protocol::ProjectId::new(),
            kind: pdm_protocol::ItemKind::Part,
            title: title.into(),
            part_number: None,
            latest: pdm_protocol::VersionId::new(),
            main: None,
            revision: None,
            locks: vec![],
            in_review: false,
            created_by: None,
            changed_at: 0,
            configurations: Vec::new(),
        };
        let files = [file("/a", 300), file("/b", 100), file("/old", 0)];
        let named = |r: &Recent| match r {
            Recent::File(f) => f.path.clone(),
            Recent::Item(s) => s.title.clone(),
        };
        let (x, y) = (summary("X"), summary("Y"));
        let items = [(200, &x), (0, &y)];
        let got: Vec<String> = merge_recent(&files, items, 10).iter().map(named).collect();
        assert_eq!(got, ["/a", "X", "/b", "/old", "Y"]);
        let got: Vec<String> = merge_recent(&files, items, 2).iter().map(named).collect();
        assert_eq!(got, ["/a", "X"], "as many as it keeps");
    }

    #[test]
    fn a_part_view_round_trips_and_has_defaults() {
        let v: PartView = serde_json::from_value(json!({})).unwrap();
        assert!(v.planes && v.edges && v.grid && !v.render);
        assert!(
            v.plane_sizes.is_empty(),
            "an older file: planes suit the part"
        );
        let w = PartView {
            hidden: vec!["XY_Plane".into(), "body:Extrude".into()],
            plane_sizes: [("XY_Plane".to_string(), [-50.0, -20.0, 3000.0, 400.0])].into(),
            environment: Some("loft".into()),
            camera: Some(SavedCamera {
                target: [1.0, 2.0, 3.0],
                distance: 200.0,
                yaw: 0.5,
                pitch: 0.25,
                perspective: Some(30.0),
            }),
            ..Default::default()
        };
        let back: PartView = serde_json::from_value(json!(w)).unwrap();
        assert_eq!(back, w);
        let c = back.camera.unwrap().camera();
        assert_eq!(c.distance, 200.0);
        assert!(matches!(
            c.projection,
            cad_render::camera::Projection::Perspective { .. }
        ));
    }

    /// What a part's file brings is the part's own: its
    /// own section, and what its bodies use that the library lacks; an
    /// entry the library has is the library's, and the library is not
    /// changed.
    #[test]
    fn materials_a_part_brings_are_its_own() {
        let lib = Library::builtin();
        let mut used = Library::default();
        let mut steel = lib.material("Steel").unwrap().clone();
        steel.look.roughness = 0.9; // the library's stays
        used.materials.push(steel);
        // made on another computer: a name and an id this library lacks
        let mut unobtainium = lib.material("Titanium").unwrap().clone();
        unobtainium.name = "Unobtainium".into();
        unobtainium.id = cad_core::materials::new_id();
        unobtainium.categories.push("c-elsewhere".into());
        used.materials.push(unobtainium);
        let mut own = Library::default();
        let mut paint = lib.finish("Gloss Paint").unwrap().clone();
        paint.look.roughness = 0.6;
        own.finishes.push(paint);
        let out = own_from_file(&lib, Some(own), Some(&used));
        assert_eq!(out.names(LookKind::Material), ["Unobtainium"]);
        assert!(out.material("Unobtainium").unwrap().categories.is_empty());
        assert_eq!(out.finish("Gloss Paint").unwrap().look.roughness, 0.6);
        assert_eq!(
            lib.with_own(&out).look_of(LookKind::Material, "Steel"),
            lib.look_of(LookKind::Material, "Steel")
        );
        assert!(own_from_file(&lib, None, None).is_empty());
    }

    #[test]
    fn saved_files_take_the_extension() {
        assert_eq!(
            with_extension(Path::new("/a/Bracket"), KIND_PART),
            PathBuf::from("/a/Bracket.volapart")
        );
        assert_eq!(
            with_extension(Path::new("/a/v1.2"), KIND_ASSEMBLY),
            PathBuf::from("/a/v1.2.volaasm")
        );
        // another kind's becomes its own
        assert_eq!(
            with_extension(Path::new("/a/Bracket.voladraw"), KIND_PART),
            PathBuf::from("/a/Bracket.volapart")
        );
        // its own, Imbrex's store's or FreeCAD's stays as it is:
        // FreeCAD's is refused before the save, not renamed
        for name in [
            "/a/Bracket.volapart",
            "/a/item.vola",
            "/a/Bracket.VOLA",
            "/a/Bracket.FCStd",
            "/a/B.fcstd",
        ] {
            assert_eq!(
                with_extension(Path::new(name), KIND_PART),
                PathBuf::from(name)
            );
        }
    }

    /// A file is named as the engine's are by its extension, in any case
    /// (what it is comes from what it holds); the words are the engine's
    /// own (`cad-engine`'s files.rs).
    #[test]
    fn a_files_kind_is_its_extensions() {
        for name in [
            "/a/B.volapart",
            "/a/B.VolaAsm",
            "/a/B.voladraw",
            "/a/item.vola",
        ] {
            assert!(is_document(Path::new(name)), "{name}");
        }
        assert!(is_freecad(Path::new("/a/B.fcstd")) && !is_document(Path::new("/a/B.FCStd")));
        assert!(!is_document(Path::new("/a/B.step")) && !is_freecad(Path::new("/a/B.step")));
        assert_eq!(document_name("Part1-1", KIND_PART), "Part1-1.volapart");
        assert_eq!(document_name("Sheet", KIND_DRAWING), "Sheet.voladraw");
        assert_eq!(
            saves_not_words(Path::new("/a/Part1-1.FCStd"), KIND_ASSEMBLY),
            "Files are saved as .volapart, .volaasm, .voladraw and .volascript. Name the file Part1-1.volaasm."
        );
    }
}
