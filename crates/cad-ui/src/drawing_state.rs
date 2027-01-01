//! Drawings in the application state: tabs next to their part, the New
//! Drawing dialog, the drawing commands, the engine requests a drawing
//! makes (projections, references) and the replies, live updates when a
//! part changes, and export. The editing itself is in `drawing_edit`; this
//! is the glue to the kernel and the command registry. No GPUI.

use crate::app_state::{AppState, KernelReply, SketchTool, block, human_text};
use crate::busy::Task;
use crate::drawing_edit::{
    Dialog, DimMode, DrawingEditor, DrawingId, DropAt, ExportChoice, ExportFormat, Field, LeftTab,
    ModelDoc, Node, ProjKey, Request, RowSort, Sel, StyleKind, Tool,
};
use cad_brand::app;
use cad_core::ids::DocId;
use cad_drawing::layout::System;
use cad_drawing::model::{
    ComponentInfo, Drawing, HiddenLines, ModelId, Orient, TangentEdges, ViewKind, ViewScale,
};
use cad_drawing::standard::{Orientation, Paper, Scale, Standard};
use cad_drawing::style::{self, Arrow, HatchPattern, LineType, TextCase};
use cad_protocol::methods::drawing as pdrawing;
use cad_words::ui::drawing_state as words;
use serde_json::Value;
use std::collections::BTreeMap;

/// A view's hidden lines come with it, ready to be shown at once, up to so
/// many. A big assembly's are nearly all it has, a hundred megabytes of a
/// building's three views, and come when a view shows them.
const HIDDEN_AT_MOST: usize = 10_000;

/// What a new drawing starts with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FirstViews {
    /// Front, top and side, placed to fit.
    #[default]
    Standard3,
    /// The Model View tool, to place a view by hand.
    ModelView,
    Empty,
}

/// The New Drawing dialog: over a part (Make Drawing), or blank (the start
/// page's New Drawing; its views come once it is open). A paper and its
/// way up, and a sheet template drawn for it: the
/// template sets the standard, units and styles; the app's own take
/// Settings › Drawings'.
#[derive(Clone, Debug, PartialEq)]
pub struct NewDrawing {
    pub part: Option<DocId>,
    pub picker: crate::sheet_templates::Picker,
    /// Settings › Drawings' first views; not asked in the dialog (the Views
    /// tab places them), a script may say.
    pub views: FirstViews,
}

/// A drawing's own document, where it projects its parts' published
/// results in an engine of its own (`drawing.published`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnDoc {
    /// Being made: the drawing's requests wait for it.
    Opening,
    Open(DocId),
    /// Not to be (it could not be made): the parts' own engines answer, as
    /// before.
    Off,
}

/// A part whose tab closed while drawings drew it in their own documents
/// (`AppState::held_closed`): its file and uid, which
/// those documents read it from, and its sheet metal bodies as they hold it.
#[derive(Clone, Debug)]
pub(crate) struct HeldClosed {
    pub path: Option<std::path::PathBuf>,
    pub uid: Option<String>,
    /// Its sheet metal bodies as each configuration asked (none: its
    /// default), each body's lasting id and its name in the tree: what
    /// Flat Pattern lists with no tab to read them from.
    pub sheets: BTreeMap<Option<cad_core::ids::ConfigurationId>, HeldSheets>,
}

/// What a drawing's own document said of a closed part's sheet metal.
#[derive(Clone, Debug)]
pub(crate) enum HeldSheets {
    Asking,
    Known(Vec<(cad_core::ids::ObjectName, String)>),
    /// It could not say (the file did not read): Flat Pattern asks for the
    /// part open, as before.
    Unread,
}

/// Where a request of a drawing goes when its own document answers it:
/// that document, and the part it is about (its document, file and uid).
#[derive(Clone, Debug)]
struct Held {
    own: DocId,
    part: DocId,
    path: Option<std::path::PathBuf>,
    uid: Option<String>,
    /// Which of the part's configurations the request is about; none: its default.
    configuration: Option<cad_core::ids::ConfigurationId>,
    /// The part's tab is closed: the document holds it from its file
    /// (`AppState::held_closed`).
    closed: bool,
}

impl Held {
    fn part(&self) -> pdrawing::HeldPart {
        pdrawing::HeldPart {
            path: self.path.clone(),
            uid: self.uid.clone(),
            configuration: self.configuration,
        }
    }

    /// The part taken into the drawing's document before a request about
    /// it: from the part's engine while its tab is open, else from its file.
    async fn take(&self, k: &cad_kernel::KernelClient) -> Result<(), cad_kernel::KernelError> {
        if self.closed {
            return k
                .hold_closed_part_in_drawing(
                    self.own,
                    self.path.clone(),
                    self.uid.clone(),
                    self.configuration,
                )
                .await;
        }
        k.forward_part_to_drawing(
            self.part,
            self.own,
            self.path.clone(),
            self.uid.clone(),
            self.configuration,
        )
        .await
    }
}

/// The drawings' projections on their way to the engines and in them: one
/// asked for again, or no longer wanted, is not run if it still waits, and
/// one no longer wanted stops the engine working it out.
#[derive(Clone, Default)]
pub(crate) struct Projections(std::sync::Arc<std::sync::Mutex<ProjectionsAsked>>);

#[derive(Default)]
struct ProjectionsAsked {
    asks: u64,
    /// Each one's newest ask; none once it is answered or dropped.
    newest: BTreeMap<(DrawingId, ProjKey), u64>,
    /// The ask each lane's engine works on.
    running: BTreeMap<u32, u64>,
}

impl Projections {
    /// `at` asked for: the ask's number, for its job.
    fn ask(&self, at: (DrawingId, ProjKey)) -> u64 {
        let Ok(mut p) = self.0.lock() else {
            return 0;
        };
        p.asks += 1;
        let ask = p.asks;
        p.newest.insert(at, ask);
        ask
    }

    /// Whether ask `ask` of `at` is wanted still.
    fn wanted(&self, at: &(DrawingId, ProjKey), ask: u64) -> bool {
        self.0.lock().is_ok_and(|p| p.newest.get(at) == Some(&ask))
    }

    /// Ask `ask` of `at` goes to `lane`'s engine now; false where it is not
    /// wanted any more, or was asked for again.
    fn start(&self, lane: u32, at: &(DrawingId, ProjKey), ask: u64) -> bool {
        let Ok(mut p) = self.0.lock() else {
            return true;
        };
        let wanted = p.newest.get(at) == Some(&ask);
        if wanted {
            p.running.insert(lane, ask);
        }
        wanted
    }

    /// Whether ask `ask` of `at`, answered now, was still wanted.
    fn done(&self, lane: u32, at: &(DrawingId, ProjKey), ask: u64) -> bool {
        let Ok(mut p) = self.0.lock() else {
            return true;
        };
        if p.running.get(&lane) == Some(&ask) {
            p.running.remove(&lane);
        }
        let wanted = p.newest.get(at) == Some(&ask);
        if wanted {
            p.newest.remove(at);
        }
        wanted
    }

    /// `at` is not wanted any more: `stop` is called with the lane whose
    /// engine works on it, if one does, while nothing else can start there.
    fn drop_ask(&self, at: &(DrawingId, ProjKey), stop: impl Fn(u32)) {
        let Ok(mut p) = self.0.lock() else {
            return;
        };
        let Some(ask) = p.newest.remove(at) else {
            return;
        };
        if let Some((lane, _)) = p.running.iter().find(|(_, a)| **a == ask) {
            stop(*lane);
        }
    }

    /// Every projection of drawing `id`, closed.
    fn drop_all(&self, id: DrawingId, stop: impl Fn(u32)) {
        let keys: Vec<(DrawingId, ProjKey)> = match self.0.lock() {
            Ok(p) => p.newest.keys().filter(|k| k.0 == id).cloned().collect(),
            Err(_) => return,
        };
        for k in keys {
            self.drop_ask(&k, &stop);
        }
    }
}

/// Whether a failure says the drawing's own document is gone (its engine
/// started again): it is made again for the next request.
fn own_gone(e: &cad_kernel::KernelError) -> bool {
    e.rpc()
        .is_some_and(|r| r.code == cad_protocol::envelope::ErrorCode::DocumentNotFound)
}

/// Replies to a drawing's engine requests.
pub enum DrawingReply {
    /// The drawing's own document made (or why not).
    OwnOpened(Result<DocId, cad_words::Text>),
    /// Its own document is gone: made again for the next request; what
    /// the request it answered came to, after.
    OwnLost(Box<DrawingReply>),
    Projected {
        key: ProjKey,
        generation: u64,
        result: Box<pdrawing::ProjectResult>,
    },
    /// A check of the projection the drawing's file kept came back with
    /// the revision the model has now.
    Checked {
        key: ProjKey,
        generation: u64,
        revision: String,
    },
    ProjectFailed {
        key: ProjKey,
        message: cad_words::Text,
    },
    RefsAdded {
        ann: cad_drawing::model::AnnId,
        indices: Vec<usize>,
        refs: Vec<String>,
        /// The part the engine wrote them into (a part with no element ids
        /// yet, or its bar moved up): it has something to save.
        written: Option<DocId>,
    },
    Resolved(Vec<pdrawing::Resolved>),
    /// What the hole `element` is an edge of is, for Hole Callout.
    Hole {
        element: cad_core::ids::ElementName,
        component: Option<cad_core::ids::ObjectName>,
        callout: Option<pdrawing::HoleCallout>,
    },
    Failed(cad_words::Text),
    /// A projection not run: the same lines of a newer generation were
    /// asked for while it waited in the queue.
    Superseded,
    /// A hosted sketch's request solved (`sketch.solve_state`).
    SketchSolved {
        of: cad_drawing::sketches::SketchOf,
        name: cad_words::StepName,
        result: Box<cad_protocol::methods::sketch::ApplyResult>,
        then: crate::sketch_edit::AfterApply,
        new_externals: Vec<cad_drawing::model::Anchor>,
        drag: Option<cad_protocol::methods::sketch::DragPhase>,
    },
    SketchSolveFailed {
        of: cad_drawing::sketches::SketchOf,
        name: cad_words::StepName,
        message: cad_words::Text,
        /// The engine's own words, behind Details.
        detail: Option<String>,
        then: crate::sketch_edit::AfterApply,
        drag: Option<cad_protocol::methods::sketch::DragPhase>,
    },
    /// References made for a sketch's externals.
    SketchRefsAdded {
        of: cad_drawing::sketches::SketchOf,
        indices: Vec<usize>,
        refs: Vec<String>,
        written: Option<DocId>,
    },
    /// The sheet metal bodies of closed part `doc` as `configuration`, as
    /// the drawing's own document holds it.
    HeldSheets {
        doc: DocId,
        configuration: Option<cad_core::ids::ConfigurationId>,
        sheets: Result<Vec<(cad_core::ids::ObjectName, String)>, cad_words::Text>,
    },
}

impl DrawingReply {
    pub fn name(&self) -> &'static str {
        match self {
            DrawingReply::OwnOpened(_) => "drawing's document opened",
            DrawingReply::OwnLost(_) => "drawing's document lost",
            DrawingReply::Projected { .. } => "drawing projected",
            DrawingReply::Checked { .. } => "drawing checked",
            DrawingReply::ProjectFailed { .. } => "drawing project failed",
            DrawingReply::RefsAdded { .. } => "drawing refs added",
            DrawingReply::Resolved(_) => "drawing resolved",
            DrawingReply::Hole { .. } => "drawing hole read",
            DrawingReply::SketchRefsAdded { .. } => "drawing sketch refs added",
            DrawingReply::SketchSolved { .. } => "drawing sketch solved",
            DrawingReply::SketchSolveFailed { .. } => "drawing sketch solve failed",
            DrawingReply::Failed(_) => "drawing failed",
            DrawingReply::Superseded => "drawing projection superseded",
            DrawingReply::HeldSheets { .. } => "drawing held sheets",
        }
    }
}

/// What the hole is that the one element of `params` is an edge of.
async fn hole_said(
    k: &cad_kernel::KernelClient,
    params: pdrawing::ReferenceAddParams,
) -> Result<Option<pdrawing::HoleCallout>, cad_kernel::KernelError> {
    let (doc, part, configuration) = (params.doc, params.part.clone(), params.configuration);
    let refs = k.drawing_reference_add(params).await?.refs;
    let found = match part {
        Some(part) => k.drawing_reference_resolve_on(doc, refs, Some(part)).await,
        None => {
            k.drawing_reference_resolve_as(doc, refs, configuration)
                .await
        }
    };
    Ok(found?.results.into_iter().find_map(|r| r.hole))
}

/// Today's date and time for `{{date}}` and `{{time}}`, from the system
/// clock (UTC; no time-zone database in the app).
pub fn system_now(file_name: &str) -> System {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    // civil from days (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    System {
        date: format!("{y:04}-{m:02}-{d:02}"),
        time: format!("{:02}:{:02}", rem / 3600, (rem % 3600) / 60),
        file_name: file_name.to_owned(),
    }
}

impl AppState {
    /// The date and time a drawing's `{{date}}` and `{{time}}` read now:
    /// the clock's, or a scripted run's fixed ones, so captures do not
    /// change with the day.
    pub(crate) fn clock(&self, file_name: &str) -> System {
        if self.fixed_clock {
            System {
                date: "2026-10-11".into(),
                time: "12:00".into(),
                file_name: file_name.to_owned(),
            }
        } else {
            system_now(file_name)
        }
    }
}

fn arg_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key).and_then(Value::as_str)
}

fn arg_u32(args: &Value, key: &str) -> Option<u32> {
    args.get(key).and_then(Value::as_u64).map(|n| n as u32)
}

use crate::sheet_templates::{paper_named, pick};

impl AppState {
    pub fn drawing(&self) -> Option<&DrawingEditor> {
        let i = self.active_drawing.filter(|_| !self.start_page)?;
        self.drawings.get(i)
    }

    pub fn drawing_mut(&mut self) -> Option<&mut DrawingEditor> {
        let i = self.active_drawing.filter(|_| !self.start_page)?;
        self.drawings.get_mut(i)
    }

    pub(crate) fn drawing_by_id(&mut self, id: DrawingId) -> Option<&mut DrawingEditor> {
        self.drawings.iter_mut().find(|d| d.id == id)
    }

    /// The keymap context while a drawing is active: the tool's own, which
    /// falls back to `drawing`.
    pub fn drawing_key_context(&self) -> Option<&'static str> {
        let d = self.drawing()?;
        // a sketch tool at work takes the part sketcher's keys;
        // a sketch line selected keeps the drawing's
        if d.sketch_keys() {
            return Some("sketch");
        }
        Some(
            d.tool
                .as_ref()
                .and_then(|t| t.context())
                .map(|c| c.context())
                .unwrap_or("drawing"),
        )
    }

    /// Shows a part tab (leaving any drawing).
    pub fn show_part(&mut self, index: usize) {
        self.start_page = false;
        self.active_drawing = None;
        self.active_document = Some(index);
        self.active_ext = None;
    }

    pub fn show_drawing(&mut self, index: usize) {
        if index < self.drawings.len() {
            self.start_page = false;
            self.active_drawing = Some(index);
            self.active_ext = None;
        }
    }

    /// `drawing.new_from_part`: the New Drawing dialog over the part.
    /// `{"part": i}` names the part (the start page); else the one showing.
    fn open_new_drawing(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let d = match arg_u32(args, "part") {
            Some(i) => self.documents.get(i as usize),
            None => self.active(),
        };
        let Some(d) = d else {
            return Err(words::OPEN_A_PART_TO_MAKE_A.into());
        };
        // a drawing names its parts by their files
        if let Some(why) = self.virtual_refused(d) {
            return Err(why);
        }
        // an assembly draws its components
        if let Some(a) = &d.state.assembly {
            if a.components.is_empty() {
                return Err(words::THIS_ASSEMBLY_HAS_NO_COMPONENTS_YET.into());
            }
            let part = d.id;
            self.show_new_drawing(Some(part));
            return Ok(());
        }
        // The mock builds no solids but projects the showcase for any part.
        if self.kernel_solids && d.state.part.as_ref().is_none_or(|b| b.bodies.is_empty()) {
            return Err(words::THIS_PART_HAS_NO_SOLID_YET.into());
        }
        let part = d.id;
        self.show_new_drawing(Some(part));
        Ok(())
    }

    /// `drawing.add_model`: an open part joins the drawing, as many as it
    /// needs. `{"part": i}` names it; without, the one open part not in
    /// it yet, else the Models tab lists them. Under the PDM the list
    /// always, as Insert Components', since it also takes one from the
    /// PDM.
    fn add_model_command(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(d) = self.drawing() else {
            return Err(words::OPEN_A_DRAWING_FIRST.into());
        };
        let shown: Vec<DocId> = d.models.values().map(|m| m.doc).collect();
        let free: Vec<usize> = (0..self.documents.len())
            .filter(|i| !shown.contains(&self.documents[*i].id))
            .filter(|i| !crate::virtual_docs::is_virtual(&self.documents[*i]))
            .collect();
        if let Some(i) = arg_u32(args, "part") {
            let i = i as usize;
            if let Some(why) = self.documents.get(i).and_then(|d| self.virtual_refused(d)) {
                return Err(why);
            }
            if let Some(doc) = self.documents.get(i)
                && shown.contains(&doc.id)
            {
                return Err(words::label_is_already_in_this_drawing(&doc.state.label));
            }
            return self.add_model_to_drawing(i);
        }
        let pdm = self.pdm.on();
        match free.as_slice() {
            _ if pdm => {
                let d = self.drawing_mut().expect("a drawing, checked above");
                d.left_tab = LeftTab::Models;
                d.choosing_model = true;
                Ok(())
            }
            // none open to add: one from a file
            [] if self.files.native => self.add_model_from_file(&Value::Null),
            [] if self.documents.is_empty() => Err(words::NO_PART_IS_OPEN_OPEN_OR.into()),
            [] => Err(words::EVERY_OPEN_PART_IS_ALREADY_IN.into()),
            [i] => self.add_model_to_drawing(*i),
            _ => {
                let d = self.drawing_mut().expect("a drawing, checked above");
                d.left_tab = LeftTab::Models;
                d.choosing_model = true;
                Ok(())
            }
        }
    }

    /// The open part `i` becomes the showing drawing's model (one step).
    fn add_model_to_drawing(&mut self, i: usize) -> Result<(), cad_words::Text> {
        let Some(part) = self.documents.get(i) else {
            return Err(words::THAT_PART_IS_NOT_OPEN.into());
        };
        let assembly = part.state.assembly.is_some();
        if !assembly
            && self.kernel_solids
            && part.state.part.as_ref().is_none_or(|b| b.bodies.is_empty())
        {
            return Err(words::THIS_PART_HAS_NO_SOLID_YET.into());
        }
        let Some(body) = model_object(part) else {
            return Err(words::THIS_PART_HAS_NO_BODY.into());
        };
        let (doc, label) = (part.id, part.state.label.clone());
        let Some(d) = self.drawing_mut() else {
            return Err(words::OPEN_A_DRAWING_FIRST.into());
        };
        let m = d.add_model(&label, body, doc);
        if assembly && let Some(link) = d.drawing.models.iter_mut().find(|l| l.id == m) {
            link.assembly = true;
        }
        self.drawings_know_their_parts();
        self.sync_assembly_models();
        Ok(())
    }

    /// The part a command asked for is in the drawing: the command goes on
    /// (`DrawingEditor::wants_model`).
    fn go_on_with_model(&mut self) {
        if let Some(command) = self.drawing_mut().and_then(DrawingEditor::take_wanted) {
            self.run(command, Value::Null);
        }
    }

    /// `drawing.new`: the New Drawing dialog for a blank drawing.
    fn open_blank_drawing(&mut self) -> Result<(), cad_words::Text> {
        self.show_new_drawing(None);
        Ok(())
    }

    /// New Drawing open, its search empty.
    fn show_new_drawing(&mut self, part: Option<DocId>) {
        self.pdm
            .view
            .texts
            .remove(crate::sheet_templates::SEARCH_KEY);
        self.new_drawing = Some(self.new_drawing_defaults(part));
    }

    /// What New Drawing starts with: the template and paper used last
    /// (else Settings › Drawings' standard and paper), and Settings' first
    /// views.
    fn new_drawing_defaults(&self, part: Option<DocId>) -> NewDrawing {
        let lib = &self.templates.library;
        let recent = Some(self.settings.last_template.clone())
            .filter(|k| !k.is_empty() && lib.template(k).is_some());
        let chosen = recent.clone().unwrap_or_else(|| {
            cad_drawing::format::default_for(self.drawing_defaults.standard).into()
        });
        let orientation = if self.settings.orientation == "portrait" {
            Orientation::Portrait
        } else {
            Orientation::Landscape
        };
        let title = part
            .and_then(|p| self.documents.iter().find(|d| d.id == p))
            .map(|d| d.state.label.clone())
            .unwrap_or_else(|| words::DRAWING.text().into());
        let mut picker = crate::sheet_templates::Picker::new(
            self.drawing_defaults.paper,
            orientation,
            &chosen,
            &title,
        );
        picker.recent = recent;
        picker.date = self.clock("").date;
        // the app's own named and drawn as Settings › Drawings makes
        // them: ISO's at third angle is AS 1100
        picker.builtins = crate::sheet_templates::builtins_shown(&self.settings);
        picker.refresh(lib, cad_drawing::template::SheetRole::Following);
        NewDrawing {
            part,
            picker,
            views: self.settings.first_views(),
        }
    }

    /// `drawing.create`: makes the drawing the dialog describes.
    fn create_drawing(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let Some(nd) = self.new_drawing.clone() else {
            return Err(words::MAKE_DRAWING_STARTS_FROM_A_PART.into());
        };
        let mut nd = nd;
        if let Some(p) = arg_str(args, "paper").and_then(crate::sheet_templates::paper_named) {
            nd.picker.paper = p;
        }
        if let Some(k) = arg_str(args, "template") {
            nd.picker.chosen = k.to_owned();
        }
        let Some(entry) = self.template_entry(&nd.picker.chosen) else {
            return Err(words::THAT_SHEET_TEMPLATE_IS_NO_LONGER.into());
        };
        let fit = nd.picker.fit();
        if !entry.fits(&fit) {
            return Err(words::title_has_no_paper_label_sheet(
                &fit.paper_label(),
                &entry.title,
            ));
        }
        let part = match nd.part {
            Some(doc) => {
                let Some(part) = self.documents.iter().find(|d| d.id == doc) else {
                    self.new_drawing = None;
                    return Err(words::THAT_PART_IS_NO_LONGER_OPEN.into());
                };
                let Some(body) = model_object(part) else {
                    return Err(words::THIS_PART_HAS_NO_BODY.into());
                };
                Some((doc, part.state.label.clone(), body))
            }
            None => None,
        };
        self.next_drawing += 1;
        let n = self.next_drawing;
        let label = match &part {
            // a name the app gives is English in every language, as Sketch1
            Some((_, label, _)) => words::label_drawing(&label).english(),
            None => format!("Drawing{n}"),
        };
        let key = format!("{label}-{n}-{}", std::process::id());
        let mut drawing = Drawing::new(&label, &key, entry.standard);
        match &entry.template {
            // a template of the user's or the organisation's: its
            // settings, styles and variables
            Some(t) => {
                drawing.settings = t.drawing.settings.clone();
                drawing.styles = t.drawing.styles.clone();
                drawing.variables = t.drawing.variables.clone();
            }
            // the app's own: Settings › Drawings, what new drawings
            // started with before templates (each keeps its own copy:
            // Drawing Properties)
            None => {
                let (projection, units) =
                    crate::sheet_templates::builtin_settings(&self.settings, entry.standard);
                drawing.settings.linear_text = self.settings.linear_text.clone();
                drawing.settings.angle_text = self.settings.angle_text.clone();
                drawing.settings.radius_text = self.settings.radius_text.clone();
                drawing.settings.diameter_text = self.settings.diameter_text.clone();
                drawing.settings.projection = projection;
                drawing.settings.units = units;
                // Settings' decimals are for Settings' units; the other
                // standard's units bring their own
                drawing.settings.precision = if units == self.settings.units {
                    self.settings.precision
                } else {
                    units.precision()
                };
            }
        }
        // the model before the sheet, so ids run as they always have
        // (scripts name sheet 2)
        let mut models = BTreeMap::new();
        if let Some((doc, label, body)) = &part {
            let model = drawing.add_model(label, body.clone());
            // an assembly's: its views show components
            let assembly = self
                .documents
                .iter()
                .any(|d| d.id == *doc && d.state.assembly.is_some());
            if let Some(link) = drawing.models.iter_mut().find(|l| l.id == model) {
                link.assembly = assembly;
            }
            models.insert(
                model,
                ModelDoc {
                    doc: *doc,
                    object: body.clone(),
                    generation: 0,
                    missing: false,
                },
            );
        }
        let sheet = drawing.add_sheet(fit.paper, fit.orientation, None);
        if let Some(s) = drawing.sheet_mut(sheet) {
            s.custom = fit.custom;
        }
        drawing.use_template(sheet, &entry);
        // the file it will be, of the engine's
        let file_name = crate::files::document_name(&label, crate::files::KIND_DRAWING);
        let mut editor = DrawingEditor::new(
            DrawingId(n),
            drawing,
            models,
            if self.fixed_clock {
                // scripted runs: the same date and time every day, so
                // captures do not change with the clock
                System {
                    date: "2026-10-11".into(),
                    time: "12:00".into(),
                    file_name,
                }
            } else {
                system_now(&file_name)
            },
        );
        // a blank drawing waits for its views (Model View picks the part)
        let views = if part.is_some() {
            nd.views
        } else {
            FirstViews::Empty
        };
        match views {
            FirstViews::Standard3 => editor.standard_3_view(sheet),
            FirstViews::ModelView => editor.start(Tool::ModelView {
                orient: Orient::Front,
            }),
            FirstViews::Empty => {}
        }
        // a new drawing's own creation is not an undo step
        editor.undo.clear();
        editor.mark_saved();
        editor.snap_views = self.settings.snap_views;
        editor.set_quick_views(self.settings.quick_views);
        self.new_drawing = None;
        // the template, paper and way up used, chosen next time (a script's
        // are not the user's choice: "remember": false)
        if args.get("remember").and_then(Value::as_bool) != Some(false) {
            self.settings.last_template = entry.key.clone();
            self.settings.paper = fit.paper;
            self.settings.orientation = match fit.orientation {
                Orientation::Portrait => "portrait",
                Orientation::Landscape => "landscape",
            }
            .into();
            self.drawing_defaults.paper = fit.paper;
            self.save_settings();
        }
        // it opens on the Views tab, where its views are placed
        // next to its part: after the part's other drawings
        editor.sketch_look = self.settings.sketch_look;
        self.drawings.push(editor);
        // its part's uid and file from now
        self.drawings_know_their_parts();
        self.active_drawing = Some(self.drawings.len() - 1);
        self.active_ext = None;
        self.start_page = false;
        self.drawing_tab = crate::drawing_panels::DrawingTab::Views;
        // what its model says of itself before its views are asked for: the
        // display states' hidden bodies among it, or a big assembly's views
        // are worked out whole, then again without them
        self.sync_part_names();
        self.flush_drawings();
        Ok(())
    }

    /// The drawings of a part, in the order the tabs show them.
    pub fn drawings_of(&self, part: DocId) -> Vec<usize> {
        self.drawings
            .iter()
            .enumerate()
            .filter(|(_, d)| d.models.values().any(|m| m.doc == part))
            .map(|(i, _)| i)
            .collect()
    }

    /// A part saved: the views of an assembly as another of its
    /// configurations than it shows project again, as the engine reads the
    /// parts only that configuration uses from their files.
    pub(crate) fn drawings_other_configurations(&mut self, asm: DocId) {
        if self.configurations_drawn_apart(asm).is_empty() {
            return;
        }
        for d in &mut self.drawings {
            d.model_changed(asm);
        }
        self.flush_drawings();
    }

    /// What a drawing newly shows of an assembly as another configuration
    /// than it shows (a view set to one, a drawing opened, the assembly
    /// showing another): the parts open in engines of their own send the
    /// configurations that one uses, once each, so the
    /// view is not of what the assembly last held of them.
    fn send_drawn_apart(&mut self) {
        let asms: Vec<DocId> = self
            .documents
            .iter()
            .filter(|d| d.state.assembly.is_some())
            .map(|d| d.id)
            .collect();
        for a in asms {
            let now = self.configurations_drawn_apart(a);
            let was = self.drawn_apart_sent.get(&a).cloned().unwrap_or_default();
            let gained = now.iter().any(|c| !was.contains(c));
            if now.is_empty() {
                self.drawn_apart_sent.remove(&a);
            } else {
                self.drawn_apart_sent.insert(a, now);
            }
            if !gained {
                continue;
            }
            let parts: Vec<DocId> = self
                .documents
                .iter()
                .filter(|d| {
                    d.state.part.is_some()
                        && crate::engines::engine_of(d.id) != crate::engines::engine_of(a)
                })
                .map(|d| d.id)
                .collect();
            for p in parts {
                self.assemblies_part_changed_among(p, Some(&[a]));
            }
        }
    }

    /// A part changed: its drawings re-project and re-resolve.
    pub(crate) fn drawings_model_changed(&mut self, doc: DocId) {
        for d in &mut self.drawings {
            d.model_changed(doc);
        }
        self.flush_drawings();
    }

    /// Each drawing's models take their display states and what each hides
    /// as the model has them now: a view in a state that
    /// hides something else is another projection, asked for as it is wanted.
    fn sync_model_states(&mut self) {
        let shown: std::collections::BTreeSet<DocId> = self
            .drawings
            .iter()
            .flat_map(|e| e.models.values().map(|m| m.doc))
            .collect();
        type Known = (
            Vec<cad_drawing::model::ModelState>,
            Vec<cad_drawing::model::ModelExploded>,
        );
        // an assembly's exploded views with them
        let known: Vec<(DocId, Known)> = self
            .documents
            .iter()
            .filter(|d| shown.contains(&d.id))
            .filter_map(|d| Some((d.id, (model_states(d)?, crate::exploded::for_drawings(d)?))))
            .collect();
        for e in &mut self.drawings {
            let links: Vec<(ModelId, DocId)> = e.models.iter().map(|(m, x)| (*m, x.doc)).collect();
            let mut changed = false;
            for (model, doc) in links {
                if let Some((_, (states, exploded))) = known.iter().find(|(d, _)| *d == doc)
                    && let Some(link) = e.drawing.models.iter_mut().find(|l| l.id == model)
                    && (&link.states != states || &link.exploded != exploded)
                {
                    link.states = states.clone();
                    link.exploded = exploded.clone();
                    changed = true;
                }
            }
            if changed {
                e.pump();
                e.relayout();
            }
        }
    }

    /// Each drawing of an assembly takes its components as the assembly
    /// has them now (what its BOM counts and balloons number), and its
    /// views project again when the assembly changed: a component moved,
    /// hidden, inserted or gone, or a part of it edited.
    pub(crate) fn sync_assembly_models(&mut self) {
        let mut changed: Vec<DocId> = Vec::new();
        self.sync_model_states();
        // each as the drawings of it say its masses: in the assembly's unit,
        // or a drawing's own
        type Mass = Option<cad_core::units::MassUnit>;
        let mut seen: Vec<(DocId, Mass, Vec<ComponentInfo>, u64)> = Vec::new();
        for d in &self.documents {
            let Some(a) = d.state.assembly.as_ref() else {
                continue;
            };
            for e in &self.drawings {
                let mass = e.drawing.settings.mass;
                if e.models.values().any(|m| m.doc == d.id)
                    && !seen.iter().any(|s| s.0 == d.id && s.1 == mass)
                {
                    let units = cad_core::units::Units {
                        mass: mass.or(d.units.mass),
                        ..d.units
                    };
                    seen.push((d.id, mass, components_of(d, a, units), mark_of(d)));
                }
            }
        }
        for e in &mut self.drawings {
            let mut relayout = false;
            let mass = e.drawing.settings.mass;
            let links: Vec<(ModelId, DocId)> = e.models.iter().map(|(m, x)| (*m, x.doc)).collect();
            for (model, doc) in links {
                let Some((_, _, comps, mark)) =
                    seen.iter().find(|(d, m, ..)| *d == doc && *m == mass)
                else {
                    continue;
                };
                if let Some(link) = e.drawing.models.iter_mut().find(|l| l.id == model) {
                    link.assembly = true;
                    if &link.components != comps {
                        link.components = comps.clone();
                        relayout = true;
                    }
                }
                match e.assembly_marks.insert(model, *mark) {
                    Some(old) if old != *mark => changed.push(doc),
                    _ => {}
                }
            }
            if relayout {
                e.relayout();
            }
        }
        changed.sort();
        changed.dedup();
        for doc in changed {
            for e in &mut self.drawings {
                e.model_changed(doc);
            }
        }
        self.flush_drawings();
    }

    /// Part `doc`'s tab closed. A drawing whose own
    /// document draws it goes on from the part's file, which that document
    /// reads (`own_docs_part_closed`, `Held::take`): its views project, a
    /// dimension placed references the part and references resolve as
    /// before, so nothing is said. Its views project again only when the
    /// tab closed with changes not saved, which the file does not have.
    /// `held` is the part's file and uid when its drawings can do that (it
    /// was drawn apart and has a file). A drawing that cannot (the part
    /// never saved, an assembly's, its own document refused) keeps what it
    /// shows, and its canvas says the part is closed, with Open.
    pub(crate) fn drawings_part_closed(
        &mut self,
        doc: DocId,
        held: Option<(Option<std::path::PathBuf>, Option<String>)>,
        changed: bool,
    ) {
        let mut holding = false;
        for d in &mut self.drawings {
            let own = !matches!(self.drawing_docs.get(&d.id), Some(OwnDoc::Off));
            if held.is_some() && own {
                holding |= d.models.values().any(|m| m.doc == doc && !m.missing);
                if changed {
                    d.model_changed(doc);
                }
            } else {
                d.model_closed(doc);
            }
        }
        if holding && let Some((path, uid)) = held {
            self.held_closed.insert(
                doc,
                HeldClosed {
                    path,
                    uid,
                    sheets: BTreeMap::new(),
                },
            );
        }
    }

    /// Asks the drawings' own documents for the sheet metal bodies of each
    /// part they hold since its tab closed, as the configuration its model
    /// shows, once each: Flat Pattern lists them while
    /// the app has no tab to read them from.
    fn ask_held_sheets(&mut self) {
        type Ask = (
            DrawingId,
            DocId,
            Option<cad_core::ids::ConfigurationId>,
            DocId,
            Option<std::path::PathBuf>,
            Option<String>,
        );
        let mut asks: Vec<Ask> = Vec::new();
        for e in &self.drawings {
            let Some(OwnDoc::Open(own)) = self.drawing_docs.get(&e.id) else {
                continue;
            };
            for link in &e.drawing.models {
                let Some(m) = e.models.get(&link.id).filter(|m| !m.missing) else {
                    continue;
                };
                let Some(h) = self.held_closed.get(&m.doc) else {
                    continue;
                };
                let asked = |a: &Ask| a.1 == m.doc && a.2 == link.configuration;
                if h.sheets.contains_key(&link.configuration) || asks.iter().any(asked) {
                    continue;
                }
                asks.push((
                    e.id,
                    m.doc,
                    link.configuration,
                    *own,
                    h.path.clone(),
                    h.uid.clone(),
                ));
            }
        }
        for (id, doc, configuration, own, path, uid) in asks {
            if let Some(h) = self.held_closed.get_mut(&doc) {
                h.sheets.insert(configuration, HeldSheets::Asking);
            }
            let was = self.worker.lane;
            self.worker.lane = crate::engines::engine_of(own);
            self.worker.submit_as(Task::Background, move |k| {
                let got = block(k.drawing_held_sheets(own, path, uid, configuration));
                let gone = got.as_ref().is_err_and(own_gone);
                let reply = DrawingReply::HeldSheets {
                    doc,
                    configuration,
                    sheets: got
                        .map(|s| s.into_iter().map(|s| (s.body, s.label)).collect())
                        .map_err(|e| human_text(&e)),
                };
                let reply = if gone {
                    DrawingReply::OwnLost(Box::new(reply))
                } else {
                    reply
                };
                KernelReply::Drawing { drawing: id, reply }
            });
            self.worker.lane = was;
        }
    }

    /// A closed part's sheet metal bodies come back (`ask_held_sheets`).
    /// Asked again when the drawing's own document was lost meanwhile (its
    /// engine restarted), once it is made again.
    fn take_held_sheets(
        &mut self,
        id: DrawingId,
        doc: DocId,
        configuration: Option<cad_core::ids::ConfigurationId>,
        sheets: Result<Vec<(cad_core::ids::ObjectName, String)>, cad_words::Text>,
    ) {
        let again = !matches!(self.drawing_docs.get(&id), Some(OwnDoc::Open(_)));
        let Some(h) = self.held_closed.get_mut(&doc) else {
            return;
        };
        match sheets {
            Ok(s) => {
                h.sheets.insert(configuration, HeldSheets::Known(s));
            }
            Err(_) if again => {
                h.sheets.remove(&configuration);
            }
            Err(why) => {
                log::warn!("a closed part's sheet metal could not be read for its drawing: {why}");
                h.sheets.insert(configuration, HeldSheets::Unread);
            }
        }
    }

    /// The closed parts no open drawing draws any more are let go.
    pub(crate) fn prune_held_closed(&mut self) {
        let drawn: std::collections::BTreeSet<DocId> = self
            .drawings
            .iter()
            .flat_map(|e| e.models.values().map(|m| m.doc))
            .collect();
        self.held_closed.retain(|doc, _| drawn.contains(doc));
    }

    pub(crate) fn close_drawing(
        &mut self,
        index: usize,
        force: bool,
    ) -> Result<(), cad_words::Text> {
        let Some(d) = self.drawings.get(index) else {
            return Err(words::THAT_DRAWING_IS_NOT_OPEN.into());
        };
        // its file still being read: its tab goes, and so
        // does the read (`files::stop_reading`); still on its way from
        // Imbrex, it opens no more
        if let Some(opening) = d.opening.clone() {
            let tab = crate::windows::TabKey::Drawing(d.id);
            self.confirm_close_drawing = None;
            match opening.path() {
                Some(path) => {
                    self.drop_opening_drawing(index);
                    self.stop_reading(path);
                }
                None => self.drop_fetch(tab),
            }
            return Ok(());
        }
        // a merge under way: what was selected in it is lost
        // with the tab, asked first
        let doc = crate::pdm_docs::drawing_doc(d.id);
        if !force && self.merge_asks(doc, crate::pdm_merge_leave::Leaving::Tab) {
            return Ok(());
        }
        let Some(d) = self.drawings.get(index) else {
            return Err(words::THAT_DRAWING_IS_NOT_OPEN.into());
        };
        let runs = self.terminal_running(crate::pdm_docs::drawing_doc(d.id));
        if !force && (d.modified || runs.is_some()) {
            self.active_drawing = Some(index);
            self.active_ext = None;
            self.confirm_close_drawing = Some(d.id);
            return Ok(());
        }
        self.confirm_close_drawing = None;
        self.merge_closing(doc);
        let gone = self.drawings.remove(index);
        self.terminals
            .document_gone(crate::pdm_docs::drawing_doc(gone.id));
        self.active_drawing = match self.active_drawing {
            Some(a) if a == index => None,
            Some(a) if a > index => Some(a - 1),
            a => a,
        };
        self.drawing_gone(gone);
        // the last tab of a drawing whose part closed: the Start page
        self.start_page_if_nothing_open();
        Ok(())
    }

    /// The drawing `index` read again from `path`, in its tab: that stays where
    /// it is, in front or behind.
    pub(crate) fn read_drawing_again(
        &mut self,
        index: usize,
        path: std::path::PathBuf,
        item: pdm_protocol::ItemId,
    ) -> Result<(), cad_words::Text> {
        let (id, label) = {
            let e = self.drawings.get(index);
            let e = e.ok_or(words::THAT_DRAWING_IS_NOT_OPEN)?;
            (e.id, e.drawing.name.clone())
        };
        self.merge_closing(crate::pdm_docs::drawing_doc(id));
        // the tab as one shown from the click has it, until the file is read
        let last = self.push_drawing_tab(
            crate::files::Opening::Fetching(crate::files::Fetch {
                item,
                version: None,
                line: None,
                from: None,
                asked: std::time::Instant::now(),
                stop: Default::default(),
            }),
            label,
        );
        let mut waiting = self.drawings.remove(last);
        waiting.id = id;
        let gone = std::mem::replace(&mut self.drawings[index], waiting);
        self.drawing_gone(gone);
        self.open_fetched(crate::windows::TabKey::Drawing(id), path)
    }

    /// What was held for a drawing that is not shown any more, let go.
    fn drawing_gone(&mut self, mut gone: crate::drawing_edit::DrawingEditor) {
        self.projections
            .drop_all(gone.id, |lane| self.worker.stop(lane));
        if let Some(OwnDoc::Open(own)) = self.drawing_docs.remove(&gone.id) {
            self.close_own_doc(own);
        }
        // what the engine held in its parts for changes not kept goes
        // with them
        for r in gone.discard_refs() {
            if let Request::RemoveRefs { doc, refs, .. } = r {
                self.remove_refs_job(gone.id, doc, refs);
            }
        }
        self.pdm.docs.forget(crate::pdm_docs::drawing_doc(gone.id));
        self.prune_held_closed();
        self.close_drawn_behind(&gone);
    }

    /// The parts the drawing `gone` opened out of sight go with it, but one
    /// another drawing shows, or given a tab since.
    fn close_drawn_behind(&mut self, gone: &crate::drawing_edit::DrawingEditor) {
        let uses = |e: &crate::drawing_edit::DrawingEditor, doc: DocId| {
            e.models.values().any(|m| m.doc == doc && !m.missing)
        };
        let behind = &self.files.drawn_behind;
        let closes: Vec<(DocId, std::path::PathBuf)> = self
            .documents
            .iter()
            .filter(|d| d.background && uses(gone, d.id))
            .filter(|d| !self.drawings.iter().any(|e| uses(e, d.id)))
            .filter_map(|d| Some((d.id, d.state.path.clone()?)))
            .filter(|(_, p)| behind.iter().any(|b| crate::files::same_path(b, p)))
            .collect();
        for (doc, path) in closes {
            self.close_behind(doc, &path);
        }
    }

    /// A part read out of sight for a drawing that let it go meanwhile (closed,
    /// or read again from another version) goes as soon as it is here.
    pub(crate) fn close_if_let_go(&mut self, doc: DocId) {
        let mut models = self.drawings.iter().flat_map(|e| e.models.values());
        let Some(path) = self.doc(doc).and_then(|d| d.state.path.clone()) else {
            return;
        };
        let mut behind = self.files.drawn_behind.iter();
        if behind.any(|b| crate::files::same_path(b, &path)) && !models.any(|m| m.doc == doc) {
            self.close_behind(doc, &path);
        }
    }

    fn close_behind(&mut self, doc: DocId, path: &std::path::Path) {
        let others = |b: &std::path::PathBuf| !crate::files::same_path(b, path);
        self.files.drawn_behind.retain(others);
        self.run(
            "file.close",
            serde_json::json!({ "doc": doc.0, "force": true }),
        );
    }

    /// Sends what the drawings asked the engine for, and shows their
    /// messages.
    pub(crate) fn flush_drawings(&mut self) {
        self.open_merged_models();
        self.go_on_with_model();
        self.send_drawn_apart();
        self.ask_held_sheets();
        let mut jobs = Vec::new();
        let mut messages = Vec::new();
        let mut detail = None;
        let showing = self.active_drawing.filter(|_| !self.start_page);
        // a drawing of parts in engines that draw them in a document of
        // its own: that document first, its requests waiting for it
        let waiting = self.own_docs_wanted();
        for (i, d) in self.drawings.iter_mut().enumerate() {
            for key in d.take_dropped() {
                self.projections
                    .drop_ask(&(d.id, key), |lane| self.worker.stop(lane));
            }
            if waiting.contains(&d.id) {
                continue;
            }
            for r in d.take_requests_showing(showing == Some(i)) {
                jobs.push((d.id, r));
            }
            messages.extend(d.take_messages());
            if let Some(said) = d.take_detail() {
                detail = Some(said);
            }
        }
        // lines from the parts' meshes, at once: a batch a drawing and part
        let mut quick: BTreeMap<
            (DrawingId, DocId, cad_core::ids::ObjectName),
            Vec<crate::quick_views::Job>,
        > = BTreeMap::new();
        let mut other_configuration = vec![];
        let jobs: Vec<(DrawingId, Request)> = jobs
            .into_iter()
            .filter_map(|(id, request)| match request {
                Request::Quick {
                    key,
                    generation,
                    doc,
                    configuration,
                    object,
                    frame,
                    pixels,
                } => {
                    // the part's mesh is the configuration it shows: a view
                    // of another waits for the engine's lines
                    if !self.shows_configuration(doc, configuration) {
                        other_configuration.push((id, key, generation));
                        return None;
                    }
                    quick
                        .entry((id, doc, object))
                        .or_default()
                        .push(crate::quick_views::Job {
                            key,
                            generation,
                            frame,
                            pixels,
                        });
                    None
                }
                other => Some((id, other)),
            })
            .collect();
        for (id, key, generation) in other_configuration {
            if let Some(d) = self.drawing_by_id(id) {
                d.on_quick_unavailable(vec![(key, generation)]);
            }
        }
        for ((id, doc, object), batch) in quick {
            let shape = self
                .documents
                .iter()
                .find(|d| d.id == doc)
                .and_then(|d| d.scene.source_shared(&object));
            match shape {
                Some(shape) => self.quick.submit(id, shape, batch),
                None => {
                    if let Some(d) = self.drawing_by_id(id) {
                        d.on_quick_unavailable(
                            batch.into_iter().map(|j| (j.key, j.generation)).collect(),
                        );
                    }
                }
            }
        }
        // a drawing's views project, and its references resolve, while it
        // stays live (each view says it is projecting): nothing here holds
        // the app
        for (id, request) in jobs {
            // a part's request its drawing's own document answers
            if let Some(held) = self.held_route(id, &request) {
                self.submit_held(id, request, held);
                continue;
            }
            // a held reference lives in the part: it has something to save
            // (references by element id write nothing; an add says when it wrote)
            if let Some(doc) = request.part_written() {
                self.files.dirty.insert(doc);
            }
            match request {
                // taken out above
                Request::Quick { .. } => {}
                Request::Project {
                    key,
                    generation,
                    doc,
                    object,
                    frame,
                    section,
                    hide,
                    only,
                    flat,
                    check,
                    configuration,
                    state,
                    exploded,
                    hidden,
                    ..
                } => {
                    // asked for again or dropped before its turn comes, it
                    // is not run (a part edited twice runs its views'
                    // hidden-line removal once more, not twice)
                    let projections = self.projections.clone();
                    // in its document's own lane, one job at a time: a stop
                    // reaches this projection and nothing else
                    let was = self.worker.lane;
                    let lane = crate::engines::engine_of(doc);
                    self.worker.lane = lane;
                    let at = (id, key.clone());
                    let ask = projections.ask(at.clone());
                    // how finely its curves are drawn, as Settings says now
                    let curves = Some(self.settings.drawing_curves.asked());
                    self.worker.submit_as(Task::Background, move |k| {
                        if !projections.start(lane, &at, ask) {
                            return KernelReply::Drawing {
                                drawing: id,
                                reply: DrawingReply::Superseded,
                            };
                        }
                        let (moves, trails) = apart(exploded);
                        let params = pdrawing::ProjectParams {
                            moves,
                            trails,
                            curves,
                            state,
                            doc,
                            object,
                            frame,
                            section,
                            hidden: true,
                            hidden_at_most: (!hidden).then_some(HIDDEN_AT_MOST),
                            tangent: true,
                            hide,
                            only,
                            // an assembly's view as the configuration
                            // its model shows
                            configuration,
                            part: None,
                            flat,
                            check: check.clone(),
                        };
                        let result = block(k.drawing_project(params));
                        let wanted = projections.done(lane, &at, ask);
                        let reply = match result {
                            // stopped, as nobody waits for it
                            Err(_) if !wanted => DrawingReply::Superseded,
                            Ok(result) if check.is_some() => DrawingReply::Checked {
                                key,
                                generation,
                                revision: result.revision,
                            },
                            Ok(result) => DrawingReply::Projected {
                                key,
                                generation,
                                result: Box::new(result),
                            },
                            Err(e) => DrawingReply::ProjectFailed {
                                key,
                                message: human_text(&e),
                            },
                        };
                        KernelReply::Drawing { drawing: id, reply }
                    });
                    self.worker.lane = was;
                }
                Request::AddSketchRefs {
                    doc,
                    object,
                    holder,
                    of,
                    elements,
                    ..
                } => self.worker.submit_as(Task::Background, move |k| {
                    let (indices, names): (Vec<usize>, Vec<_>) = elements.into_iter().unzip();
                    let params = pdrawing::ReferenceAddParams {
                        doc,
                        object,
                        holder,
                        elements: names,
                        part: None,
                        flat: None,
                        component: None,
                        configuration: None,
                    };
                    let reply = match block(k.drawing_reference_add(params)) {
                        Ok(r) => DrawingReply::SketchRefsAdded {
                            of,
                            indices,
                            refs: r.refs,
                            written: r.written.then_some(doc),
                        },
                        Err(e) => DrawingReply::Failed(words::keep_the_sketch_on_the_model(
                            human_text(&e),
                        )),
                    };
                    KernelReply::Drawing { drawing: id, reply }
                }),
                // a drawing's sketch, solved detached
                Request::SketchSolve {
                    of,
                    name,
                    state,
                    ops,
                    drag,
                    then,
                    new_externals,
                } => self.worker.submit_as(Task::Background, move |k| {
                    use cad_protocol::methods::sketch::SolveStateParams;
                    let phase = drag.as_ref().map(|d| d.phase);
                    let params = SolveStateParams { state, ops, drag };
                    let reply = match block(k.sketch_solve_state(params)) {
                        Ok(result) => DrawingReply::SketchSolved {
                            of,
                            name,
                            result: Box::new(result),
                            then,
                            new_externals,
                            drag: phase,
                        },
                        Err(e) => DrawingReply::SketchSolveFailed {
                            of,
                            name,
                            message: human_text(&e),
                            detail: e.detail(),
                            then,
                            drag: phase,
                        },
                    };
                    KernelReply::Drawing { drawing: id, reply }
                }),
                Request::AddRefs {
                    doc,
                    configuration,
                    object,
                    holder,
                    ann,
                    elements,
                    flat,
                    component,
                } => self.worker.submit_as(Task::Background, move |k| {
                    let (indices, names): (Vec<usize>, Vec<_>) = elements.into_iter().unzip();
                    // through a component, on the assembly as the view is drawn
                    let configuration = configuration.filter(|_| component.is_some());
                    let params = pdrawing::ReferenceAddParams {
                        doc,
                        object,
                        holder,
                        elements: names,
                        part: None,
                        flat,
                        component,
                        configuration,
                    };
                    let reply = match block(k.drawing_reference_add(params)) {
                        Ok(r) => DrawingReply::RefsAdded {
                            ann,
                            indices,
                            refs: r.refs,
                            written: r.written.then_some(doc),
                        },
                        Err(e) => DrawingReply::Failed(words::keep_track_of_the_model_human(
                            human_text(&e),
                        )),
                    };
                    KernelReply::Drawing { drawing: id, reply }
                }),
                Request::Hole {
                    doc,
                    configuration,
                    object,
                    holder,
                    element,
                    flat,
                    component,
                } => self.worker.submit_as(Task::Background, move |k| {
                    let params = pdrawing::ReferenceAddParams {
                        doc,
                        object,
                        holder,
                        elements: vec![element.clone()],
                        part: None,
                        flat,
                        configuration: configuration.filter(|_| component.is_some()),
                        component: component.clone(),
                    };
                    let reply = match block(hole_said(k, params)) {
                        Ok(callout) => DrawingReply::Hole {
                            element,
                            component,
                            callout,
                        },
                        Err(e) => {
                            DrawingReply::Failed(words::check_the_model_human(human_text(&e)))
                        }
                    };
                    KernelReply::Drawing { drawing: id, reply }
                }),
                Request::Resolve {
                    doc,
                    configuration,
                    refs,
                } => {
                    self.worker.submit_as(Task::Background, move |k| {
                        // an assembly's references through its components, on it
                        // as their views are drawn
                        let reply =
                            match block(k.drawing_reference_resolve_as(doc, refs, configuration)) {
                                Ok(r) => DrawingReply::Resolved(r.results),
                                Err(e) => DrawingReply::Failed(words::check_the_model_human(
                                    human_text(&e),
                                )),
                            };
                        KernelReply::Drawing { drawing: id, reply }
                    })
                }
                Request::RemoveRefs { doc, refs, .. } => self.remove_refs_job(id, doc, refs),
                Request::Rebind {
                    doc,
                    reference,
                    element,
                    ..
                } => self.worker.submit_as(Task::Background, move |k| {
                    let params = pdrawing::RebindParams {
                        doc,
                        reference,
                        element,
                        part: None,
                    };
                    let reply = match block(k.drawing_reference_rebind(params)) {
                        Ok(()) => DrawingReply::Resolved(vec![]),
                        Err(e) => DrawingReply::Failed(words::re_attach_human(human_text(&e))),
                    };
                    KernelReply::Drawing { drawing: id, reply }
                }),
            }
        }
        // the drawing in front weighs its parts for {{mass}}
        self.drawings_want_mass();
        if let Some((text, error)) = messages.pop() {
            // a hosted sketch's failure: the engine's words behind Details
            match detail.filter(|(of, _)| error && *of == text) {
                Some((_, d)) => self.say_with_detail(text, Some(d)),
                None => self.say_status(text, error),
            }
        }
    }

    /// A click on a model's configuration pill in the Models tab: its
    /// part's configurations, to pick for every view of it.
    pub fn open_model_configuration_menu(&mut self, model: ModelId, at: (f32, f32)) {
        let Some(d) = self.drawing() else { return };
        let Some(link) = d.drawing.model(model) else {
            return;
        };
        let part_open = d.models.get(&model).is_some_and(|m| !m.missing);
        let entries = crate::menus::drawing_configurations(
            link,
            part_open,
            serde_json::json!({ "model": model.0 }),
        );
        self.menu = (!entries.is_empty()).then(|| crate::menus::OpenMenu::new(at, entries));
    }

    /// Whether part `doc` now shows the configuration a view naming
    /// `configuration` uses (none: its default; one it lacks: its default).
    /// The configurations of assembly `asm` that a drawing's views show and
    /// it does not: the engine draws each from a copy of
    /// it, which takes what the assembly holds of its parts, so the parts'
    /// engines send it those configurations of their parts too.
    pub(crate) fn configurations_drawn_apart(
        &self,
        asm: DocId,
    ) -> Vec<cad_core::ids::ConfigurationId> {
        let Some(all) = self.doc(asm).map(|d| d.configurations()) else {
            return vec![];
        };
        let mut apart = vec![];
        for d in &self.drawings {
            for l in d.drawing.models.iter().filter(|l| l.assembly) {
                if d.models.get(&l.id).is_none_or(|m| m.doc != asm)
                    || self.shows_configuration(asm, l.configuration)
                {
                    continue;
                }
                let used = l
                    .configuration
                    .filter(|id| all.iter().any(|c| c.id == *id))
                    .or_else(|| all.iter().find(|c| c.default).map(|c| c.id));
                if let Some(id) = used
                    && !apart.contains(&id)
                {
                    apart.push(id);
                }
            }
        }
        apart
    }

    fn shows_configuration(
        &self,
        doc: DocId,
        configuration: Option<cad_core::ids::ConfigurationId>,
    ) -> bool {
        let Some(d) = self.documents.iter().find(|d| d.id == doc) else {
            return true;
        };
        let all = d.configurations();
        if all.len() < 2 {
            return true;
        }
        let used = configuration
            .filter(|id| all.iter().any(|c| c.id == *id))
            .or_else(|| all.iter().find(|c| c.default).map(|c| c.id));
        all.iter().find(|c| c.showing).map(|c| c.id) == used
    }

    /// Whether part `doc` is open here as a part (not an assembly, whose
    /// drawing draws its components where it is) in an engine whose
    /// documents draw parts' published results, or was, and its drawings'
    /// own documents hold it from its file since its tab closed.
    pub(crate) fn drawn_apart(&self, doc: DocId) -> bool {
        if self.held_closed.contains_key(&doc) {
            return true;
        }
        self.documents
            .iter()
            .any(|d| d.id == doc && d.state.part.is_some() && d.state.assembly.is_none())
            && self
                .worker
                .pool
                .as_ref()
                .is_some_and(|p| p.draws(crate::engines::engine_of(doc)))
    }

    /// The drawings whose own documents are not made yet (each asked for
    /// now, once): their requests wait for them.
    fn own_docs_wanted(&mut self) -> Vec<DrawingId> {
        let mut waiting = vec![];
        let mut open = vec![];
        for d in &self.drawings {
            if !d
                .models
                .values()
                .any(|m| !m.missing && self.drawn_apart(m.doc))
            {
                continue;
            }
            match self.drawing_docs.get(&d.id) {
                Some(OwnDoc::Open(_)) | Some(OwnDoc::Off) => {}
                Some(OwnDoc::Opening) => waiting.push(d.id),
                None => {
                    open.push((d.id, d.label().to_owned()));
                    waiting.push(d.id);
                }
            }
        }
        for (id, label) in open {
            self.drawing_docs.insert(id, OwnDoc::Opening);
            // a new document goes to an engine of its own (the pool's), off
            // every part's lane
            let was = self.worker.lane;
            self.worker.lane = crate::app_state::PAGE_LANE;
            self.worker.submit_as(Task::Background, move |k| {
                let made = block(k.doc_new(&label, false))
                    .map(|info| info.id)
                    .map_err(|e| human_text(&e));
                KernelReply::Drawing {
                    drawing: id,
                    reply: DrawingReply::OwnOpened(made),
                }
            });
            self.worker.lane = was;
        }
        waiting
    }

    /// Where `request` of drawing `id` goes when its own document answers
    /// it: a request about a part that document draws.
    fn held_route(&self, id: DrawingId, request: &Request) -> Option<Held> {
        let Some(OwnDoc::Open(own)) = self.drawing_docs.get(&id) else {
            return None;
        };
        let (part, configuration) = match request {
            Request::Project {
                doc, configuration, ..
            }
            | Request::AddSketchRefs {
                doc, configuration, ..
            }
            | Request::AddRefs {
                doc, configuration, ..
            }
            | Request::Hole {
                doc, configuration, ..
            }
            | Request::Resolve {
                doc, configuration, ..
            }
            | Request::RemoveRefs {
                doc, configuration, ..
            }
            | Request::Rebind {
                doc, configuration, ..
            } => (*doc, *configuration),
            Request::SketchSolve { .. } | Request::Quick { .. } => return None,
        };
        if !self.drawn_apart(part) {
            return None;
        }
        // its tab, else its file since the tab closed
        let (path, uid, closed) = match self.documents.iter().find(|d| d.id == part) {
            Some(d) => (d.state.path.clone(), d.state.uid.clone(), false),
            None => {
                let h = self.held_closed.get(&part)?;
                (h.path.clone(), h.uid.clone(), true)
            }
        };
        Some(Held {
            own: *own,
            part,
            path,
            uid,
            configuration,
            closed,
        })
    }

    /// A part's request answered by its drawing's own document, in that
    /// document's lane: the part's result taken there first (only the
    /// bodies it lacks come with bytes; nothing but versions when the part
    /// has not changed), so the part's engine goes on modelling while the
    /// drawing projects.
    fn submit_held(&mut self, id: DrawingId, request: Request, held: Held) {
        log::debug!(
            target: "cad::drawings",
            "{} of part {:?} in the drawing's own document {:?} (engine {})",
            match &request {
                Request::Project { .. } => "a projection",
                Request::Resolve { .. } => "references resolved",
                _ => "references",
            },
            held.part,
            held.own,
            crate::engines::engine_of(held.own)
        );
        let was = self.worker.lane;
        self.worker.lane = crate::engines::engine_of(held.own);
        // a reply, or the drawing's own document gone and made again next time
        let lost = |e: &cad_kernel::KernelError, reply: DrawingReply| {
            if own_gone(e) {
                DrawingReply::OwnLost(Box::new(reply))
            } else {
                reply
            }
        };
        match request {
            Request::Project {
                key,
                generation,
                object,
                frame,
                section,
                hide,
                only,
                flat,
                check,
                state,
                exploded,
                hidden,
                ..
            } => {
                let projections = self.projections.clone();
                let lane = self.worker.lane;
                let at = (id, key.clone());
                let ask = projections.ask(at.clone());
                // how finely its curves are drawn, as Settings says now
                let curves = Some(self.settings.drawing_curves.asked());
                self.worker.submit_as(Task::Background, move |k| {
                    let superseded = || KernelReply::Drawing {
                        drawing: id,
                        reply: DrawingReply::Superseded,
                    };
                    if !projections.wanted(&at, ask) {
                        return superseded();
                    }
                    let (moves, trails) = apart(exploded);
                    let params = pdrawing::ProjectParams {
                        moves,
                        trails,
                        curves,
                        state,
                        doc: held.own,
                        object,
                        frame,
                        section,
                        hidden: true,
                        hidden_at_most: (!hidden).then_some(HIDDEN_AT_MOST),
                        tangent: true,
                        hide,
                        only,
                        // the part's is its held part's
                        configuration: None,
                        part: Some(held.part()),
                        flat,
                        check: check.clone(),
                    };
                    // the part is taken in whole, then stopping is safe
                    let taken = block(held.take(k));
                    if taken.is_ok() && !projections.start(lane, &at, ask) {
                        return superseded();
                    }
                    let result = taken.and_then(|()| block(k.drawing_project(params)));
                    let wanted = projections.done(lane, &at, ask);
                    let reply = match result {
                        // stopped, as nobody waits for it; a document gone
                        // is still made again
                        Err(e) if !wanted => lost(&e, DrawingReply::Superseded),
                        Ok(result) if check.is_some() => DrawingReply::Checked {
                            key,
                            generation,
                            revision: result.revision,
                        },
                        Ok(result) => DrawingReply::Projected {
                            key,
                            generation,
                            result: Box::new(result),
                        },
                        Err(e) => lost(
                            &e,
                            DrawingReply::ProjectFailed {
                                key,
                                message: human_text(&e),
                            },
                        ),
                    };
                    KernelReply::Drawing { drawing: id, reply }
                });
            }
            Request::AddSketchRefs {
                object,
                holder,
                of,
                elements,
                ..
            } => self.worker.submit_as(Task::Background, move |k| {
                let (indices, names): (Vec<usize>, Vec<_>) = elements.into_iter().unzip();
                let params = pdrawing::ReferenceAddParams {
                    doc: held.own,
                    object,
                    holder,
                    elements: names,
                    part: Some(held.part()),
                    flat: None,
                    component: None,
                    configuration: None,
                };
                let reply = match block(async {
                    held.take(k).await?;
                    k.drawing_reference_add(params).await
                }) {
                    Ok(r) => DrawingReply::SketchRefsAdded {
                        of,
                        indices,
                        refs: r.refs,
                        written: None,
                    },
                    Err(e) => lost(
                        &e,
                        DrawingReply::Failed(words::keep_the_sketch_on_the_model(human_text(&e))),
                    ),
                };
                KernelReply::Drawing { drawing: id, reply }
            }),
            Request::AddRefs {
                object,
                holder,
                ann,
                elements,
                flat,
                component,
                ..
            } => self.worker.submit_as(Task::Background, move |k| {
                let (indices, names): (Vec<usize>, Vec<_>) = elements.into_iter().unzip();
                let params = pdrawing::ReferenceAddParams {
                    doc: held.own,
                    object,
                    holder,
                    elements: names,
                    part: Some(held.part()),
                    flat,
                    component,
                    configuration: None,
                };
                let reply = match block(async {
                    held.take(k).await?;
                    k.drawing_reference_add(params).await
                }) {
                    Ok(r) => DrawingReply::RefsAdded {
                        ann,
                        indices,
                        refs: r.refs,
                        written: None,
                    },
                    Err(e) => lost(
                        &e,
                        DrawingReply::Failed(words::keep_track_of_the_model_human(human_text(&e))),
                    ),
                };
                KernelReply::Drawing { drawing: id, reply }
            }),
            Request::Hole {
                object,
                holder,
                element,
                flat,
                component,
                ..
            } => self.worker.submit_as(Task::Background, move |k| {
                let params = pdrawing::ReferenceAddParams {
                    doc: held.own,
                    object,
                    holder,
                    elements: vec![element.clone()],
                    part: Some(held.part()),
                    flat,
                    component: component.clone(),
                    configuration: None,
                };
                let reply = match block(async {
                    held.take(k).await?;
                    hole_said(k, params).await
                }) {
                    Ok(callout) => DrawingReply::Hole {
                        element,
                        component,
                        callout,
                    },
                    Err(e) => lost(
                        &e,
                        DrawingReply::Failed(words::check_the_model_human(human_text(&e))),
                    ),
                };
                KernelReply::Drawing { drawing: id, reply }
            }),
            Request::Resolve { refs, .. } => self.worker.submit_as(Task::Background, move |k| {
                let reply = match block(async {
                    held.take(k).await?;
                    k.drawing_reference_resolve_on(held.own, refs, Some(held.part()))
                        .await
                }) {
                    Ok(r) => DrawingReply::Resolved(r.results),
                    Err(e) => lost(
                        &e,
                        DrawingReply::Failed(words::check_the_model_human(human_text(&e))),
                    ),
                };
                KernelReply::Drawing { drawing: id, reply }
            }),
            Request::RemoveRefs { refs, .. } => self.worker.submit_as(Task::Background, move |k| {
                let reply =
                    match block(k.drawing_reference_remove_on(held.own, refs, Some(held.part()))) {
                        Ok(()) => DrawingReply::Resolved(vec![]),
                        Err(e) => lost(
                            &e,
                            DrawingReply::Failed(words::tidy_the_parts_references_human(
                                human_text(&e),
                            )),
                        ),
                    };
                KernelReply::Drawing { drawing: id, reply }
            }),
            Request::Rebind {
                reference, element, ..
            } => self.worker.submit_as(Task::Background, move |k| {
                let params = pdrawing::RebindParams {
                    doc: held.own,
                    reference,
                    element,
                    part: Some(held.part()),
                };
                let reply = match block(k.drawing_reference_rebind(params)) {
                    Ok(()) => DrawingReply::Resolved(vec![]),
                    Err(e) => lost(
                        &e,
                        DrawingReply::Failed(words::re_attach_human(human_text(&e))),
                    ),
                };
                KernelReply::Drawing { drawing: id, reply }
            }),
            // routed above: never here
            Request::SketchSolve { .. } | Request::Quick { .. } => {}
        }
        self.worker.lane = was;
    }

    /// A drawing's own document closed with it, in its own lane.
    fn close_own_doc(&mut self, own: DocId) {
        let was = self.worker.lane;
        self.worker.lane = crate::engines::engine_of(own);
        self.worker.submit_as(Task::Background, move |k| {
            let _ = block(k.doc_close(own));
            KernelReply::Drawing {
                drawing: DrawingId(u32::MAX),
                reply: DrawingReply::Superseded,
            }
        });
        self.worker.lane = was;
    }

    /// Part `part`'s tab closed: the drawings drawing it in their own
    /// documents read it from its file (a part never saved goes), so they
    /// keep its last saved state.
    pub(crate) fn own_docs_part_closed(
        &mut self,
        part: DocId,
        path: Option<std::path::PathBuf>,
        uid: Option<String>,
    ) {
        let owns: Vec<DocId> = self
            .drawings
            .iter()
            .filter(|d| d.models.values().any(|m| m.doc == part))
            .filter_map(|d| match self.drawing_docs.get(&d.id) {
                Some(OwnDoc::Open(own)) => Some(*own),
                _ => None,
            })
            .collect();
        for own in owns {
            let (path, uid) = (path.clone(), uid.clone());
            let was = self.worker.lane;
            self.worker.lane = crate::engines::engine_of(own);
            self.worker.submit_as(Task::Background, move |k| {
                let _ = block(k.drawing_part_closed(own, path, uid));
                KernelReply::Drawing {
                    drawing: DrawingId(u32::MAX),
                    reply: DrawingReply::Superseded,
                }
            });
            self.worker.lane = was;
        }
    }

    /// Asks the part `doc` to forget references a drawing no longer uses; nobody waits on it.
    fn remove_refs_job(&mut self, drawing: DrawingId, doc: DocId, refs: Vec<String>) {
        self.worker.submit_as(Task::Background, move |k| {
            let reply = match block(k.drawing_reference_remove(doc, refs)) {
                Ok(()) => DrawingReply::Resolved(vec![]),
                Err(e) => {
                    DrawingReply::Failed(words::tidy_the_parts_references_human(human_text(&e)))
                }
            };
            KernelReply::Drawing { drawing, reply }
        })
    }

    /// Drawing views' lines from the parts' meshes that came back: each
    /// drawing shows them. Whether anything did.
    pub(crate) fn take_quick_views(&mut self) -> bool {
        let done = self.quick.drain();
        let any = !done.is_empty();
        for batch in done {
            log::debug!(
                target: "cad::latency",
                "quick views: {} from the mesh in {:.1} ms",
                batch.lines.len(),
                batch.took.as_secs_f64() * 1e3
            );
            let Some(d) = self.drawing_by_id(batch.drawing) else {
                continue;
            };
            for (key, generation, pixels, result) in batch.lines {
                d.on_quick(key, generation, pixels, result);
            }
            if !batch.failed.is_empty() {
                d.on_quick_unavailable(batch.failed);
            }
        }
        any
    }

    pub(crate) fn apply_drawing(&mut self, id: DrawingId, reply: DrawingReply) {
        let reply = match reply {
            DrawingReply::OwnOpened(made) => {
                match made {
                    Ok(own) if self.drawing_by_id(id).is_some() => {
                        self.drawing_docs.insert(id, OwnDoc::Open(own));
                    }
                    // closed while it was made
                    Ok(own) => self.close_own_doc(own),
                    Err(why) => {
                        log::warn!("a drawing's own document could not be made: {why}");
                        self.drawing_docs.insert(id, OwnDoc::Off);
                    }
                }
                self.flush_drawings();
                return;
            }
            DrawingReply::OwnLost(then) => {
                self.drawing_docs.remove(&id);
                *then
            }
            other => other,
        };
        // a closed part's, kept whether or not its drawing is still open
        if let DrawingReply::HeldSheets {
            doc,
            configuration,
            sheets,
        } = reply
        {
            self.take_held_sheets(id, doc, configuration, sheets);
            return;
        }
        let Some(d) = self.drawing_by_id(id) else {
            return;
        };
        match reply {
            DrawingReply::OwnOpened(_)
            | DrawingReply::OwnLost(_)
            | DrawingReply::HeldSheets { .. } => {}
            DrawingReply::Projected {
                key,
                generation,
                result,
            } => d.on_projected(key, generation, *result),
            DrawingReply::Checked {
                key,
                generation,
                revision,
            } => d.on_checked(key, generation, revision),
            DrawingReply::ProjectFailed { key, message } => d.on_project_failed(key, message),
            DrawingReply::RefsAdded {
                ann,
                indices,
                refs,
                written,
            } => {
                d.on_refs_added(ann, indices, refs);
                if let Some(doc) = written {
                    self.files.dirty.insert(doc);
                }
            }
            DrawingReply::Hole {
                element,
                component,
                callout,
            } => d.on_hole(&element, component.as_ref(), callout),
            DrawingReply::Resolved(results) => {
                if !results.is_empty() {
                    d.on_resolved(results)
                }
            }
            DrawingReply::SketchSolved {
                of,
                name,
                result,
                then,
                new_externals,
                drag,
            } => {
                let r = *result;
                d.on_sketch_solved(
                    of,
                    name,
                    r.state,
                    r.new_geometry,
                    r.new_constraints,
                    then,
                    new_externals,
                    drag,
                )
            }
            DrawingReply::SketchSolveFailed {
                of,
                name,
                message,
                detail,
                then,
                drag,
            } => d.on_sketch_failed(of, &name, &message, detail.as_deref(), then, drag),
            DrawingReply::SketchRefsAdded {
                of,
                indices,
                refs,
                written,
            } => {
                d.on_sketch_refs_added(of, indices, refs);
                if let Some(doc) = written {
                    self.files.dirty.insert(doc);
                }
            }
            DrawingReply::Failed(message) => {
                // a script's change waiting for it is refused instead
                if !self.script_drawing_failed(id, &message) {
                    self.say_status(message, true);
                }
                return;
            }
            // the newer one answers
            DrawingReply::Superseded => return,
        }
        self.flush_drawings();
    }

    /// Commands while a drawing is the active document, and the ones that
    /// start one. `None`: not a drawing command (the part's handler runs).
    pub(crate) fn drawing_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        // a drawing's sketch answers the part sketcher's commands:
        // its tools and its editor's. What it does not know
        // goes on to the drawing's and the window's (Show Tab, ...), not to
        // "not built yet".
        // One tool at a time: the one at work is kept as OK
        // keeps it, then the other starts; the same asked
        // again carries on
        match self.drawing().and_then(|d| d.second_tool(id)) {
            Some(Ok(())) => return Some(Ok(())),
            Some(Err(_)) => {
                if let Some(d) = self.drawing_mut() {
                    d.make_way();
                }
                self.flush_drawings();
                if let Some(r) = self.drawing().and_then(|d| d.second_tool(id)) {
                    return Some(r);
                }
            }
            None => {}
        }
        if self.drawing().is_some()
            && (SketchTool::from_command(id).is_some()
                || SketchTool::from_construction(id).is_some()
                || cad_sketch::relations::Relation::from_command(id).is_some()
                || self.drawing().is_some_and(|d| d.sketch_active()))
            && let Some(r) = self.drawing_sketch_command(id, args)
        {
            return Some(r);
        }
        match id {
            "drawing.new_from_part" => return Some(self.open_new_drawing(args)),
            "drawing.new" => return Some(self.open_blank_drawing()),
            // {"part": i}: the open part i becomes the showing drawing's model
            "drawing.add_model" => return Some(self.add_model_command(args)),
            // the views' new link reads what that configuration has of its
            // own (its part number in the title block)
            "drawing.view_configuration" => {
                let r = self.drawing_command_inner(id, args);
                self.sync_part_names();
                return r;
            }
            "drawing.create" => return Some(self.create_drawing(args)),
            "drawing.new_dialog" => return Some(self.set_new_drawing(args)),
            "sheet.template_dialog" => return Some(self.set_sheet_template(args)),
            "sheet.use_template" => return Some(self.use_sheet_template(args)),
            "sheet.reload_template" => return Some(self.reload_sheet_template(args)),
            "sheet.locate_template" => return Some(self.locate_sheet_template(args)),
            "drawing.set" if arg_str(args, "prop") == Some("template") => {
                return Some(self.set_sheet_template_prop(args));
            }
            "window.show_tab" => return Some(self.show_tab(args)),
            "file.close" if args.get("drawing").is_some() => {
                let i = arg_u32(args, "drawing").unwrap_or(0) as usize;
                if args.get("cancel").and_then(Value::as_bool).unwrap_or(false) {
                    self.confirm_close_drawing = None;
                    self.windows.stop_closing();
                    return Some(Ok(()));
                }
                let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
                return Some(self.close_drawing(i, force));
            }
            _ => {}
        }
        let mass = self.drawing()?.drawing.settings.mass;
        let result = self.drawing_command_inner(id, args);
        // its title block's and its bills' masses in the unit just chosen,
        // or an Undo's
        if self
            .drawing()
            .is_some_and(|e| e.drawing.settings.mass != mass)
        {
            self.sync_part_names();
        }
        self.flush_drawings();
        result
    }

    /// A sketch command in a drawing: a tool starts on the hosted sketch,
    /// an editor command goes to its editor. `None`: not one of them.
    fn drawing_sketch_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if let Some(tool) = SketchTool::from_command(id)
            && self.drawing().is_some()
        {
            self.note_tool(tool);
            // Insert Sketch Entity lists what there is
            if tool == SketchTool::InsertEntity {
                self.list_templates();
            }
        }
        // its pane's list and a copy's version, as a part's sketch has them
        if matches!(
            id,
            "sketch.insert_pick" | "sketch.entity_search" | "sketch.template_version"
        ) {
            return self.insert_command(id, args);
        }
        // Text's font list, as a part's sketch has it
        if let Some(done) = self.font_list_command(id, args) {
            return Some(done);
        }
        let d = self.drawing_mut()?;
        let construction = SketchTool::from_construction(id);
        if let Some(tool) = SketchTool::from_command(id).or(construction) {
            let r = d.start_sketch_tool(tool);
            if construction.is_some()
                && let Some(h) = &mut d.sketch
            {
                h.editor.draw_construction(tool);
            }
            d.flush_sketch_requests();
            return Some(r);
        }
        let r = match id {
            "sketch.cancel" => {
                d.escape();
                Some(Ok(()))
            }
            // the tray's Done and Cancel for a sketch tool; the part
            // sketcher's Exit Sketch is its OK here, a drawing's sketches
            // being modeless
            "drawing.done" | "sketch.exit" if d.sketching() => {
                d.finish_sketch_tool();
                Some(Ok(()))
            }
            // nothing to exit: no sketch is opened in a drawing
            "sketch.exit" => Some(Ok(())),
            "drawing.cancel" if d.sketching() => {
                d.end_sketch_tool();
                Some(Ok(()))
            }
            // a relation with nothing at work picks in the sketch under the
            // pointer
            _ if cad_sketch::relations::Relation::from_command(id).is_some()
                && !d.sketch_active() =>
            {
                if let Some(r) = cad_sketch::relations::Relation::from_command(id) {
                    d.start_sketch_relation(r);
                }
                Some(Ok(()))
            }
            // the drawing's undo owns its sketches' history
            "edit.undo"
            | "edit.redo"
            | "sketch.snap_points"
            | "sketch.snap_curves"
            | "sketch.snap_inference" => None,
            _ => {
                let h = d.sketch.as_mut()?;
                crate::app_state::editor_command(&mut h.editor, id, args)
            }
        };
        d.flush_sketch_requests();
        r
    }

    /// `drawing.new_dialog`: the picker's paper (`paper`), way up
    /// (`orientation`), template (`template`, a key) and search
    /// (`search`); `views` for a script (`standard3`, `model_view`,
    /// `empty`); `cancel` closes it.
    fn set_new_drawing(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let lib = self.templates.library.clone();
        let Some(nd) = &mut self.new_drawing else {
            return Ok(());
        };
        if args.get("cancel").and_then(Value::as_bool).unwrap_or(false) {
            self.new_drawing = None;
            return Ok(());
        }
        pick(&mut nd.picker, args);
        match arg_str(args, "views") {
            Some("standard3") => nd.views = FirstViews::Standard3,
            Some("model_view") => nd.views = FirstViews::ModelView,
            Some("empty") => nd.views = FirstViews::Empty,
            _ => {}
        }
        nd.picker
            .refresh(&lib, cad_drawing::template::SheetRole::Following);
        Ok(())
    }

    /// `window.show_tab {"part": i}` or `{"drawing": i}`.
    fn show_tab(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        // the PDM's tabs
        if args.get("pdm").is_some() {
            self.start_page = true;
            self.page_tab = crate::app_state::PageTab::Pdm;
            return Ok(());
        }
        if args.get("org").is_some() {
            self.start_page = true;
            self.page_tab = crate::app_state::PageTab::Org;
            return Ok(());
        }
        // the Library's
        if args.get("library").is_some() {
            self.start_page = true;
            self.page_tab = crate::app_state::PageTab::Library;
            return Ok(());
        }
        if let Some(i) = arg_u32(args, "drawing") {
            self.show_drawing(i as usize);
        } else if let Some(i) = arg_u32(args, "part") {
            let busy = self
                .documents
                .get(i as usize)
                .is_some_and(|d| d.session().is_some());
            let _ = busy;
            self.show_part(i as usize);
        }
        Ok(())
    }

    fn canvas_wh(&self) -> (f64, f64) {
        self.canvas_size
    }

    /// The sheet metal bodies of the part a drawing's new views show: each body's lasting id and its name in the tree;
    /// why there are none to lay flat.
    pub fn drawing_sheet_bodies(
        &self,
    ) -> Result<Vec<(cad_core::ids::ObjectName, String)>, cad_words::Text> {
        self.sheet_bodies_or().map_err(|(said, _)| said)
    }

    /// [`Self::drawing_sheet_bodies`], or why there are none twice: the
    /// sentence a refusal says, and the Flat Pattern button's tooltip.
    /// From the part's tab, else, its tab closed, from what the drawing's
    /// own document holds of it.
    #[allow(clippy::type_complexity)]
    pub(crate) fn sheet_bodies_or(
        &self,
    ) -> Result<Vec<(cad_core::ids::ObjectName, String)>, (cad_words::Text, cad_words::Msg)> {
        const OPEN: cad_words::Msg = words::OPEN_THE_PART_TO_LAY_ITS;
        const ASSEMBLY: cad_words::Msg = words::FLAT_PATTERN_LAYS_A_PARTS_SHEET;
        let d = self
            .drawing()
            .ok_or((cad_words::Text::from(words::NO_DRAWING_IS_OPEN), OPEN))?;
        let model = d.model_for_new_view().ok_or((
            cad_words::Text::from(words::THIS_DRAWING_SHOWS_NO_MODEL_ADD),
            words::ADD_A_MODEL_TO_THE_DRAWING,
        ))?;
        let link = d
            .drawing
            .model(model)
            .ok_or((cad_words::Text::from(words::THAT_MODEL_IS_GONE), OPEN))?;
        if link.assembly {
            return Err((ASSEMBLY.into(), ASSEMBLY));
        }
        let closed = || (words::open_label_to_lay_its_sheet(&link.label), OPEN);
        let m = d
            .models
            .get(&model)
            .filter(|m| !m.missing)
            .ok_or_else(closed)?;
        let bodies: Vec<_> = match self.documents.iter().find(|x| x.id == m.doc) {
            Some(part) => part
                .state
                .part
                .as_ref()
                .map(|p| {
                    p.bodies
                        .iter()
                        .filter(|b| b.sheet.is_some())
                        .map(|b| {
                            let id = if b.id.0.is_empty() {
                                b.name.clone()
                            } else {
                                b.id.clone()
                            };
                            (id, b.label.clone())
                        })
                        .collect()
                })
                .unwrap_or_default(),
            None => {
                let h = self.held_closed.get(&m.doc).ok_or_else(closed)?;
                match h.sheets.get(&link.configuration) {
                    Some(HeldSheets::Known(b)) => b.clone(),
                    Some(HeldSheets::Unread) => return Err(closed()),
                    // asked at the next tick
                    Some(HeldSheets::Asking) | None => {
                        return Err((
                            words::wait_a_moment_label_s_sheet(&link.label),
                            words::WAIT_A_MOMENT_THE_PARTS_SHEET,
                        ));
                    }
                }
            }
        };
        if bodies.is_empty() {
            return Err((
                words::label_has_no_sheet_metal_flat(&link.label),
                words::THE_PART_HAS_NO_SHEET_METAL,
            ));
        }
        Ok(bodies)
    }

    fn drawing_command_inner(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let (w, h) = self.canvas_wh();
        // Hidden Lines' key, for Shift+H's sentence when none is hidden
        let hide_key = (id == "drawing.toggle_ghosts")
            .then(|| self.key_label("drawing.toggle_hidden_lines"))
            .flatten();
        // the part's sheet metal bodies, for Flat Pattern
        let sheets = (id == "drawing.flat_view").then(|| self.drawing_sheet_bodies());
        let d = self.drawing_mut()?;
        let r: Result<(), cad_words::Text> = match id {
            "edit.undo" => {
                if !d.undo() {
                    return Some(Err(words::NOTHING_TO_UNDO.into()));
                }
                Ok(())
            }
            "edit.redo" => {
                if !d.redo() {
                    return Some(Err(words::NOTHING_TO_REDO.into()));
                }
                Ok(())
            }
            "edit.delete" => {
                if d.editing.is_some() {
                    return Some(Ok(()));
                }
                // a selected style deletes as Delete Style would
                if d.selection.is_empty() && d.style_selected.is_some() {
                    return Some(delete_style(d));
                }
                if !d.delete_selection() {
                    return Some(Err(words::SELECT_SOMETHING_TO_DELETE.into()));
                }
                Ok(())
            }
            // the command bar's Done: what a right-click does (finishes a
            // spline, puts down a grab, ends the tool)
            "drawing.done" => {
                d.right_click();
                Ok(())
            }
            "selection.clear" | "drawing.cancel" => {
                d.escape();
                Ok(())
            }
            "selection.all" => {
                // what the outliner hides is not drawn, so not taken
                let dr = &d.drawing;
                d.selection = dr
                    .views
                    .iter()
                    .filter(|v| !dr.is_hidden(Node::View(v.id)))
                    .map(|v| Sel::View(v.id))
                    .chain(
                        dr.annotations
                            .iter()
                            .filter(|a| !dr.is_hidden(Node::Ann(a.id)))
                            .map(|a| Sel::Ann(a.id)),
                    )
                    .collect();
                Ok(())
            }
            "view.fit" => {
                d.fit(w, h);
                Ok(())
            }
            "drawing.model_view" => {
                d.start(Tool::ModelView {
                    orient: Orient::Front,
                });
                Ok(())
            }
            // a sheet laid out already is refused, said why
            "drawing.standard_3_view" => match d.current_sheet() {
                Some(_) if d.model_for_new_view().is_none() => {
                    d.ask_for_model("drawing.standard_3_view");
                    Ok(())
                }
                Some(s) => match d.standard_3_refusal(s) {
                    Some(why) => Err(why),
                    None => {
                        d.standard_3_view(s);
                        Ok(())
                    }
                },
                None => Err(words::ADD_A_SHEET_FIRST.into()),
            },
            "drawing.projected_view" => {
                d.start(Tool::Projected {
                    parent: None,
                    aligned: true,
                });
                Ok(())
            }
            "drawing.section_view" => {
                d.start(Tool::Section {
                    parent: None,
                    a: None,
                    b: None,
                    flip: false,
                    aligned: true,
                });
                Ok(())
            }
            "drawing.detail_view" => {
                d.start(Tool::Detail {
                    parent: None,
                    center: None,
                    radius: None,
                });
                Ok(())
            }
            // H on a component's line in an assembly view hides it there,
            // on a ghost shows it; else the hidden lines
            "drawing.toggle_hidden_lines" => {
                if !d.hide_parts_of_selection() {
                    d.toggle_hidden_lines();
                }
                Ok(())
            }
            // Shift+H: hidden components as ghosts ({"view"}: that one's)
            "drawing.toggle_ghosts" => {
                if let Some(v) = arg_u32(args, "view") {
                    let v = cad_drawing::model::ViewId(v);
                    let on = d.drawing.view(v).is_some_and(|x| !x.ghosts);
                    d.change(
                        if on {
                            words::SHOW_HIDDEN_COMPONENTS.text()
                        } else {
                            words::HIDE_GHOSTS.text()
                        },
                        |dr| {
                            if let Some(x) = dr.view_mut(v) {
                                x.ghosts = on;
                            }
                        },
                    );
                    Ok(())
                } else {
                    d.toggle_ghosts(hide_key)
                }
            }
            // {"view", "component"}: a hidden component shown again
            "drawing.show_part" => {
                let (Some(v), Some(comp)) = (arg_u32(args, "view"), arg_str(args, "component"))
                else {
                    return Some(Err(words::WHICH_VIEW_AND_COMPONENT.into()));
                };
                let v = cad_drawing::model::ViewId(v);
                let comp = cad_core::ids::ObjectName::from(comp);
                let name = d
                    .drawing
                    .view(v)
                    .and_then(|x| d.drawing.model(x.model))
                    .and_then(|m| m.components.iter().find(|c| c.name == comp))
                    .map(|c| c.display.clone())
                    .unwrap_or_else(|| comp.to_string());
                d.change(&words::show_name(&name).to_string(), |dr| {
                    if let Some(x) = dr.view_mut(v) {
                        x.hidden_parts.retain(|c| c != &comp);
                    }
                });
                Ok(())
            }
            // a section leaving components whole: {"view", "component",
            // "cut"} that one, else the selection's
            "drawing.exclude_from_section" => {
                match (arg_u32(args, "view"), arg_str(args, "component")) {
                    (Some(v), Some(comp)) => {
                        let cut = args.get("cut").and_then(Value::as_bool).unwrap_or(false);
                        d.set_part_cut(
                            cad_drawing::model::ViewId(v),
                            &cad_core::ids::ObjectName::from(comp),
                            cut,
                        )
                    }
                    _ => d.exclude_selection_from_section(),
                }
            }
            // {"view", "component", "name"?}: a component's own hatch
            "drawing.set_part_hatch" => {
                let (Some(v), Some(comp)) = (arg_u32(args, "view"), arg_str(args, "component"))
                else {
                    return Some(Err(words::WHICH_VIEW_AND_COMPONENT.into()));
                };
                d.set_part_hatch(
                    cad_drawing::model::ViewId(v),
                    &cad_core::ids::ObjectName::from(comp),
                    arg_str(args, "name").map(str::to_owned),
                )
            }
            "drawing.toggle_tangent_edges" => {
                d.toggle_tangent_edges();
                Ok(())
            }
            "drawing.break_alignment" => {
                d.break_alignment();
                Ok(())
            }
            "drawing.grab" => {
                if d.grab() {
                    Ok(())
                } else {
                    Err(words::POINT_AT_A_VIEW_OR_SELECT.into())
                }
            }
            // the arrows: what is selected moves a step; nothing that can
            // move, nothing happens
            "drawing.nudge_left"
            | "drawing.nudge_right"
            | "drawing.nudge_up"
            | "drawing.nudge_down"
            | "drawing.nudge_left_far"
            | "drawing.nudge_right_far"
            | "drawing.nudge_up_far"
            | "drawing.nudge_down_far" => {
                let step = if id.ends_with("_far") {
                    crate::drawing_edit::NUDGE_FAR_MM
                } else {
                    crate::drawing_edit::NUDGE_MM
                };
                let way = id
                    .trim_start_matches("drawing.nudge_")
                    .trim_end_matches("_far");
                // paper y runs down
                let by = match way {
                    "left" => [-step, 0.0],
                    "right" => [step, 0.0],
                    "up" => [0.0, -step],
                    _ => [0.0, step],
                };
                d.nudge(by);
                Ok(())
            }
            // a tool's pick box: an entry's × ({"input", "index"}), or the
            // box clicked to pick into it again ({"input"})
            "drawing.tool_unpick" | "drawing.tool_input" => {
                let Some(input) = arg_str(args, "input") else {
                    return Some(Err(words::WHICH_BOX.into()));
                };
                let index = arg_u32(args, "index").map(|i| i as usize);
                if id == "drawing.tool_unpick" && index.is_none() {
                    return Some(Err(words::WHICH_PICK.into()));
                }
                d.tool_unpick(input, index);
                Ok(())
            }
            // the part sketcher's tools, on the view under the pointer or
            // the sheet
            "drawing.line" | "drawing.rectangle" | "drawing.circle" | "drawing.arc"
            | "drawing.spline" | "drawing.point" => d.start_sketch_tool(match id {
                "drawing.line" => SketchTool::Line,
                "drawing.rectangle" => SketchTool::Rectangle,
                "drawing.circle" => SketchTool::Circle,
                "drawing.arc" => SketchTool::ArcThreePoint,
                "drawing.spline" => SketchTool::Spline,
                _ => SketchTool::Point,
            }),
            "annotate.smart_dimension" => {
                d.start_dimension(DimMode::Smart);
                Ok(())
            }
            "annotate.aligned" => {
                d.start_dimension(DimMode::Aligned);
                Ok(())
            }
            "annotate.radius" => {
                d.start_dimension(DimMode::Radius);
                Ok(())
            }
            "annotate.diameter" => {
                d.start_dimension(DimMode::Diameter);
                Ok(())
            }
            "annotate.angle" => {
                d.start_dimension(DimMode::Angle);
                Ok(())
            }
            "annotate.note" => {
                d.start(Tool::Note {
                    tip: None,
                    on_sheet: false,
                });
                Ok(())
            }
            "annotate.hole_callout" => {
                d.start(Tool::HOLE_CALLOUT);
                Ok(())
            }
            "annotate.centre_mark" => {
                d.start(Tool::CentreMark);
                Ok(())
            }
            "annotate.intersection" => {
                d.start_intersection();
                Ok(())
            }
            "annotate.centreline" => {
                d.start(Tool::Centreline { first: None });
                Ok(())
            }
            // {"ann", "index"}: that anchor, lost or not; else the first lost
            "annotate.reattach" => {
                match (arg_u32(args, "ann"), arg_u32(args, "index")) {
                    (Some(a), Some(i)) => {
                        let ann = cad_drawing::model::AnnId(a);
                        d.selection = vec![Sel::Ann(ann)];
                        d.start(Tool::Reattach {
                            ann,
                            index: i as usize,
                            choice: 0,
                        });
                    }
                    _ => {
                        d.start_reattach();
                    }
                }
                Ok(())
            }
            // assemblies
            "annotate.bom" => d.add_bom(),
            // {"ann", "part"}: a part of several bodies in that BOM listed
            // with its bodies under it, or not
            "drawing.bom_expand" => {
                let (Some(a), Some(part)) = (arg_u32(args, "ann"), arg_str(args, "part")) else {
                    return Some(Err(words::WHICH_TABLE_AND_PART.into()));
                };
                let ann = cad_drawing::model::AnnId(a);
                let on = match d.drawing.annotation(ann).map(|x| &x.kind) {
                    Some(cad_drawing::model::AnnKind::Bom(b)) => !b.expanded.contains(part),
                    _ => return Some(Err(words::THAT_TABLE_IS_GONE.into())),
                };
                let part = part.to_owned();
                d.change(
                    if on {
                        words::EXPAND_INTO_BODIES.text()
                    } else {
                        words::COLLAPSE_BODIES.text()
                    },
                    |dr| {
                        if let Some(cad_drawing::model::AnnKind::Bom(b)) =
                            dr.annotation_mut(ann).map(|x| &mut x.kind)
                        {
                            if on {
                                b.expanded.insert(part);
                            } else {
                                b.expanded.remove(&part);
                            }
                        }
                    },
                );
                Ok(())
            }
            // {"ann", "column": "material"|"mass"}: that BOM shows the
            // column, or no longer
            "drawing.bom_column" => {
                use cad_drawing::model::{AnnKind, BomColumn};
                let column = match arg_str(args, "column") {
                    Some("material") => BomColumn::Material,
                    Some("mass") => BomColumn::Mass,
                    _ => return Some(Err(words::WHICH_TABLE_AND_COLUMN.into())),
                };
                let Some(ann) = arg_u32(args, "ann").map(cad_drawing::model::AnnId) else {
                    return Some(Err(words::WHICH_TABLE_AND_COLUMN.into()));
                };
                if !matches!(
                    d.drawing.annotation(ann).map(|x| &x.kind),
                    Some(AnnKind::Bom(_))
                ) {
                    return Some(Err(words::THAT_TABLE_IS_GONE.into()));
                }
                let was = d.layout().annotations.get(&ann).map(|i| i.bounds);
                d.change(words::COLUMNS_OF_THE_BILL.text(), |dr| {
                    if let Some(AnnKind::Bom(b)) = dr.annotation_mut(ann).map(|x| &mut x.kind)
                        && !b.columns.remove(&column)
                    {
                        b.columns.insert(column);
                    }
                });
                d.keep_table_left(ann, was);
                Ok(())
            }
            // a sheet metal body laid flat: {"body"} that one, else the
            // part's first
            "drawing.flat_view" if d.model_for_new_view().is_none() => {
                d.ask_for_model("drawing.flat_view");
                Ok(())
            }
            "drawing.flat_view" => match sheets.unwrap_or_else(|| Ok(vec![])) {
                Err(why) => Err(why),
                Ok(bodies) => {
                    let wanted = arg_str(args, "body");
                    match bodies
                        .into_iter()
                        .find(|(b, _)| wanted.is_none_or(|w| b.as_str() == w))
                    {
                        Some((body, _)) => {
                            d.start_flat_view(body);
                            Ok(())
                        }
                        None => Err(words::THAT_BODY_IS_NOT_SHEET_METAL.into()),
                    }
                }
            },
            "annotate.bend_table" => d.add_bend_table(),
            // revisions; {"edit": key}: a typed one again
            "annotate.revision_table" => d.add_revision_table(),
            "annotate.new_revision" => d.start_revision(arg_str(args, "edit")),
            "annotate.revision_cloud" => {
                d.start_revision_marks(crate::drawing_revisions::Draws::Cloud);
                Ok(())
            }
            "annotate.revision_mark" => {
                d.start_revision_marks(crate::drawing_revisions::Draws::Mark);
                Ok(())
            }
            "annotate.geometric_tolerance"
            | "annotate.datum_feature"
            | "annotate.weld_symbol"
            | "annotate.surface_finish" => {
                d.start_symbol(id, arg_u32(args, "attach").map(cad_drawing::model::AnnId))
            }
            "annotate.balloon" => d.start_balloon(),
            "annotate.auto_balloon" => d.auto_balloon(),
            // unbuilt: one word for a stub (decision 3)
            "drawing.break" => Err(crate::command_bar::NOT_BUILT.into()),
            "dimension.measure_horizontal"
            | "dimension.measure_vertical"
            | "dimension.measure_aligned"
            | "dimension.measure_smart"
            | "dimension.cycle_text"
            | "dimension.toggle_text_place"
            | "dimension.flip_arrows"
            | "dimension.toggle_diameter"
            | "dimension.far_side"
            | "dimension.reflex" => {
                d.dimension_modifier(id);
                Ok(())
            }
            "section.flip" => {
                d.flip_section();
                Ok(())
            }
            "section.toggle_alignment" | "projected.toggle_alignment" => {
                d.toggle_alignment();
                Ok(())
            }
            "model_view.next_orientation" => {
                d.next_orientation();
                d.pump();
                Ok(())
            }
            "reattach.next_candidate" => {
                d.next_reattach_candidate();
                Ok(())
            }
            "note.toggle_placement" => {
                d.toggle_note_placement();
                Ok(())
            }
            // a selected note takes another leader
            "note.add_leader" => match d.selection.as_slice() {
                [Sel::Ann(a)] if d.takes_leaders(*a) => {
                    let ann = *a;
                    d.start(Tool::Leader { ann: Some(ann) });
                    Ok(())
                }
                // no note selected: the note is clicked first
                [] => {
                    d.start(Tool::Leader { ann: None });
                    Ok(())
                }
                _ => Err(words::SELECT_ONE_NOTE_TO_GIVE_IT.into()),
            },
            // in a template's own tab, New Sheet asks which paper and place
            "sheet.add" if d.is_template_doc() => {
                return self.template_command("template.add_sheet", args);
            }
            "sheet.add" => {
                d.add_sheet();
                Ok(())
            }
            "sheet.next" => {
                d.go_to_sheet(1, w, h);
                Ok(())
            }
            "sheet.previous" => {
                d.go_to_sheet(-1, w, h);
                Ok(())
            }
            "sheet.properties" => {
                if let Some(s) = d.current_sheet() {
                    d.selection = vec![Sel::Sheet(s)];
                }
                Ok(())
            }
            "sheet.template" => {
                let sheet = arg_u32(args, "sheet")
                    .map(cad_drawing::model::SheetId)
                    .or_else(|| d.current_sheet());
                return Some(self.open_sheet_template(sheet));
            }
            "drawing.properties" => {
                d.dialog = Some(Dialog::Properties);
                Ok(())
            }
            "file.export_drawing" => {
                // as the last export of this session was asked for
                let choice = self.drawing_exports.choice.clone();
                if let Some(d) = self.drawing_mut() {
                    d.dialog = Some(Dialog::Export(choice));
                }
                Ok(())
            }
            // the drawing showing; a part's tab (`doc`) closes its part
            // (the part's × closed the drawing in front)
            "file.close" if args.get("doc").is_none() => {
                let i = self.active_drawing?;
                let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
                if args.get("cancel").and_then(Value::as_bool).unwrap_or(false) {
                    self.confirm_close_drawing = None;
                    self.windows.stop_closing();
                    return Some(Ok(()));
                }
                return Some(self.close_drawing(i, force));
            }
            // Print Sheet…: the sheet showing alone; its
            // answers come back as Print…'s
            "file.print_sheet" => {
                let mut a = serde_json::Map::new();
                if let Some(p) = arg_str(args, "path") {
                    a.insert("path".into(), Value::String(p.to_owned()));
                }
                a.insert("sheet".into(), Value::String("showing".into()));
                return Some(self.print_drawing(&Value::Object(a)));
            }
            // Print…: the system's print panel with the set of sheets; {"failed"} and {"printed"} are its answer
            "file.print" => {
                // a job written to a file is in flight until it is
                // (the harness waits for it)
                if args.get("failed").is_some() || args.get("printed").is_some() {
                    if args.get("path").is_some() || args.get("printed").is_some() {
                        self.drawing_exports.in_flight =
                            self.drawing_exports.in_flight.saturating_sub(1);
                    }
                }
                if let Some(e) = arg_str(args, "failed") {
                    // the system's print panel's own words
                    let e = cad_words::Text::verbatim(e.to_owned());
                    self.toast(false, words::PRINT_FAILED, Some(e), None);
                    return Some(Ok(()));
                }
                if let Some(p) = arg_str(args, "printed") {
                    let path = std::path::PathBuf::from(p);
                    self.toast(
                        true,
                        words::PRINTED_TO_A_PDF,
                        Some(cad_words::Text::verbatim(p.to_owned())),
                        Some(path),
                    );
                    return Some(Ok(()));
                }
                return Some(self.print_drawing(args));
            }
            "drawing.export_run" => {
                if args.get("save_as").and_then(Value::as_bool) == Some(true) {
                    let id = d.id;
                    return Some(self.drawing_export_save_as(id));
                }
                let r = self.export_drawing(args);
                if let Err(e) = &r {
                    self.toast(false, words::EXPORT_FAILED, Some(e.clone().into()), None);
                }
                return Some(r);
            }
            "drawing.select" => {
                let sel = parse_sel(args);
                let extend = args.get("extend").and_then(Value::as_bool).unwrap_or(false);
                match sel {
                    Some(s) if extend => {
                        if let Some(i) = d.selection.iter().position(|x| *x == s) {
                            d.selection.remove(i);
                        } else {
                            d.selection.push(s);
                        }
                    }
                    Some(s) => d.selection = vec![s],
                    None => d.selection.clear(),
                }
                if !d.selection.is_empty() {
                    d.style_selected = None;
                    d.model_selected = None;
                }
                Ok(())
            }
            "drawing.hover" => {
                d.hover = parse_sel(args);
                Ok(())
            }
            "drawing.left_tab" => {
                d.left_tab = match arg_str(args, "tab") {
                    Some("models") => LeftTab::Models,
                    Some("styles") => LeftTab::Styles,
                    Some("variables") => LeftTab::Variables,
                    _ => LeftTab::Outliner,
                };
                Ok(())
            }
            "drawing.orientation" => {
                // a model row's Add View: views of that model from here on
                if let Some(m) = arg_u32(args, "model") {
                    d.view_model = Some(cad_drawing::model::ModelId(m));
                }
                let o = arg_str(args, "orient")
                    .and_then(orient_named)
                    .unwrap_or(Orient::Front);
                d.set_orientation(o);
                d.pump();
                Ok(())
            }
            "drawing.edit" => {
                let Some(field) = parse_field(args) else {
                    return Some(Err(words::NOTHING_TO_EDIT_THERE.into()));
                };
                // the field already open keeps its typing (a click in it)
                if d.editing.as_ref().is_none_or(|x| x.target != field) {
                    let text = field_text(d, &field);
                    d.begin_edit(field, text);
                }
                // a click: the caret where it landed; Tab: everything
                if let Some(at) = arg_u32(args, "caret") {
                    let count = arg_u32(args, "count").unwrap_or(1) as usize;
                    d.field_click(at as usize, count, false);
                } else if args.get("select").and_then(Value::as_bool).unwrap_or(false)
                    && let Some(e) = d.editing.as_mut()
                {
                    e.buf.select_all();
                }
                Ok(())
            }
            "drawing.set" if arg_str(args, "target") == Some("revision") => d.set_revision(args),
            "drawing.set" if arg_str(args, "target") == Some("symbol") => d.set_symbol(args),
            "drawing.set" => set_property(d, args),
            // a field set to a value at once (a picked preset)
            "drawing.field_value" => {
                let (Some(field), Some(v)) = (parse_field(args), arg_str(args, "value")) else {
                    return Some(Err(words::NOTHING_TO_SET_THERE.into()));
                };
                d.begin_edit(field, v.to_owned());
                d.commit_editing();
                Ok(())
            }
            "drawing.close_dialog" => {
                d.dialog = None;
                Ok(())
            }
            "drawing.export_option" => {
                if let Some(Dialog::Export(c)) = &mut d.dialog {
                    if let Some(f) = arg_str(args, "format").and_then(ExportFormat::of_ext) {
                        c.format = f;
                    }
                    for (k, slot) in [
                        ("all_sheets", &mut c.all_sheets),
                        ("monochrome", &mut c.monochrome),
                        ("outlines", &mut c.outlines),
                        ("weights", &mut c.weights),
                    ] {
                        if let Some(v) = args.get(k).and_then(Value::as_bool) {
                            *slot = v;
                        }
                    }
                }
                Ok(())
            }
            "drawing.show_lost" => {
                d.show_lost = !d.show_lost;
                let lost: Vec<Sel> = d.lost().into_iter().map(Sel::Ann).collect();
                if d.show_lost {
                    d.selection = lost;
                }
                Ok(())
            }
            "style.select" => {
                let kind = arg_str(args, "kind")
                    .and_then(StyleKind::parse)
                    .unwrap_or(StyleKind::Dimension);
                d.style_selected = arg_str(args, "name").map(|n| (kind, n.to_owned()));
                // a style and the sheet are not selected together
                d.selection.clear();
                d.model_selected = None;
                d.tool = None;
                Ok(())
            }
            "style.new" => new_style(d, args),
            "style.duplicate" => duplicate_style(d),
            "edit.copy" => {
                // nothing selected: Copy does nothing, silently
                d.copy();
                Ok(())
            }
            "edit.cut" => {
                if d.copy() {
                    d.delete_selection();
                    Ok(())
                } else {
                    Err(words::SELECT_SOMETHING_TO_CUT.into())
                }
            }
            "edit.paste" => {
                let at = d.cursor.unwrap_or(d.camera.center);
                if d.paste(at) {
                    Ok(())
                } else {
                    Err(words::NOTHING_COPIED_YET.into())
                }
            }
            // a selected style duplicates as before; else the selection
            "edit.duplicate" if d.style_selected.is_some() && d.selection.is_empty() => {
                duplicate_style(d)
            }
            "edit.duplicate" => {
                if d.duplicate() {
                    Ok(())
                } else {
                    Err(words::SELECT_SOMETHING_TO_DUPLICATE.into())
                }
            }
            "style.new_folder" => {
                let kind = style_kind_arg(d, args);
                let mut name = String::new();
                d.change(words::NEW_STYLE_FOLDER.text(), |dr| {
                    name = dr.styles.add_folder(kind)
                });
                // named straight away, like a new folder in Finder
                d.begin_edit(Field::StyleFolder(kind, name.clone()), name);
                Ok(())
            }
            "style.delete" => delete_style(d),
            // F2: the selected item's name in its outliner row, or the
            // selected style's in the Styles tab
            "drawing.rename" if d.style_selected.is_none() => match d.selection.as_slice() {
                [s] => match sel_node(*s) {
                    Some(it) => {
                        d.rename_row(it);
                        Ok(())
                    }
                    None => Err(words::THAT_HAS_NO_NAME_TO_CHANGE.into()),
                },
                [] => Err(words::SELECT_SOMETHING_TO_RENAME.into()),
                _ => Err(words::SELECT_ONE_THING_TO_RENAME.into()),
            },
            "drawing.rename" => match d.style_selected.clone() {
                Some((kind, name))
                    if !style::Styles::is_builtin(d.drawing.settings.standard, kind, &name) =>
                {
                    d.begin_edit(Field::StyleName(kind, name.clone()), name);
                    Ok(())
                }
                Some((_, name)) => Err(words::name_is_one_of_the_standards(&name)),
                None => Err(words::SELECT_A_STYLE_TO_RENAME.into()),
            },
            // {"sheet"|"view"|"ann": id, "extend": bool}
            "outline.select" => {
                let Some(it) = parse_sel(args).and_then(sel_node) else {
                    return Some(Err(words::WHICH_ROW.into()));
                };
                let extend = args.get("extend").and_then(Value::as_bool).unwrap_or(false);
                let range = args.get("range").and_then(Value::as_bool).unwrap_or(false);
                d.outline_pick(it, extend, range, w, h);
                Ok(())
            }
            "outline.toggle" if args.get("model").is_some() => {
                if let Some(m) = arg_u32(args, "model").map(ModelId)
                    && !d.models_collapsed.remove(&m)
                {
                    d.models_collapsed.insert(m);
                }
                Ok(())
            }
            // {"view": id}: a view still projecting goes, with its step;
            // none: the three standard views the sheet waits for
            "drawing.cancel_projection" => {
                if args.get("view").is_none() && d.pending_three().is_some() {
                    d.cancel_three();
                    return Some(Ok(()));
                }
                let Some(v) = args["view"]
                    .as_u64()
                    .map(|v| cad_drawing::model::ViewId(v as u32))
                else {
                    return Some(Err(words::WHICH_VIEW.into()));
                };
                d.cancel_projection(v);
                Ok(())
            }
            // no row named: every row selected, as a menu opened on several
            // has it
            "outline.hide" | "outline.lock" if args.is_null() => {
                let done = if id == "outline.hide" {
                    d.toggle_hidden_selected()
                } else {
                    d.toggle_locked_selected()
                };
                if done {
                    Ok(())
                } else {
                    Err(words::SELECT_ROWS_IN_THE_OUTLINER_FIRST.into())
                }
            }
            "outline.hide" | "outline.lock" | "outline.toggle" | "outline.frame" => {
                let Some(it) = parse_sel(args).and_then(sel_node) else {
                    return Some(Err(words::WHICH_ROW.into()));
                };
                match id {
                    "outline.hide" => d.toggle_hidden(it),
                    "outline.lock" => d.toggle_locked(it),
                    "outline.frame" => d.centre_on(it),
                    _ => d.toggle_row(it),
                }
                Ok(())
            }
            // {"drag": {..}, "target": {..}, "at": "before"|"into"|"after"}, or null
            "outline.drag_over" => {
                let drag = args.get("drag").and_then(parse_sel).and_then(sel_node);
                let target = args.get("target").and_then(parse_sel).and_then(sel_node);
                match (drag, target) {
                    (Some(a), Some(b)) => d.outline_drag_over(a, b, drop_at(args)),
                    // null: the drag ended off every row
                    _ => {
                        d.outline_drop = None;
                        d.outline_dragging = None;
                    }
                }
                Ok(())
            }
            "outline.move" => {
                let Some(it) = parse_sel(args).and_then(sel_node) else {
                    d.outline_drop = None;
                    return Some(Err(words::WHICH_ROW.into()));
                };
                d.outline_drop_row(it);
                Ok(())
            }
            // {"sort": "note"} toggles a sort, {"children": true} toggles
            // "Hide Children", {"open": bool} the popup (no args: toggles it)
            "outline.filter" => {
                // the row under the pointer may be gone: forget its hover
                d.hover = None;
                if let Some(k) = arg_str(args, "sort").and_then(RowSort::parse) {
                    if !d.outline_filter.remove(&k) {
                        d.outline_filter.insert(k);
                    }
                } else if args.get("children").is_some() {
                    d.filter_children = !d.filter_children;
                } else {
                    d.filter_open = args
                        .get("open")
                        .and_then(Value::as_bool)
                        .unwrap_or(!d.filter_open);
                }
                Ok(())
            }
            "drawing.view_configuration" => {
                let configuration = args
                    .get("configuration")
                    .and_then(Value::as_u64)
                    .map(cad_core::ids::ConfigurationId);
                // what its part calls it, kept for when the part loses it
                let name_in = |d: &DrawingEditor,
                               model: ModelId|
                 -> Result<Option<String>, cad_words::Text> {
                    let Some(link) = d.drawing.model(model) else {
                        return Err(words::THAT_MODEL_IS_NO_LONGER_IN.into());
                    };
                    match configuration {
                        None => Ok(None),
                        Some(id) => link
                            .configurations
                            .iter()
                            .find(|c| c.id == id)
                            .map(|c| Some(c.name.clone()))
                            .ok_or_else(|| {
                                words::label_no_longer_has_that_configuration(&link.label)
                            }),
                    }
                };
                if let Some(model) = arg_u32(args, "model").map(ModelId) {
                    return Some(name_in(d, model).map(|name| {
                        d.set_model_configuration(model, configuration, name);
                    }));
                }
                let views: Vec<cad_drawing::model::ViewId> = match arg_u32(args, "view") {
                    Some(v) => vec![cad_drawing::model::ViewId(v)],
                    None => d
                        .selection
                        .iter()
                        .filter_map(|x| match x {
                            Sel::View(v) => Some(*v),
                            _ => None,
                        })
                        .collect(),
                };
                if views.is_empty() {
                    return Some(Err(words::SELECT_A_VIEW_FIRST.into()));
                }
                for v in views {
                    let Some(model) = d.drawing.view(v).map(|x| x.model) else {
                        continue;
                    };
                    match name_in(d, model) {
                        Ok(name) => {
                            d.set_view_configuration(v, configuration, name);
                        }
                        Err(why) => return Some(Err(why.into())),
                    }
                }
                Ok(())
            }
            "model.select" => {
                d.model_selected = arg_u32(args, "model").map(ModelId);
                if d.model_selected.is_some() {
                    d.selection.clear();
                    d.style_selected = None;
                    d.tool = None;
                }
                Ok(())
            }
            "style.delete_folder" => {
                let kind = style_kind_arg(d, args);
                let Some(name) = arg_str(args, "name").map(str::to_owned) else {
                    return Some(Err(words::WHICH_FOLDER.into()));
                };
                d.change(words::DELETE_FOLDER.text(), |dr| {
                    dr.styles.delete_folder(kind, &name)
                });
                Ok(())
            }
            "style.toggle_folder" => {
                let kind = style_kind_arg(d, args);
                if let Some(name) = arg_str(args, "name") {
                    let key = (kind, name.to_owned());
                    if !d.style_collapsed.remove(&key) {
                        d.style_collapsed.insert(key);
                    }
                }
                Ok(())
            }
            // {"kind", "target", "at": "before"|"into"|"after"}, or null
            "style.drag_over" => {
                d.style_drop = match (arg_str(args, "target"), arg_str(args, "at")) {
                    (Some(t), Some(at)) => Some((
                        style_kind_arg(d, args),
                        t.to_owned(),
                        match at {
                            "into" => DropAt::Into,
                            "after" => DropAt::After,
                            _ => DropAt::Before,
                        },
                    )),
                    _ => None,
                };
                Ok(())
            }
            // {"kind", "name", "folder": bool}: dropped where `style.drag_over` said
            "style.move" => move_style(d, args),
            // {"kind", "name"} (null name: Inherit) on what is selected
            "style.apply" => apply_style(d, args),
            // Sketch tools from the part's keys mean nothing here.
            id if id.starts_with("sketch.")
                || id.starts_with("feature.")
                || id.starts_with("constraint.") =>
            {
                Err(words::THAT_WORKS_IN_A_PART_THIS.into())
            }
            _ => return None,
        };
        Some(r)
    }

    /// Save As… of a drawing's export: the save panel, starting in
    /// Documents and named after the drawing; its answer runs
    /// `drawing.export_run {"path", "panel": true}`, the panel having
    /// asked before replacing a file.
    pub(crate) fn drawing_export_save_as(
        &mut self,
        drawing: DrawingId,
    ) -> Result<(), cad_words::Text> {
        if !self.files.native {
            return Err(words::SAVE_AS_NEEDS_A_PATH_HERE.into());
        }
        let Some(d) = self.drawings.iter().find(|d| d.id == drawing) else {
            return Err(words::THAT_DRAWING_IS_NOT_OPEN.into());
        };
        let format = match &d.dialog {
            Some(Dialog::Export(c)) => c.format,
            _ => ExportFormat::default(),
        };
        let name = format!("{}.{}", d.drawing.name, format.ext());
        let dir = self.drawing_export_dir(drawing);
        self.files
            .dialogs
            .push(crate::files::FileDialog::DrawingExport { dir, name });
        Ok(())
    }

    /// Where a drawing's export writes without being asked, as a part's
    /// does: beside the drawing's file, else (never saved, or an item's
    /// file in the PDM's own folders) Documents/Cad.
    pub fn drawing_export_dir(&self, drawing: DrawingId) -> std::path::PathBuf {
        (self.drawings.iter().find(|d| d.id == drawing))
            .and_then(|d| d.path.as_ref()?.parent().map(|p| p.to_owned()))
            .filter(|dir| !self.pdm_owns(dir))
            .unwrap_or_else(|| crate::files::documents_dir().join(app!()))
    }

    /// A drawing's export again, as the question about files there
    /// already was answered: `replace` writes over them.
    pub(crate) fn drawing_export_again(
        &mut self,
        drawing: DrawingId,
        path: Option<std::path::PathBuf>,
        replace: bool,
    ) -> Result<(), cad_words::Text> {
        if self.drawing().map(|d| d.id) != Some(drawing) {
            return Err(words::SHOW_THE_DRAWING_TO_EXPORT_IT.into());
        }
        let mut args = serde_json::json!({ "replace": replace });
        if let Some(p) = path {
            args["path"] = serde_json::json!(p);
        }
        let r = self.export_drawing(&args);
        if let Err(e) = &r {
            self.toast(false, words::EXPORT_FAILED, Some(e.clone().into()), None);
        }
        r
    }

    /// Writes the drawing out as the export dialog says. `{"path": ...}`
    /// sets where (a folder or a file); the default is
    /// [`AppState::drawing_export_dir`]. A file there already is asked about
    /// first unless `{"replace": true}` (the question's
    /// Replace) or `{"panel": true}` (the save panel asked; not for an
    /// SVG a sheet, named after the sheets).
    fn export_drawing(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use cad_drawing::export::{ExportOptions, TextMode};
        // only the PDM writes in its folders
        if let Some(p) = arg_str(args, "path")
            && self.pdm_owns(std::path::Path::new(p))
        {
            return Err(words::ONLY_IMBREX_WRITES_IN_THAT_FOLDER.into());
        }
        let Some(beside) = self.drawing().map(|d| self.drawing_export_dir(d.id)) else {
            return Ok(());
        };
        let Some(d) = self.drawing_mut() else {
            return Ok(());
        };
        // a view's lines from the mesh are for the screen only; one the engine could not draw is left out, and
        // never holds the export up
        if d.exports_wait() {
            return Err(words::A_VIEW_IS_STILL_PROJECTING_EXPORT.into());
        }
        let left_out = d.failed_view_names();
        let mut choice = match &d.dialog {
            Some(Dialog::Export(c)) => c.clone(),
            _ => ExportChoice::default(),
        };
        // a file's ending says what it is, whatever the dialog has chosen
        if let Some(f) = arg_str(args, "path")
            .and_then(|p| std::path::Path::new(p).extension()?.to_str())
            .and_then(ExportFormat::of_ext)
        {
            choice.format = f;
        }
        if choice.exporting {
            return Err(words::THE_EXPORT_BEFORE_IS_STILL_BEING.into());
        }
        // Exports never see the UI: the layout has no selection or hover.
        let cur = d.current_sheet();
        let sheets: Vec<_> = d
            .layout()
            .sheets
            .iter()
            .filter(|s| choice.all_sheets || Some(s.sheet) == cur)
            .cloned()
            .collect();
        if sheets.is_empty() {
            return Err(words::THERE_IS_NO_SHEET_TO_EXPORT.into());
        }
        let opts = ExportOptions {
            monochrome: choice.monochrome,
            text: if choice.outlines {
                TextMode::Outlines
            } else {
                TextMode::Embedded
            },
            line_weights: choice.weights,
        };
        let name = d.drawing.name.clone();
        let dir = match arg_str(args, "path") {
            Some(p) => std::path::PathBuf::from(p),
            None => beside,
        };
        let (dir, file_stem) = if dir.extension().is_some() {
            (
                dir.parent().map(|p| p.to_path_buf()).unwrap_or_default(),
                dir.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or(name.clone()),
            )
        } else {
            (dir, name.clone())
        };
        // files there already: asked first, nothing written
        let files = export_files(&sheets, choice.format, &dir, &file_stem);
        let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
        let replace = flag("replace") || (flag("panel") && files.len() == 1);
        let there: Vec<std::path::PathBuf> = files.into_iter().filter(|f| f.exists()).collect();
        if !replace && !there.is_empty() {
            let drawing = d.id;
            self.say_status(
                words::there_is_already_there(&(crate::files::file_name(&there[0]))),
                false,
            );
            self.files.replace = Some(crate::files::ReplaceQuestion {
                over: crate::files::Over::There(there),
                writing: crate::files::Writing::DrawingExport {
                    drawing,
                    path: arg_str(args, "path").map(std::path::PathBuf::from),
                },
            });
            return Ok(());
        }
        // the file is made and written off the UI thread: a big part's
        // sheet held the window a tenth to a third of a second; the dialog says it is being written, a
        // toast where it went
        if let Some(Dialog::Export(c)) = &mut d.dialog {
            c.format = choice.format;
            c.exporting = true;
            c.written = None;
        }
        let drawing = d.id;
        self.drawing_exports.choice = ExportChoice {
            all_sheets: true,
            written: None,
            exporting: false,
            ..choice
        };
        let format = choice.format;
        let done = self.drawing_exports.tx.clone();
        let wrote = std::thread::Builder::new()
            .name(words::DRAWING_EXPORT.text().into())
            .spawn(move || {
                let result = write_export(&sheets, &opts, &name, format, &dir, &file_stem);
                let _ = done.send(ExportDone {
                    drawing,
                    sheets: sheets.len(),
                    result,
                });
            });
        if let Err(e) = wrote {
            if let Some(Dialog::Export(c)) = self.drawing_mut().and_then(|d| d.dialog.as_mut()) {
                c.exporting = false;
            }
            return Err(words::cannot_start_the_export_e(&e));
        }
        self.drawing_exports.in_flight += 1;
        if !left_out.is_empty() {
            self.say_status(
                words::exporting_without_names_verb_could_not(
                    left_out.len(),
                    &cad_words::and_list(&left_out),
                ),
                false,
            );
        }
        Ok(())
    }

    /// Print…: the whole set of sheets in its order, a page each, drawn as the PDF export draws
    /// them, off the UI thread (a big part's sheet takes a tenth of a second and more), then the
    /// system's print panel with them (`print_panel`), whose page range prints fewer; `{"sheet":
    /// "showing"}` (Print Sheet…) the sheet showing alone; `{"path"}` has the print system write
    /// the job to that PDF instead, no panel (the harness, tests). The set by default is the
    /// developer's.
    fn print_drawing(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        use cad_drawing::export::{ExportOptions, TextMode};
        let to = arg_str(args, "path").map(|p| crate::files::absolute(p.into()));
        if let Some(dir) = to.as_ref().and_then(|p| p.parent()) {
            std::fs::create_dir_all(dir)
                .map_err(|e| words::cannot_write_to_dir_e(&dir.display(), &e))?;
        }
        if to.is_none() && !self.files.native {
            return Err(words::PRINT_NEEDS_THE_SYSTEMS_PRINT_PANEL.into());
        }
        let Some(d) = self.drawing() else {
            return Ok(());
        };
        // a view's lines from the mesh are for the screen only
        if d.exports_wait() {
            return Err(words::A_VIEW_IS_STILL_PROJECTING_PRINT.into());
        }
        let showing = d.current_sheet();
        let only_showing = arg_str(args, "sheet") == Some("showing");
        let sheets: Vec<_> = d
            .layout()
            .sheets
            .iter()
            .filter(|s| !only_showing || Some(s.sheet) == showing)
            .cloned()
            .collect();
        // the paper is the first sheet's size; the others fit it
        let Some(size) = sheets
            .first()
            .and_then(|s| d.drawing.sheet(s.sheet))
            .map(|s| s.size())
        else {
            return Err(words::THERE_IS_NO_SHEET_TO_PRINT.into());
        };
        let title = match sheets.first() {
            Some(first) if only_showing && d.drawing.sheets.len() > 1 => {
                format!("{} {}", d.drawing.name, first.name)
            }
            _ => d.drawing.name.clone(),
        };
        // as Export's PDF reads by default: black on white, its weights
        let opts = ExportOptions {
            monochrome: true,
            text: TextMode::Embedded,
            line_weights: true,
        };
        let done = self.drawing_exports.print_tx.clone();
        std::thread::Builder::new()
            .name(words::DRAWING_PRINT.text().into())
            .spawn(move || {
                let pdf = cad_drawing::export::pdf(&sheets, &opts, &title);
                let _ = done.send(crate::files::FileDialog::Print {
                    pdf,
                    size_mm: size,
                    title,
                    to,
                });
            })
            .map_err(|e| words::cannot_start_printing_e(&e))?;
        self.drawing_exports.in_flight += 1;
        Ok(())
    }

    /// Exports written since the last tick: their dialog and a toast say
    /// where they went, or why not. Whether any came.
    pub(crate) fn take_drawing_exports(&mut self) -> bool {
        let mut any = false;
        // sheets drawn for Print…: their print panel, for the window
        while let Ok(job) = self.drawing_exports.print_rx.try_recv() {
            any = true;
            // one written to a file stays in flight until it is
            // (`file.print {"printed"}`); a panel's is the user's now
            if matches!(job, crate::files::FileDialog::Print { to: None, .. }) {
                self.drawing_exports.in_flight = self.drawing_exports.in_flight.saturating_sub(1);
            }
            self.files.dialogs.push(job);
        }
        while let Ok(done) = self.drawing_exports.rx.try_recv() {
            any = true;
            self.drawing_exports.in_flight = self.drawing_exports.in_flight.saturating_sub(1);
            if let Some(d) = self.drawing_by_id(done.drawing)
                && let Some(Dialog::Export(c)) = &mut d.dialog
            {
                c.exporting = false;
                if let Ok((_, what)) = &done.result {
                    c.written = Some(what.clone());
                }
            }
            match done.result {
                // a toast says where it went, with Reveal in Finder
                Ok((written, what)) => {
                    let n = done.sheets;
                    self.toast(
                        true,
                        words::exported_n_sheets(&n),
                        Some(what.into()),
                        written.first().cloned(),
                    );
                }
                Err(e) => self.toast(false, words::EXPORT_FAILED, Some(e.into()), None),
            }
        }
        any
    }
}

/// Drawing exports at work off the UI thread, and what they wrote.
pub(crate) struct DrawingExports {
    tx: std::sync::mpsc::Sender<ExportDone>,
    rx: std::sync::mpsc::Receiver<ExportDone>,
    /// Print…'s sheet drawn, for its panel.
    print_tx: std::sync::mpsc::Sender<crate::files::FileDialog>,
    print_rx: std::sync::mpsc::Receiver<crate::files::FileDialog>,
    /// Started and not taken back yet.
    pub(crate) in_flight: usize,
    /// What the last export was asked for as, which Export opens with.
    choice: ExportChoice,
}

impl Default for DrawingExports {
    fn default() -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let (print_tx, print_rx) = std::sync::mpsc::channel();
        Self {
            tx,
            rx,
            print_tx,
            print_rx,
            in_flight: 0,
            choice: ExportChoice::default(),
        }
    }
}

/// One export written, or why not: the files and what the confirmation
/// says of them.
struct ExportDone {
    drawing: DrawingId,
    sheets: usize,
    result: Result<(Vec<std::path::PathBuf>, cad_words::Text), cad_words::Text>,
}

/// The files an export writes: one PDF or DXF of every sheet, or an SVG
/// a sheet (named after it when there are several).
pub(crate) fn export_files(
    sheets: &[cad_drawing::display::SheetDisplay],
    format: ExportFormat,
    dir: &std::path::Path,
    file_stem: &str,
) -> Vec<std::path::PathBuf> {
    let ext = format.ext();
    match format {
        ExportFormat::Pdf | ExportFormat::Dxf => vec![dir.join(format!("{file_stem}.{ext}"))],
        ExportFormat::Svg if sheets.len() == 1 => vec![dir.join(format!("{file_stem}.{ext}"))],
        ExportFormat::Svg => sheets
            .iter()
            .map(|s| dir.join(format!("{file_stem} {}.{ext}", s.name)))
            .collect(),
    }
}

/// Makes and writes the export's files ([`export_files`]); a failure says
/// why, as a save's does.
pub(crate) fn write_export(
    sheets: &[cad_drawing::display::SheetDisplay],
    opts: &cad_drawing::export::ExportOptions,
    name: &str,
    format: ExportFormat,
    dir: &std::path::Path,
    file_stem: &str,
) -> Result<(Vec<std::path::PathBuf>, cad_words::Text), cad_words::Text> {
    use cad_drawing::export;
    use cad_kernel::written::why_not_written;
    let files = export_files(sheets, format, dir, file_stem);
    let first = files.first().cloned().unwrap_or_else(|| dir.to_owned());
    std::fs::create_dir_all(dir).map_err(|e| why_not_written(&first, &e))?;
    let mut written = Vec::new();
    match format {
        ExportFormat::Pdf => {
            std::fs::write(&first, export::pdf(sheets, opts, name))
                .map_err(|e| why_not_written(&first, &e))?;
            written.push(first);
        }
        ExportFormat::Dxf => {
            std::fs::write(&first, export::dxf(sheets, opts))
                .map_err(|e| why_not_written(&first, &e))?;
            written.push(first);
        }
        ExportFormat::Svg => {
            for (s, path) in sheets.iter().zip(files) {
                std::fs::write(&path, export::svg(s, opts))
                    .map_err(|e| why_not_written(&path, &e))?;
                written.push(path);
            }
        }
    }
    let what = match written.as_slice() {
        [one] => cad_words::Text::verbatim(one.display().to_string()),
        many => words::count_files_in_dir(&many.len(), &dir.display()),
    };
    Ok((written, what))
}

fn orient_named(s: &str) -> Option<Orient> {
    Some(match s {
        "front" => Orient::Front,
        "back" => Orient::Back,
        "top" => Orient::Top,
        "bottom" => Orient::Bottom,
        "left" => Orient::Left,
        "right" => Orient::Right,
        "iso" | "isometric" => Orient::ISO,
        _ => return None,
    })
}

/// `{"view": n}`, `{"ann": n}` or `{"sheet": n}`.
pub fn parse_sel(args: &Value) -> Option<Sel> {
    use cad_drawing::model::{AnnId, SheetId, ViewId};
    if let Some(v) = arg_u32(args, "view") {
        return Some(Sel::View(ViewId(v)));
    }
    if let Some(a) = arg_u32(args, "ann") {
        return Some(Sel::Ann(AnnId(a)));
    }
    // a sheet template's field, picture or symbol
    if let (Some(s), Some(m)) = (arg_u32(args, "sheet"), arg_u32(args, "mark")) {
        return Some(Sel::Mark(SheetId(s), m));
    }
    arg_u32(args, "sheet").map(|s| Sel::Sheet(SheetId(s)))
}

/// A selection as an outliner row (a title block field is no row).
pub fn sel_node(s: Sel) -> Option<Node> {
    match s {
        Sel::Sheet(x) => Some(Node::Sheet(x)),
        Sel::View(x) => Some(Node::View(x)),
        Sel::Ann(x) => Some(Node::Ann(x)),
        // a line's row is its view's, a ghost's too
        Sel::Edge(v, _) | Sel::Ghost(v, _) | Sel::Vertex(v, _) => Some(Node::View(v)),
        Sel::Field(..) | Sel::Mark(..) => None,
    }
}

fn drop_at(args: &Value) -> DropAt {
    match arg_str(args, "at") {
        Some("into") => DropAt::Into,
        Some("after") => DropAt::After,
        _ => DropAt::Before,
    }
}

/// The field a `drawing.edit` argument names (Tab finds its place).
pub fn parse_field_args(args: &Value) -> Option<Field> {
    parse_field(args)
}

/// `{"sketch": {"of": "view", "id": 2}}`: whose sketch.
fn sketch_of(args: &Value) -> Option<cad_drawing::sketches::SketchOf> {
    serde_json::from_value(args.get("sketch")?.clone()).ok()
}

/// `{"field": "note", "ann": 3}` and friends.
fn parse_field(args: &Value) -> Option<Field> {
    use cad_drawing::model::{AnnId, SheetId, ViewId};
    let n = |k: &str| arg_u32(args, k);
    let name = || arg_str(args, "name").map(str::to_owned);
    Some(match arg_str(args, "field")? {
        "note" => Field::Note(AnnId(n("ann")?)),
        "note_height" => Field::NoteHeight(AnnId(n("ann")?)),
        "dim_text" => Field::DimText(AnnId(n("ann")?)),
        "dim_before" => Field::DimBefore(AnnId(n("ann")?)),
        "dim_after" => Field::DimAfter(AnnId(n("ann")?)),
        "dim_override" => Field::DimOverride(AnnId(n("ann")?)),
        "dim_tolerance" => Field::DimTolerance(AnnId(n("ann")?)),
        "sketch_dim_text" => Field::SketchDimText(sketch_of(args)?, n("id")?),
        "sketch_dim_tolerance" => Field::SketchDimTolerance(sketch_of(args)?, n("id")?),
        "sheet_field" => Field::SheetField(SheetId(n("sheet")?), name()?),
        "sheet_scale" => Field::SheetScale(SheetId(n("sheet")?)),
        "sheet_name" => Field::SheetName(SheetId(n("sheet")?)),
        "custom_size" => Field::CustomSize(SheetId(n("sheet")?)),
        "view_scale" => Field::ViewScale(ViewId(n("view")?)),
        "view_turn" => Field::ViewTurn(ViewId(n("view")?)),
        // a sheet template's field, border and words
        "template_field" => {
            use crate::drawing_edit::TemplateProp as P;
            Field::TemplateField(
                SheetId(n("sheet")?),
                name()?,
                match arg_str(args, "prop")? {
                    "name" => P::Name,
                    "label" => P::Label,
                    "default" => P::Default,
                    "height" => P::Height,
                    "label_height" => P::LabelHeight,
                    _ => return None,
                },
            )
        }
        "template_border" => Field::TemplateBorder(
            SheetId(n("sheet")?),
            match arg_str(args, "which")? {
                "left" => "left",
                "top" => "top",
                "right" => "right",
                "bottom" => "bottom",
                "zones" => "zones",
                _ => return None,
            },
        ),
        "template_text" => Field::TemplateText(match arg_str(args, "which")? {
            "title" => "title",
            "description" => "description",
            "draft" => "draft",
            _ => return None,
        }),
        "variable_name" => Field::VariableName(n("index")? as usize),
        "variable_value" => Field::VariableValue(n("index")? as usize),
        "model_property" => Field::ModelProperty(ModelId(n("model")?), name()?),
        "bom_cell" => Field::BomCell(
            AnnId(n("ann")?),
            arg_str(args, "part")?.to_owned(),
            n("column")? as u8,
        ),
        "bom_rows" => Field::BomRows(AnnId(n("ann")?)),
        "revision_next" => Field::RevisionNext,
        "symbol" => Field::Symbol(n("ann").map(AnnId), arg_str(args, "which")?.to_owned()),
        "revision_form" => {
            let which = arg_str(args, "which")?;
            Field::RevisionForm(
                crate::drawing_revisions::FORM
                    .into_iter()
                    .find(|f| *f == which)?,
            )
        }
        "drawing_text" => Field::DrawingText(match arg_str(args, "which")? {
            "linear_text" => "linear_text",
            "angle_text" => "angle_text",
            "radius_text" => "radius_text",
            "diameter_text" => "diameter_text",
            "name" => "name",
            _ => return None,
        }),
        "item_name" => Field::ItemName(sel_node(parse_sel(args)?)?),
        "style_color" => Field::StyleColor(StyleKind::parse(arg_str(args, "kind")?)?, name()?),
        "style_name" | "style_folder" => {
            let kind = StyleKind::parse(arg_str(args, "kind")?)?;
            if arg_str(args, "field")? == "style_name" {
                Field::StyleName(kind, name()?)
            } else {
                Field::StyleFolder(kind, name()?)
            }
        }
        "style_number" => {
            let kind = match arg_str(args, "kind")? {
                "line" => StyleKind::Line,
                "hatch" => StyleKind::Hatch,
                "font" => StyleKind::Font,
                _ => StyleKind::Dimension,
            };
            let which: &'static str = match arg_str(args, "which")? {
                "width" => "width",
                "dash_scale" => "dash_scale",
                "angle" => "angle",
                "spacing" => "spacing",
                "alternate_angle" => "alternate_angle",
                "height" => "height",
                "width_factor" => "width_factor",
                "text_height" => "text_height",
                "arrow_length" => "arrow_length",
                "arrow_width" => "arrow_width",
                "gap" => "gap",
                "overshoot" => "overshoot",
                "precision" => "precision",
                _ => return None,
            };
            Field::StyleNumber(kind, name()?, which)
        }
        _ => return None,
    })
}

pub use crate::drawing_edit::field_text;

/// `drawing.set`: one property from a panel's control, as one undo step.
/// `{"target": "view", "view": n, "prop": "hidden_lines", "value": "visible"}`.
pub(crate) fn set_property(e: &mut DrawingEditor, args: &Value) -> Result<(), cad_words::Text> {
    use cad_drawing::model::{AnnKind, TextAlign};
    let target =
        arg_str(args, "target").ok_or(cad_words::Text::from(words::DRAWING_SET_NEEDS_A_TARGET))?;
    let prop = arg_str(args, "prop")
        .ok_or(cad_words::Text::from(words::DRAWING_SET_NEEDS_A_PROP))?
        .to_owned();
    let value = args.get("value").cloned().unwrap_or(Value::Null);
    let s = value.as_str().unwrap_or_default().to_owned();
    let b = value.as_bool().unwrap_or(false);
    match target {
        "view" => {
            let v = cad_drawing::model::ViewId(
                arg_u32(args, "view").ok_or(cad_words::Text::from(words::WHICH_VIEW_2))?,
            );
            // edited with others selected: all of them, except what names
            // one view
            let views: Vec<_> = if e.selection.contains(&Sel::View(v))
                && !matches!(prop.as_str(), "letter" | "orient" | "x" | "y")
            {
                e.selection
                    .iter()
                    .filter_map(|x| match x {
                        Sel::View(w) => Some(*w),
                        _ => None,
                    })
                    .collect()
            } else {
                vec![v]
            };
            let num = value.as_f64().or_else(|| {
                crate::drawing_edit::PAPER
                    .read(
                        &s,
                        cad_core::units::Quantity::Length,
                        &cad_core::units::NoScope,
                    )
                    .ok()
            });
            // a turn about the middle of what each view draws, which it
            // leaves in place
            let pivots: BTreeMap<cad_drawing::model::ViewId, cad_drawing::geom::P2> = views
                .iter()
                .filter_map(|v| {
                    let i = e.layout().views.get(v)?;
                    (i.ready && !i.bounds.is_empty()).then(|| (*v, i.bounds.center()))
                })
                .collect();
            e.change(words::VIEW_PROPERTIES.text(), |d| {
                // a drawing from before exploded views has no style for them
                if prop == "exploded" {
                    let standard = d.settings.standard;
                    d.styles.add_missing_lines(standard);
                }
                for v in views {
                    if prop == "turn" {
                        let deg = value
                            .as_f64()
                            .or_else(|| s.trim().trim_end_matches('°').trim().parse::<f64>().ok());
                        if let Some(t) = deg.filter(|t| t.is_finite()) {
                            cad_drawing::layout::turn_view(d, v, t, pivots.get(&v).copied());
                        }
                        continue;
                    }
                    let Some(view) = d.view_mut(v) else { continue };
                    match prop.as_str() {
                        // a placed section looks the other way: cut again
                        "flip" => {
                            if let ViewKind::Section { flip, .. } = &mut view.kind {
                                *flip = !*flip;
                            }
                        }
                        "x" => {
                            if let Some(x) = num {
                                view.at[0] = x;
                            }
                        }
                        "y" => {
                            if let Some(y) = num {
                                view.at[1] = y;
                            }
                        }
                        "hidden_lines" => {
                            view.hidden_lines = match s.as_str() {
                                "visible" => HiddenLines::Visible,
                                "wireframe" => HiddenLines::Wireframe,
                                _ => HiddenLines::Removed,
                            }
                        }
                        "tangent" => {
                            view.tangent = match s.as_str() {
                                "font" => TangentEdges::Font,
                                "removed" => TangentEdges::Removed,
                                _ => TangentEdges::Visible,
                            }
                        }
                        "scale" => {
                            view.scale = match s.as_str() {
                                "sheet" => ViewScale::Sheet,
                                "parent" => ViewScale::Parent,
                                other => Scale::parse(other)
                                    .map(ViewScale::Custom)
                                    .unwrap_or(view.scale),
                            }
                        }
                        "label" => view.show_label = b,
                        // {"value": its id}; none: followed
                        "display_state" => {
                            view.display_state = value.as_u64().and_then(|n| u32::try_from(n).ok());
                        }
                        // {"value": its number}: 0 assembled; none: followed
                        "exploded" => {
                            view.exploded = value.as_u64().and_then(|n| u32::try_from(n).ok());
                        }
                        "explode_lines" => view.explode_lines = Some(b),
                        "aligned" => view.aligned = b,
                        "locked" => view.locked = b,
                        "orient" => {
                            if let (ViewKind::Model { orient }, Some(o)) =
                                (&mut view.kind, orient_named(&s))
                            {
                                *orient = o;
                            }
                        }
                        // which sheet metal body a flat pattern lays flat
                        "flat_body" if !s.is_empty() => {
                            if let ViewKind::Flat { body } = &mut view.kind {
                                *body = cad_core::ids::ObjectName::from(s.as_str());
                            }
                        }
                        "letter" if !s.is_empty() => view.letter = s.to_uppercase(),
                        _ => {}
                    }
                    // a section's name follows its letter; a name kept in the
                    // document is English, as `Drawing::add_view` gives it
                    if prop == "letter" {
                        let l = view.letter.clone();
                        match view.kind {
                            ViewKind::Section { .. } => {
                                view.name = words::section_view_l_l(&l).english()
                            }
                            ViewKind::Detail { .. } => {
                                view.name = words::detail_view_l(&l).english()
                            }
                            _ => {}
                        }
                    }
                }
            });
        }
        "sheet" => {
            let id = cad_drawing::model::SheetId(
                arg_u32(args, "sheet").ok_or(cad_words::Text::from(words::WHICH_SHEET))?,
            );
            // which numbered sheet it is, in every export and in
            // {{sheet_number}}: its place among the sheets, the canvas left
            // as it is
            if prop == "number" {
                let n = value
                    .as_u64()
                    .or_else(|| s.trim().parse::<u64>().ok())
                    .ok_or(cad_words::Text::from(words::A_SHEETS_NUMBER_IS_A_WHOLE))?;
                let count = e.drawing.sheets.len() as u64;
                if n < 1 || n > count {
                    return Err(words::a_sheets_number_is_1_to(&count));
                }
                let others: Vec<_> = e
                    .drawing
                    .sheets
                    .iter()
                    .map(|x| x.id)
                    .filter(|x| *x != id)
                    .collect();
                let (target, at) = match n {
                    1 => (others.first().copied(), DropAt::Before),
                    k => (others.get(k as usize - 2).copied(), DropAt::After),
                };
                if let Some(t) = target {
                    e.change(words::SHEET_NUMBER.text(), |d| {
                        d.place_sheets();
                        d.move_item(Node::Sheet(id), Node::Sheet(t), at);
                    });
                }
                return Ok(());
            }
            // where its top-left corner goes on the canvas, mm: [x, y]
            if prop == "at" {
                let at = value
                    .as_array()
                    .and_then(|a| Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?]))
                    .ok_or(cad_words::Text::from(words::AT_IS_X_Y_THE_SHEETS))?;
                e.change(words::MOVE_SHEET.text(), |d| {
                    d.place_sheets();
                    if let Some(sh) = d.sheet_mut(id) {
                        sh.at = Some(at);
                    }
                });
                return Ok(());
            }
            e.change(words::SHEET_PROPERTIES.text(), |d| {
                let Some(sh) = d.sheet_mut(id) else { return };
                match prop.as_str() {
                    "paper" => {
                        if let Some(p) = paper_named(&s) {
                            sh.paper = p;
                        }
                        // a template's paper is a paper one way up, and a
                        // custom one a size
                        match args.get("orientation").and_then(Value::as_str) {
                            Some("portrait") => sh.orientation = Orientation::Portrait,
                            Some("landscape") => sh.orientation = Orientation::Landscape,
                            _ => {}
                        }
                        if let Some(c) = args.get("custom").and_then(Value::as_array)
                            && let (Some(w), Some(h)) = (
                                c.first().and_then(Value::as_f64),
                                c.get(1).and_then(Value::as_f64),
                            )
                        {
                            sh.custom = Some([w, h]);
                        }
                    }
                    "orientation" => {
                        sh.orientation = if s == "portrait" {
                            Orientation::Portrait
                        } else {
                            Orientation::Landscape
                        }
                    }
                    "scale" => {
                        if let Some(sc) = Scale::parse(&s) {
                            sh.scale = sc;
                        }
                    }
                    _ => {}
                }
            });
        }
        "dimension" => {
            let a = cad_drawing::model::AnnId(
                arg_u32(args, "ann").ok_or(cad_words::Text::from(words::WHICH_DIMENSION))?,
            );
            let anns = edited_together(e, a);
            e.change(words::DIMENSION_PROPERTIES.text(), |d| {
                for a in anns {
                    let Some(AnnKind::Dimension(dim)) = d.annotation_mut(a).map(|x| &mut x.kind)
                    else {
                        continue;
                    };
                    use cad_drawing::model::{DimKind, Measure};
                    match prop.as_str() {
                        // what a linear one measures
                        "measure" => {
                            if let DimKind::Linear { measure } = &mut dim.kind {
                                *measure = match s.as_str() {
                                    "horizontal" => Measure::Horizontal,
                                    "vertical" => Measure::Vertical,
                                    _ => Measure::Aligned,
                                }
                            }
                        }
                        // Ø or R (M)
                        "radial" => {
                            dim.kind = match (dim.kind, s.as_str()) {
                                (DimKind::Radius | DimKind::Diameter, "diameter") => {
                                    DimKind::Diameter
                                }
                                (DimKind::Radius | DimKind::Diameter, _) => DimKind::Radius,
                                (k, _) => k,
                            }
                        }
                        "reflex" => {
                            if let DimKind::Angle { reflex, .. } = &mut dim.kind {
                                *reflex = b;
                            }
                        }
                        "align" => {
                            dim.align = match s.as_str() {
                                "horizontal" => TextAlign::Horizontal,
                                "perpendicular" => TextAlign::Perpendicular,
                                _ => TextAlign::Parallel,
                            }
                        }
                        "place" => {
                            dim.place = if s == "offset" {
                                cad_drawing::model::TextPlace::Offset
                            } else {
                                cad_drawing::model::TextPlace::Inline
                            }
                        }
                        "arrows_out" => dim.arrows_out = b,
                        "far_side" => dim.far_side = b,
                        "precision" => dim.precision = s.parse().ok(),
                        "tolerance" if s == "none" => {
                            dim.tolerance = cad_drawing::model::Tolerance::None
                        }
                        "style" => dim.style = (!s.is_empty()).then(|| s.clone()),
                        _ => {}
                    }
                }
            });
        }
        // a drawing sketch's dimension: its look, as a view dimension's
        // properties; its direction is the sketch's
        "sketch_dimension" => {
            use cad_drawing::model::{TextPlace, Tolerance};
            use cad_protocol::sketch::{ConstraintId, ConstraintKind as K};
            let of = sketch_of(args).ok_or(cad_words::Text::from(words::WHOSE_SKETCH))?;
            let id = arg_u32(args, "id").ok_or(cad_words::Text::from(words::WHICH_DIMENSION))?;
            let h = e.sketch.as_ref().filter(|h| h.of == of);
            if prop == "measure" {
                let kind = match s.as_str() {
                    "horizontal" => K::DistanceX,
                    "vertical" => K::DistanceY,
                    _ => K::Distance,
                };
                let n = h.map(|h| h.editor.model.state.constraints.len() as u32);
                let Some(n) = n else {
                    return Err(words::THE_SKETCH_IS_NOT_OPEN.into());
                };
                // the look goes with it to the end of the list, the ones
                // after it move up (ids are positions)
                let ok = e
                    .sketch
                    .as_mut()
                    .is_some_and(|h| h.editor.set_dimension_kind(ConstraintId(id), kind));
                if ok {
                    e.change(words::DIMENSION_DIRECTION.text(), |d| {
                        if let Some(sk) = d.sketch_mut(of) {
                            let mut looks = std::collections::BTreeMap::new();
                            let moved = sk.looks.remove(&id);
                            for (k, l) in std::mem::take(&mut sk.looks) {
                                looks.insert(if k > id { k - 1 } else { k }, l);
                            }
                            if let Some(l) = moved {
                                looks.insert(n - 1, l);
                            }
                            sk.looks = looks;
                        }
                    });
                    e.flush_sketch_requests();
                }
                return Ok(());
            }
            // with several of its dimensions selected, all of them
            let ids: Vec<u32> = match h {
                Some(h)
                    if h.editor
                        .is_selected(&cad_sketch::items::SketchItem::Constraint {
                            id: ConstraintId(id),
                        }) =>
                {
                    h.editor
                        .selection
                        .iter()
                        .filter_map(|x| match x {
                            cad_sketch::items::SketchItem::Constraint { id } => Some(id.0),
                            _ => None,
                        })
                        .collect()
                }
                _ => vec![id],
            };
            e.change(words::DIMENSION_PROPERTIES.text(), |d| {
                let Some(sk) = d.sketch_mut(of) else { return };
                for id in ids {
                    let l = sk.looks.entry(id).or_default();
                    match prop.as_str() {
                        "radial" => l.diameter = Some(s == "diameter"),
                        "reflex" => l.reflex = b,
                        "align" => {
                            l.align = Some(match s.as_str() {
                                "horizontal" => TextAlign::Horizontal,
                                "perpendicular" => TextAlign::Perpendicular,
                                _ => TextAlign::Parallel,
                            })
                        }
                        "place" => {
                            l.place = if s == "offset" {
                                TextPlace::Offset
                            } else {
                                TextPlace::Inline
                            }
                        }
                        "arrows_out" => l.arrows_out = b,
                        "far_side" => l.far_side = b,
                        "precision" => l.precision = s.parse().ok(),
                        "tolerance" if s == "none" => l.tolerance = Tolerance::None,
                        "style" => l.style = (!s.is_empty()).then(|| s.clone()),
                        _ => {}
                    }
                }
            });
        }
        // sketch geometry, centre marks, centrelines: their line style, and
        // a sketch shape's construction
        "line" => {
            let a = cad_drawing::model::AnnId(
                arg_u32(args, "ann").ok_or(cad_words::Text::verbatim("which?"))?,
            );
            let anns = edited_together(e, a);
            e.change(words::LINE_PROPERTIES.text(), |d| {
                for a in anns {
                    let Some(x) = d.annotation_mut(a) else {
                        continue;
                    };
                    if prop == "style" {
                        x.line = (!s.is_empty() && s != "inherit").then(|| s.clone());
                    }
                }
            });
        }
        "note" => {
            let a = cad_drawing::model::AnnId(
                arg_u32(args, "ann").ok_or(cad_words::Text::from(words::WHICH_NOTE))?,
            );
            let anns = if prop == "remove_leader" {
                vec![a]
            } else {
                edited_together(e, a)
            };
            e.change(words::NOTE_PROPERTIES.text(), |d| {
                for a in anns {
                    let Some(AnnKind::Note(n)) = d.annotation_mut(a).map(|x| &mut x.kind) else {
                        continue;
                    };
                    use cad_drawing::model::{Corner, NoteAlign};
                    match prop.as_str() {
                        "border" => n.border = b,
                        "hide_leaders" => n.hide_leaders = b,
                        "align" => {
                            n.align = match s.as_str() {
                                "center" => NoteAlign::Center,
                                "right" => NoteAlign::Right,
                                _ => NoteAlign::Left,
                            }
                        }
                        // the corner leaders meet; "auto" faces the first tip
                        "corner" => {
                            n.corner = match s.as_str() {
                                "top_left" => Some(Corner::TopLeft),
                                "top_right" => Some(Corner::TopRight),
                                "bottom_left" => Some(Corner::BottomLeft),
                                "bottom_right" => Some(Corner::BottomRight),
                                _ => None,
                            };
                            // a chosen corner starts with its own shoulder
                            for t in &mut n.leaders {
                                match t {
                                    cad_drawing::model::Tip::Model { bend, .. }
                                    | cad_drawing::model::Tip::Free { bend, .. } => *bend = None,
                                }
                            }
                        }
                        "style" => n.style = (!s.is_empty() && s != "inherit").then(|| s.clone()),
                        // the last leader goes (the note keeps at least none)
                        "remove_leader" => {
                            n.leaders.pop();
                        }
                        _ => {}
                    }
                }
            });
        }
        "placement" => {
            // move an annotation between its view and its sheet, keeping
            // where it is on the paper
            let a = cad_drawing::model::AnnId(
                arg_u32(args, "ann").ok_or(cad_words::Text::from(words::WHICH_ANNOTATION))?,
            );
            move_between(e, a);
        }
        "settings" => {
            let step = match prop.as_str() {
                "add_variable" => words::NEW_VARIABLE.text(),
                "remove_variable" => words::DELETE_VARIABLE.text(),
                _ => words::DRAWING_PROPERTIES.text(),
            };
            e.change(step, |d| {
                let st = &mut d.settings;
                match prop.as_str() {
                    "standard" => {
                        st.standard = if s == "ansi" {
                            Standard::Ansi
                        } else {
                            Standard::Iso
                        };
                    }
                    "projection" => {
                        st.projection = if s == "third" {
                            cad_drawing::standard::Projection::Third
                        } else {
                            cad_drawing::standard::Projection::First
                        }
                    }
                    "mass_unit" => {
                        if let Some(u) = crate::app_units::parse_mass(&s) {
                            st.mass = u;
                        }
                    }
                    "units" => {
                        if let Some(u) = cad_core::units::LengthUnit::ALL
                            .into_iter()
                            .find(|u| u.suffix() == s)
                            && u != st.units
                        {
                            st.units = u;
                            // a unit brings its usual decimals:
                            // inches .123; Precision changes them
                            st.precision = u.precision();
                        }
                    }
                    "precision" => st.precision = s.parse().unwrap_or(st.precision).min(6),
                    "angle_precision" => {
                        st.angle_precision = s.parse().unwrap_or(st.angle_precision).min(4)
                    }
                    "add_variable" => {
                        let n = d.variables.len() + 1;
                        d.variables.push(cad_drawing::model::Variable {
                            name: format!("variable_{n}"),
                            value: String::new(),
                            description: String::new(),
                        });
                    }
                    "remove_variable" => {
                        if let Ok(i) = s.parse::<usize>()
                            && i < d.variables.len()
                        {
                            d.variables.remove(i);
                        }
                    }
                    _ => {}
                }
            });
            // a new one's name typed first, Tab on to its value, as a
            // part's
            if prop == "add_variable"
                && let Some(v) = e.drawing.variables.last()
            {
                let (i, name) = (e.drawing.variables.len() - 1, v.name.clone());
                e.left_tab = LeftTab::Variables;
                e.begin_edit(Field::VariableName(i), name);
            }
        }
        "style" => set_style(e, &prop, &value, args)?,
        _ => return Err(words::drawing_set_cannot_set_target(&target)),
    }
    Ok(())
}

/// Moves an annotation from its view to its sheet or back, keeping its
/// place on the paper (either is fine for free items).
pub(crate) fn move_between(e: &mut DrawingEditor, a: cad_drawing::model::AnnId) {
    use cad_drawing::model::Placement;
    let Some(ann) = e.drawing.annotation(a).cloned() else {
        return;
    };
    if !ann.anchors().is_empty() {
        e.messages
            .push((words::IT_MEASURES_MODEL_GEOMETRY_SO_IT.into(), false));
        return;
    }
    let to = match ann.placement {
        Placement::View(v) => match e.drawing.view(v) {
            Some(view) => Placement::Sheet(view.sheet),
            None => return,
        },
        Placement::Sheet(s) => {
            let at = e.layout().annotations.get(&a).map(|i| i.bounds.center());
            match at.and_then(|p| {
                e.layout()
                    .views
                    .iter()
                    .find(|(_, v)| v.sheet == s && v.bounds.contains(p))
                    .map(|(id, _)| *id)
            }) {
                Some(v) => Placement::View(v),
                None => {
                    e.messages
                        .push((words::MOVE_IT_OVER_A_VIEW_FIRST.into(), false));
                    return;
                }
            }
        }
    };
    // the same move as the outliner's drag, where it is drawn
    e.change(words::MOVE_TO_VIEW_OR_SHEET.text(), |d| d.reown(a, to));
}

/// The annotations an edit to `a` reaches: with `a` among several selected of
/// its sort, all of them (the panel says Mixed where they differ), else `a`
/// alone.
fn edited_together(
    e: &DrawingEditor,
    a: cad_drawing::model::AnnId,
) -> Vec<cad_drawing::model::AnnId> {
    use std::mem::discriminant;
    let d = &e.drawing;
    let Some(kind) = d.annotation(a).map(|x| discriminant(&x.kind)) else {
        return vec![a];
    };
    if !e.selection.contains(&Sel::Ann(a)) {
        return vec![a];
    }
    e.selection
        .iter()
        .filter_map(|s| match s {
            Sel::Ann(x) => Some(*x),
            _ => None,
        })
        .filter(|x| {
            d.annotation(*x)
                .is_some_and(|y| discriminant(&y.kind) == kind)
        })
        .collect()
}

fn set_style(
    e: &mut DrawingEditor,
    prop: &str,
    value: &Value,
    args: &Value,
) -> Result<(), cad_words::Text> {
    let kind = arg_str(args, "kind").unwrap_or("line").to_owned();
    let name = arg_str(args, "name")
        .ok_or(cad_words::Text::from(words::WHICH_STYLE))?
        .to_owned();
    let s = value.as_str().unwrap_or_default().to_owned();
    let b = value.as_bool();
    let prop = prop.to_owned();
    e.change(words::EDIT_STYLE.text(), |d| {
        let st = &mut d.styles;
        let based = |v: &str| (!v.is_empty() && v != "inherit").then(|| v.to_owned());
        match kind.as_str() {
            "line" => {
                if let Some(x) = st.lines.iter_mut().find(|x| x.name == name) {
                    match prop.as_str() {
                        "line_type" => {
                            x.line_type = LineType::ALL
                                .into_iter()
                                .find(|t| t.label().eq_ignore_ascii_case(&s))
                        }
                        "based_on" => x.based_on = based(&s),
                        // a preset: null goes back to what it inherits
                        "width" => x.width = value.as_f64().filter(|w| *w > 0.0),
                        // a palette pick, or "inherit": the theme's
                        "color" => {
                            x.color = cad_drawing::style::parse_rgb(&s)
                                .map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))
                        }
                        "layer" => x.layer = (!s.is_empty()).then(|| s.clone()),
                        "export" => x.no_export = b.map(|v| !v),
                        _ => {}
                    }
                }
            }
            "hatch" => {
                if let Some(x) = st.hatches.iter_mut().find(|x| x.name == name) {
                    match prop.as_str() {
                        "pattern" => {
                            x.pattern = HatchPattern::ALL
                                .into_iter()
                                .find(|p| format!("{p:?}").eq_ignore_ascii_case(&s))
                        }
                        "based_on" => x.based_on = based(&s),
                        "line" => x.line = based(&s),
                        "material" => x.material = (!s.is_empty()).then(|| s.clone()),
                        _ => {}
                    }
                }
            }
            "font" => {
                if let Some(x) = st.fonts.iter_mut().find(|x| x.name == name) {
                    match prop.as_str() {
                        "case" => {
                            x.case = Some(if s == "upper" {
                                TextCase::Upper
                            } else {
                                TextCase::AsTyped
                            })
                        }
                        "based_on" => x.based_on = based(&s),
                        "embed" => x.embed = b,
                        _ => {}
                    }
                }
            }
            _ => {
                if prop == "default" {
                    st.dim_default = name.clone();
                }
                if let Some(x) = st.dims.iter_mut().find(|x| x.name == name) {
                    match prop.as_str() {
                        "arrow" => {
                            x.arrow = Arrow::ALL
                                .into_iter()
                                .find(|a| format!("{a:?}").eq_ignore_ascii_case(&s))
                        }
                        "based_on" => x.based_on = based(&s),
                        "trim_zeros" => x.trim_zeros = b,
                        "line" => x.line = based(&s),
                        _ => {}
                    }
                }
            }
        }
    });
    Ok(())
}

/// The kind a style command means: its `kind`, else the selected style's,
/// else linework.
fn style_kind_arg(e: &DrawingEditor, args: &Value) -> StyleKind {
    arg_str(args, "kind")
        .and_then(StyleKind::parse)
        .or(e.style_selected.as_ref().map(|s| s.0))
        .unwrap_or(StyleKind::Line)
}

/// `style.new {"kind"}`: a new style that inherits everything, selected
/// and named straight away.
fn new_style(e: &mut DrawingEditor, args: &Value) -> Result<(), cad_words::Text> {
    let kind = style_kind_arg(e, args);
    let mut name = String::new();
    e.change(words::NEW_STYLE.text(), |d| {
        name = d.styles.add(kind, None, None)
    });
    e.style_selected = Some((kind, name.clone()));
    e.selection.clear();
    e.begin_edit(Field::StyleName(kind, name.clone()), name);
    Ok(())
}

/// `style.duplicate`: a copy of the selected style, next to it.
fn duplicate_style(e: &mut DrawingEditor) -> Result<(), cad_words::Text> {
    let Some((kind, base)) = e.style_selected.clone() else {
        return Err(words::SELECT_A_STYLE_TO_DUPLICATE.into());
    };
    let mut name = String::new();
    e.change(words::DUPLICATE_STYLE.text(), |d| {
        let st = &mut d.styles;
        name = st.free_name(kind, &format!("{base} copy"));
        fn copy<T: Clone>(
            v: &mut Vec<T>,
            base: &str,
            name: &str,
            key: impl Fn(&mut T) -> &mut String,
        ) {
            if let Some(i) = v.iter_mut().position(|x| key(x) == base) {
                let mut c = v[i].clone();
                *key(&mut c) = name.to_owned();
                v.insert(i + 1, c);
            }
        }
        match kind {
            StyleKind::Line => copy(&mut st.lines, &base, &name, |s| &mut s.name),
            StyleKind::Hatch => copy(&mut st.hatches, &base, &name, |s| &mut s.name),
            StyleKind::Font => copy(&mut st.fonts, &base, &name, |s| &mut s.name),
            StyleKind::Dimension => copy(&mut st.dims, &base, &name, |s| &mut s.name),
        }
    });
    e.style_selected = Some((kind, name));
    Ok(())
}

/// `style.move`: the dragged row goes where `style.drag_over` last said.
fn move_style(e: &mut DrawingEditor, args: &Value) -> Result<(), cad_words::Text> {
    let kind = style_kind_arg(e, args);
    let drop = e.style_drop.take();
    let (Some(name), Some((dk, target, at))) = (arg_str(args, "name"), drop) else {
        return Ok(());
    };
    if dk != kind {
        return Ok(()); // styles stay in their own section
    }
    let folder_row = args.get("folder").and_then(Value::as_bool).unwrap_or(false);
    let standard = e.drawing.settings.standard;
    if !folder_row && style::Styles::is_builtin(standard, kind, name) {
        return Err(words::name_is_one_of_the_standards_2(&name));
    }
    let name = name.to_owned();
    let entries = e.drawing.styles.entries(kind);
    let folder_of = |n: &str| entries.iter().find(|x| x.0 == n).and_then(|x| x.1.clone());
    // a style after `n` in its folder, for "after"
    let next_after = |n: &str| {
        let f = folder_of(n);
        let i = entries.iter().position(|x| x.0 == n)?;
        entries[i + 1..]
            .iter()
            .find(|x| x.1 == f)
            .map(|x| x.0.clone())
    };
    e.change(
        if folder_row {
            words::MOVE_FOLDER.text()
        } else {
            words::MOVE_STYLE.text()
        },
        |d| {
            let st = &mut d.styles;
            let target_folder = target.strip_prefix("folder:");
            if folder_row {
                // folders reorder among folders
                let before = match (target_folder, at) {
                    (Some(t), DropAt::Before) => Some(t.to_owned()),
                    (Some(t), _) => {
                        let names: Vec<String> = st.folders_of(kind).map(str::to_owned).collect();
                        names
                            .iter()
                            .position(|x| x == t)
                            .and_then(|i| names.get(i + 1).cloned())
                    }
                    (None, _) => None,
                };
                if before.as_deref() != Some(name.as_str()) {
                    st.move_folder(kind, &name, before.as_deref());
                }
                return;
            }
            match (target_folder, at) {
                (Some(f), _) => st.move_style(kind, &name, Some(f), None),
                (None, DropAt::Before) => {
                    let f = folder_of(&target);
                    st.move_style(kind, &name, f.as_deref(), Some(&target));
                }
                (None, _) => {
                    let f = folder_of(&target);
                    let next = next_after(&target).filter(|n| *n != name);
                    st.move_style(kind, &name, f.as_deref(), next.as_deref());
                }
            }
        },
    );
    Ok(())
}

/// What in the selection can take a style of `kind`: sketch geometry,
/// centre marks and centrelines a line style; sections a hatch style;
/// notes a font style; dimensions a dimension style.
pub fn style_targets(e: &DrawingEditor, kind: StyleKind) -> Vec<Sel> {
    use cad_drawing::model::{AnnKind, ViewKind};
    e.selection
        .iter()
        .copied()
        .filter(|s| match (kind, s) {
            (StyleKind::Hatch, Sel::View(v)) => e
                .drawing
                .view(*v)
                .is_some_and(|v| matches!(v.kind, ViewKind::Section { .. })),
            // a whole view's linework, or single edges of it
            (StyleKind::Line, Sel::View(_)) => true,
            (StyleKind::Line, Sel::Edge(v, c)) => e.curve_element(*v, *c).is_some(),
            (_, Sel::Ann(a)) => e.drawing.annotation(*a).is_some_and(|a| {
                matches!(
                    (kind, &a.kind),
                    (StyleKind::Line, AnnKind::CentreMark { .. })
                        | (StyleKind::Line, AnnKind::Centreline { .. })
                        | (StyleKind::Font, AnnKind::Note(_))
                        | (StyleKind::Dimension, AnnKind::Dimension(_))
                )
            }),
            _ => false,
        })
        .collect()
}

/// `style.apply`: the style (or Inherit) on what in the selection takes it.
fn apply_style(e: &mut DrawingEditor, args: &Value) -> Result<(), cad_words::Text> {
    use cad_drawing::model::AnnKind;
    let kind = style_kind_arg(e, args);
    let name = arg_str(args, "name").map(str::to_owned);
    let targets = style_targets(e, kind);
    if targets.is_empty() {
        return Err(words::select_something_that_takes_a_noun(&kind.noun()));
    }
    // edges by the element they show, found before the drawing changes
    let edges: Vec<(cad_drawing::model::ViewId, String)> = targets
        .iter()
        .filter_map(|t| match *t {
            Sel::Edge(v, c) => e.curve_element(v, c).map(|el| (v, el)),
            _ => None,
        })
        .collect();
    e.change(words::APPLY_STYLE.text(), |d| {
        for (v, element) in &edges {
            if let Some(v) = d.view_mut(*v) {
                match &name {
                    Some(n) => {
                        v.edge_lines.insert(element.clone(), n.clone());
                    }
                    None => {
                        v.edge_lines.remove(element);
                    }
                }
            }
        }
        for t in &targets {
            match *t {
                Sel::View(v) if kind == StyleKind::Line => {
                    if let Some(v) = d.view_mut(v) {
                        v.line = name.clone();
                    }
                }
                Sel::View(v) => {
                    if let Some(v) = d.view_mut(v) {
                        v.hatch = name.clone();
                    }
                }
                Sel::Ann(a) => {
                    if let Some(a) = d.annotation_mut(a) {
                        match (&mut a.kind, kind) {
                            (AnnKind::Dimension(x), StyleKind::Dimension) => x.style = name.clone(),
                            (AnnKind::Note(x), StyleKind::Font) => x.style = name.clone(),
                            (_, StyleKind::Line) => a.line = name.clone(),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    });
    Ok(())
}

fn delete_style(e: &mut DrawingEditor) -> Result<(), cad_words::Text> {
    let Some((kind, name)) = e.style_selected.clone() else {
        return Err(words::SELECT_A_STYLE_FIRST.into());
    };
    let builtin = style::Styles::for_standard(e.drawing.settings.standard);
    let is_builtin = builtin.lines.iter().any(|x| x.name == name)
        || builtin.hatches.iter().any(|x| x.name == name)
        || builtin.fonts.iter().any(|x| x.name == name)
        || builtin.dims.iter().any(|x| x.name == name);
    if is_builtin {
        return Err(words::name_is_one_of_the_standards_3(&name));
    }
    e.change(words::DELETE_STYLE.text(), |d| {
        // what named it goes back to Inherit
        d.clear_style(kind, &name);
        let st = &mut d.styles;
        match kind {
            StyleKind::Line => st.lines.retain(|x| x.name != name),
            StyleKind::Hatch => st.hatches.retain(|x| x.name != name),
            StyleKind::Font => st.fonts.retain(|x| x.name != name),
            StyleKind::Dimension => st.dims.retain(|x| x.name != name),
        }
    });
    e.style_selected = None;
    Ok(())
}

/// Defaults for new drawings (Settings › Drawings).
#[derive(Clone, Debug, PartialEq)]
pub struct DrawingDefaults {
    pub standard: Standard,
    pub paper: Paper,
}

impl Default for DrawingDefaults {
    fn default() -> Self {
        DrawingDefaults {
            standard: Standard::Iso,
            paper: Paper::A3,
        }
    }
}

/// The status bar's hint for a drawing: the tool's next step, or what can
/// be done. `model_view` is Model View's key here (the keymap's), `sketch_cancel` what ends a sketch's mode.
pub fn hint(
    d: &DrawingEditor,
    model_view: Option<String>,
    sketch_cancel: Option<String>,
) -> String {
    if d.editing.is_some() {
        return words::TYPING_INSERTS_A_VARIABLE_OR_A.text().into();
    }
    // a sketch at work: the part sketcher's hint
    if let Some(h) = d.sketch.as_ref().filter(|_| d.sketch_active())
        && let Some(hint) = crate::app_state::editor_hint(&h.editor, sketch_cancel.as_deref())
    {
        return hint;
    }
    if let Some(t) = &d.tool {
        let step = d
            .steps()
            .into_iter()
            .find(|s| !s.1)
            .map(|s| s.0)
            .unwrap_or_default();
        // asking for the part another tool draws: that tool's name
        let title = match d.wants_model {
            Some("drawing.standard_3_view") => words::STANDARD_3_VIEW.text().to_owned(),
            Some(_) => words::FLAT_PATTERN_VIEW.text().to_owned(),
            None => t.title(),
        };
        return words::title_step_esc_cancels(&step, &title).to_string();
    }
    // a sheet template's own tab
    if d.is_template_doc() {
        return words::A_SHEET_TEMPLATE_ITS_LINES_WITH.text().into();
    }
    let model_view = match model_view {
        Some(k) => words::model_view_k(&k).to_string(),
        None => words::MODEL_VIEW.text().to_owned(),
    };
    if d.drawing.models.is_empty() {
        return words::a_blank_drawing_model_view_picks(&model_view).to_string();
    }
    if d.drawing.views.is_empty() {
        return words::model_view_places_a_view_of(&model_view).to_string();
    }
    words::CLICK_A_LINE_A_DIMENSION_OR.text().into()
}

/// What a drawing of a document projects: a part's part, an assembly's
/// assembly.
fn model_object(d: &crate::app_state::OpenDocument) -> Option<cad_core::ids::ObjectName> {
    if let Some(a) = &d.state.assembly {
        return Some(a.name.clone());
    }
    d.state.part.as_ref().map(|b| b.name.clone())
}

/// An assembly's components as its drawings count and number them,
/// their masses in `units`.
fn components_of(
    d: &crate::app_state::OpenDocument,
    a: &cad_core::assembly::Assembly,
    units: cad_core::units::Units,
) -> Vec<ComponentInfo> {
    let made = crate::evaluate::made_and_weighed(d, a);
    a.components
        .iter()
        // a suppressed component is not counted,
        // in the configuration the assembly shows or by its own flag
        .filter(|c| !c.out())
        .map(|c| {
            let linked = a.parts.get(&c.part.key());
            let configuration = linked.and_then(|p| p.configuration_name());
            ComponentInfo {
                name: c.name.clone(),
                // one line of the BOM, however its uses keep their insides
                part: c.part.shared_key(),
                configured: configuration.map(|_| c.part.part_key()).unwrap_or_default(),
                configuration: configuration.unwrap_or_default().to_owned(),
                label: c.part.label.clone(),
                display: c.display_name(),
                // its part's properties as the configuration it uses
                properties: linked.map(|p| p.properties.clone()).unwrap_or_default(),
                // one body of its part, and its part's bodies' numbers there
                body: c.body.as_ref().map(|b| b.0.clone()),
                bodies: linked
                    .map(|p| {
                        p.bodies
                            .iter()
                            .filter_map(|b| {
                                p.numbers
                                    .get(b.id.as_str())
                                    .map(|n| (b.id.0.clone(), n.clone()))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                material: match made.get(&c.name).map_or(&[][..], |m| &m.0) {
                    [] => String::new(),
                    [one] => one.clone(),
                    _ => words::SEVERAL_MATERIALS.text().to_owned(),
                },
                mass: made
                    .get(&c.name)
                    .and_then(|m| m.1)
                    // a drawing prints a point in every language
                    .map(|kg| units.show_mass(kg).kept().to_owned())
                    .unwrap_or_default(),
            }
        })
        .collect()
}

/// An exploded view as the engine is asked to draw it: what it moves, and its
/// lines.
fn apart(
    x: Option<cad_drawing::model::ModelExploded>,
) -> (Vec<pdrawing::ExplodedMove>, Vec<pdrawing::ExplodeTrail>) {
    x.map(|x| (x.moves.into_iter().map(|m| m.moved).collect(), x.trails))
        .unwrap_or_default()
}

/// A model's display states and what each hides, for its drawings; none of
/// an assembly while a part it uses is not known here yet (its states would
/// hide less than they do).
fn model_states(d: &crate::app_state::OpenDocument) -> Option<Vec<cad_drawing::model::ModelState>> {
    use pdrawing::{HiddenBody, StateHides};
    let hides = |s: &cad_core::display_states::DisplayState| match &d.state.assembly {
        None => Some(StateHides {
            components: vec![],
            bodies: s
                .hidden
                .iter()
                .map(|b| HiddenBody {
                    component: None,
                    body: b.clone(),
                })
                .collect(),
        }),
        Some(a) => {
            let linked = &d.assembly.as_ref()?.linked;
            let mut out = StateHides::default();
            for c in a.components.iter().filter(|c| !c.out() && !c.part.missing) {
                let (visible, inside) = s.component_shows(&c.name);
                if !visible {
                    out.components.push(c.name.clone());
                    continue;
                }
                let bodies = crate::assembly_state::hidden_in_state(
                    s,
                    linked.get(&c.part.key())?,
                    c,
                    inside,
                );
                out.bodies.extend(bodies.into_iter().map(|body| HiddenBody {
                    component: Some(c.name.clone()),
                    body,
                }));
            }
            Some(out)
        }
    };
    d.display
        .states
        .iter()
        .map(|s| {
            Some(cad_drawing::model::ModelState {
                id: s.id,
                name: s.name.clone(),
                default: s.id == d.display.default,
                hides: hides(s)?,
            })
        })
        .collect()
}

/// What an assembly's views show, as one number: its components, where
/// they are, which show, and its parts' meshes.
fn mark_of(d: &crate::app_state::OpenDocument) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    if let Some(a) = &d.state.assembly {
        for c in &a.components {
            c.name.hash(&mut h);
            c.visible.hash(&mut h);
            c.part.missing.hash(&mut h);
            for v in c.placement.translation.iter().chain(&c.placement.rotation) {
                ((v * 1e6).round() as i64).hash(&mut h);
            }
            // the part's, at whichever level it is drawn
            let generation = d
                .assembly
                .as_ref()
                .and_then(|v| v.part_generation.get(&c.part.key()))
                .copied()
                .unwrap_or(0);
            generation.hash(&mut h);
        }
    }
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LaunchOptions;
    use cad_drawing::model::{AnnKind, Dimension, Placement};
    use serde_json::json;

    /// A drawing with no views, open, and one dimension on its sheet.
    fn drawing() -> AppState {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.new_dialog", json!({ "views": "empty" }));
        s.run("drawing.create", Value::Null);
        let d = s.drawing_mut().expect("a drawing");
        let sheet = d.drawing.sheets[0].id;
        let dim: Dimension = serde_json::from_value(json!({
            "kind": { "kind": "linear", "measure": "auto" },
            "anchors": [],
            "text_at": [0.0, 0.0]
        }))
        .unwrap();
        let mut id = None;
        d.change("Dimension", |dr| {
            id = Some(dr.add_annotation(Placement::Sheet(sheet), AnnKind::Dimension(dim)))
        });
        s
    }

    /// In Automode Dimension the drawing's tool keys (S, N,
    /// L, G, ...) are refused with the one sentence, the tool and its
    /// picks kept, its buttons greyed saying why; Esc, then they work.
    #[test]
    #[ignore = "draft: a start finishes what is armed; this changes at its hardening"]
    fn a_tool_key_waits_while_smart_dimension_runs() {
        use cad_commands::CommandHandler;
        let mut s = drawing();
        s.run("annotate.smart_dimension", Value::Null);
        assert_eq!(s.key_context(), "drawing.dimension");
        for key in ["s", "e", "p", "n", "l", "c", "b"] {
            let id = s
                .key_command(key)
                .unwrap_or_else(|| panic!("{key} is bound"));
            let spec = s.commands.get(&id).unwrap().id;
            assert_eq!(
                s.execute(spec, Value::Null),
                Err(crate::app_state::FINISH_FIRST.into()),
                "{key}: {id}"
            );
            assert!(
                matches!(s.drawing().unwrap().tool, Some(Tool::Dimension { .. })),
                "{key} kept the dimension tool"
            );
        }
        assert!(!s.drawing().unwrap().sketching());
        s.drawing_tab = crate::drawing_panels::TABS[0].0;
        let bar = crate::drawing_panels::bar_offered(&s);
        let section = bar.iter().find_map(|i| match i {
            crate::bar_layout::Item::Button {
                command: "drawing.section_view",
                disabled,
                note,
                ..
            } => Some((*disabled, note.clone())),
            _ => None,
        });
        assert_eq!(
            section,
            Some((true, Some(crate::app_state::FINISH_FIRST.text().to_owned())))
        );
        s.run("drawing.cancel", Value::Null);
        assert!(s.drawing().unwrap().tool.is_none());
        let spec = s.commands.get("drawing.section_view").unwrap().id;
        assert_eq!(s.execute(spec, Value::Null), Ok(()));
    }

    fn type_text(s: &mut AppState, text: &str) {
        let d = s.drawing_mut().unwrap();
        for ch in text.chars() {
            d.type_key(&ch.to_string(), Some(ch), false);
        }
        d.type_key("enter", None, false);
    }

    fn dim_style(s: &AppState) -> Option<String> {
        s.drawing()
            .unwrap()
            .drawing
            .annotations
            .iter()
            .find_map(|a| match &a.kind {
                AnnKind::Dimension(d) => Some(d.style.clone()),
                _ => None,
            })
            .flatten()
    }

    #[test]
    fn an_export_is_written_off_the_ui_thread_and_says_where() {
        // The file was made and written in the
        // command, holding the window
        let mut s = drawing();
        s.run("file.export_drawing", Value::Null);
        let dir = std::env::temp_dir().join(format!("cad-export-{}", std::process::id()));
        let path = dir.join("Sheets.pdf");
        s.run(
            "drawing.export_run",
            json!({ "path": path.to_string_lossy() }),
        );
        let choice = |s: &AppState| match &s.drawing().unwrap().dialog {
            Some(Dialog::Export(c)) => c.clone(),
            other => panic!("{other:?}"),
        };
        // the dialog says it is being written, or (a quick thread) where
        let c = choice(&s);
        assert!(c.exporting || c.written.is_some());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while s.drawing_exports.in_flight > 0 && std::time::Instant::now() < deadline {
            s.tick(std::time::Instant::now());
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(path.exists());
        let c = choice(&s);
        assert!(!c.exporting);
        assert_eq!(
            c.written,
            Some(cad_words::Text::verbatim(path.display().to_string()))
        );
        assert!(
            s.toasts
                .iter()
                .any(|t| t.ok && t.title == "Exported 1 sheet")
        );
        // a folder that cannot be made says why, in a toast
        let blocked = dir.join("file");
        std::fs::write(&blocked, b"").unwrap();
        s.run(
            "drawing.export_run",
            json!({ "path": blocked.join("Sheets.pdf").to_string_lossy() }),
        );
        while s.drawing_exports.in_flight > 0 && std::time::Instant::now() < deadline {
            s.tick(std::time::Instant::now());
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(s.toasts.iter().any(|t| !t.ok && t.title == "Export failed"));
        assert!(!choice(&s).exporting);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_style_applies_to_selected_edges_or_a_whole_view() {
        // Apply on linework
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let v = d.drawing.views[0].id;
        let element = d.curve_element(v, 0).expect("the mock's curves name edges");
        d.selection = vec![Sel::Edge(v, 0)];
        let apply = |s: &mut AppState, name: Value| {
            let spec = s.commands.get("style.apply").unwrap().id;
            cad_commands::CommandHandler::execute(s, spec, json!({ "kind": "line", "name": name }))
                .unwrap();
        };
        apply(&mut s, json!("Centre lines"));
        let view = |s: &AppState| s.drawing().unwrap().drawing.view(v).unwrap().clone();
        assert_eq!(
            view(&s).edge_lines.get(&element).map(String::as_str),
            Some("Centre lines")
        );
        assert_eq!(s.drawing().unwrap().undo_label(), Some("Apply Style"));
        // Inherit takes it off again
        apply(&mut s, Value::Null);
        assert!(view(&s).edge_lines.is_empty());
        // a view selected: all its lines
        s.drawing_mut().unwrap().selection = vec![Sel::View(v)];
        apply(&mut s, json!("Hidden edges"));
        assert_eq!(view(&s).line.as_deref(), Some("Hidden edges"));
    }

    #[test]
    fn a_new_style_is_named_in_place_and_its_rename_follows_its_users() {
        let mut s = drawing();
        s.run("style.new", json!({ "kind": "dimension" }));
        // the whole name is selected: typing replaces it
        type_text(&mut s, "Ticks");
        let d = s.drawing().unwrap();
        assert!(d.drawing.styles.has(StyleKind::Dimension, "Ticks"));
        assert_eq!(
            d.style_selected,
            Some((StyleKind::Dimension, "Ticks".into()))
        );
        // Apply needs something that takes a dimension style
        let ann = d.drawing.annotations[0].id;
        s.run("drawing.select", json!({ "ann": ann.0 }));
        assert_eq!(
            s.drawing().unwrap().style_selected,
            None,
            "selecting clears the style"
        );
        s.run(
            "style.apply",
            json!({ "kind": "dimension", "name": "Ticks" }),
        );
        assert_eq!(dim_style(&s).as_deref(), Some("Ticks"));
        // renaming carries the dimension with it
        s.run(
            "style.select",
            json!({ "kind": "dimension", "name": "Ticks" }),
        );
        s.run("drawing.rename", Value::Null);
        type_text(&mut s, "Oblique");
        assert_eq!(dim_style(&s).as_deref(), Some("Oblique"));
        // Delete takes the selected style; what used it inherits again
        s.run("edit.delete", Value::Null);
        assert_eq!(dim_style(&s), None);
        assert!(
            !s.drawing()
                .unwrap()
                .drawing
                .styles
                .has(StyleKind::Dimension, "Oblique")
        );
        // the standard's styles keep their names
        s.run(
            "style.select",
            json!({ "kind": "line", "name": style::role::VISIBLE }),
        );
        s.run("drawing.rename", Value::Null);
        assert!(s.drawing().unwrap().editing.is_none());
    }

    #[test]
    fn a_style_dropped_on_a_folder_goes_into_it() {
        let mut s = drawing();
        s.run("style.new", json!({ "kind": "font" }));
        type_text(&mut s, "Big");
        s.run("style.new_folder", json!({ "kind": "font" }));
        type_text(&mut s, "Mine");
        s.run(
            "style.drag_over",
            json!({ "kind": "font", "target": "folder:Mine", "at": "into" }),
        );
        s.run(
            "style.move",
            json!({ "kind": "font", "name": "Big", "folder": false }),
        );
        let st = &s.drawing().unwrap().drawing.styles;
        assert!(
            st.entries(StyleKind::Font)
                .iter()
                .any(|e| e.0 == "Big" && e.1.as_deref() == Some("Mine"))
        );
        // a folder's styles stay when it goes
        s.run(
            "style.delete_folder",
            json!({ "kind": "font", "name": "Mine" }),
        );
        let st = &s.drawing().unwrap().drawing.styles;
        assert!(
            st.entries(StyleKind::Font)
                .iter()
                .any(|e| e.0 == "Big" && e.1.is_none())
        );
        assert_eq!(st.folders_of(StyleKind::Font).count(), 0);
    }

    /// The test drawing with Standard 3 View on its sheet, settled.
    fn drawing_with_views() -> AppState {
        let mut s = drawing();
        s.run("drawing.standard_3_view", Value::Null);
        s.settle();
        s
    }

    #[test]
    fn the_outliner_renames_hides_and_locks_rows() {
        let mut s = drawing_with_views();
        let v = s.drawing().unwrap().drawing.views[0].id;
        // F2 renames the one thing selected, in its row, name selected
        s.run("outline.select", json!({ "view": v.0 }));
        s.run("drawing.rename", Value::Null);
        assert!(s.drawing().unwrap().editing.is_some());
        type_text(&mut s, "Front");
        assert_eq!(s.drawing().unwrap().drawing.view(v).unwrap().name, "Front");
        // the eye hides it and what hangs off it; it stays selected, so
        // Hide goes back to Show on it
        s.run("outline.hide", json!({ "view": v.0 }));
        let d = s.drawing().unwrap();
        assert!(!d.selection.is_empty(), "stays selected");
        assert!(!d.layout().views.contains_key(&v));
        assert!(
            d.drawing
                .views
                .iter()
                .all(|x| d.drawing.is_hidden(Node::View(x.id)))
        );
        s.run("edit.undo", Value::Null);
        assert!(s.drawing().unwrap().layout().views.contains_key(&v));
        // the padlock holds it where it is
        s.run("outline.lock", json!({ "view": v.0 }));
        let d = s.drawing_mut().unwrap();
        let at = d.drawing.view(v).unwrap().at;
        // the view's grip: how a view is taken
        let p = crate::drawing_edit::tests::grip_of(d, v);
        d.press(p, false);
        d.pointer_move(geom_add(p, [30.0, 0.0]));
        d.release(geom_add(p, [30.0, 0.0]), true, false);
        assert_eq!(d.drawing.view(v).unwrap().at, at);
        // unlocked, the same drag moves it
        s.run("outline.lock", json!({ "view": v.0 }));
        let d = s.drawing_mut().unwrap();
        d.press(p, false);
        d.pointer_move(geom_add(p, [30.0, 0.0]));
        d.release(geom_add(p, [30.0, 0.0]), true, false);
        assert_ne!(d.drawing.view(v).unwrap().at, at);
    }

    fn geom_add(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
        [a[0] + b[0], a[1] + b[1]]
    }

    #[test]
    fn a_row_dropped_on_a_sheet_moves_there() {
        let mut s = drawing_with_views();
        s.run("sheet.add", Value::Null);
        let d = s.drawing().unwrap();
        let (s2, v) = (d.drawing.sheets[1].id, d.drawing.views[1].id);
        s.run(
            "outline.drag_over",
            json!({ "drag": { "view": v.0 }, "target": { "sheet": s2.0 }, "at": "into" }),
        );
        assert!(s.drawing().unwrap().outline_drop.is_some());
        s.run("outline.move", json!({ "view": v.0 }));
        let d = s.drawing().unwrap();
        assert_eq!(d.drawing.view(v).unwrap().sheet, s2);
        assert!(d.outline_drop.is_none());
        // a dimension stays with what it measures: it does not drag
        let dim = d.drawing.annotations[0].id;
        s.run(
            "outline.drag_over",
            json!({ "drag": { "ann": dim.0 }, "target": { "sheet": s2.0 }, "at": "into" }),
        );
        assert!(s.drawing().unwrap().outline_drop.is_none());
    }

    #[test]
    fn the_filter_hides_sorts_and_their_children() {
        let mut s = drawing_with_views();
        let n = s.drawing().unwrap().outline_rows().len();
        s.run("outline.filter", json!({ "sort": "view" }));
        // views go, and with "Hide Children" what is in them
        let rows = s.drawing().unwrap().outline_rows();
        assert!(rows.iter().all(|r| !matches!(r.node, Node::View(_))));
        assert!(rows.len() < n);
        s.run("outline.filter", json!({ "children": true }));
        let rows = s.drawing().unwrap().outline_rows();
        assert!(rows.iter().all(|r| !matches!(r.node, Node::View(_))));
        // a closed row hides what is under it
        s.run("outline.filter", json!({ "sort": "view" }));
        let sheet = s.drawing().unwrap().drawing.sheets[0].id;
        s.run("outline.toggle", json!({ "sheet": sheet.0 }));
        assert_eq!(s.drawing().unwrap().outline_rows().len(), 1);
    }

    #[test]
    fn an_edit_reaches_every_selected_dimension() {
        let mut s = drawing();
        // a second dimension like the first
        let d = s.drawing_mut().unwrap();
        let first = d.drawing.annotations[0].clone();
        let mut second = None;
        d.change("Dimension", |dr| {
            second = Some(dr.add_annotation(first.placement, first.kind.clone()))
        });
        let (a, b) = (first.id, second.unwrap());
        d.selection = vec![Sel::Ann(a), Sel::Ann(b)];
        s.run(
            "drawing.set",
            json!({ "target": "dimension", "ann": a.0, "prop": "precision", "value": "3" }),
        );
        let prec = |s: &AppState, x: cad_drawing::model::AnnId| match &s
            .drawing()
            .unwrap()
            .drawing
            .annotation(x)
            .unwrap()
            .kind
        {
            AnnKind::Dimension(dd) => dd.precision,
            _ => None,
        };
        assert_eq!((prec(&s, a), prec(&s, b)), (Some(3), Some(3)));
        // one selected alone: only it
        s.drawing_mut().unwrap().selection = vec![Sel::Ann(b)];
        s.run(
            "drawing.set",
            json!({ "target": "dimension", "ann": b.0, "prop": "precision", "value": "1" }),
        );
        assert_eq!((prec(&s, a), prec(&s, b)), (Some(3), Some(1)));
    }

    #[test]
    fn new_drawing_is_blank_until_a_part_is_added() {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        // the angle and the units Settings › Drawings chose apart from the
        // standard, which app's own templates take
        s.settings.projection = cad_drawing::standard::Projection::Third;
        s.settings.units = cad_core::units::LengthUnit::In;
        s.run("drawing.new", Value::Null);
        assert_eq!(s.new_drawing.as_ref().unwrap().part, None);
        s.run("drawing.create", Value::Null);
        let d = s.drawing().expect("a drawing");
        assert!(d.drawing.models.is_empty() && d.drawing.views.is_empty());
        assert_eq!(
            d.drawing.settings.standard,
            cad_drawing::standard::Standard::Iso
        );
        assert_eq!(
            d.drawing.settings.projection,
            cad_drawing::standard::Projection::Third
        );
        assert_eq!(d.drawing.settings.units, cad_core::units::LengthUnit::In);
        // its title block has nothing to fill in yet, and says no problem
        assert!(d.layout().problems.is_empty(), "{:?}", d.layout().problems);
        s.run("drawing.add_model", json!({ "part": 0 }));
        let d = s.drawing().unwrap();
        assert_eq!(d.drawing.models.len(), 1);
        assert_eq!(d.undo_label(), Some("Add Model"));
    }

    #[test]
    fn a_tool_started_on_the_sheet_moves_on_to_the_view_under_the_pointer() {
        use cad_drawing::sketches::SketchOf;
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let v = d.drawing.views[0].id;
        let info = d.layout().views[&v].clone();
        let o = d.drawing.sheet_origin(info.sheet);
        let blank = [o[0] + 5.0, o[1] + 5.0];
        let inside = [
            o[0] + info.bounds.center()[0],
            o[1] + info.bounds.center()[1],
        ];
        d.pointer_move(blank);
        s.run("sketch.line", Value::Null);
        let d = s.drawing_mut().unwrap();
        assert_eq!(
            d.sketch.as_ref().map(|h| h.of),
            Some(SketchOf::Sheet(info.sheet))
        );
        d.pointer_move(inside);
        assert_eq!(d.sketch.as_ref().map(|h| h.of), Some(SketchOf::View(v)));
        assert!(d.shows_view_box(v), "the view's box shows");
        d.pointer_move(blank);
        assert_eq!(
            d.sketch.as_ref().map(|h| h.of),
            Some(SketchOf::Sheet(info.sheet))
        );
        // once a line has its first point, it stays in its sketch
        d.click(blank, false, 1);
        d.pointer_move(inside);
        assert_eq!(
            d.sketch.as_ref().map(|h| h.of),
            Some(SketchOf::Sheet(info.sheet))
        );
    }

    #[test]
    fn right_click_ends_a_drawing_sketchs_chain_then_its_tool() {
        use cad_drawing::sketches::SketchOf;
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let v = d.drawing.views[0].id;
        let info = d.layout().views[&v].clone();
        let o = d.drawing.sheet_origin(info.sheet);
        let c = info.bounds.center();
        let (a, b) = (
            [o[0] + c[0] - 6.0, o[1] + c[1] + 2.0],
            [o[0] + c[0] + 6.0, o[1] + c[1] + 2.5],
        );
        s.run("drawing.line", Value::Null);
        let d = s.drawing_mut().unwrap();
        d.pointer_move(a);
        d.click(a, false, 1);
        d.pointer_move(b);
        d.click(b, false, 1);
        s.flush_drawings();
        s.settle();
        s.settle();
        let busy = |s: &AppState| {
            s.drawing()
                .and_then(|d| d.sketch.as_ref())
                .and_then(|h| h.editor.tool.as_ref())
                .is_some_and(|t| t.busy())
        };
        assert!(busy(&s));
        // the chain ends, the tool stays
        s.drawing_mut().unwrap().right_click();
        s.flush_drawings();
        assert!(!busy(&s));
        assert!(s.drawing().unwrap().sketching());
        // then the tool is done, the line kept
        s.drawing_mut().unwrap().right_click();
        s.flush_drawings();
        s.settle();
        let d = s.drawing().unwrap();
        assert!(!d.sketching());
        let n = d
            .drawing
            .sketch(SketchOf::View(v))
            .unwrap()
            .state
            .geometry
            .len();
        assert_eq!(n, 1);
        // Automode Dimension's first pick lights the sketch's edge or point
        // alone, not the model under it
        s.run("annotate.smart_dimension", Value::Null);
        let lit = |s: &mut AppState, p: [f64; 2]| {
            let d = s.drawing_mut().unwrap();
            d.pointer_move(p);
            (
                d.sketch.as_ref().and_then(|h| h.editor.hover),
                d.hover_pick.is_some(),
            )
        };
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        assert!(matches!(
            lit(&mut s, mid),
            (Some(cad_sketch::items::SketchItem::Edge { .. }), false)
        ));
        assert!(matches!(
            lit(&mut s, b),
            (Some(cad_sketch::items::SketchItem::Point { .. }), false)
        ));
    }

    /// Every tool the sketch's dock shows in a drawing starts from it with
    /// nothing drawn or selected: Trim, Extend, Offset and the like were
    /// drawn as the rest and refused.
    #[test]
    fn every_tool_of_the_dock_starts_in_a_drawing() {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        for (_, tools) in crate::sketch_docks::GROUPS.iter().flat_map(|f| f.iter()) {
            for tool in *tools {
                assert!(!s.drawing().unwrap().sketch_active());
                let id = tool.command();
                let when = s.commands.get(id).unwrap().when;
                assert!(when.holds(&s.command_context()), "{id} is refused");
                s.run(id, Value::Null);
                assert_eq!(s.drawing().unwrap().sketch_tool, Some(*tool), "{id}");
                s.run("drawing.cancel", Value::Null);
            }
        }
    }

    /// Exit Sketch has no key, and Enter is still the OK of a
    /// drawing's sketch tool, as its tray says: the chain, then the tool.
    #[test]
    fn enter_ends_a_drawing_sketchs_chain_then_its_tool() {
        use cad_drawing::sketches::SketchOf;
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let v = d.drawing.views[0].id;
        let info = d.layout().views[&v].clone();
        let o = d.drawing.sheet_origin(info.sheet);
        let c = info.bounds.center();
        s.run("drawing.line", Value::Null);
        let d = s.drawing_mut().unwrap();
        for (x, y) in [(-6.0, 2.0), (6.0, 2.5)] {
            let p = [o[0] + c[0] + x, o[1] + c[1] + y];
            d.pointer_move(p);
            d.click(p, false, 1);
        }
        s.flush_drawings();
        s.settle();
        s.settle();
        let busy = |s: &AppState| {
            s.drawing()
                .and_then(|d| d.sketch.as_ref())
                .and_then(|h| h.editor.tool.as_ref())
                .is_some_and(|t| t.busy())
        };
        assert!(busy(&s));
        // the chain ends, the tool stays
        assert!(s.press("enter"));
        s.flush_drawings();
        assert!(!busy(&s));
        assert!(s.drawing().unwrap().sketching());
        // then the tool is done, the line kept
        assert_eq!(s.key_context(), "sketch");
        assert_eq!(s.key_command("enter").as_deref(), Some("drawing.done"));
        assert!(s.press("enter"));
        s.flush_drawings();
        s.settle();
        let d = s.drawing().unwrap();
        assert!(!d.sketching());
        let kept = d.drawing.sketch(SketchOf::View(v)).unwrap();
        assert_eq!(kept.state.geometry.len(), 1);
    }

    /// ⌘C and ⌘V on a drawing's sketch copy its line in
    /// place, through the part sketcher's clipboard; with nothing of the
    /// sketch at work, ⌘C is the drawing's own again.
    #[test]
    fn a_drawings_sketch_copies_and_pastes_its_lines() {
        use cad_drawing::sketches::SketchOf;
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let v = d.drawing.views[0].id;
        let info = d.layout().views[&v].clone();
        let o = d.drawing.sheet_origin(info.sheet);
        let c = info.bounds.center();
        let (a, b) = (
            [o[0] + c[0] - 6.0, o[1] + c[1] + 2.0],
            [o[0] + c[0] + 6.0, o[1] + c[1] + 2.5],
        );
        s.run("drawing.line", Value::Null);
        let d = s.drawing_mut().unwrap();
        d.pointer_move(a);
        d.click(a, false, 1);
        d.pointer_move(b);
        d.click(b, false, 1);
        s.flush_drawings();
        s.settle();
        s.settle();
        s.run("drawing.cancel", Value::Null);
        let lines = |s: &AppState| {
            s.drawing()
                .unwrap()
                .drawing
                .sketch(SketchOf::View(v))
                .unwrap()
                .state
                .geometry
                .len()
        };
        assert_eq!(lines(&s), 1);
        let d = s.drawing_mut().unwrap();
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        d.pointer_move(mid);
        d.press(mid, false);
        d.click(mid, false, 1);
        // a line selected keeps the drawing's keys; its
        // ⌘C and ⌘V go to the sketch at work
        assert_eq!(s.key_context(), "drawing");
        for chord in ["cmd-c", "cmd-v"] {
            let id = s.key_command(chord).expect("bound in a drawing");
            s.run(&id, Value::Null);
            s.flush_drawings();
            s.settle();
            s.settle();
        }
        assert_eq!(lines(&s), 2);
        let d = s.drawing().unwrap();
        let h = d.sketch.as_ref().unwrap();
        assert_eq!(h.editor.selection.len(), 1, "the copy selected");
        let g = &h.editor.model.state.geometry;
        assert_eq!(g[0].geometry, g[1].geometry, "in place");
        assert!(s.sketch_clip.is_some());
    }

    #[test]
    fn sketches_off_the_paper_go_on_the_sheet_and_a_click_takes_a_line_alone() {
        use cad_drawing::sketches::SketchOf;
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let v = d.drawing.views[0].id;
        let info = d.layout().views[&v].clone();
        let o = d.drawing.sheet_origin(info.sheet);
        let c = info.bounds.center();
        // a line in the view, clear of its edges
        let (a, b) = (
            [o[0] + c[0] - 6.0, o[1] + c[1] + 2.0],
            [o[0] + c[0] + 6.0, o[1] + c[1] + 2.5],
        );
        let line = |s: &mut AppState, a: [f64; 2], b: [f64; 2]| {
            s.run("drawing.line", Value::Null);
            let d = s.drawing_mut().unwrap();
            d.pointer_move(a);
            d.click(a, false, 1);
            d.pointer_move(b);
            d.click(b, false, 1);
            s.flush_drawings();
            s.settle();
            s.settle();
            s.run("drawing.cancel", Value::Null);
        };
        line(&mut s, a, b);
        let d = s.drawing().unwrap();
        assert_eq!(
            d.drawing
                .sketch(SketchOf::View(v))
                .unwrap()
                .state
                .geometry
                .len(),
            1
        );
        // far off the paper, after the view's sketch: the sheet's
        let far = |dx: f64| [o[0] - 300.0 + dx, o[1] - 200.0];
        line(&mut s, far(0.0), far(20.0));
        let d = s.drawing().unwrap();
        assert_eq!(
            d.drawing
                .sketch(SketchOf::View(v))
                .unwrap()
                .state
                .geometry
                .len(),
            1
        );
        let sheet = d
            .drawing
            .sketch(SketchOf::Sheet(info.sheet))
            .expect("the sheet's sketch");
        assert_eq!(sheet.state.geometry.len(), 1);
        // a click on the view's line, over the view: the line is selected,
        // not the view, and X deletes it alone
        let d = s.drawing_mut().unwrap();
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        d.pointer_move(mid);
        d.press(mid, false);
        d.click(mid, false, 1);
        assert!(d.selection.is_empty(), "{:?}", d.selection);
        assert_eq!(d.sketch.as_ref().map(|h| h.of), Some(SketchOf::View(v)));
        assert_eq!(d.sketch.as_ref().unwrap().editor.selection.len(), 1);
        // as the window dispatches a key
        let id = s
            .keymap
            .resolve("x", Some(s.key_context()))
            .map(str::to_owned)
            .expect("X is bound here");
        assert_eq!(id, "edit.delete");
        s.run(&id, Value::Null);
        s.flush_drawings();
        s.settle();
        s.settle();
        let d = s.drawing().unwrap();
        assert!(d.drawing.view(v).is_some(), "the view stays");
        assert!(
            d.drawing
                .sketch(SketchOf::View(v))
                .unwrap()
                .state
                .geometry
                .is_empty()
        );
        // the line off the paper lights under the pointer and picks too
        let d = s.drawing_mut().unwrap();
        let off = far(10.0);
        d.pointer_move(off);
        assert!(
            d.sketch.as_ref().is_some_and(|h| h.editor.hover.is_some()),
            "pointed at, it lights"
        );
        d.pointer_move(far(-60.0));
        assert!(d.sketch.as_ref().is_some_and(|h| h.editor.hover.is_none()));
        d.pointer_move(off);
        d.press(off, false);
        d.click(off, false, 1);
        assert_eq!(
            d.sketch.as_ref().map(|h| h.of),
            Some(SketchOf::Sheet(info.sheet))
        );
        assert_eq!(d.sketch.as_ref().unwrap().editor.selection.len(), 1);
        // the drawing's keys stay with it selected (they
        // were the part sketcher's); Esc lets go of it
        assert_eq!(s.key_context(), "drawing");
        let esc = s
            .keymap
            .resolve("escape", Some(s.key_context()))
            .map(str::to_owned)
            .expect("Esc is bound here");
        s.run(&esc, Value::Null);
        assert!(
            s.drawing()
                .unwrap()
                .sketch
                .as_ref()
                .unwrap()
                .editor
                .selection
                .is_empty()
        );
        assert_eq!(s.key_context(), "drawing");
        // dragged and let go, the line stays where it was dropped and the
        // pointer moves on without it
        let d = s.drawing_mut().unwrap();
        let before = d
            .drawing
            .sketch(SketchOf::Sheet(info.sheet))
            .unwrap()
            .state
            .clone();
        d.pointer_move(off);
        d.press(off, false);
        d.pointer_move(geom_add(off, [0.0, 8.0]));
        assert!(d.sketch.as_ref().unwrap().editor.dragging());
        assert!(d.holding(), "the canvas lets go of it");
        d.release(geom_add(off, [0.0, 8.0]), true, false);
        s.flush_drawings();
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        assert!(d.sketch_press.is_none());
        assert!(!d.sketch.as_ref().unwrap().editor.dragging());
        let dropped = d
            .drawing
            .sketch(SketchOf::Sheet(info.sheet))
            .unwrap()
            .state
            .clone();
        assert_ne!(dropped, before, "it moved");
        d.pointer_move(geom_add(off, [0.0, 30.0]));
        s.flush_drawings();
        s.settle();
        let d = s.drawing().unwrap();
        assert_eq!(
            d.drawing.sketch(SketchOf::Sheet(info.sheet)).unwrap().state,
            dropped,
            "it stays put"
        );
        // with a line selected, the part's tab still shows the part
        let d = s.drawing_mut().unwrap();
        let there = geom_add(off, [0.0, 8.0]);
        d.pointer_move(there);
        d.press(there, false);
        d.click(there, false, 1);
        assert!(!d.sketch.as_ref().unwrap().editor.selection.is_empty());
        // its keys are the drawing's still: no Mirror
        // Entities on M, no Exit Sketch on ⌘↵
        assert_eq!(s.key_context(), "drawing");
        for (key, cmd) in [
            ("s", "drawing.section_view"),
            ("p", "drawing.projected_view"),
            ("m", "drawing.model_view"),
            ("h", "drawing.toggle_hidden_lines"),
            ("enter", "drawing.done"),
            ("x", "edit.delete"),
        ] {
            assert_eq!(s.key_command(key).as_deref(), Some(cmd), "{key}");
        }
        assert_eq!(s.key_command("cmd-enter"), None);
        let show_tab = s.commands.get("window.show_tab").unwrap().id;
        assert_eq!(
            cad_commands::CommandHandler::execute(
                &mut s,
                show_tab,
                serde_json::json!({ "part": 0 })
            ),
            Ok(())
        );
        assert!(s.drawing().is_none(), "the part shows");
    }

    #[test]
    fn a_sketch_dimension_takes_a_view_dimensions_properties() {
        use cad_drawing::sketches::SketchOf;
        use cad_protocol::sketch::ConstraintKind;
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let sheet = d.drawing.sheets[0].id;
        let o = d.drawing.sheet_origin(sheet);
        let w = d.drawing.sheets[0].size()[0];
        let at = |x: f64, y: f64| [o[0] + w + x, o[1] + y];
        let click = |s: &mut AppState, p: [f64; 2]| {
            let d = s.drawing_mut().unwrap();
            d.pointer_move(p);
            d.click(p, false, 1);
            s.flush_drawings();
            s.settle();
            s.settle();
        };
        // a slanted line, dimensioned along itself
        s.run("drawing.line", Value::Null);
        click(&mut s, at(15.0, 100.0));
        click(&mut s, at(55.0, 70.0));
        s.run("drawing.cancel", Value::Null);
        s.run("annotate.smart_dimension", Value::Null);
        click(&mut s, at(35.0, 85.0));
        click(&mut s, at(45.0, 95.0));
        s.text_input_chord("enter", None, "enter");
        s.settle();
        let of = SketchOf::Sheet(sheet);
        let d = s.drawing_mut().unwrap();
        let id = d
            .drawing
            .sketch(of)
            .unwrap()
            .state
            .constraints
            .iter()
            .find(|c| c.kind.is_dimensional())
            .expect("a dimension")
            .id;
        let set = |s: &mut AppState, prop: &str, value: Value| {
            let spec = s.commands.get("drawing.set").unwrap().id;
            cad_commands::CommandHandler::execute(
                s,
                spec,
                json!({ "target": "sketch_dimension", "sketch": of, "id": id.0, "prop": prop, "value": value }),
            )
            .unwrap();
            s.settle();
        };
        set(&mut s, "precision", json!("2"));
        set(&mut s, "arrows_out", json!(true));
        let look = |s: &AppState| {
            s.drawing()
                .unwrap()
                .drawing
                .sketch(of)
                .unwrap()
                .looks
                .values()
                .next()
                .cloned()
        };
        let l = look(&s).expect("a look");
        assert_eq!((l.precision, l.arrows_out), (Some(2), true));
        // its direction is the sketch's: now a horizontal distance, the
        // look still its own
        set(&mut s, "measure", json!("horizontal"));
        s.settle();
        let d = s.drawing().unwrap();
        let sk = d.drawing.sketch(of).unwrap();
        let dims: Vec<_> = sk
            .state
            .constraints
            .iter()
            .filter(|c| c.kind.is_dimensional())
            .collect();
        assert_eq!(dims.len(), 1);
        assert_eq!(dims[0].kind, ConstraintKind::DistanceX);
        assert!(
            (dims[0].value.unwrap().abs() - 40.0).abs() < 1e-6,
            "{:?}",
            dims[0].value
        );
        assert_eq!(
            sk.looks.get(&dims[0].id.0).map(|l| l.precision),
            Some(Some(2))
        );
        assert_eq!(sk.looks.len(), 1);
        // one step back undoes it
        s.run("edit.undo", Value::Null);
        s.settle();
        let sk = s.drawing().unwrap().drawing.sketch(of).unwrap().clone();
        assert!(
            sk.state
                .constraints
                .iter()
                .any(|c| c.kind == ConstraintKind::Distance)
        );
    }

    #[test]
    fn a_sketch_dimension_off_the_paper_drags_as_drawn_in_one_undo_step() {
        use cad_drawing::display::{Item, Owner};
        use cad_drawing::sketches::SketchOf;
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let sheet = d.drawing.sheets[0].id;
        let o = d.drawing.sheet_origin(sheet);
        let w = d.drawing.sheets[0].size()[0];
        // right of the paper: the sheet's sketch, which does not print there
        let at = |x: f64, y: f64| [o[0] + w + x, o[1] + y];
        let click = |s: &mut AppState, p: [f64; 2]| {
            let d = s.drawing_mut().unwrap();
            d.pointer_move(p);
            d.click(p, false, 1);
            s.flush_drawings();
            s.settle();
            s.settle();
        };
        s.run("drawing.line", Value::Null);
        click(&mut s, at(15.0, 100.0));
        click(&mut s, at(55.0, 100.0));
        s.run("drawing.cancel", Value::Null);
        s.run("annotate.smart_dimension", Value::Null);
        click(&mut s, at(35.0, 100.0));
        click(&mut s, at(35.0, 90.0));
        s.text_input_chord("enter", None, "enter");
        s.settle();
        let d = s.drawing_mut().unwrap();
        d.escape();
        d.escape();
        assert!(!d.sketch_active());
        // where the drawing draws its value
        let text = |d: &DrawingEditor| {
            d.layout().sheets[0]
                .items
                .iter()
                .find_map(|i| match i {
                    Item::Text(t) if matches!(t.owner, Owner::SketchDim(..)) => {
                        Some(t.bounds().center())
                    }
                    _ => None,
                })
                .expect("the dimension is drawn")
        };
        let t0 = text(d);
        let grab = geom_add(t0, o);
        assert!(
            d.sketch_dim_under(grab).is_some(),
            "picked off the paper, where it is drawn"
        );
        let steps = d.undo.len();
        d.pointer_move(grab);
        d.press(grab, false);
        let to = geom_add(grab, [6.0, -12.0]);
        d.pointer_move(geom_add(grab, [3.0, -6.0]));
        d.pointer_move(to);
        let t1 = text(d);
        assert!(
            cad_drawing::geom::dist(t1, t0) > 5.0,
            "the drawn dimension follows the pointer: {t0:?} {t1:?}"
        );
        assert!(d.holding());
        d.release(to, true, false);
        s.flush_drawings();
        s.settle();
        s.settle();
        let d = s.drawing().unwrap();
        assert!(
            cad_drawing::geom::dist(text(d), t1) < 1e-6,
            "stays where dropped"
        );
        assert_eq!(d.undo.len(), steps + 1);
        assert_eq!(d.undo_label(), Some("Move Dimension"));
        s.run("edit.undo", Value::Null);
        s.settle();
        let d = s.drawing().unwrap();
        assert!(
            cad_drawing::geom::dist(text(d), t0) < 1e-6,
            "undone in one step"
        );
        let label = |d: &DrawingEditor| {
            d.drawing
                .sketch(SketchOf::Sheet(sheet))
                .unwrap()
                .state
                .constraints
                .iter()
                .find_map(|c| c.label)
        };
        assert!(label(d).is_some());
    }

    #[test]
    fn a_drawing_shows_several_models_each_view_its_own() {
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        // two parts open: the showcase, and a new one the drawing is of
        s.run("file.showcase", Value::Null);
        s.settle();
        s.run("file.new", Value::Null);
        s.settle();
        assert_eq!(s.documents.len(), 2);
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        assert_eq!(s.drawing().unwrap().drawing.models.len(), 1);
        // the one open part not in it yet comes in
        let add = |s: &mut AppState| {
            let id = s.commands.get("drawing.add_model").unwrap().id;
            cad_commands::CommandHandler::execute(s, id, Value::Null)
        };
        assert_eq!(add(&mut s), Ok(()));
        let d = s.drawing().unwrap();
        assert_eq!(d.drawing.models.len(), 2);
        let second = d.drawing.models[1].id;
        assert_eq!(d.model_for_new_view(), Some(second));
        assert!(add(&mut s).is_err(), "none left");
        // Add View on the first model, then on the second: each view its own
        let first = s.drawing().unwrap().drawing.models[0].id;
        for (m, at) in [(first, [60.0, 260.0]), (second, [300.0, 260.0])] {
            s.run(
                "drawing.orientation",
                serde_json::json!({ "orient": "front", "model": m.0 }),
            );
            let d = s.drawing_mut().unwrap();
            let o = d.drawing.sheet_origin(d.drawing.sheets[0].id);
            let p = [o[0] + at[0], o[1] + at[1]];
            d.pointer_move(p);
            d.click(p, false, 1);
            s.flush_drawings();
            s.settle();
        }
        let d = s.drawing().unwrap();
        let n = d.drawing.views.len();
        assert_eq!(d.drawing.views[n - 2].model, first);
        assert_eq!(d.drawing.views[n - 1].model, second);
    }

    #[test]
    fn a_drawing_sketch_is_a_part_sketch_solved_by_the_engine() {
        use cad_drawing::sketches::SketchOf;
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.create", Value::Null);
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let v = d.drawing.views[0].id;
        let info = d.layout().views[&v].clone();
        let c = info.bounds.center();
        let origin = d.drawing.sheet_origin(info.sheet);
        let at = |dx: f64, dy: f64| [origin[0] + c[0] + dx, origin[1] + c[1] + dy];
        let (a, b) = (at(-10.0, 30.0), at(10.0, 30.0));
        // the part sketcher's Line, in the view under the pointer
        s.run("drawing.line", Value::Null);
        let d = s.drawing_mut().unwrap();
        assert!(d.sketching());
        d.pointer_move(a);
        assert_eq!(d.sketch.as_ref().map(|h| h.of), Some(SketchOf::View(v)));
        d.click(a, false, 1);
        d.pointer_move(b);
        d.click(b, false, 1);
        s.flush_drawings();
        s.settle();
        s.settle();
        let d = s.drawing_mut().unwrap();
        let sk = d
            .drawing
            .sketch(SketchOf::View(v))
            .expect("the view has a sketch");
        assert_eq!(sk.state.geometry.len(), 1, "{:?}", sk.state);
        // drawn along a model edge: the part sketcher put both ends on it,
        // the edge linked as the sketch's external, held by a drawing
        // reference
        use cad_protocol::sketch::{ConstraintKind, GeoId};
        assert_eq!(sk.state.external.len(), 1);
        assert_eq!(
            sk.state
                .constraints
                .iter()
                .filter(|c| c.kind == ConstraintKind::PointOnCurve
                    && c.second.map(|r| r.geo) == Some(GeoId(-3)))
                .count(),
            2,
            "{:?}",
            sk.state.constraints
        );
        assert_eq!(sk.externals.len(), 1);
        assert!(
            !sk.externals[0].reference.is_empty(),
            "the engine made its reference"
        );
        // one drawing undo step for the line
        assert_eq!(d.undo_label(), Some("Line"));
        // Esc ends the chain, then the tool
        d.escape();
        d.escape();
        assert!(!d.sketching());
        // Automode Dimension on it: a driving dimension in the sketch,
        // typed as in a part, true size whatever the view's scale
        s.run("annotate.smart_dimension", Value::Null);
        let d = s.drawing_mut().unwrap();
        let mid = at(0.0, 30.0);
        let place = at(0.0, 40.0);
        d.pointer_move(mid);
        d.click(mid, false, 1);
        assert!(d.sketching(), "the sketch's Automode Dimension took over");
        d.pointer_move(place);
        d.click(place, false, 1);
        s.flush_drawings();
        s.settle();
        for ch in ['2', '5'] {
            s.text_input_chord(&ch.to_string(), Some(ch), &ch.to_string());
        }
        s.text_input_chord("enter", None, "enter");
        s.settle();
        s.settle();
        let d = s.drawing().unwrap();
        let sk = d.drawing.sketch(SketchOf::View(v)).unwrap();
        let dim = sk
            .state
            .constraints
            .iter()
            .find(|c| c.kind == ConstraintKind::Distance)
            .expect("a driving distance");
        assert_eq!(dim.value, Some(25.0));
        assert!(dim.driving);
        let cad_protocol::sketch::Geometry::Line { start, end } = sk.state.geometry[0].geometry
        else {
            panic!()
        };
        assert!((cad_drawing::geom::dist(start, end) - 25.0).abs() < 1e-6);
        // drawn on the sheet in the drawing's dimension style, reading 25
        let texts: Vec<String> = d.layout().sheets[0]
            .items
            .iter()
            .filter_map(|i| match i {
                cad_drawing::display::Item::Text(t)
                    if matches!(t.owner, cad_drawing::display::Owner::SketchDim(..)) =>
                {
                    Some(t.text.clone())
                }
                _ => None,
            })
            .collect();
        assert_eq!(texts, vec!["25".to_owned()]);
        let d = s.drawing_mut().unwrap();
        d.escape();
        d.escape();
        // undone step by step, back to no sketch geometry
        for _ in 0..4 {
            s.run("edit.undo", Value::Null);
        }
        let d = s.drawing().unwrap();
        assert!(
            d.drawing
                .sketch(SketchOf::View(v))
                .is_none_or(|sk| sk.state.geometry.is_empty())
        );
    }

    #[test]
    fn a_line_off_every_view_goes_into_the_sheets_sketch() {
        use cad_drawing::sketches::SketchOf;
        let mut s = AppState::new(&LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings_persist = false;
        s.settle();
        s.run("drawing.new_from_part", Value::Null);
        s.run("drawing.new_dialog", json!({ "views": "empty" }));
        s.run("drawing.create", Value::Null);
        let d = s.drawing_mut().unwrap();
        let sheet = d.drawing.sheets[0].id;
        let o = d.drawing.sheet_origin(sheet);
        let (a, b) = ([o[0] + 40.0, o[1] + 50.0], [o[0] + 90.0, o[1] + 52.0]);
        s.run("drawing.line", Value::Null);
        let d = s.drawing_mut().unwrap();
        d.pointer_move(a);
        assert_eq!(
            d.sketch.as_ref().map(|h| h.of),
            Some(SketchOf::Sheet(sheet))
        );
        d.click(a, false, 1);
        d.pointer_move(b);
        d.click(b, false, 1);
        s.flush_drawings();
        s.settle();
        s.settle();
        let sk = s
            .drawing()
            .unwrap()
            .drawing
            .sketch(SketchOf::Sheet(sheet))
            .unwrap()
            .clone();
        let cad_protocol::sketch::Geometry::Line { start, end } = sk.state.geometry[0].geometry
        else {
            panic!()
        };
        // y up on the sheet: 50 mm down is -50; drawn level, kept level
        assert!(
            (start[1] + 50.0).abs() < 1e-6 && (end[1] - start[1]).abs() < 1e-6,
            "{start:?} {end:?}"
        );
        assert!(sk.externals.is_empty(), "a sheet has no model under it");
    }

    #[test]
    fn dates_are_civil() {
        let s = system_now("x");
        assert_eq!(s.date.len(), 10);
        assert!(s.date.starts_with("20"));
        assert_eq!(&s.time[2..3], ":");
    }
}
