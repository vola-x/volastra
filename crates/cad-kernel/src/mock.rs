//! An in-process fake kernel. Speaks the real wire protocol over pipes, so it
//! exercises framing, multiplexing and the typed API end to end, and lets the
//! UI run on a machine without FreeCAD (`cad --mock-kernel`).
//!
//! It is deliberately simple: documents are in-memory and every object
//! tessellates to a cube. Extend it only when a UI feature needs more
//! fidelity for its tests. It does keep FreeCAD's undo model (named steps,
//! app-opened transactions that later calls join), the real sketch
//! placements per standard plane, and solves sketches with the Rust
//! engine's solver (`cad_gcs`, planegcs's equations)
//! as that engine drives it, with FreeCAD's conventions (ids renumber on
//! delete, conflicts leave the geometry alone), because the sketch tools
//! are built on all of them.

use crate::client::{KernelClient, KernelMessage};
use crate::transport::{ReadFrames, WriteFrames};
use crate::{mock_drawing, mock_variables};
use cad_core::document::{
    Body, BodyKind, DocumentState, Feature, FeatureKind, ObjectStatus, ObjectSummary, OriginPlane,
    Part, PartOrigin, RefAxis, RefPlane, RefPoint,
};
use cad_core::ids::{DocId, ElementKind, ElementName, ObjectName};
use cad_core::materials::LookKind;
use cad_protocol::envelope::{AttachmentMeta, DType, Envelope, ErrorCode, RpcError};
use cad_protocol::framing::{Frame, read_frame, write_frame};
use cad_protocol::methods::{
    configuration, doc, drawing, feature, kernel, object, part, shape, sketch, variable,
};
use cad_protocol::sketch::{ConstraintId, GeoId, RefSlot, SketchOp, SketchState};
use cad_protocol::{PROTOCOL_VERSION, READY_SENTINEL, evaluate};
use cad_tools::{EdgeKind, FaceKind};
use cad_words::kernel::mock as words;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, BufReader, Write};
use std::thread::{self, JoinHandle};

// Assemblies: components, mates, the solve.
#[path = "mock_assembly.rs"]
mod asm;

// Import: a STEP file's parts as boxes.
#[path = "mock_import.rs"]
mod imp;

pub struct MockKernel {
    pub client: KernelClient,
    pub events: crossbeam_channel::Receiver<KernelMessage>,
    pub server_thread: JoinHandle<()>,
    pub reader_thread: JoinHandle<()>,
}

impl MockKernel {
    /// Spawns the mock server on a thread connected through OS pipes, exactly
    /// like a child process would be (including the banner and the sentinel).
    pub fn spawn() -> io::Result<Self> {
        Self::spawn_from(0)
    }

    /// A mock numbering its documents after `base`, as an engine of the
    /// app's several does (`CAD_DOC_BASE`).
    ///
    /// It saves as the engine does, a part's `.volapart`, an assembly's
    /// `.volaasm`, a drawing's `.voladraw` (or Imbrex's `.vola`), refusing
    /// any other name in the engine's words, opens by what a file holds,
    /// and says so in its hello (`files.<extension>`).
    pub fn spawn_from(base: u32) -> io::Result<Self> {
        let (server_rx, client_tx) = io::pipe()?; // client -> server
        let (client_rx, mut server_tx) = io::pipe()?; // server -> client

        let server_thread = thread::Builder::new()
            .name("cad-mock-kernel".into())
            .spawn(move || {
                let _ = writeln!(server_tx, "{} mock kernel (no engine)", cad_brand::APP);
                let _ = writeln!(server_tx, "{READY_SENTINEL} {PROTOCOL_VERSION}");
                let _ = server_tx.flush();
                let mut state = MockState {
                    next_doc: base,
                    ..MockState::default()
                };
                let mut reader = BufReader::new(server_rx);
                while let Ok(frame) = read_frame(&mut reader) {
                    let (envelope, attachments) = state.handle(frame);
                    // what the request reported as it ran, before its answer
                    for (event, blobs) in std::mem::take(&mut state.events) {
                        let att: Vec<&[u8]> = blobs.iter().map(Vec::as_slice).collect();
                        if write_frame(&mut server_tx, &event, &att).is_err() {
                            break;
                        }
                    }
                    let att: Vec<&[u8]> = attachments.iter().map(Vec::as_slice).collect();
                    if write_frame(&mut server_tx, &envelope, &att).is_err() {
                        break;
                    }
                    if state.shutdown {
                        break;
                    }
                }
            })?;

        let mut reader = BufReader::new(client_rx);
        crate::launcher::wait_for_sentinel(&mut reader)
            .map_err(|e| io::Error::other(e.to_string()))?;
        let (client, events, reader_thread) = KernelClient::new(
            Box::new(ReadFrames(reader)),
            Box::new(WriteFrames(client_tx)),
        );
        Ok(Self {
            client,
            events,
            server_thread,
            reader_thread,
        })
    }
}

type Attachment = (AttachmentMeta, Vec<u8>);
type DispatchResult = Result<(Value, Vec<Attachment>), (ErrorCode, cad_words::Text)>;

#[derive(Default)]
struct MockState {
    next_doc: u32,
    docs: BTreeMap<DocId, MockDoc>,
    /// What each assembly holds of each part (`assembly.part_result`), by
    /// the assembly and the part's file: the versions, the mock's parts
    /// having no shape to hold.
    part_results: BTreeMap<(DocId, String), Vec<String>>,
    /// The parts drawings' own documents hold (`drawing.published`), by the
    /// drawing's document and the part's file else uid: their versions.
    drawing_parts: BTreeMap<(DocId, String), Vec<String>>,
    /// What is in the sub-assemblies whose results it holds, as sent.
    part_inner: BTreeMap<(DocId, String), Vec<cad_core::assembly::InnerComponent>>,
    /// Where documents whose files moved are now, by uid
    /// (`assembly.found_parts`).
    found: BTreeMap<String, std::path::PathBuf>,
    shutdown: bool,
    /// Events the request being answered reported (an Import's
    /// progress), written before its answer.
    events: Vec<(Envelope, Vec<Vec<u8>>)>,
}

impl MockState {
    /// Why `path` is no file this mock saves, in the words of the engine
    /// it stands in for (`cad-engine`'s `files::target_of`): `ext` is
    /// the document's kind's.
    fn saves_not(&self, path: &std::path::Path, ext: &str) -> Option<cad_words::Text> {
        use cad_brand::{ASSEMBLY_EXT, DRAWING_EXT, PART_EXT};
        let ours = path
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(cad_brand::is_doc_ext);
        (!ours).then(|| {
            words::this_engine_saves_part_ext_assembly(
                ASSEMBLY_EXT,
                DRAWING_EXT,
                ext,
                PART_EXT,
                path.file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            )
        })
    }

    /// Why `path`, which the mock did not write, is no file it opens, as
    /// that engine says it of a file that is not one of its own
    /// (cad-files' words): one named as the engine's files are opens
    /// as the sample part.
    fn opens_not(&self, path: &std::path::Path) -> Option<cad_words::Text> {
        let ours = path
            .extension()
            .and_then(|x| x.to_str())
            .is_some_and(cad_brand::is_doc_ext);
        (!ours).then(|| {
            words::to_string_lossy_could_not_be(
                path.file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            )
        })
    }
}

#[derive(Default)]
struct MockDoc {
    tree: DocumentState,
    sketches: BTreeMap<ObjectName, SketchState>,
    placements: BTreeMap<ObjectName, sketch::SketchPlacement>,
    next_object: u32,
    /// Undo steps, oldest first: the step name and the state before it.
    undo: Vec<(String, Snapshot)>,
    redo: Vec<(String, Snapshot)>,
    /// The newest step's number.
    numbered: u64,
    /// A transaction opened by `doc.transaction_begin`: its name and the
    /// state to restore on abort.
    open: Option<(String, Snapshot)>,
    /// A drag outside a transaction: the state before it.
    drag: Option<Snapshot>,
    /// Drawing references: not part of the undo history.
    drawing_refs: mock_drawing::MockRefs,
    /// The app's data sections (`doc.save`'s `data`): kept with the
    /// file, never undone.
    data: BTreeMap<String, Value>,
    /// An assembly's Lock mates: the second component's placement
    /// relative to the first's when it was made (FreeCAD keeps it on the
    /// joint).
    locks: BTreeMap<ObjectName, cad_core::assembly::Placement>,
    /// Each Import: its file's bodies and how it was last built.
    imports: BTreeMap<ObjectName, imp::MockImport>,
    /// Its Delete Body features' bodies, and what they took out: undone and saved with the tree.
    deletes: crate::mock_delete_body::Deletes,
    /// Its configurations: undone and saved with the tree.
    configs: crate::mock_configurations::Configs,
    /// Each sketch's solver, kept between requests as the Rust engine
    /// keeps them (`cad-engine`'s `sketches::Solvers`): an edit
    /// diagnoses only what it changed and a drag's steps keep the last
    /// solve's verdict. A cache by what it was made from, so it stands
    /// whatever the sketch comes from (an undo, a file) and is never in a
    /// snapshot.
    solvers: BTreeMap<ObjectName, cad_gcs::Solver>,
    /// How each body a mock tool made new was made (Free mode's note): undone with the tree.
    notes: crate::mock_free::Notes,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Snapshot {
    /// The number of the undo step it is kept with (`undo_steps`).
    #[serde(default)]
    step: u64,
    tree: DocumentState,
    sketches: BTreeMap<ObjectName, SketchState>,
    placements: BTreeMap<ObjectName, sketch::SketchPlacement>,
    locks: BTreeMap<ObjectName, cad_core::assembly::Placement>,
    imports: BTreeMap<ObjectName, imp::MockImport>,
    deletes: crate::mock_delete_body::Deletes,
    #[serde(default)]
    configs: crate::mock_configurations::Configs,
    #[serde(default)]
    notes: crate::mock_free::Notes,
}

impl MockDoc {
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            step: 0,
            tree: self.tree.clone(),
            sketches: self.sketches.clone(),
            placements: self.placements.clone(),
            locks: self.locks.clone(),
            imports: self.imports.clone(),
            deletes: self.deletes.clone(),
            configs: self.configs.clone(),
            notes: self.notes.clone(),
        }
    }

    /// Puts the document back as `snap` was, but for its file and its
    /// name: a save or a rename is never an undo step, and an abort keeps
    /// the name a save gave mid-edit (FreeCAD's adapter).
    fn restore(&mut self, snap: Snapshot) {
        let (path, label, uid) = (
            self.tree.path.take(),
            std::mem::take(&mut self.tree.label),
            self.tree.uid.take(),
        );
        let part = self.tree.part.as_ref().map(|p| p.label.clone());
        self.tree = snap.tree;
        self.tree.path = path;
        self.tree.label = label;
        self.tree.uid = uid;
        if let (Some(p), Some(label)) = (self.tree.part.as_mut(), part) {
            p.label = label;
        }
        self.sketches = snap.sketches;
        self.placements = snap.placements;
        self.locks = snap.locks;
        self.imports = snap.imports;
        self.deletes = snap.deletes;
        self.configs = snap.configs;
        self.notes = snap.notes;
    }

    /// Starts a mutation: `Some(state before)` when it is its own undo
    /// step, `None` when it joins an open transaction.
    fn step(&self) -> Option<Snapshot> {
        self.open.is_none().then(|| self.snapshot())
    }

    fn end_step(&mut self, before: Option<Snapshot>, name: &str) {
        if let Some(mut before) = before {
            self.numbered += 1;
            before.step = self.numbered;
            self.undo.push((name.to_owned(), before));
            self.redo.clear();
        }
        self.tree.modified = true;
    }

    /// The tree with the undo and redo names, most recent first.
    fn tree(&self) -> DocumentState {
        let mut tree = self.tree.clone();
        // a mate of a suppressed component waits as a suppressed one does,
        // its own flag kept, as the engine says it
        if let Some(a) = tree.assembly.as_mut() {
            // a pattern's copies go out with their seed, suppressed or left
            // out of the configuration showing
            let seeds: Vec<ObjectName> = a
                .components
                .iter()
                .filter(|c| c.out())
                .map(|c| c.name.clone())
                .collect();
            for c in &mut a.components {
                if c.pattern.as_ref().is_some_and(|p| seeds.contains(&p.seed)) {
                    c.suppressed = true;
                }
            }
            let off: Vec<ObjectName> = a
                .components
                .iter()
                .filter(|c| c.out())
                .map(|c| c.name.clone())
                .collect();
            for m in &mut a.mates {
                if off.contains(&m.first.component) || off.contains(&m.second.component) {
                    m.suppressed = true;
                }
            }
        }
        // a body with no material of its own is made of the part's, as the engine says it
        if let Some(part) = tree.part.as_mut()
            && let Some(m) = part.material.clone()
        {
            for b in part.bodies.iter_mut().filter(|b| b.material.is_none()) {
                b.material = Some(m.clone());
                part.material_from_part.push(b.id.clone());
            }
        }
        // a sketch let loose is listed on its own, not under its feature,
        // and shows (`let_sketches_loose`)
        if let Some(part) = tree.part.as_mut() {
            let rows: Vec<ObjectName> = part.features.iter().map(|f| f.name.clone()).collect();
            for f in &mut part.features {
                for c in f.children.extract_if(.., |c| rows.contains(c)) {
                    if let Some(o) = tree.objects.get_mut(&c) {
                        o.visible = true;
                    }
                }
            }
        }
        // a Delete Body stays below what made the bodies it takes, as FreeCAD's adapter says it
        let made: Vec<(ObjectName, Vec<ObjectName>)> = self
            .deletes
            .specs
            .iter()
            .map(|(f, bodies)| {
                let mut uses: Vec<ObjectName> = vec![];
                for m in bodies.iter().filter_map(|(b, _)| maker(&tree, b)) {
                    if !uses.contains(&m) && &m != f {
                        uses.push(m);
                    }
                }
                (f.clone(), uses)
            })
            .collect();
        if let Some(part) = tree.part.as_mut() {
            for (f, uses) in made {
                if let Some(row) = part.features.iter_mut().find(|r| r.name == f) {
                    row.uses = uses;
                }
            }
        }
        // what the configuration showing leaves out is suppressed here
        // only
        let mut here: Vec<ObjectName> = vec![];
        if let Some(part) = tree.part.as_mut() {
            let left = self.configs.left_out_here();
            for f in &mut part.features {
                if left.contains(&f.name) && !f.suppressed {
                    f.suppressed = true;
                    here.push(f.name.clone());
                }
            }
        }
        suppress_users(&mut tree);
        if !here.is_empty() {
            let mut said: Vec<(ObjectName, ObjectStatus)> = vec![];
            if let Some(part) = tree.part.as_mut() {
                for f in &mut part.features {
                    if let ObjectStatus::Suppressed { with, here: h } = &mut f.status
                        && here.contains(with.as_ref().unwrap_or(&f.name))
                    {
                        *h = true;
                        said.push((f.name.clone(), f.status.clone()));
                    }
                }
            }
            for (name, status) in said {
                if let Some(o) = tree.objects.get_mut(&name) {
                    o.status = status;
                }
            }
        }
        if let Some(part) = tree.part.as_mut().filter(|p| !p.variables.is_empty()) {
            let labels: BTreeMap<ObjectName, String> = self
                .tree
                .objects
                .iter()
                .map(|(n, o)| (n.clone(), o.label.clone()))
                .collect();
            mock_variables::refresh_uses(part, &self.sketches, &labels);
        }
        tree.undo = self.undo.iter().rev().map(|(n, _)| n.clone()).collect();
        tree.redo = self.redo.iter().rev().map(|(n, _)| n.clone()).collect();
        let numbers = self.undo.iter().rev().map(|(_, s)| s.step);
        tree.undo_steps = numbers.chain([0]).collect();
        tree
    }

    /// The kernel's refusal of `what` while a transaction is open: the
    /// app's one sentence for it (`errors.FINISH_FIRST`), never the
    /// transaction by name.
    fn refuse_if_open(&self, _what: &str) -> Result<(), (ErrorCode, cad_words::Text)> {
        match &self.open {
            Some(_) => Err((
                ErrorCode::InvalidParams,
                cad_words::Text::from(words::FINISH_WHAT_YOU_ARE_DOING_FIRST),
            )),
            None => Ok(()),
        }
    }
}

/// Whether two states of a document are the same but for what a save or a
/// rename sets, never an undo step: its file, its name, whether it is
/// saved. A sketch saved mid-edit and kept unchanged leaves no step.
fn same_file_aside(a: &DocumentState, b: &DocumentState) -> bool {
    let plain = |t: &DocumentState| {
        let mut t = t.clone();
        t.path = None;
        t.label.clear();
        t.uid = None;
        t.modified = false;
        if let Some(p) = t.part.as_mut() {
            p.label.clear();
        }
        t
    };
    plain(a) == plain(b)
}

/// The bar between a feature and the sketches it absorbed:
/// as FreeCAD's adapter shows it, the sketches features of their own just
/// above it, the bar under the last. They stay among its children here,
/// so the next move absorbs them again (`absorb_again`); `tree` lists
/// them once. The tip: the last of them, else the feature before it.
fn let_sketches_loose(
    part: &mut Part,
    objects: &BTreeMap<ObjectName, ObjectSummary>,
    feature: &ObjectName,
) -> Option<ObjectName> {
    let at = part.features.iter().position(|f| &f.name == feature)?;
    let sketches: Vec<Feature> = part.features[at]
        .children
        .iter()
        .filter_map(|c| objects.get(c))
        .filter(|o| o.kind.is_sketch())
        .map(|o| Feature {
            uses: vec![],
            name: o.name.clone(),
            label: o.label.clone(),
            kind: FeatureKind::Sketch,
            status: o.status.clone(),
            suppressed: false,
            visible: o.visible,
            children: vec![],
            bodies: vec![],
        })
        .collect();
    if sketches.is_empty() {
        return at.checked_sub(1).map(|i| part.features[i].name.clone());
    }
    let tip = sketches.last().map(|s| s.name.clone());
    part.features.splice(at..at, sketches);
    tip
}

/// Sketches let loose go back under the feature that absorbed them.
fn absorb_again(part: &mut Part) {
    let absorbed: Vec<ObjectName> = part
        .features
        .iter()
        .flat_map(|f| f.children.iter().cloned())
        .collect();
    part.features.retain(|f| !absorbed.contains(&f.name));
}

/// What `object.delete` and `part.delete_features` do to the part, as
/// FreeCAD's adapter does it: an Import goes with its bodies, a feature
/// with the bodies it made (a body's id is the feature that first made
/// it), the sketches it absorbed that no other feature does rows of their
/// own again where it was, shown; a sketch deleted fails the features
/// that absorbed it, which then make no body. The bar
/// stays: under what was above a deleted tip. The Delete Bodies are
/// settled after (`Deletes::settle`).
fn delete_in_part(d: &mut MockDoc, name: &ObjectName) {
    let lead = d
        .tree
        .objects
        .get(name)
        .and_then(|o| o.feature.clone())
        .filter(|f| d.imports.contains_key(f))
        .unwrap_or_else(|| name.clone());
    let sketch = d
        .tree
        .objects
        .get(&lead)
        .is_some_and(|o| o.kind.is_sketch());
    d.tree.objects.remove(&lead);
    d.sketches.remove(&lead);
    d.placements.remove(&lead);
    let mut failed: Vec<ObjectName> = vec![];
    let tree = &mut d.tree;
    if let Some(part) = tree.part.as_mut() {
        if let Some(at) = part.features.iter().position(|f| f.name == lead) {
            let gone = part.features.remove(at);
            let mut loose = vec![];
            for c in &gone.children {
                let kept = part
                    .features
                    .iter()
                    .any(|f| &f.name == c || f.children.contains(c));
                let Some(o) = tree.objects.get_mut(c).filter(|o| o.kind.is_sketch()) else {
                    continue;
                };
                if kept {
                    continue;
                }
                o.visible = true;
                loose.push(Feature {
                    uses: vec![],
                    name: o.name.clone(),
                    label: o.label.clone(),
                    kind: FeatureKind::Sketch,
                    status: o.status.clone(),
                    suppressed: false,
                    visible: true,
                    children: vec![],
                    bodies: vec![],
                });
            }
            let n = loose.len();
            part.features.splice(at..at, loose);
            if part.tip.as_ref() == Some(&lead) {
                part.tip = (at + n)
                    .checked_sub(1)
                    .map(|i| part.features[i].name.clone());
            }
        }
        part.bodies.retain(|b| b.id != lead);
        if sketch {
            for f in part
                .features
                .iter_mut()
                .filter(|f| f.children.contains(&lead))
            {
                f.children.retain(|c| c != &lead);
                f.status = gone_status();
                failed.push(f.name.clone());
            }
            part.bodies.retain(|b| !failed.contains(&b.id));
        }
    }
    for f in &failed {
        if let Some(o) = d.tree.objects.get_mut(f) {
            o.status = gone_status();
        }
    }
    d.deletes
        .taken
        .retain(|(_, _, b)| b.id != lead && !failed.contains(&b.id));
    imp::deleted(d, &lead);
}

/// A feature whose sketch was deleted, as FreeCAD's adapter says it
/// (`health.GONE`).
fn gone_status() -> ObjectStatus {
    ObjectStatus::Error {
        message: cad_words::Text::from(words::SOMETHING_IT_WAS_GIVEN_IS_GONE),
        summary: Some(cad_words::Text::from(words::MISSING_GEOMETRY)),
        fix: None,
        detail: String::new(),
        blame: vec![],
    }
}

/// The row that made `object`: itself, the feature an
/// engine object is part of, or the Import or feature that made the body
/// of that id or name.
/// What is suppressed as the engine says it: a row keeps
/// the user's flag (`Feature::suppressed`); in order, a row that uses a
/// suppressed one (`Feature::uses`) goes with it, naming the one the user
/// suppressed, as the engine leaves out what does not build without it.
/// Each such row and its object say so; a suppressed plane, axis or point
/// is not listed, nor a suppressed Import's bodies.
fn suppress_users(tree: &mut DocumentState) {
    let Some(part) = tree.part.as_ref() else {
        return;
    };
    let mut out: BTreeMap<ObjectName, Option<ObjectName>> = BTreeMap::new();
    for f in &part.features {
        let with = if f.suppressed {
            Some(None)
        } else {
            f.uses.iter().find_map(|u| {
                out.get(u)
                    .map(|root| Some(root.clone().unwrap_or(u.clone())))
            })
        };
        if let Some(with) = with {
            out.insert(f.name.clone(), with);
        }
    }
    if out.is_empty() {
        return;
    }
    let gone: Vec<ObjectName> = part
        .bodies
        .iter()
        .filter(|b| maker(tree, &b.id).is_some_and(|m| out.contains_key(&m)))
        .map(|b| b.name.clone())
        .collect();
    let Some(part) = tree.part.as_mut() else {
        return;
    };
    for f in &mut part.features {
        if let Some(with) = out.get(&f.name) {
            f.suppressed = true;
            f.status = ObjectStatus::Suppressed {
                with: with.clone(),
                here: false,
            };
            if let Some(o) = tree.objects.get_mut(&f.name) {
                o.status = f.status.clone();
            }
        }
    }
    part.planes.retain(|x| !out.contains_key(&x.name));
    part.axes.retain(|x| !out.contains_key(&x.name));
    part.points.retain(|x| !out.contains_key(&x.name));
    part.bodies.retain(|b| !gone.contains(&b.name));
}

fn maker(tree: &DocumentState, object: &ObjectName) -> Option<ObjectName> {
    let part = tree.part.as_ref()?;
    let row = |n: &ObjectName| part.features.iter().any(|f| &f.name == n);
    if row(object) {
        return Some(object.clone());
    }
    if let Some(f) = tree.objects.get(object).and_then(|o| o.feature.clone())
        && row(&f)
    {
        return Some(f);
    }
    let id = part
        .bodies
        .iter()
        .find(|b| &b.name == object)
        .map_or(object, |b| &b.id);
    part.features
        .iter()
        .find(|f| &f.name == id || f.bodies.iter().any(|b| &b.id == id))
        .map(|f| f.name.clone())
}

/// The rows that say they failed, features and sketches: what a delete
/// breaks is what is here after it and not before (`part.delete_features`).
fn failing_rows(tree: &DocumentState) -> BTreeSet<ObjectName> {
    tree.part
        .iter()
        .flat_map(|p| &p.features)
        .filter(|f| matches!(f.status, ObjectStatus::Error { .. }))
        .map(|f| f.name.clone())
        .collect()
}

/// A request refused for what it asked: the mock's invalid parameters, in
/// words as the engine's are.
pub(crate) fn refuse(message: impl Into<cad_words::Text>) -> (ErrorCode, cad_words::Text) {
    (ErrorCode::InvalidParams, message.into())
}

fn err(id: u64, code: ErrorCode, message: impl Into<cad_words::Text>) -> (Envelope, Vec<Vec<u8>>) {
    let message = message.into();
    // An object asked for and not there is said in words, as the
    // kernel's `errors.gone`: its name (internal, never shown, a text with
    // no id and no space) in `data.object`. Sent by id
    // as the engine sends it.
    let error = match code {
        ErrorCode::ObjectNotFound if message.id().is_none() && !message.english().contains(' ') => {
            let mut error = RpcError::new(
                code,
                cad_words::Text::from(words::SOMETHING_IT_USES_IS_NO_LONGER),
            );
            error.data = Some(serde_json::json!({ "object": message.english() }));
            error
        }
        _ => RpcError::new(code, message),
    };
    (Envelope::Error { id, error }, vec![])
}

fn ok(id: u64, result: Value) -> (Envelope, Vec<Vec<u8>>) {
    (
        Envelope::Response {
            id,
            result,
            attachments: vec![],
        },
        vec![],
    )
}

impl MockState {
    fn handle(&mut self, frame: Frame) -> (Envelope, Vec<Vec<u8>>) {
        let Envelope::Request {
            id, method, params, ..
        } = frame.envelope
        else {
            return err(
                0,
                ErrorCode::InvalidRequest,
                cad_words::Text::from(words::EXPECTED_A_REQUEST),
            );
        };
        match self.dispatch(&method, params) {
            Ok((result, attachments)) => {
                if attachments.is_empty() {
                    ok(id, result)
                } else {
                    let metas: Vec<AttachmentMeta> =
                        attachments.iter().map(|(m, _)| m.clone()).collect();
                    let bufs: Vec<Vec<u8>> = attachments.into_iter().map(|(_, b)| b).collect();
                    (
                        Envelope::Response {
                            id,
                            result,
                            attachments: metas,
                        },
                        bufs,
                    )
                }
            }
            Err((code, message)) => err(id, code, message),
        }
    }

    fn dispatch(&mut self, method: &str, params: Value) -> DispatchResult {
        let bad = |e: serde_json::Error| {
            (
                ErrorCode::InvalidParams,
                cad_words::Text::verbatim(e.to_string()),
            )
        };
        // what Free mode has none of, refused by name first
        if let Some(why) = params
            .get("doc")
            .and_then(|v| serde_json::from_value::<DocId>(v.clone()).ok())
            .and_then(|id| self.doc(id).ok())
            .and_then(|d| crate::mock_free::refused(&d.tree, method, &params))
        {
            return Err((ErrorCode::InvalidParams, cad_words::Text::from(why)));
        }
        match method {
            kernel::HELLO => Ok((
                json!(kernel::HelloResult {
                    protocol_version: PROTOCOL_VERSION,
                    engine: "Mock".into(),
                    engine_version: cad_brand::VERSION.into(),
                    components: Default::default(),
                    platform: std::env::consts::OS.into(),
                    // drawing.project replays a recording (mock_drawing)
                    capabilities: [
                        "mock".to_owned(),
                        drawing::CAPABILITY.into(),
                        doc::IMPORT_STEP_CAPABILITY.into(),
                        // its own files' bodies, as boxes (mock_import)
                        doc::IMPORT_CAD_CAPABILITY.into(),
                        sketch::SOLVE_STATE_CAPABILITY.into(),
                        sketch::SPACE_CAPABILITY.into(),
                        cad_protocol::assembly::CAPABILITY.into(),
                        configuration::CAPABILITY.into(),
                        cad_protocol::methods::property::CAPABILITY.into(),
                        // the Base and Collapse (mock_free), as the engine
                        part::FREE_CAPABILITY.into(),
                        // the files it saves, as the engine's: one
                        // extension per kind
                        format!("{}{}", doc::FILES_CAPABILITY_PREFIX, cad_brand::PART_EXT),
                        format!(
                            "{}{}",
                            doc::FILES_CAPABILITY_PREFIX,
                            cad_brand::ASSEMBLY_EXT
                        ),
                        format!("{}{}", doc::FILES_CAPABILITY_PREFIX, cad_brand::DRAWING_EXT),
                        // as the engine's: a part's result goes to the
                        // assembly using it, and no document moves
                        part::RESULT_CAPABILITY.to_owned(),
                        // and a drawing draws a part's result in its own
                        // document
                        drawing::PUBLISHED_CAPABILITY.to_owned(),
                    ]
                    .into(),
                    // every tool, as the app's engine lists them: the UI
                    // works under the mock as on the engine
                    tools: kernel::ToolVersion::every(),
                }),
                vec![],
            )),
            kernel::SHUTDOWN => {
                self.shutdown = true;
                Ok((json!(null), vec![]))
            }
            // an Import is made at once here: nothing runs to stop
            kernel::STOP => Ok((json!(null), vec![])),
            doc::NEW => {
                let p: doc::NewParams = serde_json::from_value(params).map_err(bad)?;
                // a template file is the engine's
                if p.template {
                    return Err((
                        ErrorCode::NotImplemented,
                        cad_words::Text::from(words::A_SKETCH_ENTITY_TEMPLATE_NEEDS_A),
                    ));
                }
                if p.algorithmic {
                    return Err((ErrorCode::NotImplemented, cad_words::Text::from(NO_SCRIPTS)));
                }
                let info = self.new_doc(&p.label, None);
                if p.part {
                    let d = self.doc_mut(info.id)?;
                    add_part(d, &p.label);
                } else if p.assembly {
                    let d = self.doc_mut(info.id)?;
                    asm::make_assembly(d, &p.label);
                }
                Ok((json!(info), vec![]))
            }
            doc::OPEN => {
                let p: doc::OpenParams = serde_json::from_value(params).map_err(bad)?;
                let is = p
                    .recovered
                    .as_ref()
                    .map_or(Some(p.path.clone()), |r| r.file.clone());
                if let Some(d) = self
                    .docs
                    .values()
                    .find(|d| is.is_some() && d.tree.path == is)
                {
                    return Ok((json!(info_of(&d.tree)), vec![]));
                }
                // as the app's engine, its own files alone, known by what
                // they hold: a file the mock saved comes back as it was,
                // whatever its name says (a part named `.voladraw`); another
                // named as the engine's files are opens as the sample part
                let file = mock_files::read(&p.path)?;
                if file.is_none()
                    && let Some(why) = self.opens_not(&p.path)
                {
                    return Err((ErrorCode::InvalidParams, why));
                }
                if file.is_none() && holds_script(&p.path) {
                    let name = p
                        .path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    return Err((
                        ErrorCode::NotImplemented,
                        words::name_is_an_algorithmic_part_no(&name, NO_SCRIPTS),
                    ));
                }
                if let Some(file) = file {
                    let info = self.new_doc(&file.tree.label, Some(p.path.clone()));
                    let d = self.doc_mut(info.id)?;
                    file.restore_into(d, info.id, Some(&p.path));
                    // a file that names itself (the PDM's item.vola)
                    // keeps its name
                    if let Some(name) = d
                        .data
                        .get("file")
                        .and_then(|f| f.get("name"))
                        .and_then(Value::as_str)
                        .filter(|n| !n.trim().is_empty())
                        .map(str::to_owned)
                    {
                        d.tree.label = name.clone();
                        if let Some(part) = &mut d.tree.part {
                            part.label = name;
                        }
                    }
                    // an autosave opens as the document it copies
                    if let Some(r) = p.recovered {
                        d.tree.path = r.file;
                        d.tree.label = r.label.clone();
                        if let Some(part) = &mut d.tree.part {
                            part.label = r.label;
                        }
                    }
                    let assembly = d.tree.assembly.is_some();
                    let info = info_of(&d.tree);
                    // its parts found again (or missing), and solved
                    if assembly {
                        self.assembly_opened(info.id);
                    }
                    return Ok((json!(info), vec![]));
                }
                // an autosave is one the mock wrote: anything else is a
                // copy cut short, which does not open, as FreeCAD's
                // `could not be read`
                if p.recovered.is_some() {
                    let name = p
                        .path
                        .file_name()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    return Err((
                        ErrorCode::InvalidParams,
                        words::name_could_not_be_read(&name),
                    ));
                }
                let label = p
                    .path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "Untitled".into());
                let info = self.new_doc(&label, Some(p.path));
                let doc_id = info.id;
                self.populate_sample(doc_id);
                Ok((json!(info), vec![]))
            }
            doc::SAVE => {
                let p: doc::SaveParams = serde_json::from_value(params).map_err(bad)?;
                // as the app's engine, its own files alone: refused before
                // anything changes, as that engine does
                let at = p.path.clone().or_else(|| {
                    (!p.copy)
                        .then(|| self.docs.get(&p.doc).and_then(|d| d.tree.path.clone()))
                        .flatten()
                });
                let ext = cad_brand::ext_of(match self.docs.get(&p.doc) {
                    Some(d) if d.tree.assembly.is_some() => "assembly",
                    Some(d) if p.data.contains_key("drawing") || d.data.contains_key("drawing") => {
                        "drawing"
                    }
                    _ => "part",
                });
                if let Some(why) = at.as_deref().and_then(|t| self.saves_not(t, ext)) {
                    return Err((ErrorCode::InvalidParams, why));
                }
                // mid-edit (a sketch open) it saves as it is, the edit
                // going on
                let d = self.doc_mut(p.doc)?;
                for (name, value) in p.data {
                    if value.is_null() {
                        d.data.remove(&name);
                    } else {
                        d.data.insert(name, value);
                    }
                }
                let target = match (&p.path, &d.tree.path) {
                    (Some(path), _) => path.clone(),
                    (None, Some(path)) if !p.copy => path.clone(),
                    _ => {
                        return Err((
                            ErrorCode::InvalidParams,
                            cad_words::Text::from(words::IT_HAS_NO_FILE_YET_USE),
                        ));
                    }
                };
                // as it was, for a save that cannot write: its file and
                // name stay (as FreeCAD's adapter puts them
                // back)
                let before = (
                    d.tree.path.clone(),
                    d.tree.label.clone(),
                    d.tree.part.as_ref().map(|p| p.label.clone()),
                    d.tree.modified,
                );
                if !p.copy {
                    // the document is its file: named after it, unless it
                    // keeps its name (the PDM's item.vola)
                    let stem = target
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    d.tree.path = Some(target.clone());
                    if !stem.is_empty() && !p.keep_name {
                        d.tree.label = stem.clone();
                        if let Some(part) = &mut d.tree.part {
                            part.label = stem;
                        }
                    }
                    d.tree.modified = false;
                }
                // the uid the file is written with, the document's unless
                // a copy
                let uid_was = d.tree.uid.clone();
                if let Some(uid) = &p.uid {
                    d.tree.uid = Some(uid.clone());
                }
                let written = mock_files::write(&target, d);
                if p.copy || written.is_err() {
                    d.tree.uid = uid_was;
                }
                if let Err(e) = written {
                    let (path, label, part, modified) = before;
                    d.tree.path = path;
                    d.tree.label = label;
                    if let (Some(p), Some(l)) = (d.tree.part.as_mut(), part) {
                        p.label = l;
                    }
                    d.tree.modified = modified;
                    return Err(e);
                }
                Ok((json!(info_of(&d.tree)), vec![]))
            }
            // the mock builds no solids: nothing to write (FreeCAD's
            // adapter writes STEP, STL and 3MF)
            // it builds no solids, so no sheets, and does not say it has them
            part::FLAT
            | part::BENDS
            | part::SET_BEND
            | part::SET_SHEET_RULE
            | part::SHEET_CHECKS
            | part::SET_SHEET_LIMITS => Err((
                ErrorCode::NotImplemented,
                cad_words::Text::from(words::THE_MOCK_KERNEL_BUILDS_NO_SHEET),
            )),
            part::EXPORT => {
                let p: part::ExportParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc(p.doc)?;
                // a STEP with no geometry, so what follows an export (a
                // release's outputs) runs on the mock; meshes it cannot
                if p.format != part::ExportFormat::Step {
                    return Err((
                        ErrorCode::NotImplemented,
                        cad_words::Text::from(words::THE_MOCK_KERNEL_BUILDS_NO_SOLIDS),
                    ));
                }
                // a file there already is written over only when asked: else nothing is written and it is named
                if !p.replace && p.path.exists() {
                    return Ok((
                        json!(part::ExportResult {
                            exists: vec![p.path.clone()],
                            ..Default::default()
                        }),
                        vec![],
                    ));
                }
                let text = format!(
                    "ISO-10303-21;\nHEADER;\nFILE_NAME('{}','',(''),(''),'{} mock kernel','','');\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n",
                    d.tree.label.replace('\'', ""),
                    cad_brand::APP
                );
                // why not, as the engine's adapter says it
                let failed = |e: std::io::Error| {
                    (
                        ErrorCode::KernelError,
                        crate::written::why_not_written(&p.path, &e),
                    )
                };
                if let Some(dir) = p.path.parent() {
                    std::fs::create_dir_all(dir).map_err(failed)?;
                }
                std::fs::write(&p.path, text).map_err(failed)?;
                // an assembly's components, as FreeCAD's adapter counts
                // them: those whose part is found; the others said
                let (bodies, skipped) = match &d.tree.assembly {
                    Some(a) => (
                        a.components.iter().filter(|c| !c.part.missing).count(),
                        a.components
                            .iter()
                            .filter(|c| c.part.missing)
                            .map(|c| c.display_name())
                            .collect(),
                    ),
                    None => (0, vec![]),
                };
                Ok((
                    json!(part::ExportResult {
                        files: vec![p.path.clone()],
                        bodies,
                        skipped,
                        ..Default::default()
                    }),
                    vec![],
                ))
            }
            doc::DATA => {
                let p: doc::DocParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc(p.doc)?;
                Ok((
                    json!(doc::DataResult {
                        sections: d.data.clone()
                    }),
                    vec![],
                ))
            }
            doc::LIST => {
                let list: Vec<doc::DocInfo> =
                    self.docs.values().map(|d| info_of(&d.tree)).collect();
                Ok((json!(list), vec![]))
            }
            doc::RENAME => {
                let p: doc::RenameParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                d.tree.label = p.name.clone();
                if let Some(part) = &mut d.tree.part {
                    part.label = p.name;
                }
                Ok((json!(info_of(&d.tree)), vec![]))
            }
            doc::SET_FILE => {
                let p: doc::SetFileParams = serde_json::from_value(params).map_err(bad)?;
                if !p.path.is_file() {
                    return Err((
                        ErrorCode::InvalidParams,
                        words::path_is_not_there(&p.path.display()),
                    ));
                }
                let d = self.doc_mut(p.doc)?;
                d.tree.path = Some(p.path);
                Ok((json!(info_of(&d.tree)), vec![]))
            }
            doc::CLOSE => {
                let p: doc::DocParams = serde_json::from_value(params).map_err(bad)?;
                self.docs
                    .remove(&p.doc)
                    .map(|_| (json!(null), vec![]))
                    .ok_or((
                        ErrorCode::DocumentNotFound,
                        cad_words::Text::verbatim(format!("{}", p.doc)),
                    ))
            }
            doc::TREE => {
                let p: doc::DocParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc(p.doc)?;
                Ok((json!(d.tree()), vec![]))
            }
            // nothing is ever due in the mock: its rebuild is the tree
            doc::REBUILD => {
                let p: doc::DocParams = serde_json::from_value(params).map_err(bad)?;
                Ok((json!(self.doc(p.doc)?.tree()), vec![]))
            }
            doc::RECOMPUTE => {
                let p: doc::DocParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc(p.doc)?;
                Ok((
                    json!(doc::RecomputeResult {
                        ok: true,
                        failures: vec![],
                        changed: vec![],
                        tree: d.tree(),
                    }),
                    vec![],
                ))
            }
            doc::UNDO | doc::REDO => {
                let undo = method == doc::UNDO;
                let p: doc::DocParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                d.refuse_if_open(if undo { "undo" } else { "redo" })?;
                let mut current = d.snapshot();
                let (from, to) = if undo {
                    (&mut d.undo, &mut d.redo)
                } else {
                    (&mut d.redo, &mut d.undo)
                };
                if let Some((name, snap)) = from.pop() {
                    current.step = snap.step;
                    to.push((name, current));
                    d.restore(snap);
                }
                Ok((json!(d.tree()), vec![]))
            }
            doc::TRANSACTION_BEGIN => {
                let p: doc::TransactionParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                d.refuse_if_open("open a transaction")?;
                d.open = Some((p.name.as_str().to_owned(), d.snapshot()));
                Ok((json!(null), vec![]))
            }
            doc::TRANSACTION_COMMIT | doc::TRANSACTION_ABORT => {
                let p: doc::DocParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                // Refused with none open, as the app's engine refuses it: the app's tests
                // catch that here.
                if d.open.is_none() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::NO_TRANSACTION_IS_OPEN),
                    ));
                }
                // in Free mode a tool's row leaves the timeline at OK, a Base
                // row standing for what it made (the engine's fold);
                // refused while it does not build, the transaction still open
                if method == doc::TRANSACTION_COMMIT && crate::mock_free::folds(&d.tree) {
                    if let Some(why) = crate::mock_free::why_not_fold(&d.tree) {
                        return Err((ErrorCode::InvalidParams, why));
                    }
                    let imports = &d.imports;
                    let note = crate::mock_free::note_of(&d.tree, |name| {
                        imports.get(name).and_then(|i| serde_json::to_value(i).ok())
                    });
                    let mut sketches = crate::mock_free::Sketches {
                        states: &mut d.sketches,
                        placements: &mut d.placements,
                    };
                    for name in crate::mock_free::collapse(&mut d.tree, &mut sketches, None) {
                        d.sketches.remove(&name);
                        d.placements.remove(&name);
                        d.imports.remove(&name);
                    }
                    crate::mock_free::keep_note(&mut d.tree, &mut d.notes, note);
                }
                let Some((name, before)) = d.open.take() else {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::NO_TRANSACTION_IS_OPEN),
                    ));
                };
                if method == doc::TRANSACTION_ABORT {
                    d.restore(before);
                } else if !same_file_aside(&before.tree, &d.tree) || before.sketches != d.sketches {
                    // FreeCAD drops a transaction that changed nothing.
                    d.end_step(Some(before), &name);
                }
                Ok((json!(null), vec![]))
            }
            object::DELETE => {
                let p: object::ObjectParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let label = d
                    .tree
                    .objects
                    .get(&p.object)
                    .map(|o| o.label.clone())
                    .ok_or((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(p.object.to_string()),
                    ))?;
                let before = d.step();
                // a component goes with its mates (assemblies)
                if asm::delete(d, &p.object) {
                    d.end_step(before, &format!("Delete {label}"));
                    return Ok((json!(d.tree()), vec![]));
                }
                delete_in_part(d, &p.object);
                d.deletes.settle(&mut d.tree);
                d.end_step(before, &format!("Delete {label}"));
                Ok((json!(d.tree()), vec![]))
            }
            // every feature folded into the Base
            part::COLLAPSE => {
                let p: part::CollapseParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                if let Some(why) =
                    crate::mock_free::why_not(&d.tree, d.configs.list.len(), d.open.is_some())
                {
                    return Err((ErrorCode::InvalidParams, cad_words::Text::from(why)));
                }
                let before = d.step();
                let mut sketches = crate::mock_free::Sketches {
                    states: &mut d.sketches,
                    placements: &mut d.placements,
                };
                for name in
                    crate::mock_free::collapse(&mut d.tree, &mut sketches, p.shown.as_deref())
                {
                    d.sketches.remove(&name);
                    d.placements.remove(&name);
                    d.imports.remove(&name);
                }
                d.end_step(before, "Collapse");
                Ok((json!(d.tree()), vec![]))
            }
            // Free mode's Edit, the engine's refusals
            part::REMAKE => {
                let p: part::RemakeParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let free = d
                    .tree
                    .part
                    .as_ref()
                    .is_some_and(|part| part.mode == cad_core::document::PartMode::Free);
                if !free {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::EDIT_REMAKES_A_BODY_IN_FREEFORM),
                    ));
                }
                if d.open.is_none() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::EDIT_OPENS_IN_A_TRANSACTION_BEGIN),
                    ));
                }
                let body = d.tree.part.as_ref().and_then(|part| {
                    part.bodies
                        .iter()
                        .find(|b| b.name == p.body || b.id == p.body)
                        .map(|b| (b.id.clone(), b.label.clone()))
                });
                let Some((id, label)) = body else {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::THERE_IS_NO_SUCH_BODY),
                    ));
                };
                let Some(note) = d.notes.0.get(&id).cloned() else {
                    return Err((
                        ErrorCode::InvalidParams,
                        words::label_keeps_no_note_of_how(&label),
                    ));
                };
                let feature = crate::mock_free::remake(&mut d.tree, &mut d.notes, &note);
                if let Some(own) = note
                    .own
                    .clone()
                    .and_then(|v| serde_json::from_value::<imp::MockImport>(v).ok())
                {
                    d.imports.insert(feature.clone(), own);
                }
                imp::refresh(d);
                Ok((json!(part::RemakeResult { feature }), vec![]))
            }
            // Free mode and back, the engine's rule
            part::SET_MODE => {
                let p: part::SetModeParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                if d.open.is_some() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::FINISH_WHAT_YOU_ARE_DOING_FIRST),
                    ));
                }
                let now = d.tree.part.as_ref().map(|part| part.mode);
                if now == Some(p.mode) {
                    return Ok((json!(d.tree()), vec![]));
                }
                // Convert to Freeform…: the features folded in first, in
                // the same step, refused as a collapse is
                let fold = p.collapse
                    && p.mode == cad_core::document::PartMode::Free
                    && crate::mock_free::why_not_free(&d.tree, 1).is_some();
                if fold {
                    if let Some(why) =
                        crate::mock_free::why_not(&d.tree, d.configs.list.len(), d.open.is_some())
                    {
                        return Err((ErrorCode::InvalidParams, cad_words::Text::from(why)));
                    }
                } else if p.mode == cad_core::document::PartMode::Free
                    && let Some(why) = crate::mock_free::why_not_free(&d.tree, d.configs.list.len())
                {
                    return Err((ErrorCode::InvalidParams, cad_words::Text::from(why)));
                }
                let before = d.step();
                if fold {
                    let mut sketches = crate::mock_free::Sketches {
                        states: &mut d.sketches,
                        placements: &mut d.placements,
                    };
                    let shown = p.shown.as_deref();
                    for name in crate::mock_free::collapse(&mut d.tree, &mut sketches, shown) {
                        d.sketches.remove(&name);
                        d.placements.remove(&name);
                        d.imports.remove(&name);
                    }
                }
                let mut sketches = crate::mock_free::Sketches {
                    states: &mut d.sketches,
                    placements: &mut d.placements,
                };
                crate::mock_free::set_mode(&mut d.tree, &mut sketches, p.mode);
                let name = match p.mode {
                    cad_core::document::PartMode::Free => "Convert to Freeform",
                    cad_core::document::PartMode::Features => "Convert to Features",
                };
                d.end_step(before, name);
                Ok((json!(d.tree()), vec![]))
            }
            // features and sketches together, asking first:
            // tried on the part, taken back when it breaks anything
            part::DELETE_FEATURES => {
                let p: part::DeleteFeaturesParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                d.refuse_if_open("delete")?;
                if p.objects.is_empty() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::NOTHING_TO_DELETE),
                    ));
                }
                if let Some(o) = p.objects.iter().find(|o| !d.tree.objects.contains_key(*o)) {
                    return Err((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(o.to_string()),
                    ));
                }
                let name = p.name.clone().map(String::from).unwrap_or_else(|| {
                    match p.objects.as_slice() {
                        [one] => format!("Delete {}", d.tree.objects[one].label),
                        many => format!("Delete {} items", many.len()),
                    }
                });
                let failing = failing_rows(&d.tree);
                let before = d.step();
                // the last first, as the kernel goes
                let order: Vec<ObjectName> = d
                    .tree
                    .part
                    .iter()
                    .flat_map(|part| &part.features)
                    .flat_map(|f| std::iter::once(&f.name).chain(&f.children))
                    .cloned()
                    .collect();
                let mut objects = p.objects.clone();
                objects.sort_by_key(|o| std::cmp::Reverse(order.iter().position(|n| n == o)));
                for o in &objects {
                    if d.tree.objects.contains_key(o) {
                        delete_in_part(d, o);
                    }
                }
                d.deletes.settle(&mut d.tree);
                let now = failing_rows(&d.tree);
                let breaks: Vec<part::Broken> = d
                    .tree
                    .part
                    .iter()
                    .flat_map(|part| &part.features)
                    .filter(|f| now.contains(&f.name) && !failing.contains(&f.name))
                    .filter(|f| !p.objects.contains(&f.name))
                    .map(|f| part::Broken {
                        name: f.name.clone(),
                        label: f.label.clone(),
                    })
                    .collect();
                if p.ask && !breaks.is_empty() {
                    if let Some(before) = before {
                        d.restore(before);
                    }
                    let r = part::DeleteFeaturesResult { tree: None, breaks };
                    return Ok((json!(r), vec![]));
                }
                d.end_step(before, &name);
                let r = part::DeleteFeaturesResult {
                    tree: Some(d.tree()),
                    breaks,
                };
                Ok((json!(r), vec![]))
            }
            object::PROPERTIES => {
                let p: object::ObjectParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc(p.doc)?;
                if !d.tree.objects.contains_key(&p.object) {
                    return Err((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(p.object.to_string()),
                    ));
                }
                Ok((
                    json!(object::PropertiesResult { properties: vec![] }),
                    vec![],
                ))
            }
            object::SET_VISIBLE => {
                let p: object::SetVisibleParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                if let Some(o) = d.tree.objects.get_mut(&p.object) {
                    o.visible = p.visible;
                }
                asm::follow(d, &p.object, Some(p.visible), None);
                Ok((json!(null), vec![]))
            }
            object::SET_LABEL => {
                let p: object::SetLabelParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                if !d.tree.objects.contains_key(&p.object) {
                    return Err((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(p.object.to_string()),
                    ));
                }
                let label = p.label.trim().to_owned();
                if label.is_empty() || d.tree.objects[&p.object].label == label {
                    return Ok((json!(null), vec![]));
                }
                let before = d.step();
                if let Some(o) = d.tree.objects.get_mut(&p.object) {
                    o.label = label.clone();
                }
                if let Some(part) = &mut d.tree.part {
                    for f in part.features.iter_mut().filter(|f| f.name == p.object) {
                        f.label = label.clone();
                    }
                }
                asm::follow(d, &p.object, None, Some(&label));
                d.end_step(before, "Rename");
                Ok((json!(null), vec![]))
            }
            // the mock's ids name their element, as its references do
            // (`mock_drawing::MockRefs`): nothing is kept, every element
            // is found again as itself
            part::ELEMENT_IDS => {
                let p: part::ElementIdsParams = serde_json::from_value(params).map_err(bad)?;
                self.doc(p.doc)?;
                let ids = p
                    .elements
                    .iter()
                    .map(|e| {
                        Some(format!(
                            "{}{}/{}",
                            crate::mock_drawing::ID_PREFIX,
                            p.object,
                            e.0
                        ))
                    })
                    .collect();
                Ok((json!(part::ElementIdsResult { ids }), vec![]))
            }
            part::SET_BODIES => {
                let p: part::SetBodiesParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                // the part's own material
                if p.part {
                    let part::BodyChange::Material(material) = &p.change else {
                        return Err((
                            ErrorCode::InvalidParams,
                            cad_words::Text::from(words::ONLY_A_MATERIAL_GOES_ON_THE),
                        ));
                    };
                    let Some(part) = d.tree.part.as_ref() else {
                        return Err((
                            ErrorCode::InvalidParams,
                            cad_words::Text::from(words::NO_PART),
                        ));
                    };
                    if part.material == *material {
                        return Ok((json!(d.tree()), vec![]));
                    }
                    let before = d.step();
                    if let Some(part) = &mut d.tree.part {
                        part.material = material.clone();
                        // one that varies: the configuration showing's
                        d.configs.bodies_changed(part);
                    }
                    // the app's name for it where it gives one
                    let step = match (&p.step, material) {
                        (Some(s), _) => s.as_str().to_owned(),
                        (None, Some(m)) => format!("Apply {m}"),
                        (None, None) => "Remove Material".to_owned(),
                    };
                    d.end_step(before, &step);
                    return Ok((json!(d.tree()), vec![]));
                }
                let names = d
                    .tree
                    .part
                    .as_ref()
                    .map(|part| p.bodies.iter().find(|b| part.body(b).is_none()).cloned());
                match names {
                    None => {
                        return Err((
                            ErrorCode::InvalidParams,
                            cad_words::Text::from(words::NO_PART),
                        ));
                    }
                    Some(Some(missing)) => {
                        return Err((
                            ErrorCode::ObjectNotFound,
                            cad_words::Text::verbatim(missing.to_string()),
                        ));
                    }
                    Some(None) => {}
                }
                let before = d.step();
                // a body's own name is its feature's (the mock's bodies are
                // their features' objects)
                let mut labels: BTreeMap<ObjectName, String> = d
                    .tree
                    .objects
                    .iter()
                    .map(|(n, o)| (n.clone(), o.label.clone()))
                    .collect();
                for f in d.tree.part.iter().flat_map(|p| &p.features) {
                    labels.insert(f.name.clone(), f.label.clone());
                }
                // the app's name for it, else as the kernel names them
                // (handlers/part.py)
                let step = match &p.change {
                    _ if p.step.is_some() => p.step.clone().map(String::from).unwrap_or_default(),
                    part::BodyChange::Label(_) => "Rename Body".to_owned(),
                    part::BodyChange::Material(Some(m))
                    | part::BodyChange::Finish(Some(m))
                    | part::BodyChange::Look {
                        material: Some(m), ..
                    } => {
                        format!("Apply {m}")
                    }
                    part::BodyChange::Material(None)
                    | part::BodyChange::Look { material: None, .. } => "Remove Material".to_owned(),
                    part::BodyChange::Finish(None) => "Apply Raw".to_owned(),
                    part::BodyChange::Mass(m) if m.is_some_and(|m| !m.is_empty()) => {
                        "Override Mass".to_owned()
                    }
                    part::BodyChange::Mass(_) => "Remove Mass Override".to_owned(),
                };
                if let Some(part) = &mut d.tree.part {
                    for b in part
                        .bodies
                        .iter_mut()
                        .filter(|b| p.bodies.contains(&b.name))
                    {
                        match &p.change {
                            part::BodyChange::Label(l) => {
                                b.label = l
                                    .clone()
                                    .filter(|l| !l.trim().is_empty())
                                    .or_else(|| labels.get(&b.name).cloned())
                                    .unwrap_or_else(|| b.name.to_string());
                            }
                            part::BodyChange::Material(m) => b.material = m.clone(),
                            part::BodyChange::Finish(f) => b.finish = f.clone(),
                            part::BodyChange::Look { material, finish } => {
                                b.material = material.clone();
                                b.finish = finish.clone();
                            }
                            part::BodyChange::Mass(m) => b.mass = m.and_then(|m| m.some()),
                        }
                    }
                    // one whose material varies: the configuration showing's
                    d.configs.bodies_changed(part);
                }
                d.end_step(before, &step);
                Ok((json!(d.tree()), vec![]))
            }
            part::LIBRARY_STEP => {
                let p: part::LibraryStepParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                if d.tree.part.is_none() && d.tree.assembly.is_none() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::NO_PART),
                    ));
                }
                let before = d.step();
                // an assembly's display states
                if let Some(a) = &mut d.tree.assembly {
                    a.library_step = Some(p.step);
                }
                if let Some(part) = &mut d.tree.part {
                    part.library_step = Some(p.step);
                    for r in &p.renames {
                        for b in &mut part.bodies {
                            let slot = match r.kind {
                                LookKind::Material => &mut b.material,
                                LookKind::Finish => &mut b.finish,
                            };
                            if slot.as_deref() == Some(r.from.as_str()) {
                                *slot = r.to.clone();
                            }
                        }
                    }
                }
                // each configuration's material too
                for r in p.renames.iter().filter(|r| r.kind == LookKind::Material) {
                    for c in &mut d.configs.list {
                        c.materials
                            .values_mut()
                            .filter(|m| m.as_deref() == Some(r.from.as_str()))
                            .for_each(|m| *m = r.to.clone());
                    }
                }
                d.end_step(before, p.name.as_str());
                Ok((json!(d.tree()), vec![]))
            }
            variable::SET | variable::RENAME | variable::DELETE => self.variables(method, params),
            m if m == configuration::TABLE => {
                let p: configuration::TableParams =
                    serde_json::from_value(params).map_err(|e| {
                        (
                            ErrorCode::InvalidParams,
                            cad_words::Text::verbatim(e.to_string()),
                        )
                    })?;
                let d = self.doc_mut(p.doc)?;
                // an assembly's: its variables, components and mates as the
                // part the rules read, and which configuration each
                // component's part is
                if let Some(a) = &d.tree.assembly {
                    let proxy = crate::mock_configurations::proxy(a);
                    let mut table = crate::mock_configurations::table(&d.configs, &proxy, p)
                        .map_err(|e| (ErrorCode::InvalidParams, e))?;
                    // as its parts stand (`parts_again`)
                    table.statuses = table
                        .configurations
                        .iter()
                        .map(|id| {
                            a.configurations
                                .iter()
                                .find(|c| c.id == *id)
                                .and_then(|c| c.status)
                                .unwrap_or(cad_core::document::ConfigurationStatus::OutOfDate)
                        })
                        .collect();
                    table.uses =
                        crate::mock_configurations::use_rows(&d.configs, a, &table.configurations);
                    return Ok((json!(table), vec![]));
                }
                let part = d.tree.part.as_ref().ok_or((
                    ErrorCode::InvalidParams,
                    cad_words::Text::from(words::THE_DOCUMENT_HAS_NO_PART),
                ))?;
                let table = crate::mock_configurations::table(&d.configs, part, p)
                    .map_err(|e| (ErrorCode::InvalidParams, e))?;
                Ok((json!(table), vec![]))
            }
            // nothing of the document changes: no undo step
            m if m == configuration::BUILD => {
                let p: configuration::IdParams = serde_json::from_value(params).map_err(|e| {
                    (
                        ErrorCode::InvalidParams,
                        cad_words::Text::verbatim(e.to_string()),
                    )
                })?;
                let d = self.doc_mut(p.doc)?;
                if d.tree.assembly.is_some() {
                    self.build_used(p.doc, p.id);
                    let d = self.doc_mut(p.doc)?;
                    return Ok((json!(d.tree()), vec![]));
                }
                d.configs.built.insert(p.id);
                if let Some(part) = d.tree.part.as_mut() {
                    d.configs.sync(part);
                }
                Ok((json!(d.tree()), vec![]))
            }
            // the mock builds nothing: every configuration is its cube, each
            // body with its material there
            m if m == configuration::MESH => {
                let p: configuration::MeshParams = serde_json::from_value(params).map_err(|e| {
                    (
                        ErrorCode::InvalidParams,
                        cad_words::Text::verbatim(e.to_string()),
                    )
                })?;
                if p.linear_deflection <= 0.0 || !p.linear_deflection.is_finite() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::A_MESH_NEEDS_A_DEFLECTION_OVER),
                    ));
                }
                let d = self.doc(p.doc)?;
                let bodies = match (&d.tree.assembly, &d.tree.part) {
                    (Some(a), _) => d.configs.component_bodies(a, p.id),
                    (None, Some(part)) => d.configs.mesh_bodies(part, p.id),
                    (None, None) => Err(words::THE_DOCUMENT_HAS_NO_PART.into()),
                }
                .map_err(|e| (ErrorCode::InvalidParams, e))?;
                let (value, attachments) = cube_tessellation(10.0);
                let mut mesh: shape::TessellateResult =
                    serde_json::from_value(value).map_err(|e| {
                        (
                            ErrorCode::KernelError,
                            cad_words::Text::verbatim(e.to_string()),
                        )
                    })?;
                // the cube is the first body's, as the part's mesh names it
                for f in &mut mesh.faces {
                    f.body = bodies.first().map(|b| b.id.clone());
                }
                Ok((
                    json!(configuration::MeshResult {
                        mesh,
                        bodies,
                        lines: Default::default(),
                    }),
                    attachments,
                ))
            }
            // the mock builds nothing: every configuration bakes, a stand-in
            // written where the file was asked for
            m if m == configuration::BAKE => {
                let p: configuration::BakeParams = serde_json::from_value(params).map_err(|e| {
                    (
                        ErrorCode::InvalidParams,
                        cad_words::Text::verbatim(e.to_string()),
                    )
                })?;
                let d = self.doc_mut(p.doc)?;
                if d.tree.assembly.is_some() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::AN_ASSEMBLY_BUILDS_NOTHING_ITS_PARTS_2),
                    ));
                }
                if !d.configs.list.iter().any(|c| c.id == p.id) {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::THAT_CONFIGURATION_IS_NO_LONGER_IN),
                    ));
                }
                d.configs.built.insert(p.id);
                if let Some(part) = d.tree.part.as_mut() {
                    d.configs.sync(part);
                }
                let bodies = d.tree.part.as_ref().map_or(0, |p| p.bodies.len()) as u32;
                std::fs::write(&p.path, format!("mock baked {}", p.id.0)).map_err(|e| {
                    (
                        ErrorCode::KernelError,
                        cad_words::Text::verbatim(e.to_string()),
                    )
                })?;
                Ok((
                    json!(configuration::BakeResult {
                        failures: vec![],
                        bodies,
                    }),
                    vec![],
                ))
            }
            m if m.starts_with("configuration.") => self.configurations(method, params),
            m if m.starts_with("property.") => self.properties(method, params),
            shape::TESSELLATE => {
                let p: shape::TessellateParams = serde_json::from_value(params).map_err(bad)?;
                let whole = self.tessellate(&p)?;
                // asked with what the client has: as pieces
                Ok(match &p.have {
                    Some(have) => crate::mock_meshes::pieces(whole, have),
                    None => whole,
                })
            }
            sketch::CREATE => {
                let p: sketch::CreateParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let placement = support_placement(&d.tree, &p.support);
                if d.tree.part.is_none() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::THE_DOCUMENT_HAS_NO_PART),
                    ));
                }
                let before = d.step();
                d.next_object += 1;
                let label = p
                    .label
                    .unwrap_or_else(|| format!("Sketch{}", d.next_object));
                // FreeCAD derives the internal name from the label.
                let mut name = ObjectName(label.clone());
                while d.tree.objects.contains_key(&name) {
                    name = ObjectName(format!("{}{:03}", label, d.next_object));
                    d.next_object += 1;
                }
                let in_space = matches!(p.support, sketch::SketchSupport::Space);
                d.sketches.insert(
                    name.clone(),
                    SketchState {
                        space: in_space.then(Default::default),
                        ..SketchState::default()
                    },
                );
                d.placements.insert(name.clone(), placement);
                d.tree.objects.insert(
                    name.clone(),
                    ObjectSummary {
                        name: name.clone(),
                        label: label.clone(),
                        kind: FeatureKind::Sketch,
                        visible: true,
                        status: ObjectStatus::Ok,
                        feature: Some(name.clone()),
                        shape: false,
                    },
                );
                // what it is placed on, when a feature made it: a face of
                // an Import's body, a plane feature
                let on = match &p.support {
                    sketch::SketchSupport::Face { object, .. } => maker(&d.tree, object),
                    sketch::SketchSupport::BasePlane { .. } | sketch::SketchSupport::Space => None,
                };
                if let Some(part) = &mut d.tree.part {
                    // At the rollback bar, the tip, where the kernel puts it.
                    let at = part.rollback_index();
                    part.tip = Some(name.clone());
                    part.features.insert(
                        at,
                        Feature {
                            uses: on.into_iter().collect(),
                            name: name.clone(),
                            label,
                            kind: FeatureKind::Sketch,
                            status: ObjectStatus::Ok,
                            suppressed: false,
                            visible: true,
                            children: vec![],
                            bodies: vec![],
                        },
                    );
                }
                d.end_step(before, "New Sketch");
                Ok((
                    json!(sketch::CreateResult {
                        sketch: name,
                        state: SketchState {
                            space: in_space.then(Default::default),
                            ..SketchState::default()
                        },
                        placement,
                    }),
                    vec![],
                ))
            }
            sketch::SET_SUPPORT => {
                let p: sketch::SetSupportParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let state = d.sketches.get(&p.sketch).cloned().ok_or((
                    ErrorCode::ObjectNotFound,
                    cad_words::Text::verbatim(p.sketch.to_string()),
                ))?;
                // a plane made after it: refused, as the kernel does
                let on = match &p.support {
                    sketch::SketchSupport::Face { object, .. } => maker(&d.tree, object),
                    sketch::SketchSupport::BasePlane { .. } | sketch::SketchSupport::Space => None,
                };
                if let (Some(on), Some(part)) = (&on, &d.tree.part) {
                    let at = |n: &ObjectName| part.features.iter().position(|f| &f.name == n);
                    if at(on) > at(&p.sketch) {
                        let label = d
                            .tree
                            .objects
                            .get(&p.sketch)
                            .map_or(p.sketch.to_string(), |o| o.label.clone());
                        return Err((
                            ErrorCode::InvalidParams,
                            words::that_is_made_after_label_pick(&label),
                        ));
                    }
                }
                let placement = support_placement(&d.tree, &p.support);
                let before = d.step();
                d.placements.insert(p.sketch.clone(), placement);
                if let Some(f) = d
                    .tree
                    .part
                    .as_mut()
                    .and_then(|part| part.features.iter_mut().find(|f| f.name == p.sketch))
                {
                    f.uses = on.into_iter().collect();
                }
                d.end_step(before, "Edit Sketch Plane");
                Ok((json!(sketch::GetResult { state, placement }), vec![]))
            }
            sketch::GET => {
                let p: sketch::SketchParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc(p.doc)?;
                let state = d.sketches.get(&p.sketch).ok_or((
                    ErrorCode::ObjectNotFound,
                    cad_words::Text::verbatim(p.sketch.to_string()),
                ))?;
                let placement = d
                    .placements
                    .get(&p.sketch)
                    .copied()
                    .unwrap_or_else(xy_placement);
                Ok((
                    json!(sketch::GetResult {
                        state: state.clone(),
                        placement,
                    }),
                    vec![],
                ))
            }
            sketch::STATES => {
                // a key is what the sketch holds: the same state, the same key
                let p: sketch::StatesParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc(p.doc)?;
                let have: BTreeSet<&String> = p.have.iter().collect();
                let sketches = d
                    .sketches
                    .iter()
                    .map(|(name, state)| {
                        let placement =
                            d.placements.get(name).copied().unwrap_or_else(xy_placement);
                        let key = mock_sketch_key(name, state, &placement);
                        let fresh = !have.contains(&key);
                        sketch::SketchEntry {
                            sketch: name.clone(),
                            key,
                            state: fresh.then(|| state.clone()),
                            placement: fresh.then_some(placement),
                        }
                    })
                    .collect();
                Ok((json!(sketch::StatesResult { sketches }), vec![]))
            }
            sketch::APPLY => {
                // `scope` says what is built after it, and nothing is here
                let p: sketch::ApplyParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                if !d.sketches.contains_key(&p.sketch) {
                    return Err((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(p.sketch.to_string()),
                    ));
                }
                let mut state = d.sketches[&p.sketch].clone();
                let mut new_geometry = Vec::new();
                let mut new_constraints = Vec::new();
                let mut picked = Picked::new();
                let vars = d.tree.variables().to_vec();
                let mut plane = None;
                for op in p.ops {
                    if let SketchOp::SetExpression {
                        constraint,
                        expression,
                    } = op
                    {
                        mock_variables::set_expression(&mut state, constraint, expression, &vars)
                            .map_err(|e| (ErrorCode::InvalidParams, e))?;
                        continue;
                    }
                    apply_op(
                        &mut state,
                        op,
                        &mut new_geometry,
                        &mut new_constraints,
                        &mut picked,
                        &mut plane,
                    )?;
                }
                if cad_sketch::ops::drop_unheld(
                    &mut state,
                    &mut cad_sketch::ops::NoJournal,
                    &mut new_geometry,
                    &mut new_constraints,
                ) {
                    picked.clear();
                }
                let solver = d.solvers.entry(p.sketch.clone()).or_default();
                if state.space.is_some() {
                    cad_gcs::relate_space(&mut state, &cad_gcs::NoFaces, &picked);
                } else {
                    cad_gcs::relate_with(solver, &mut state, None, &picked);
                }
                let before = d.step();
                d.sketches.insert(p.sketch.clone(), state.clone());
                d.end_step(before, p.name.as_str());
                Ok((
                    json!(sketch::ApplyResult {
                        state,
                        new_geometry,
                        new_constraints,
                    }),
                    vec![],
                ))
            }
            sketch::MOVE_POINT => {
                let p: sketch::MovePointParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                if !d.sketches.contains_key(&p.sketch) {
                    return Err((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(p.sketch.to_string()),
                    ));
                }
                // FreeCAD: inside an app-opened transaction a drag joins it;
                // otherwise begin..end is one "Drag" step and cancel aborts.
                let joined = d.open.is_some();
                match p.phase {
                    sketch::DragPhase::Begin if !joined => d.drag = Some(d.snapshot()),
                    sketch::DragPhase::Cancel => {
                        if let Some(before) = d.drag.take() {
                            d.restore(before);
                        }
                        return Ok((json!(d.sketches[&p.sketch]), vec![]));
                    }
                    _ => {}
                }
                let state = d.sketches.get_mut(&p.sketch).ok_or((
                    ErrorCode::ObjectNotFound,
                    cad_words::Text::verbatim(p.sketch.to_string()),
                ))?;
                // a projected copy's free end slides along what it is a copy
                // of, as the engine's does
                if p.phase == sketch::DragPhase::Begin {
                    cad_sketch::held::free(
                        state,
                        cad_protocol::sketch::GeoRef {
                            geo: p.geo,
                            pos: p.pos,
                        },
                    );
                }
                let solver = d.solvers.entry(p.sketch.clone()).or_default();
                if p.phase == sketch::DragPhase::Begin {
                    solver.let_go();
                }
                if state.space.is_some() {
                    let here = cad_protocol::sketch::GeoRef {
                        geo: p.geo,
                        pos: p.pos,
                    };
                    let z = cad_gcs::point_now(state, here).map_or(0.0, |q| q[2]);
                    let to = p.to3.unwrap_or([p.to[0], p.to[1], z]);
                    let none = cad_gcs::NoFaces;
                    cad_gcs::drag_space(solver, state, &none, p.geo, p.pos, to, &p.along);
                } else {
                    cad_gcs::drag_with(solver, state, p.geo, p.pos, p.to, &p.along, None);
                    if p.phase == sketch::DragPhase::End {
                        // a step keeps the verdict; the end counts again, as
                        // FreeCAD's rebuild does
                        cad_gcs::solve_with(solver, state, None);
                    }
                }
                let state = state.clone();
                if p.phase == sketch::DragPhase::End {
                    if let Some(before) = d.drag.take() {
                        d.end_step(Some(before), "Drag");
                    } else {
                        d.tree.modified = true;
                    }
                }
                Ok((json!(state), vec![]))
            }
            sketch::SOLVE => {
                let p: sketch::SketchParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let state = d.sketches.get(&p.sketch).ok_or((
                    ErrorCode::ObjectNotFound,
                    cad_words::Text::verbatim(p.sketch.to_string()),
                ))?;
                let mut state = state.clone();
                let solver = d.solvers.entry(p.sketch.clone()).or_default();
                cad_gcs::solve_with(solver, &mut state, None);
                Ok((json!(state.solve), vec![]))
            }
            sketch::SOLVE_STATE => {
                let p: sketch::SolveStateParams = serde_json::from_value(params).map_err(bad)?;
                Ok((json!(solve_state(p)?), vec![]))
            }
            // Solids need a geometry kernel; the mock has none,
            // so nothing lies under a sketch.
            sketch::UNDERLAY => {
                let p: sketch::UnderlayParams = serde_json::from_value(params).map_err(bad)?;
                self.doc(p.doc)?.sketches.get(&p.sketch).ok_or((
                    ErrorCode::ObjectNotFound,
                    cad_words::Text::verbatim(p.sketch.to_string()),
                ))?;
                Ok((json!(sketch::UnderlayResult::default()), vec![]))
            }
            shape::MEASURE => Err((
                ErrorCode::NotImplemented,
                cad_words::Text::from(words::MEASURING_NEEDS_A_REAL_ENGINE_THE),
            )),
            // a template file is the engine's
            sketch::READ_TEMPLATE => Err((
                ErrorCode::NotImplemented,
                cad_words::Text::from(words::READING_A_SKETCH_ENTITY_TEMPLATE_NEEDS),
            )),
            sketch::SAVE_TEMPLATE => Err((
                ErrorCode::NotImplemented,
                cad_words::Text::from(words::SAVING_A_SKETCH_ENTITY_TEMPLATE_NEEDS),
            )),
            sketch::PART_TEMPLATE
            | sketch::KEEP_TEMPLATE
            | sketch::RENAME_TEMPLATE
            | sketch::DELETE_TEMPLATE
            | sketch::HELD_TEMPLATE
            | sketch::UPDATE_COPIES
            | sketch::TAKE_TEMPLATE
            | sketch::WRITE_TEMPLATE => Err((
                ErrorCode::NotImplemented,
                cad_words::Text::from(words::TEMPLATES_KEPT_IN_A_PART_NEED),
            )),
            shape::EDGE_RUN | shape::RELATED => Err((
                ErrorCode::NotImplemented,
                cad_words::Text::from(words::THE_MOCK_KERNEL_HAS_NO_SOLIDS),
            )),
            // where planes, axes and points are; elements of solids it
            // has none of
            shape::LOCATE => {
                let p: shape::LocateParams = serde_json::from_value(params).map_err(bad)?;
                let part = self.doc(p.doc)?.tree.part.as_ref();
                let places: Vec<shape::Place> = p.refs.iter().map(|r| locate(part, r)).collect();
                Ok((json!(shape::LocateResult { places }), vec![]))
            }
            // Delete Body builds nothing: the mock answers it,
            // by its call too
            feature::CREATE | feature::UPDATE | feature::GET
                if crate::mock_delete_body::asks(method, &params, |id| {
                    self.doc(id).ok().map(|d| &d.tree)
                }) =>
            {
                let doc: DocId = serde_json::from_value(params["doc"].clone()).map_err(bad)?;
                let d = self.doc_mut(doc)?;
                let before = d.step();
                let (answer, changed) = d.deletes.answer(method, params, &mut d.tree)?;
                if changed {
                    d.end_step(before, "Delete Body");
                }
                Ok((answer, vec![]))
            }
            // an Import makes a box a part of its file (mock_import); the
            // other tools build solids, which the mock does not
            feature::CREATE => {
                let p: feature::CreateParams = serde_json::from_value(params).map_err(bad)?;
                if p.call.tool != cad_tools::IMPORT.id {
                    return Err(no_solids());
                }
                let asked = imp::asked_of(&p.call, None).ok_or((
                    ErrorCode::InvalidParams,
                    cad_words::Text::from(words::PICK_THE_FILE_TO_IMPORT),
                ))?;
                let d = self.docs.get_mut(&p.doc).ok_or((
                    ErrorCode::DocumentNotFound,
                    cad_words::Text::verbatim(p.doc.to_string()),
                ))?;
                let before = d.step();
                let lead = imp::create(d, &p, asked, &mut self.events)?;
                d.deletes.settle(&mut d.tree);
                d.end_step(before, "Import");
                Ok((json!(import_result(d, &lead, None)), vec![]))
            }
            feature::UPDATE => {
                let p: feature::UpdateParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.docs.get_mut(&p.doc).ok_or((
                    ErrorCode::DocumentNotFound,
                    cad_words::Text::verbatim(p.doc.to_string()),
                ))?;
                if !d.imports.contains_key(&p.feature) {
                    return Err(no_solids());
                }
                let before = d.step();
                let updated = imp::update(d, &p, &mut self.events)?;
                d.deletes.settle(&mut d.tree);
                d.end_step(before, "Import");
                Ok((json!(import_result(d, &p.feature, updated)), vec![]))
            }
            feature::GET => {
                let p: feature::GetParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc(p.doc)?;
                imp::get(d, &p.feature)
                    .map(|r| (json!(r), vec![]))
                    .ok_or_else(no_solids)
            }
            feature::SET_TIP => {
                let p: feature::SetTipParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                let before = d.step();
                let objects = &d.tree.objects;
                let part = d.tree.part.as_mut().ok_or((
                    ErrorCode::InvalidParams,
                    cad_words::Text::from(words::THE_DOCUMENT_HAS_NO_PART),
                ))?;
                if let Some(f) = &p.feature
                    && !part.features.iter().any(|x| &x.name == f)
                {
                    return Err((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(f.to_string()),
                    ));
                }
                absorb_again(part);
                part.tip = match (p.feature, p.before) {
                    (Some(f), true) => let_sketches_loose(part, objects, &f),
                    (None, true) => {
                        return Err((
                            ErrorCode::InvalidParams,
                            cad_words::Text::from(words::BEFORE_WHICH_FEATURE),
                        ));
                    }
                    (tip, false) => tip,
                };
                imp::refresh(d);
                d.deletes.settle(&mut d.tree);
                d.end_step(before, "Roll Back");
                Ok((json!(d.tree()), vec![]))
            }
            // Suppress and Unsuppress: the rows' own
            // flags, one undo step; put back, what one went with comes
            // back too, as the engine puts it back
            feature::SUPPRESS => {
                let p: feature::SuppressParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                d.refuse_if_open("suppress a feature")?;
                if p.features.is_empty() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::WHICH_FEATURES),
                    ));
                }
                let shown = d.tree();
                let part = shown.part.as_ref().ok_or((
                    ErrorCode::InvalidParams,
                    cad_words::Text::from(words::THE_DOCUMENT_HAS_NO_PART),
                ))?;
                let row = |n: &ObjectName| part.features.iter().find(|f| &f.name == n);
                for n in &p.features {
                    if row(n).is_none() {
                        return Err((ErrorCode::InvalidParams, words::n_is_no_feature_of_the(n)));
                    }
                }
                let own = |n: &ObjectName| {
                    d.tree
                        .part
                        .as_ref()
                        .and_then(|raw| raw.features.iter().find(|f| &f.name == n))
                        .is_some_and(|f| f.suppressed)
                };
                let left_here = d.configs.left_out_here();
                let changes = p.features.iter().any(|n| {
                    if p.suppressed {
                        !own(n) && !left_here.contains(n)
                    } else {
                        row(n).is_some_and(|f| f.suppressed)
                    }
                });
                if !changes {
                    return Ok((json!(shown), vec![]));
                }
                let verb = if p.suppressed {
                    "Suppress"
                } else {
                    "Unsuppress"
                };
                let name = match p.features.as_slice() {
                    [one] => format!("{verb} {}", row(one).map_or("", |f| f.label.as_str())),
                    many => format!("{verb} {} Features", many.len()),
                };
                let before = d.step();
                let mut todo = p.features.clone();
                for _ in 0..=d.tree.objects.len() {
                    // always in the configuration showing,
                    // as the engine's `Model::suppress_here`
                    let own: Vec<ObjectName> = d
                        .tree
                        .part
                        .as_ref()
                        .map(|raw| {
                            raw.features
                                .iter()
                                .filter(|f| todo.contains(&f.name) && f.suppressed)
                                .map(|f| f.name.clone())
                                .collect()
                        })
                        .unwrap_or_default();
                    let here = d.configs.suppress_here(&todo, p.suppressed, &own);
                    if let Some(raw) = d.tree.part.as_mut() {
                        for f in raw.features.iter_mut().filter(|f| todo.contains(&f.name)) {
                            if !here {
                                f.suppressed = p.suppressed;
                            } else if !p.suppressed {
                                f.suppressed = false;
                            }
                        }
                    }
                    if p.suppressed {
                        break;
                    }
                    let now = d.tree();
                    let with: Vec<ObjectName> = p
                        .features
                        .iter()
                        .filter_map(|n| now.objects.get(n))
                        .filter_map(|o| o.status.suppressed_with().cloned())
                        .collect();
                    if with.is_empty() {
                        break;
                    }
                    todo = with;
                }
                d.end_step(before, &name);
                Ok((json!(d.tree()), vec![]))
            }
            // a row dragged in the tree: as FreeCAD's
            // adapter refuses one, by what each uses and the bar; the mock
            // builds nothing, so nothing it passes can fail
            feature::MOVE => {
                let p: feature::MoveParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc_mut(p.doc)?;
                d.refuse_if_open("move a feature")?;
                let shown = d.tree();
                let part = shown.part.as_ref().ok_or((
                    ErrorCode::InvalidParams,
                    cad_words::Text::from(words::THE_DOCUMENT_HAS_NO_PART),
                ))?;
                let at = |n: &ObjectName| part.features.iter().position(|f| &f.name == n);
                let Some(from) = at(&p.feature) else {
                    return Err((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(p.feature.to_string()),
                    ));
                };
                // a run from it through another moves together (a folder)
                let last = p.through.clone().unwrap_or_else(|| p.feature.clone());
                let Some(to) = at(&last) else {
                    return Err((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(last.to_string()),
                    ));
                };
                let slot = match &p.after {
                    None => 0,
                    Some(a) => {
                        at(a).ok_or((
                            ErrorCode::ObjectNotFound,
                            cad_words::Text::verbatim(a.to_string()),
                        ))? + 1
                    }
                };
                match part.move_run_to(&p.feature, &last, slot) {
                    cad_core::document::MoveTo::Stays => return Ok((json!(shown), vec![])),
                    cad_core::document::MoveTo::Refused(why) => {
                        return Err((ErrorCode::InvalidParams, why));
                    }
                    cad_core::document::MoveTo::After(_) => {}
                }
                let label = if to > from {
                    format!("{} Features", to + 1 - from)
                } else {
                    part.features[from].label.clone()
                };
                let before = d.step();
                let Some(moved) = d
                    .tree
                    .part
                    .as_ref()
                    .and_then(|raw| raw.moved_run(&p.feature, &last, p.after.as_ref()))
                else {
                    return Err((
                        ErrorCode::ObjectNotFound,
                        cad_words::Text::verbatim(p.feature.to_string()),
                    ));
                };
                if let Some(raw) = d.tree.part.as_mut() {
                    raw.features = moved.features;
                    raw.tip = moved.tip;
                    // the app's step that goes with it
                    if p.library_step.is_some() {
                        raw.library_step = p.library_step;
                    }
                }
                imp::refresh(d);
                d.deletes.settle(&mut d.tree);
                d.end_step(before, &format!("Reorder {label}"));
                Ok((json!(d.tree()), vec![]))
            }
            part::RESULT => self.part_result(params),
            m if m.starts_with("assembly.") => self.assembly(m, params),
            drawing::PART_HELD => {
                let p: cad_protocol::assembly::PartHeldParams =
                    serde_json::from_value(params).map_err(bad)?;
                self.doc(p.doc)?;
                // each configuration of it held apart
                let versions = held_key(&p.path, &p.uid)
                    .map(|k| match p.configuration {
                        Some(c) => format!("{k}#{}", c.0),
                        None => k,
                    })
                    .and_then(|k| self.drawing_parts.get(&(p.doc, k)).cloned())
                    .unwrap_or_default();
                Ok((
                    json!(cad_protocol::assembly::PartHeldResult {
                        versions,
                        uses: vec![],
                        // the mock builds no sheet metal
                        sheets: vec![],
                        sets: vec![],
                        flexible: false,
                    }),
                    vec![],
                ))
            }
            drawing::PART_RESULT => {
                let p: cad_protocol::assembly::PartResultParams =
                    serde_json::from_value(params).map_err(bad)?;
                self.doc(p.doc)?;
                // by its file and by its uid, as a request may name either
                let versions: Vec<String> =
                    p.result.bodies.iter().map(|b| b.version.clone()).collect();
                for k in [
                    p.result.path.as_ref().map(|p| p.display().to_string()),
                    p.result.uid.clone(),
                ]
                .into_iter()
                .flatten()
                {
                    let k = match p.result.configuration {
                        Some(c) => format!("{k}#{}", c.0),
                        None => k,
                    };
                    self.drawing_parts.insert((p.doc, k), versions.clone());
                }
                Ok((json!(null), vec![]))
            }
            // its file read: the mock reads no file, and keeps what it held;
            // a part with no file goes
            drawing::PART_CLOSED => {
                let p: cad_protocol::assembly::PartHeldParams =
                    serde_json::from_value(params).map_err(bad)?;
                self.doc(p.doc)?;
                if p.path.is_none()
                    && let Some(k) = held_key(&None, &p.uid)
                {
                    self.drawing_parts.remove(&(p.doc, k));
                }
                Ok((json!(null), vec![]))
            }
            drawing::PROJECT => {
                let p: drawing::ProjectParams = serde_json::from_value(params).map_err(bad)?;
                // the mock builds no sheet metal, so it lays nothing flat
                if p.flat.is_some() {
                    return Err((
                        ErrorCode::KernelError,
                        cad_words::Text::from(words::THE_MOCK_KERNEL_LAYS_NO_SHEET),
                    ));
                }
                // a part a drawing's document holds: the recording, as for any
                if let Some(part) = &p.part {
                    self.drawing_holds(p.doc, part)?;
                    return Ok((
                        json!(mock_drawing::answer(mock_drawing::project(&p), &p)),
                        vec![],
                    ));
                }
                // an assembly's view: its components' wireframe
                let d = self.doc(p.doc)?;
                if d.tree.assembly.as_ref().is_some_and(|a| a.name == p.object) {
                    let (edges, vertices) =
                        asm::placed_wire(d, &p.hide, &p.only, p.state.as_ref(), &p.moves);
                    let r = mock_drawing::project_assembly(&edges, &vertices, &p);
                    return Ok((json!(mock_drawing::answer(r, &p)), vec![]));
                }
                self.object_exists(p.doc, &p.object)?;
                Ok((
                    json!(mock_drawing::answer(mock_drawing::project(&p), &p)),
                    vec![],
                ))
            }
            drawing::REFERENCE_ADD => {
                let p: drawing::ReferenceAddParams = serde_json::from_value(params).map_err(bad)?;
                // it lays nothing flat, so nothing on a flat is referenced
                if p.flat.is_some() {
                    return Err((
                        ErrorCode::KernelError,
                        cad_words::Text::from(words::THE_MOCK_KERNEL_LAYS_NO_SHEET),
                    ));
                }
                match &p.part {
                    Some(part) => self.drawing_holds(p.doc, part)?,
                    None => self.object_exists(p.doc, &p.object)?,
                }
                if p.holder.is_empty() {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::A_HOLDER_NEEDS_A_NAME),
                    ));
                }
                // an assembly's lines, through their component:
                // a reference names the component and its element, as an id does
                if let Some(component) = &p.component {
                    let d = self.doc(p.doc)?;
                    let refs = p
                        .elements
                        .iter()
                        .map(|e| {
                            asm::component_element(d, component, e)
                                .map(|_| drawing::through_component(component, e.as_str()))
                                .ok_or_else(|| {
                                    (
                                        ErrorCode::InvalidParams,
                                        words::that_is_no_longer_on_the(that(&e.0)),
                                    )
                                })
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    return Ok((
                        json!(drawing::ReferenceAddResult {
                            refs,
                            written: false
                        }),
                        vec![],
                    ));
                }
                known_elements(&p.elements)?;
                let d = self.doc_mut(p.doc)?;
                let refs = d.drawing_refs.add(&p.holder, &p.object, &p.elements);
                // nothing of a drawing in the part
                Ok((
                    json!(drawing::ReferenceAddResult {
                        refs,
                        written: false
                    }),
                    vec![],
                ))
            }
            drawing::REFERENCE_RESOLVE => {
                let p: drawing::ReferencesParams = serde_json::from_value(params).map_err(bad)?;
                let d = self.doc(p.doc)?;
                let mut results = d.drawing_refs.resolve(&p.refs);
                // through a component: where the assembly's view draws it
                for r in &mut results {
                    if let Some((component, element)) = drawing::component_of(&r.reference) {
                        let element = ElementName(element.into());
                        let found = asm::component_element(d, &component, &element);
                        r.state = if found.is_some() {
                            drawing::RefState::Ok
                        } else {
                            drawing::RefState::Lost
                        };
                        r.element = found.is_some().then_some(element);
                        r.geometry = found;
                    }
                }
                Ok((json!(drawing::ResolveResult { results }), vec![]))
            }
            drawing::REFERENCE_REBIND => {
                let p: drawing::RebindParams = serde_json::from_value(params).map_err(bad)?;
                known_elements(std::slice::from_ref(&p.element))?;
                if !self
                    .doc_mut(p.doc)?
                    .drawing_refs
                    .rebind(&p.reference, &p.element)
                {
                    return Err((
                        ErrorCode::InvalidParams,
                        cad_words::Text::from(words::THAT_REFERENCE_IS_GONE_ATTACH_IT),
                    ));
                }
                Ok((json!(null), vec![]))
            }
            drawing::REFERENCE_REMOVE => {
                let p: drawing::ReferencesParams = serde_json::from_value(params).map_err(bad)?;
                self.doc_mut(p.doc)?.drawing_refs.remove(&p.refs);
                Ok((json!(null), vec![]))
            }
            // The geometry tests are the engine's; the mock's
            // bodies are made up, so it has nothing they could hold it to
            cad_protocol::geometry::GEOMETRY => Err((
                ErrorCode::NotImplemented,
                cad_words::Text::from(words::THE_MOCK_KERNEL_BUILDS_NO_GEOMETRY),
            )),
            // Every mock body is the same cube in the same
            // place, which is no overlap to speak of; nor a cut through a
            // solid
            evaluate::INTERFERENCES | evaluate::INTERFERENCE_MESH | evaluate::SECTION_FACES => {
                Err((
                    ErrorCode::NotImplemented,
                    cad_words::Text::from(words::THE_MOCK_KERNEL_HAS_NO_SOLIDS_2),
                ))
            }
            // The mock builds nothing, so each feature
            // takes no time
            evaluate::PERFORMANCE => {
                let p: evaluate::PerformanceParams = serde_json::from_value(params).map_err(bad)?;
                let tree = &self.doc(p.doc)?.tree;
                let objects = tree
                    .part
                    .iter()
                    .flat_map(|part| &part.features)
                    .map(|f| evaluate::ObjectTime {
                        object: f.name.clone(),
                        label: f.label.clone(),
                        seconds: 0.0,
                        failed: false,
                    })
                    .collect();
                let r = evaluate::PerformanceResult {
                    total: 0.0,
                    objects,
                };
                Ok((json!(r), vec![]))
            }
            // Every mock body is its cube
            evaluate::MASS_PROPERTIES => {
                let p: evaluate::MassPropertiesParams =
                    serde_json::from_value(params).map_err(bad)?;
                let tree = &self.doc(p.doc)?.tree;
                Ok((
                    json!(crate::mock_evaluate::mass_properties(tree, &p)),
                    vec![],
                ))
            }
            // The surface showcase's wing, from its planform
            evaluate::SECTIONS => {
                let p: evaluate::SectionsParams = serde_json::from_value(params).map_err(bad)?;
                let tree = &self.doc(p.doc)?.tree;
                crate::mock_evaluate::sections(tree, &p)
                    .map(|r| (json!(r), vec![]))
                    .map_err(|e| (ErrorCode::InvalidParams, e))
            }
            evaluate::DISTANCE => Err((
                ErrorCode::NotImplemented,
                cad_words::Text::from(words::MEASURING_NEEDS_A_REAL_ENGINE_THE),
            )),
            // its hello has no `algo::CAPABILITY`, so the app asks none of
            // these
            m if m.starts_with("algo.") => {
                Err((ErrorCode::NotImplemented, cad_words::Text::from(NO_SCRIPTS)))
            }
            other => Err((
                ErrorCode::MethodNotFound,
                cad_words::Text::verbatim(format!("mock kernel: {other}")),
            )),
        }
    }

    /// A shape's whole mesh, as the mock makes it.
    fn tessellate(&self, p: &shape::TessellateParams) -> DispatchResult {
        let d = self.doc(p.doc)?;
        if !d.tree.objects.contains_key(&p.object) {
            return Err((
                ErrorCode::ObjectNotFound,
                cad_words::Text::verbatim(p.object.to_string()),
            ));
        }
        // a component: its part's shape, in the part's frame
        if let Some(t) = asm::tessellate_component(d, &p.object) {
            return Ok(t);
        }
        // What a feature takes away: only a Delete
        // Body's here, the mock cutting nothing, as FreeCAD's
        // adapter refuses it for a feature that takes nothing.
        if p.part == shape::ShapePart::Removed && !d.deletes.specs.contains_key(&p.object) {
            return Err((
                ErrorCode::KernelError,
                words::object_takes_nothing_away(&p.object),
            ));
        }
        // Imports' bodies: a box each
        if let Some(t) = imp::tessellate(d, &p.object, p.part) {
            return Ok(t);
        }
        Ok(cube_tessellation(10.0))
    }

    fn doc(&self, id: DocId) -> Result<&MockDoc, (ErrorCode, cad_words::Text)> {
        self.docs.get(&id).ok_or((
            ErrorCode::DocumentNotFound,
            cad_words::Text::verbatim(id.to_string()),
        ))
    }

    /// That drawing's document `id` holds `part` (`drawing.part_result`), as
    /// the app's engine refuses what it was not sent.
    fn drawing_holds(
        &self,
        id: DocId,
        part: &drawing::HeldPart,
    ) -> Result<(), (ErrorCode, cad_words::Text)> {
        self.doc(id)?;
        let by_path = part.path.as_ref().is_some_and(|p| {
            self.drawing_parts
                .contains_key(&(id, p.display().to_string()))
        });
        let by_uid = part
            .uid
            .as_ref()
            .is_some_and(|u| self.drawing_parts.contains_key(&(id, u.clone())));
        if by_path || by_uid {
            Ok(())
        } else {
            Err((
                ErrorCode::ObjectNotFound,
                cad_words::Text::from(words::THAT_PART_HAS_NOT_REACHED_THE),
            ))
        }
    }

    fn object_exists(
        &self,
        id: DocId,
        object: &ObjectName,
    ) -> Result<(), (ErrorCode, cad_words::Text)> {
        if self.doc(id)?.tree.objects.contains_key(object) {
            Ok(())
        } else {
            Err((
                ErrorCode::ObjectNotFound,
                cad_words::Text::verbatim(object.to_string()),
            ))
        }
    }

    fn doc_mut(&mut self, id: DocId) -> Result<&mut MockDoc, (ErrorCode, cad_words::Text)> {
        self.docs.get_mut(&id).ok_or((
            ErrorCode::DocumentNotFound,
            cad_words::Text::verbatim(id.to_string()),
        ))
    }

    fn new_doc(&mut self, label: &str, path: Option<std::path::PathBuf>) -> doc::DocInfo {
        self.next_doc += 1;
        let id = DocId(self.next_doc);
        let tree = DocumentState {
            id,
            label: label.to_owned(),
            path,
            modified: false,
            part: None,
            assembly: None,
            objects: BTreeMap::new(),
            undo: vec![],
            undo_steps: vec![],
            redo: vec![],
            uid: Some(mock_files::new_uid(id)),
            template: false,
            algo: None,
        };
        let info = info_of(&tree);
        self.docs.insert(
            id,
            MockDoc {
                tree,
                ..Default::default()
            },
        );
        info
    }

    /// A part with a sketch and an extrude, enough to draw a feature tree.
    fn populate_sample(&mut self, id: DocId) {
        let Some(d) = self.docs.get_mut(&id) else {
            return;
        };
        let mut objects = BTreeMap::new();
        for (name, kind) in [
            ("Part", FeatureKind::Other("part".into())),
            ("Sketch", FeatureKind::Sketch),
            ("Pad", FeatureKind::Extrude),
        ] {
            objects.insert(
                ObjectName::from(name),
                ObjectSummary {
                    name: name.into(),
                    label: name.into(),
                    kind,
                    visible: name == "Pad",
                    status: ObjectStatus::Ok,
                    feature: (name != "Part").then(|| name.into()),
                    shape: name == "Pad",
                },
            );
        }
        d.tree.objects = objects;
        d.tree.part = Some(Part {
            axes: vec![],
            points: vec![],
            base: None,
            mode: Default::default(),
            free_curves: None,
            curves: vec![],
            library_step: None,
            name: "Part".into(),
            label: "Part".into(),
            features: vec![Feature {
                uses: vec![],
                name: "Pad".into(),
                label: "Boss-Extrude1".into(),
                kind: FeatureKind::Extrude,
                status: ObjectStatus::Ok,
                suppressed: false,
                visible: true,
                children: vec!["Sketch".into()],
                bodies: vec![],
            }],
            tip: Some("Pad".into()),
            origin: None,
            bodies: vec![Body {
                role: Default::default(),
                sheet: None,
                from: None,
                made: None,
                name: "Pad".into(),
                id: "Pad".into(),
                label: "Boss-Extrude1".into(),
                kind: BodyKind::Solid,
                visible: true,
                material: None,
                finish: None,
                mass: None,
            }],
            planes: vec![],
            variables: vec![],
            configurations: vec![],
            properties: crate::mock_configurations::Configs::default()
                .property_listing(&Part::default()),
            property_template: None,
            missing: vec![],
            body_numbers: vec![],
            body_rule: None,
            templates: vec![],
            template_copies: vec![],
            merged: vec![],
            material: None,
            material_from_part: vec![],
            configuration_materials: vec![],
            body_checks: None,
            removed: vec![],
            interface: Default::default(),
        });
        d.sketches.insert("Sketch".into(), SketchState::default());
    }
}

/// An element as a message starts with it, as the kernel's `errors.that`:
/// "That edge", never "Edge3".
fn that(element: &str) -> cad_words::Msg {
    let kind = element.trim_end_matches(|c: char| c.is_ascii_digit());
    match kind {
        "Face" => words::THAT_FACE,
        "Edge" => words::THAT_EDGE,
        "Vertex" => words::THAT_VERTEX,
        _ => words::THAT,
    }
}

/// Drawing references name elements of the recorded part (mock_drawing).
/// Where a drawing's document keeps a part: its file, else its uid.
fn held_key(path: &Option<std::path::PathBuf>, uid: &Option<String>) -> Option<String> {
    path.as_ref()
        .map(|p| p.display().to_string())
        .or_else(|| uid.clone())
}

fn known_elements(elements: &[ElementName]) -> Result<(), (ErrorCode, cad_words::Text)> {
    match elements.iter().find(|e| !mock_drawing::has_element(e)) {
        Some(e) => Err((
            ErrorCode::InvalidParams,
            // by its kind, never its number (the kernel's `errors.that`)
            words::that_is_no_longer_on_the(that(&e.0)),
        )),
        None => Ok(()),
    }
}

/// Why the mock makes, opens and runs no algorithmic part:
/// it has no script runtime and builds no solids, so a script could make
/// nothing in it. Its hello leaves out `algo::CAPABILITY`, so the app offers
/// none; a file or a call that reaches it anyway is refused with this.
const NO_SCRIPTS: cad_words::Msg = words::AN_ALGORITHMIC_PART_NEEDS_A_REAL;

/// Whether the file at `path` holds a script, as the app's engine reads one
/// (`cad_files::script_text`): plain text that is neither a package (a
/// zip) nor a STEP file. Asked only of a file that is not the mock's own,
/// whose files are JSON.
fn holds_script(path: &std::path::Path) -> bool {
    std::fs::read(path).is_ok_and(|b| {
        !b.starts_with(b"PK\x03\x04")
            && !b.starts_with(b"ISO-10303-21")
            && std::str::from_utf8(&b).is_ok()
    })
}

fn info_of(tree: &DocumentState) -> doc::DocInfo {
    doc::DocInfo {
        id: tree.id,
        label: tree.label.clone(),
        path: tree.path.clone(),
        modified: tree.modified,
        uid: tree.uid.clone(),
        // the mock opens no other program's file
        made_in: None,
        partly_read: false,
        // the mock builds as it opens, `rebuild_later` or not: nothing is
        // ever due
        rebuild: None,
        // the mock writes and reads no template file
        template: false,
        // nor an algorithmic part (`NO_SCRIPTS`)
        algorithmic: false,
    }
}

/// Adds the part with its origin planes, named as FreeCAD names an
/// App::Part's (`XY_Plane`, ..., the origin point `Origin001`: its origin
/// container is `Origin`).
fn add_part(d: &mut MockDoc, label: &str) -> ObjectName {
    let origin = PartOrigin {
        xy_plane: "XY_Plane".into(),
        xz_plane: "XZ_Plane".into(),
        yz_plane: "YZ_Plane".into(),
        point: "Origin001".into(),
    };
    let summary = |name: &ObjectName, label: &str, kind: &str| ObjectSummary {
        name: name.clone(),
        label: label.to_owned(),
        kind: FeatureKind::Other(kind.to_owned()),
        visible: true,
        status: ObjectStatus::Ok,
        feature: None,
        shape: false,
    };
    let part = ObjectName::from("Part");
    let objects = &mut d.tree.objects;
    objects.insert(part.clone(), summary(&part, label, "part"));
    objects.insert(
        origin.xy_plane.clone(),
        summary(&origin.xy_plane, "XY_Plane", "plane"),
    );
    objects.insert(
        origin.xz_plane.clone(),
        summary(&origin.xz_plane, "XZ_Plane", "plane"),
    );
    objects.insert(
        origin.yz_plane.clone(),
        summary(&origin.yz_plane, "YZ_Plane", "plane"),
    );
    objects.insert(
        origin.point.clone(),
        summary(&origin.point, "Origin", "point"),
    );
    // the origin's axes and point, as the kernel lists them first
    // (`tree.standard_axes`): FreeCAD names an App::Part's `X_Axis`, ...,
    // each running along its placement's X
    let axes = [
        ("X_Axis", [1.0, 0.0, 0.0]),
        ("Y_Axis", [0.0, 1.0, 0.0]),
        ("Z_Axis", [0.0, 0.0, 1.0]),
    ]
    .into_iter()
    .map(|(name, direction)| RefAxis {
        name: name.into(),
        kept_label: format!("{} Axis", &name[..1]),
        origin: [0.0; 3],
        direction,
        standard: true,
    })
    .collect();
    let points = vec![RefPoint {
        name: origin.point.clone(),
        kept_label: "Origin".into(),
        at: [0.0; 3],
        standard: true,
    }];
    d.tree.part = Some(Part {
        axes,
        points,
        base: None,
        mode: Default::default(),
        free_curves: None,
        curves: vec![],
        library_step: None,
        name: part.clone(),
        label: label.to_owned(),
        features: vec![],
        tip: None,
        planes: OriginPlane::ALL
            .into_iter()
            .map(|p| RefPlane::standard(origin.plane(p).clone(), p))
            .collect(),
        origin: Some(origin),
        bodies: vec![],
        variables: vec![],
        configurations: vec![],
        // the core ones every model has, as the engine lists them
        properties: crate::mock_configurations::Configs::default()
            .property_listing(&Part::default()),
        property_template: None,
        missing: vec![],
        body_numbers: vec![],
        body_rule: None,
        templates: vec![],
        template_copies: vec![],
        merged: vec![],
        material: None,
        material_from_part: vec![],
        configuration_materials: vec![],
        body_checks: None,
        removed: vec![],
        interface: Default::default(),
    });
    part
}

/// Where a reference is (`shape.locate`): a plane's normal from its
/// origin, an axis, a point; an element of a solid it has none of.
fn locate(part: Option<&Part>, r: &feature::ElementRef) -> shape::Place {
    let none = |why: cad_words::Text| shape::Place {
        error: Some(why),
        ..Default::default()
    };
    let Some(part) = part else {
        return none(words::THERE_IS_NO_PART.into());
    };
    if !r.element.as_str().is_empty() {
        return none(words::WHERE_AN_ELEMENT_IS_NEEDS_A.into());
    }
    if let Some(p) = part.planes.iter().find(|p| p.name == r.object) {
        return shape::Place {
            line: Some(shape::Line {
                point: p.frame[0],
                direction: p.frame[3],
            }),
            ..Default::default()
        };
    }
    if let Some(a) = part.axes.iter().find(|a| a.name == r.object) {
        return shape::Place {
            line: Some(shape::Line {
                point: a.origin,
                direction: a.direction,
            }),
            ..Default::default()
        };
    }
    if let Some(p) = part.points.iter().find(|p| p.name == r.object) {
        return shape::Place {
            point: Some(p.at),
            ..Default::default()
        };
    }
    none(words::object_is_neither_a_line_nor(&r.object))
}

/// What the mock answers a solid feature it cannot build.
fn no_solids() -> (ErrorCode, cad_words::Text) {
    (
        ErrorCode::NotImplemented,
        cad_words::Text::from(words::SOLID_FEATURES_NEED_A_REAL_ENGINE),
    )
}

/// An Import's build, as `feature.create` and `feature.update` answer;
/// `updated`, what Update from File did.
fn import_result(
    d: &MockDoc,
    lead: &ObjectName,
    updated: Option<feature::ImportUpdate>,
) -> feature::FeatureResult {
    let imp = d.imports.get(lead);
    feature::FeatureResult {
        feature: lead.clone(),
        recompute: doc::RecomputeResult {
            ok: true,
            failures: vec![],
            changed: vec![lead.clone()],
            tree: d.tree(),
        },
        operation: None,
        follows: vec![],
        refs: vec![],
        anchor: None,
        axis: None,
        pivot: None,
        found: imp.map(imp::found_of).unwrap_or_default(),
        file: imp.map(|i| i.file.clone()),
        updated,
        pieces: vec![],
        reach: vec![],
        only: vec![],
        verdicts: Default::default(),
        named_before: None,
    }
}

fn placement_of(plane: OriginPlane) -> sketch::SketchPlacement {
    let [origin, x_axis, y_axis, normal] = plane.frame();
    sketch::SketchPlacement {
        origin,
        x_axis,
        y_axis,
        normal,
    }
}

/// The mock's key for a sketch's state (`sketch.states`): what it holds,
/// hashed, so the same state has the same key and any change another.
fn mock_sketch_key(
    name: &ObjectName,
    state: &SketchState,
    placement: &sketch::SketchPlacement,
) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut h);
    serde_json::to_string(state)
        .unwrap_or_default()
        .hash(&mut h);
    serde_json::to_string(placement)
        .unwrap_or_default()
        .hash(&mut h);
    format!("mock:{:016x}", h.finish())
}

/// Where a sketch on `support` is: a standard plane's, a plane of the part
/// (standard or made) by name as FreeCAD places it, or a face flat on XY.
fn support_placement(
    tree: &DocumentState,
    support: &sketch::SketchSupport,
) -> sketch::SketchPlacement {
    match support {
        sketch::SketchSupport::Space => placement_of(OriginPlane::Top),
        sketch::SketchSupport::BasePlane { plane } => placement_of(match plane {
            sketch::BasePlane::Xy => OriginPlane::Top,
            sketch::BasePlane::Xz => OriginPlane::Front,
            sketch::BasePlane::Yz => OriginPlane::Right,
        }),
        sketch::SketchSupport::Face { object, element } => tree
            .part
            .iter()
            .flat_map(|p| &p.planes)
            .find(|p| &p.name == object && element.as_str().is_empty())
            .map(|p| {
                let [origin, x_axis, y_axis, normal] = p.frame;
                sketch::SketchPlacement {
                    origin,
                    x_axis,
                    y_axis,
                    normal,
                }
            })
            .unwrap_or_else(xy_placement),
    }
}

fn xy_placement() -> sketch::SketchPlacement {
    sketch::SketchPlacement {
        origin: [0.0; 3],
        x_axis: [1.0, 0.0, 0.0],
        y_axis: [0.0, 1.0, 0.0],
        normal: [0.0, 0.0, 1.0],
    }
}

type OpResult = Result<(), (ErrorCode, cad_words::Text)>;

/// `sketch.solve_state`: the ops (as `sketch.apply`) or the drag (as
/// `sketch.move_point`) on the app's state, solved with the externals held
/// fixed. Nothing is kept.
impl MockState {
    /// `variable.*` (mock_variables): one undo step each.
    fn variables(&mut self, method: &str, params: Value) -> DispatchResult {
        let bad = |e: serde_json::Error| {
            (
                ErrorCode::InvalidParams,
                cad_words::Text::verbatim(e.to_string()),
            )
        };
        let doc_id: DocId =
            serde_json::from_value(params.get("doc").cloned().unwrap_or_default()).map_err(bad)?;
        let d = self.doc_mut(doc_id)?;
        // a name a property is known by is not a variable's,
        // and a variable a property's text names is not deleted
        let existing: Vec<String> = match (&d.tree.part, &d.tree.assembly) {
            (Some(p), _) => p.variables.iter().map(|v| v.name.clone()).collect(),
            (None, Some(a)) => a.variables.iter().map(|v| v.name.clone()).collect(),
            _ => vec![],
        };
        let wanted = match method {
            variable::SET => params
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|n| !existing.iter().any(|e| e == n)),
            variable::RENAME => params.get("to").and_then(Value::as_str).map(str::trim),
            _ => None,
        };
        if let Some(why) = wanted.and_then(|n| d.configs.variable_name_taken(n)) {
            return Err((ErrorCode::InvalidParams, why));
        }
        // an assembly's variables, its mates following
        if d.tree.assembly.is_some() {
            if method == variable::DELETE
                && let Some(name) = params.get("name").and_then(Value::as_str)
                && let Some(why) = d.configs.variable_used(name)
            {
                return Err((ErrorCode::InvalidParams, why));
            }
            let before = d.step();
            let step = asm::variables(d, method, &params)?;
            if method == variable::RENAME
                && let (Some(from), Some(to)) = (
                    params.get("from").and_then(Value::as_str),
                    params.get("to").and_then(Value::as_str),
                )
            {
                d.configs.variable_renamed(from, to.trim());
            }
            // what its properties' texts come to with the variables now
            if let Some(a) = d.tree.assembly.as_mut() {
                let mut proxy = crate::mock_configurations::proxy(a);
                d.configs.sync(&mut proxy);
                a.properties = proxy.properties;
                a.missing = proxy.missing;
            }
            d.end_step(before, step);
            return Ok((json!(d.tree()), vec![]));
        }
        let labels: BTreeMap<ObjectName, String> = d
            .tree
            .objects
            .iter()
            .map(|(n, o)| (n.clone(), o.label.clone()))
            .collect();
        let before = d.step();
        let mut tree = d.tree.clone();
        let mut sketches = d.sketches.clone();
        let part = tree.part.as_mut().ok_or((
            ErrorCode::InvalidParams,
            cad_words::Text::from(words::THE_DOCUMENT_HAS_NO_PART),
        ))?;
        let mut configs = d.configs.clone();
        let step = match method {
            variable::SET => {
                let p: variable::SetParams = serde_json::from_value(params).map_err(bad)?;
                mock_variables::set(
                    part,
                    &mut sketches,
                    &labels,
                    p.name.trim(),
                    p.expression.as_deref(),
                    p.comment.as_deref(),
                )
                .inspect(|_| {
                    configs.variable_set(part, p.name.trim());
                    configs.changed_everywhere();
                })
            }
            variable::RENAME => {
                let p: variable::RenameParams = serde_json::from_value(params).map_err(bad)?;
                mock_variables::rename(part, &mut sketches, &labels, &p.from, p.to.trim())
                    .map(|_| configs.variable_renamed(&p.from, p.to.trim()))
                    .map(|_| "Rename Variable")
            }
            _ => {
                let p: variable::DeleteParams = serde_json::from_value(params).map_err(bad)?;
                match configs.variable_used(&p.name) {
                    Some(why) => Err(why),
                    None => mock_variables::delete(part, &mut sketches, &labels, &p.name)
                        .map(|_| configs.variable_deleted(&p.name))
                        .map(|_| "Delete Variable"),
                }
            }
        }
        .map_err(|e| (ErrorCode::InvalidParams, e))?;
        configs.sync(part);
        d.configs = configs;
        d.tree = tree;
        d.sketches = sketches;
        d.end_step(before, step);
        Ok((json!(d.tree()), vec![]))
    }

    /// `property.*` (mock_configurations): one undo step each.
    fn properties(&mut self, method: &str, params: Value) -> DispatchResult {
        let bad = |e: serde_json::Error| {
            (
                ErrorCode::InvalidParams,
                cad_words::Text::verbatim(e.to_string()),
            )
        };
        let doc_id: DocId =
            serde_json::from_value(params.get("doc").cloned().unwrap_or_default()).map_err(bad)?;
        let d = self.doc_mut(doc_id)?;
        let before = d.step();
        let mut tree = d.tree.clone();
        let mut configs = d.configs.clone();
        let step = if let Some(a) = tree.assembly.as_mut() {
            let mut proxy = crate::mock_configurations::proxy(a);
            let step = crate::mock_configurations::property_change(
                &mut configs,
                &mut proxy,
                method,
                params,
            )
            .map_err(refuse)?;
            a.properties = proxy.properties;
            a.property_template = proxy.property_template;
            a.missing = proxy.missing;
            // what each configuration's properties come to, as the engine
            // says it with every state (a drawing of the assembly reads its
            // view's); how each stands stays its parts' (`settle`)
            for c in &mut a.configurations {
                if let Some(p) = proxy.configurations.iter().find(|p| p.id == c.id) {
                    c.properties = p.properties.clone();
                    c.shown = p.shown.clone();
                }
            }
            step
        } else {
            let part = tree.part.as_mut().ok_or((
                ErrorCode::InvalidParams,
                cad_words::Text::from(words::THE_DOCUMENT_HAS_NO_PART),
            ))?;
            crate::mock_configurations::property_change(&mut configs, part, method, params)
                .map_err(refuse)?
        };
        d.tree = tree;
        d.configs = configs;
        d.end_step(before, step);
        Ok((json!(d.tree()), vec![]))
    }

    /// `configuration.*` (mock_configurations): one undo step each.
    fn configurations(&mut self, method: &str, params: Value) -> DispatchResult {
        let bad = |e: serde_json::Error| {
            (
                ErrorCode::InvalidParams,
                cad_words::Text::verbatim(e.to_string()),
            )
        };
        let doc_id: DocId =
            serde_json::from_value(params.get("doc").cloned().unwrap_or_default()).map_err(bad)?;
        let d = self.doc_mut(doc_id)?;
        let labels: BTreeMap<ObjectName, String> = d
            .tree
            .objects
            .iter()
            .map(|(n, o)| (n.clone(), o.label.clone()))
            .collect();
        let before = d.step();
        let mut tree = d.tree.clone();
        let mut sketches = d.sketches.clone();
        let mut configs = d.configs.clone();
        if let Some(a) = tree.assembly.as_mut() {
            let step = if method == configuration::SET_USE {
                let p: configuration::SetUseParams = serde_json::from_value(params).map_err(bad)?;
                let step = crate::mock_configurations::set_use(&mut configs, a, p)
                    .map_err(|e| (ErrorCode::InvalidParams, e))?;
                let proxy = crate::mock_configurations::proxy(a);
                crate::mock_configurations::settle(&configs, a, proxy);
                step
            } else {
                let mut proxy = crate::mock_configurations::proxy(a);
                let step = crate::mock_configurations::change(
                    &mut configs,
                    &mut proxy,
                    &mut sketches,
                    &labels,
                    method,
                    params,
                )
                .map_err(|e| (ErrorCode::InvalidParams, e))?;
                crate::mock_configurations::settle(&configs, a, proxy);
                step
            };
            d.tree = tree;
            d.configs = configs;
            asm::solve(d);
            d.end_step(before, step);
            self.parts_again(doc_id);
            let d = self.doc_mut(doc_id)?;
            return Ok((json!(d.tree()), vec![]));
        }
        let part = tree.part.as_mut().ok_or((
            ErrorCode::InvalidParams,
            cad_words::Text::from(words::THE_DOCUMENT_HAS_NO_PART),
        ))?;
        let step = crate::mock_configurations::change(
            &mut configs,
            part,
            &mut sketches,
            &labels,
            method,
            params,
        )
        .map_err(|e| (ErrorCode::InvalidParams, e))?;
        d.tree = tree;
        d.sketches = sketches;
        d.configs = configs;
        d.end_step(before, step);
        Ok((json!(d.tree()), vec![]))
    }
}

fn solve_state(
    p: sketch::SolveStateParams,
) -> Result<sketch::ApplyResult, (ErrorCode, cad_words::Text)> {
    let mut state = p.state;
    renumber(&mut state);
    for (k, item) in state.external.iter_mut().enumerate() {
        item.id = GeoId(-3 - k as i32);
    }
    let mut new_geometry = Vec::new();
    let mut new_constraints = Vec::new();
    let mut picked = Picked::new();
    let mut plane = None;
    for op in p.ops {
        refuse_links(&op)?;
        apply_op(
            &mut state,
            op,
            &mut new_geometry,
            &mut new_constraints,
            &mut picked,
            &mut plane,
        )?;
    }
    if cad_sketch::ops::drop_unheld(
        &mut state,
        &mut cad_sketch::ops::NoJournal,
        &mut new_geometry,
        &mut new_constraints,
    ) {
        picked.clear();
    }
    // nothing is kept between calls, as the Rust engine's
    let mut solver = cad_gcs::Solver::new();
    match p.drag {
        Some(d) if d.phase != sketch::DragPhase::Cancel => {
            cad_gcs::drag_with(&mut solver, &mut state, d.geo, d.pos, d.to, &d.along, None);
            if d.phase == sketch::DragPhase::End {
                cad_gcs::solve_with(&mut solver, &mut state, None);
            }
        }
        _ => cad_gcs::relate_with(&mut solver, &mut state, None, &picked),
    }
    Ok(sketch::ApplyResult {
        state,
        new_geometry,
        new_constraints,
    })
}

/// `sketch.solve_state` takes its externals from the state the app sends:
/// ops that link the model are refused.
fn refuse_links(op: &SketchOp) -> OpResult {
    let links = match op {
        SketchOp::AddExternal { .. }
        | SketchOp::Project { .. }
        | SketchOp::Intersect { .. }
        | SketchOp::Pierce { .. }
        | SketchOp::DeleteExternal { .. } => true,
        SketchOp::Restore { external, .. } => external.as_ref().is_some_and(|e| !e.is_empty()),
        _ => false,
    };
    if links {
        return Err((
            ErrorCode::InvalidParams,
            cad_words::Text::from(words::SKETCH_SOLVE_STATE_TAKES_EXTERNAL_GEOMETRY),
        ));
    }
    Ok(())
}

/// One `sketch.apply` op on a copy of the state (the batch is all or
/// nothing), as the engine in Rust applies it (`cad_sketch::ops`):
/// ids follow FreeCAD's, list order renumbered on delete.
/// The relations a batch added between what the user picked, each with the
/// reference picked first (`add_constraint`'s `picked_first`): solved
/// relating, as the Rust engine solves them.
type Picked = Vec<(ConstraintId, RefSlot)>;

fn apply_op(
    state: &mut SketchState,
    op: SketchOp,
    new_geometry: &mut Vec<GeoId>,
    new_constraints: &mut Vec<ConstraintId>,
    picked: &mut Picked,
    plane: &mut Option<usize>,
) -> OpResult {
    use cad_sketch::ops;
    // a sketch with no part (a drawing's): values, no variables
    let mut expression = |state: &mut SketchState, c, e| {
        mock_variables::set_expression(state, c, e, &[]).map_err(ops::Refusal::Invalid)
    };
    let mut ctx = ops::Ctx {
        journal: &mut ops::NoJournal,
        expression: &mut expression,
        links: ops::Refusal::NotBuilt(cad_words::Text::from(words::LINKING_THE_MODEL_NEEDS_A_REAL)),
        picked: std::mem::take(picked),
        plane: *plane,
    };
    let out =
        ops::apply_one(state, op, new_geometry, new_constraints, &mut ctx).map_err(|e| match e {
            ops::Refusal::Invalid(s) => (ErrorCode::InvalidParams, s),
            ops::Refusal::NotBuilt(s) => (ErrorCode::NotImplemented, s),
        });
    *picked = ctx.picked;
    *plane = ctx.plane;
    out
}

/// Ids are list positions, as in FreeCAD.
fn renumber(state: &mut SketchState) {
    for (i, g) in state.geometry.iter_mut().enumerate() {
        g.id = GeoId(i as i32);
    }
    for (i, c) in state.constraints.iter_mut().enumerate() {
        c.id = ConstraintId(i as u32);
    }
}

fn meta(name: &str, dtype: DType, shape: Vec<u64>, bytes: &[u8]) -> AttachmentMeta {
    AttachmentMeta {
        name: name.into(),
        dtype,
        shape,
        len: bytes.len() as u64,
    }
}

/// Axis-aligned cube centred at the origin with per-face normals: 6 faces of
/// 2 triangles, 12 edges, 8 vertices, in FreeCAD's element naming.
pub fn cube_tessellation(size: f32) -> (Value, Vec<Attachment>) {
    let h = size / 2.0;
    let face_defs: [([f32; 3], [[f32; 3]; 4]); 6] = [
        (
            [-1.0, 0.0, 0.0],
            [[-h, -h, -h], [-h, -h, h], [-h, h, h], [-h, h, -h]],
        ),
        (
            [1.0, 0.0, 0.0],
            [[h, -h, -h], [h, h, -h], [h, h, h], [h, -h, h]],
        ),
        (
            [0.0, -1.0, 0.0],
            [[-h, -h, -h], [h, -h, -h], [h, -h, h], [-h, -h, h]],
        ),
        (
            [0.0, 1.0, 0.0],
            [[-h, h, -h], [-h, h, h], [h, h, h], [h, h, -h]],
        ),
        (
            [0.0, 0.0, -1.0],
            [[-h, -h, -h], [-h, h, -h], [h, h, -h], [h, -h, -h]],
        ),
        (
            [0.0, 0.0, 1.0],
            [[-h, -h, h], [h, -h, h], [h, h, h], [-h, h, h]],
        ),
    ];
    let mut positions: Vec<f32> = Vec::new();
    let mut normals: Vec<f32> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut faces = Vec::new();
    for (i, (normal, quad)) in face_defs.iter().enumerate() {
        let base = (positions.len() / 3) as u32;
        for p in quad {
            positions.extend_from_slice(p);
            normals.extend_from_slice(normal);
        }
        let start = indices.len() as u32;
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        faces.push(shape::FaceRange {
            element: ElementName::new(ElementKind::Face, i as u32 + 1),
            start,
            count: 6,
            made_by: None,
            opens: None,
            body: None,
            kind: Some(FaceKind::Flat),
        });
    }
    let corners: [[f32; 3]; 8] = [
        [-h, -h, -h],
        [h, -h, -h],
        [h, h, -h],
        [-h, h, -h],
        [-h, -h, h],
        [h, -h, h],
        [h, h, h],
        [-h, h, h],
    ];
    let edge_pairs: [(usize, usize); 12] = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    let mut edge_positions: Vec<f32> = Vec::new();
    let mut edges = Vec::new();
    for (i, (a, b)) in edge_pairs.iter().enumerate() {
        let start = (edge_positions.len() / 3) as u32;
        edge_positions.extend_from_slice(&corners[*a]);
        edge_positions.extend_from_slice(&corners[*b]);
        edges.push(shape::EdgeRange {
            element: ElementName::new(ElementKind::Edge, i as u32 + 1),
            start,
            count: 2,
            made_by: None,
            kind: Some(EdgeKind::Straight),
        });
    }
    let vertex_positions: Vec<f32> = corners.iter().flatten().copied().collect();

    let p = bytemuck::cast_slice::<f32, u8>(&positions).to_vec();
    let n = bytemuck::cast_slice::<f32, u8>(&normals).to_vec();
    let i = bytemuck::cast_slice::<u32, u8>(&indices).to_vec();
    let e = bytemuck::cast_slice::<f32, u8>(&edge_positions).to_vec();
    let v = bytemuck::cast_slice::<f32, u8>(&vertex_positions).to_vec();
    let attachments = vec![
        (meta("positions", DType::F32, vec![24, 3], &p), p.clone()),
        (meta("normals", DType::F32, vec![24, 3], &n), n.clone()),
        (meta("indices", DType::U32, vec![36], &i), i.clone()),
        (
            meta("edge_positions", DType::F32, vec![24, 3], &e),
            e.clone(),
        ),
        (
            meta("vertex_positions", DType::F32, vec![8, 3], &v),
            v.clone(),
        ),
    ];
    let result = shape::TessellateResult {
        faces,
        edges,
        vertex_count: 8,
        bbox: [[-h as f64; 3], [h as f64; 3]],
        shape_hash: Some(format!("cube-{size}")),
        bodies: vec![],
        attachments: attachments.iter().map(|(m, _)| m.clone()).collect(),
        pieces: vec![],
    };
    (json!(result), attachments)
}

/// The mock's own files. The mock implements the protocol,
/// not FreeCAD, so it saves what it holds as JSON at the path it is given;
/// opening such a file gives the document back as it was saved, with no
/// undo history, as FreeCAD's documents come back.
mod mock_files {
    use super::{MockDoc, Value};
    use crate::mock_drawing::MockRefs;
    use cad_core::document::DocumentState;
    use cad_core::ids::{DocId, ObjectName};
    use cad_protocol::envelope::ErrorCode;
    use cad_protocol::methods::sketch;
    use cad_protocol::sketch::SketchState;
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;
    use std::path::Path;

    /// What marks a file as the mock's.
    const MAGIC: &str = "cad-mock-document";

    #[derive(Serialize, Deserialize)]
    pub(super) struct MockFile {
        format: String,
        pub(super) tree: DocumentState,
        sketches: BTreeMap<ObjectName, SketchState>,
        placements: BTreeMap<ObjectName, sketch::SketchPlacement>,
        next_object: u32,
        #[serde(default)]
        pub(super) data: BTreeMap<String, Value>,
        #[serde(default)]
        refs: MockRefs,
        #[serde(default)]
        locks: BTreeMap<ObjectName, cad_core::assembly::Placement>,
        /// Its Imports, as the part keeps them.
        #[serde(default)]
        imports: BTreeMap<ObjectName, super::imp::MockImport>,
        #[serde(default)]
        deletes: crate::mock_delete_body::Deletes,
        #[serde(default)]
        pub(super) configs: crate::mock_configurations::Configs,
        /// Its undo history, oldest first, as `doc.dump` carries it to
        /// another engine; a file keeps none.
        #[serde(default)]
        undo: Vec<(String, super::Snapshot)>,
        #[serde(default)]
        redo: Vec<(String, super::Snapshot)>,
    }

    /// A uid for a new document, unique enough for one machine.
    pub(super) fn new_uid(id: DocId) -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        format!("mock-{:x}-{:x}-{}", std::process::id(), nanos, id.0)
    }

    /// A file of the mock's, read from its bytes (an Import of a part). A
    /// copy Imbrex made a document of its own has a uid's line before it
    /// (`cad_files::give_uid`): plain text is a script to that.
    pub(super) fn from_bytes(bytes: &[u8]) -> Option<MockFile> {
        let bytes = match bytes.first() {
            Some(b'#') => bytes.splitn(2, |b| *b == b'\n').nth(1).unwrap_or(&[]),
            _ => bytes,
        };
        serde_json::from_slice::<MockFile>(bytes)
            .ok()
            .filter(|f| f.format == MAGIC)
    }

    fn file_of(d: &MockDoc) -> MockFile {
        MockFile {
            format: MAGIC.into(),
            tree: DocumentState {
                undo: vec![],
                redo: vec![],
                ..d.tree.clone()
            },
            sketches: d.sketches.clone(),
            placements: d.placements.clone(),
            next_object: d.next_object,
            data: d.data.clone(),
            refs: d.drawing_refs.clone(),
            locks: d.locks.clone(),
            imports: d.imports.clone(),
            deletes: d.deletes.clone(),
            configs: d.configs.clone(),
            undo: vec![],
            redo: vec![],
        }
    }

    pub(super) fn write(path: &Path, d: &MockDoc) -> Result<(), (ErrorCode, cad_words::Text)> {
        let file = file_of(d);
        let text = serde_json::to_string(&file).map_err(|e| {
            (
                ErrorCode::KernelError,
                cad_words::Text::verbatim(e.to_string()),
            )
        })?;
        // why not, as the engine's adapter says it
        let failed = |e: std::io::Error| {
            (
                ErrorCode::KernelError,
                crate::written::why_not_written(path, &e),
            )
        };
        if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(failed)?;
        }
        std::fs::write(path, text).map_err(failed)
    }

    /// The mock's file at `path`, `None` when there is none there or it is
    /// not the mock's.
    pub(super) fn read(path: &Path) -> Result<Option<MockFile>, (ErrorCode, cad_words::Text)> {
        let Ok(bytes) = std::fs::read(path) else {
            return Ok(None);
        };
        Ok(from_bytes(&bytes))
    }

    impl MockFile {
        pub(super) fn restore_into(self, d: &mut MockDoc, id: DocId, path: Option<&Path>) {
            d.tree = DocumentState {
                id,
                path: path.map(Path::to_owned),
                modified: false,
                ..self.tree
            };
            d.sketches = self.sketches;
            d.placements = self.placements;
            d.next_object = self.next_object;
            d.data = self.data;
            d.drawing_refs = self.refs;
            d.locks = self.locks;
            d.imports = self.imports;
            d.deletes = self.deletes;
            d.configs = self.configs;
            d.undo = self.undo;
            d.redo = self.redo;
            let steps = d.undo.iter().chain(&d.redo).map(|(_, s)| s.step);
            d.numbered = steps.max().unwrap_or(0);
            // a file from before a model kept its part number and
            // description: as its PDM section kept
            // them, as the engine reads it
            if let Some(section) = d.data.get("pdm") {
                for key in ["part_number", "description"] {
                    let given = section.get(key).and_then(Value::as_str).unwrap_or_default();
                    let empty = d
                        .configs
                        .properties
                        .get(key)
                        .is_some_and(|p| p.value.is_empty());
                    if empty && !given.trim().is_empty() {
                        let _ = d.configs.properties.set_value(key, given);
                    }
                }
            }
            if let Some(part) = d.tree.part.as_mut() {
                part.properties = d.configs.property_listing(part);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::KernelError;
    use cad_protocol::sketch::{ConstraintKind, GeoRef, Geometry, PointPos};
    use std::path::Path;

    /// `part.collapse` as the engine answers it: the
    /// part's features fold into one Base row holding its bodies, one undo
    /// step; with nothing left to fold, or two configurations, refused.
    #[test]
    fn a_collapse_leaves_one_base_row_holding_the_bodies() {
        use cad_protocol::methods::feature::{CreateParams, Scope};
        let dir = std::env::temp_dir().join(format!("mock-collapse-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let step = dir.join("pair.step");
        std::fs::write(
            &step,
            "ISO-10303-21;\nDATA;\n#1 = PRODUCT('Pair','Pair','',(#9));\n\
             #2 = PRODUCT_DEFINITION_FORMATION('','',#1);\n#3 = PRODUCT_DEFINITION('design','',#2,#8);\n\
             #4 = PRODUCT('A','A','',(#9));\n#5 = PRODUCT_DEFINITION_FORMATION('','',#4);\n\
             #6 = PRODUCT_DEFINITION('design','',#5,#8);\n#7 = PRODUCT('B','B','',(#9));\n\
             #10 = PRODUCT_DEFINITION_FORMATION('','',#7);\n#11 = PRODUCT_DEFINITION('design','',#10,#8);\n\
             #20 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','A','',#3,#6,$);\n\
             #21 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','B','',#3,#11,$);\nENDSEC;\n",
        )
        .unwrap();
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client.doc_new("pair", true).await.unwrap();
            let r = client
                .feature_create(CreateParams {
                    doc: info.id,
                    call: import_call(&step),
                    label: None,
                    scope: Scope::All,
                    expressions: Default::default(),
                    progress: None,
                })
                .await
                .unwrap();
            let bodies = r.recompute.tree.part.clone().unwrap().bodies;
            assert_eq!(bodies.len(), 2);
            let t = client.part_collapse(info.id).await.unwrap();
            let part = t.part.clone().unwrap();
            assert_eq!(part.features.len(), 1);
            assert_eq!(part.features[0].kind, FeatureKind::Base);
            assert_eq!(part.base.as_ref().map(|b| b.as_str()), Some("Base"));
            let held: Vec<&ObjectName> = part.features[0].bodies.iter().map(|b| &b.id).collect();
            let ids: Vec<&ObjectName> = bodies.iter().map(|b| &b.id).collect();
            assert_eq!(held, ids);
            assert_eq!(t.undo.first().map(String::as_str), Some("Collapse"));
            let again = client.part_collapse(info.id).await;
            assert!(
                again
                    .as_ref()
                    .err()
                    .and_then(|e| e.rpc())
                    .is_some_and(|e| e.message.contains("nothing to collapse")),
                "{again:?}"
            );
            let back = client.doc_undo(info.id).await.unwrap();
            assert_eq!(back.part.unwrap().features[0].kind, FeatureKind::Import);
            // Convert to Freeform…: the collapse and the mode in one step
            let t = client
                .part_set_mode(info.id, cad_core::document::PartMode::Free, true, None)
                .await
                .unwrap();
            let part = t.part.clone().unwrap();
            assert_eq!(part.mode, cad_core::document::PartMode::Free);
            assert_eq!(part.features[0].kind, FeatureKind::Base);
            assert_eq!(
                t.undo.first().map(String::as_str),
                Some("Convert to Freeform")
            );
            assert_eq!(t.undo.get(1).map(String::as_str), Some("Import"));
            let back = client.doc_undo(info.id).await.unwrap();
            let part = back.part.unwrap();
            assert_eq!(part.mode, cad_core::document::PartMode::Features);
            assert_eq!(part.features[0].kind, FeatureKind::Import);
        });
    }

    /// `part.set_mode` as the engine answers it: a blank
    /// part to Free mode makes the Curves, refuses a sketch on a plane, and
    /// a feature keeps it out of Free mode until a Collapse; a Collapse keeps
    /// the Curves and brings a shown sketch's lines into them.
    #[test]
    fn free_mode_makes_the_curves_and_holds_to_its_rule() {
        use cad_core::document::PartMode;
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client.doc_new("free", true).await.unwrap();
            let t = client
                .part_set_mode(info.id, PartMode::Free, false, None)
                .await
                .unwrap();
            let part = t.part.clone().unwrap();
            assert_eq!(part.mode, PartMode::Free);
            let curves = part.free_curves.clone().expect("the Curves");
            assert_eq!(part.features.len(), 1);
            assert_eq!(part.features[0].name, curves);
            assert_eq!(
                t.undo.first().map(String::as_str),
                Some("Convert to Freeform")
            );
            let got = client.sketch_get(info.id, &curves).await.unwrap();
            assert!(got.state.space.is_some_and(|s| s.geometry.is_empty()));
            let on_plane = sketch::CreateParams {
                doc: info.id,
                support: sketch::SketchSupport::BasePlane {
                    plane: sketch::BasePlane::Xy,
                },
                label: None,
            };
            let no = client.sketch_create(on_plane.clone()).await;
            assert!(
                no.as_ref()
                    .err()
                    .and_then(|e| e.rpc())
                    .is_some_and(|e| e.message.starts_with("Freeform has no sketches")),
                "{no:?}"
            );
            // back to Features: a sketch with a line, which keeps Free mode out
            client
                .part_set_mode(info.id, PartMode::Features, false, None)
                .await
                .unwrap();
            let s = client.sketch_create(on_plane).await.unwrap();
            client
                .sketch_apply(sketch::ApplyParams {
                    doc: info.id,
                    sketch: s.sketch.clone(),
                    name: cad_words::StepName::plain("Line"),
                    ops: vec![SketchOp::AddGeometry {
                        geometry: Geometry::Line {
                            start: [0.0, 0.0],
                            end: [10.0, 0.0],
                        },
                        construction: false,
                    }],
                    scope: Default::default(),
                })
                .await
                .unwrap();
            let no = client
                .part_set_mode(info.id, PartMode::Free, false, None)
                .await;
            assert!(
                no.as_ref()
                    .err()
                    .and_then(|e| e.rpc())
                    .is_some_and(|e| e.message.contains("Convert it to Freeform first")),
                "{no:?}"
            );
            // collapsed: the Curves kept, the line in them where it was
            let t = client.part_collapse(info.id).await.unwrap();
            let part = t.part.unwrap();
            assert_eq!(part.free_curves.as_ref(), Some(&curves));
            assert_eq!(part.features.len(), 2, "{:?}", part.features);
            let got = client.sketch_get(info.id, &curves).await.unwrap();
            let space = got.state.space.unwrap();
            assert_eq!(
                space.geometry,
                vec![cad_protocol::sketch::SpaceShape::Line {
                    start: [0.0, 0.0, 0.0],
                    end: [10.0, 0.0, 0.0],
                }]
            );
            let t = client
                .part_set_mode(info.id, PartMode::Free, false, None)
                .await
                .unwrap();
            assert_eq!(t.part.unwrap().mode, PartMode::Free);
        });
    }

    /// A tool's OK in Free mode as the engine folds it: its
    /// row leaves the timeline, a Base row standing for each body it made,
    /// one undo step under the tool's name.
    #[test]
    fn free_mode_folds_a_tools_row_at_ok() {
        use cad_core::document::PartMode;
        use cad_protocol::methods::feature::{CreateParams, Scope};
        let dir = std::env::temp_dir().join(format!("mock-fold-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let step = dir.join("pair.step");
        std::fs::write(
            &step,
            "ISO-10303-21;\nDATA;\n#1 = PRODUCT('Pair','Pair','',(#9));\n\
             #2 = PRODUCT_DEFINITION_FORMATION('','',#1);\n#3 = PRODUCT_DEFINITION('design','',#2,#8);\n\
             #4 = PRODUCT('A','A','',(#9));\n#5 = PRODUCT_DEFINITION_FORMATION('','',#4);\n\
             #6 = PRODUCT_DEFINITION('design','',#5,#8);\n#7 = PRODUCT('B','B','',(#9));\n\
             #10 = PRODUCT_DEFINITION_FORMATION('','',#7);\n#11 = PRODUCT_DEFINITION('design','',#10,#8);\n\
             #20 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','A','',#3,#6,$);\n\
             #21 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','B','',#3,#11,$);\nENDSEC;\n",
        )
        .unwrap();
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client.doc_new("fold", true).await.unwrap();
            let t = client
                .part_set_mode(info.id, PartMode::Free, false, None)
                .await
                .unwrap();
            let curves = t.part.unwrap().free_curves.unwrap();
            client
                .transaction_begin(info.id, cad_words::StepName::plain("Import"))
                .await
                .unwrap();
            client
                .feature_create(CreateParams {
                    doc: info.id,
                    call: import_call(&step),
                    label: None,
                    scope: Scope::All,
                    expressions: Default::default(),
                    progress: None,
                })
                .await
                .unwrap();
            client.transaction_commit(info.id).await.unwrap();
            let t = client.doc_tree(info.id).await.unwrap();
            let part = t.part.unwrap();
            let rows: Vec<&ObjectName> = part.features.iter().map(|f| &f.name).collect();
            assert_eq!(rows, [&ObjectName("Base".into()), &curves]);
            assert_eq!(part.features[0].bodies.len(), 2);
            assert_eq!(part.bodies.len(), 2);
            assert_eq!(t.undo.first().map(String::as_str), Some("Import"));
            // the note: each body says what made it, and
            // Edit puts the Import's row back to edit, OK folding it again
            assert!(
                part.bodies
                    .iter()
                    .all(|b| b.made.as_deref() == Some("Import"))
            );
            let body = part.bodies[0].name.clone();
            let outside = client.part_remake(info.id, body.clone()).await;
            assert!(outside.is_err());
            client
                .transaction_begin(info.id, cad_words::StepName::plain("Edit Import1"))
                .await
                .unwrap();
            let r = client.part_remake(info.id, body).await.unwrap();
            let t = client.doc_tree(info.id).await.unwrap();
            let rows: Vec<ObjectName> = t
                .part
                .unwrap()
                .features
                .iter()
                .map(|f| f.name.clone())
                .collect();
            assert!(rows.contains(&r.feature), "{rows:?}");
            client.transaction_commit(info.id).await.unwrap();
            let t = client.doc_tree(info.id).await.unwrap();
            let part = t.part.unwrap();
            assert_eq!(part.features.len(), 2);
            assert_eq!(part.bodies.len(), 2);
            assert!(
                part.bodies
                    .iter()
                    .all(|b| b.made.as_deref() == Some("Import"))
            );
            // an Edit that changed nothing leaves no step, as the mock drops
            // every transaction that changed nothing
            assert_eq!(t.undo.first().map(String::as_str), Some("Import"));
        });
    }

    /// Engines in a pool: each numbers its documents
    /// after its base.
    #[test]
    fn engines_number_their_documents_apart() {
        let (ma, mb) = (
            MockKernel::spawn_from(100_000).unwrap(),
            MockKernel::spawn_from(200_000).unwrap(),
        );
        let (a, b) = (ma.client.clone(), mb.client.clone());
        futures::executor::block_on(async {
            a.hello().await.unwrap();
            b.hello().await.unwrap();
            let one = a.doc_new("Bracket", true).await.unwrap();
            let two = b.doc_new("Plate", true).await.unwrap();
            assert_eq!((one.id, two.id), (DocId(100_001), DocId(200_001)));
        });
    }

    /// shape.locate: planes, axes and the origin where
    /// they are; an element of a solid, which it has none of, refused.
    #[test]
    fn it_says_where_planes_axes_and_points_are() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            client.hello().await.unwrap();
            let info = client.doc_new("p", true).await.unwrap();
            let r = |object: &str, element: &str| feature::ElementRef {
                object: object.into(),
                element: cad_core::ids::ElementName(element.into()),
            };
            let got = client
                .shape_locate(shape::LocateParams {
                    doc: info.id,
                    refs: vec![
                        r("XY_Plane", ""),
                        r("Y_Axis", ""),
                        r("Origin001", ""),
                        r("Part", "Edge1"),
                    ],
                    before: None,
                })
                .await
                .unwrap();
            let p = &got.places;
            assert_eq!(p[0].line.unwrap().direction, [0.0, 0.0, 1.0]);
            assert_eq!(p[1].line.unwrap().direction, [0.0, 1.0, 0.0]);
            assert_eq!((p[2].point, p[2].line), (Some([0.0; 3]), None));
            assert!(p[3].error.is_some() && p[3].line.is_none());
        });
    }

    /// An Import of the file at `path`, every body kept, as the app sends
    /// it.
    fn import_call(path: &Path) -> feature::ToolCall {
        feature::ToolCall::of(&cad_tools::IMPORT)
            .with_text("file", &path.to_string_lossy())
            .with_switch("hidden", true)
    }

    /// Import: a STEP file's parts as boxes, one feature
    /// that reports each as it makes it; ticking, rolling back, deleting
    /// and undoing as FreeCAD's adapter does; anything not STEP refused.
    /// A part's mesh comes as pieces, a body each: put
    /// back together it is the whole mesh, and asked again, the pieces
    /// the client kept come as their keys alone.
    #[test]
    fn a_parts_mesh_comes_as_pieces_kept_by_the_client() {
        use cad_protocol::attachments::TessellatedShape;
        use cad_protocol::methods::feature::{CreateParams, Scope};

        let dir = std::env::temp_dir().join(format!("cad-mock-pieces-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let step = dir.join("pair.step");
        std::fs::write(
            &step,
            "ISO-10303-21;\nDATA;\n#1 = PRODUCT('Pair','Pair','',(#9));\n\
             #2 = PRODUCT_DEFINITION_FORMATION('','',#1);\n#3 = PRODUCT_DEFINITION('design','',#2,#8);\n\
             #4 = PRODUCT('A','A','',(#9));\n#5 = PRODUCT_DEFINITION_FORMATION('','',#4);\n\
             #6 = PRODUCT_DEFINITION('design','',#5,#8);\n#7 = PRODUCT('B','B','',(#9));\n\
             #10 = PRODUCT_DEFINITION_FORMATION('','',#7);\n#11 = PRODUCT_DEFINITION('design','',#10,#8);\n\
             #20 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','A','',#3,#6,$);\n\
             #21 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','B','',#3,#11,$);\nENDSEC;\n",
        )
        .unwrap();
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client.doc_new("pair", true).await.unwrap();
            let r = client
                .feature_create(CreateParams {
                    doc: info.id,
                    call: import_call(&step),
                    label: None,
                    scope: Scope::All,
                    expressions: Default::default(),
                    progress: None,
                })
                .await
                .unwrap();
            let part = r.recompute.tree.part.clone().unwrap().name;
            let params = shape::TessellateParams {
                fineness: None,
                fast: None,
                doc: info.id,
                object: part,
                linear_deflection: 0.05,
                angular_deflection: 12.0,
                part: shape::ShapePart::Result,
                have: None,
            };
            // whole, as a client that keeps nothing asks
            let reply = client.call(shape::TESSELLATE, &params).await.unwrap();
            let mut result: shape::TessellateResult = reply.parse().unwrap();
            assert!(result.pieces.is_empty());
            result.attachments = reply.attachment_metas.clone();
            let whole = TessellatedShape::decode(result, &reply.attachments).unwrap();
            // as pieces, put back together
            let first = client.shape_tessellate(params.clone()).await.unwrap();
            assert_eq!(client.meshes().len(), 2, "a piece a body, kept");
            assert_eq!(first.result.faces.len(), 12);
            assert_eq!(first.result.bodies, whole.result.bodies);
            let place = |s: &TessellatedShape, f: &shape::FaceRange| -> Vec<[f32; 3]> {
                s.indices[f.start as usize..(f.start + f.count) as usize]
                    .iter()
                    .map(|&i| s.positions[i as usize])
                    .collect()
            };
            for (a, b) in first.result.faces.iter().zip(&whole.result.faces) {
                assert_eq!((&a.element, &a.body), (&b.element, &b.body));
                assert_eq!(place(&first, a), place(&whole, b), "{}", a.element.0);
            }
            assert_eq!(first.edge_positions, whole.edge_positions);
            assert_eq!(first.vertex_positions, whole.vertex_positions);
            // asked again: keys alone, the same shape
            let keys = client.meshes().keys();
            let reply = client
                .call(
                    shape::TESSELLATE,
                    shape::TessellateParams {
                        fineness: None,
                        fast: None,
                        have: Some(keys),
                        ..params.clone()
                    },
                )
                .await
                .unwrap();
            assert!(
                reply.attachments.iter().all(|b| b.is_empty()),
                "nothing sent"
            );
            assert_eq!(client.shape_tessellate(params).await.unwrap(), first);
        });
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_import_makes_a_box_a_part_and_reports_each() {
        use cad_protocol::methods::events::{FEATURE_PROGRESS, FeatureProgress};
        use cad_protocol::methods::feature::{
            CreateParams, PickRef, ProgressParams, Scope, UpdateParams,
        };

        let dir = std::env::temp_dir().join(format!("cad-mock-step-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let step = dir.join("glider.step");
        std::fs::write(
            &step,
            "ISO-10303-21;\nDATA;\n#1 = PRODUCT('Glider','Glider','',(#9));\n\
             #2 = PRODUCT_DEFINITION_FORMATION('','',#1);\n#3 = PRODUCT_DEFINITION('design','',#2,#8);\n\
             #4 = PRODUCT('Wing','Wing','',(#9));\n#5 = PRODUCT_DEFINITION_FORMATION('','',#4);\n\
             #6 = PRODUCT_DEFINITION('design','',#5,#8);\n#7 = PRODUCT('Fin','Fin','',(#9));\n\
             #10 = PRODUCT_DEFINITION_FORMATION('','',#7);\n#11 = PRODUCT_DEFINITION('design','',#10,#8);\n\
             #20 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','Wing','',#3,#6,$);\n\
             #21 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','Fin','',#3,#11,$);\nENDSEC;\n",
        )
        .unwrap();
        let other = dir.join("notes.step");
        std::fs::write(&other, "not a STEP file").unwrap();
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let hello = client.hello().await.unwrap();
            assert!(
                hello
                    .capabilities
                    .iter()
                    .any(|c| c == doc::IMPORT_STEP_CAPABILITY)
            );
            let info = client.doc_new("glider", true).await.unwrap();
            client
                .transaction_begin(info.id, cad_words::StepName::plain("Import"))
                .await
                .unwrap();
            let r = client
                .feature_create(CreateParams {
                    doc: info.id,
                    call: import_call(&step),
                    label: None,
                    scope: Scope::Feature,
                    expressions: Default::default(),
                    progress: Some(ProgressParams {
                        fineness: None,
                        linear_deflection: 0.05,
                        angular_deflection: 12.0,
                    }),
                })
                .await
                .unwrap();
            client.transaction_commit(info.id).await.unwrap();
            // each body reported with its box, before the answer
            let mut made = vec![];
            while let Ok(KernelMessage::Event {
                event,
                params,
                attachment_metas,
                attachments,
            }) = mock.events.try_recv()
            {
                assert_eq!(event, FEATURE_PROGRESS);
                let p: FeatureProgress = serde_json::from_value(params).unwrap();
                if let (Some(body), Some(mesh)) = (p.body, p.mesh) {
                    assert_eq!(attachment_metas.len(), attachments.len());
                    assert!(
                        mesh.faces
                            .iter()
                            .all(|f| f.body.as_ref() == Some(&body.object))
                    );
                    made.push((p.done, p.total, body.name));
                }
            }
            assert_eq!(
                made,
                [
                    (Some(1), Some(2), "Wing".to_owned()),
                    (Some(2), Some(2), "Fin".to_owned())
                ]
            );
            let names: Vec<&str> = r.found.iter().map(|f| f.name.as_str()).collect();
            assert_eq!(names, ["Wing", "Fin"]);
            let part = r.recompute.tree.part.clone().unwrap();
            assert_eq!(part.features[0].label, "Import1");
            assert_eq!(part.features[0].kind, FeatureKind::Import);
            assert_eq!(part.bodies.len(), 2);
            assert_eq!(client.doc_tree(info.id).await.unwrap().undo, ["Import"]);
            // unticked (taken out of its box of bodies): no body, listed
            // faint under its row, shown on its own
            let wing = r.found.iter().find(|f| f.name == "Wing").unwrap();
            let r = client
                .feature_update(UpdateParams {
                    doc: info.id,
                    feature: r.feature.clone(),
                    call: import_call(&step)
                        .with_picks("bodies", [PickRef::whole(wing.object.clone())]),
                    scope: Scope::All,
                    expressions: Default::default(),
                    progress: None,
                })
                .await
                .unwrap();
            let part = r.recompute.tree.part.clone().unwrap();
            assert_eq!(
                part.bodies
                    .iter()
                    .map(|b| b.label.as_str())
                    .collect::<Vec<_>>(),
                ["Wing"]
            );
            assert_eq!(
                part.features[0]
                    .bodies
                    .iter()
                    .map(|b| (b.label.as_str(), b.ticked))
                    .collect::<Vec<_>>(),
                [("Wing", true), ("Fin", false)]
            );
            let tool = client
                .shape_tessellate(shape::TessellateParams {
                    fineness: None,
                    fast: None,
                    doc: info.id,
                    object: r.feature.clone(),
                    linear_deflection: 0.05,
                    angular_deflection: 12.0,
                    part: shape::ShapePart::Tool,
                    have: None,
                })
                .await
                .unwrap();
            assert_eq!(tool.result.faces.len(), 6, "the fin's box");
            let got = client
                .feature_get(feature::GetParams {
                    doc: info.id,
                    feature: r.feature.clone(),
                })
                .await
                .unwrap();
            let call = got.call.expect("its call");
            assert_eq!(
                call.input("bodies")
                    .iter()
                    .map(|p| p.object.as_str())
                    .collect::<Vec<_>>(),
                [wing.object.as_str()],
                "the fin left out"
            );
            // rolled back above it: no bodies; deleted, undone
            let tip = |feature: Option<ObjectName>| feature::SetTipParams {
                doc: info.id,
                feature,
                before: false,
            };
            let tree = client.feature_set_tip(tip(None)).await.unwrap();
            assert!(tree.part.unwrap().bodies.is_empty());
            client
                .feature_set_tip(tip(Some(r.feature.clone())))
                .await
                .unwrap();
            let tree = client.object_delete(info.id, &r.feature).await.unwrap();
            assert!(tree.part.as_ref().unwrap().features.is_empty());
            assert!(!tree.objects.values().any(|o| o.label == "Wing"));
            let tree = client.doc_undo(info.id).await.unwrap();
            assert_eq!(tree.part.unwrap().bodies.len(), 1);
            // not STEP, not there
            let bad = client
                .feature_create(CreateParams {
                    doc: info.id,
                    call: import_call(&other),
                    label: None,
                    scope: Scope::All,
                    expressions: Default::default(),
                    progress: None,
                })
                .await
                .unwrap_err();
            assert!(
                bad.to_string().contains("could not be read as STEP"),
                "{bad}"
            );
            let gone = client.import_part(&dir.join("gone.step")).await;
            assert!(gone.is_err());
            // File > Open's: a new part named after the file, Import1 in it
            let opened = client.import_part(&step).await.unwrap();
            assert_eq!(opened.label, "glider");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What a feature takes away: a Delete Body's bodies,
    /// each box saying its body; what takes nothing away is refused.
    #[test]
    fn a_delete_body_takes_its_bodies_away() {
        use cad_protocol::methods::feature::{CreateParams, Scope};

        let dir = std::env::temp_dir().join(format!("cad-mock-0fr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let step = dir.join("two.step");
        std::fs::write(
            &step,
            "ISO-10303-21;\nDATA;\n#1 = PRODUCT('Two','Two','',(#9));\n\
             #2 = PRODUCT_DEFINITION_FORMATION('','',#1);\n#3 = PRODUCT_DEFINITION('design','',#2,#8);\n\
             #4 = PRODUCT('Wing','Wing','',(#9));\n#5 = PRODUCT_DEFINITION_FORMATION('','',#4);\n\
             #6 = PRODUCT_DEFINITION('design','',#5,#8);\n#7 = PRODUCT('Fin','Fin','',(#9));\n\
             #10 = PRODUCT_DEFINITION_FORMATION('','',#7);\n#11 = PRODUCT_DEFINITION('design','',#10,#8);\n\
             #20 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('1','Wing','',#3,#6,$);\n\
             #21 = NEXT_ASSEMBLY_USAGE_OCCURRENCE('2','Fin','',#3,#11,$);\nENDSEC;\n",
        )
        .unwrap();
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let doc = client.doc_new("two", true).await.unwrap().id;
            let create = |call| CreateParams {
                doc,
                call,
                label: None,
                scope: Scope::All,
                expressions: Default::default(),
                progress: None,
            };
            let import = client
                .feature_create(create(import_call(&step)))
                .await
                .unwrap();
            let fin = import.recompute.tree.part.as_ref().unwrap().bodies[1]
                .id
                .clone();
            let r = client
                .feature_create(feature::CreateParams {
                    doc,
                    call: feature::ToolCall::of(&cad_tools::DELETE_BODY)
                        .with_picks("bodies", [feature::PickRef::whole(fin.clone())]),
                    label: None,
                    scope: Scope::All,
                    expressions: Default::default(),
                    progress: None,
                })
                .await
                .unwrap();
            let removed = |object: ObjectName| shape::TessellateParams {
                fineness: None,
                fast: None,
                doc,
                object,
                linear_deflection: 0.05,
                angular_deflection: 12.0,
                part: shape::ShapePart::Removed,
                have: None,
            };
            let gone = client
                .shape_tessellate(removed(r.feature.clone()))
                .await
                .unwrap();
            assert_eq!(gone.result.faces.len(), 6, "the fin's box");
            assert!(
                gone.result
                    .faces
                    .iter()
                    .all(|f| f.body.as_ref() == Some(&fin))
            );
            let refused = client
                .shape_tessellate(removed(import.feature.clone()))
                .await
                .unwrap_err();
            assert!(
                refused.to_string().contains("does not remove anything"),
                "{refused}"
            );
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hello_open_tessellate() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let hello = client.hello().await.unwrap();
            assert_eq!(hello.protocol_version, PROTOCOL_VERSION);

            let info = client
                .doc_open(Path::new("/tmp/bracket.vola"))
                .await
                .unwrap();
            assert_eq!(info.label, "bracket");
            let tree = client.doc_tree(info.id).await.unwrap();
            let part = tree.part.as_ref().expect("a part");
            assert_eq!(part.features[0].kind, FeatureKind::Extrude);

            let mesh = client
                .shape_tessellate(shape::TessellateParams {
                    fineness: None,
                    fast: None,
                    doc: info.id,
                    object: "Pad".into(),
                    linear_deflection: 0.1,
                    angular_deflection: 15.0,
                    part: Default::default(),
                    have: None,
                })
                .await
                .unwrap();
            assert_eq!(mesh.triangle_count(), 12);
            assert_eq!(mesh.result.faces.len(), 6);
            assert_eq!(mesh.result.edges.len(), 12);
            assert_eq!(mesh.vertex_positions.len(), 8);
            assert_eq!(mesh.result.faces[2].element.as_str(), "Face3");

            let missing = client.doc_tree(DocId(99)).await.unwrap_err();
            assert_eq!(missing.rpc().unwrap().code, ErrorCode::DocumentNotFound);
        });
    }

    /// A folder of its own for a test's files.
    fn scratch(name: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("cad-mock-{name}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_saved_document_opens_as_it_was() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        let dir = scratch("files");
        futures::executor::block_on(async {
            let info = client.doc_new("Part1", true).await.unwrap();
            let id = info.id;
            assert!(info.uid.is_some(), "a document is someone from the start");
            let made = client
                .sketch_create(sketch::CreateParams {
                    doc: id,
                    support: sketch::SketchSupport::BasePlane {
                        plane: sketch::BasePlane::Xy,
                    },
                    label: None,
                })
                .await
                .unwrap();
            client
                .sketch_apply(sketch::ApplyParams {
                    doc: id,
                    sketch: made.sketch.clone(),
                    name: cad_words::StepName::plain("Line"),
                    ops: vec![SketchOp::AddGeometry {
                        geometry: Geometry::Line {
                            start: [0.0, 0.0],
                            end: [10.0, 0.0],
                        },
                        construction: false,
                    }],
                    scope: Default::default(),
                })
                .await
                .unwrap();
            // nowhere to save yet
            let err = client.doc_save(id, None).await.unwrap_err();
            assert_eq!(err.rpc().unwrap().code, ErrorCode::InvalidParams);
            let path = dir.join("Bracket.vola");
            let mut data = BTreeMap::new();
            data.insert("view".to_owned(), json!({"planes": false}));
            let saved = client
                .doc_save_with(doc::SaveParams {
                    doc: id,
                    path: Some(path.clone()),
                    data,
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(saved.label, "Bracket", "named after its file");
            assert_eq!(saved.path.as_deref(), Some(path.as_path()));
            let before = client.doc_tree(id).await.unwrap();
            assert_eq!(before.part.as_ref().unwrap().label, "Bracket");
            // renamed, not as an undo step
            let renamed = client.doc_rename(id, "Bracket Two").await.unwrap();
            assert_eq!(renamed.label, "Bracket Two");
            assert_eq!(client.doc_tree(id).await.unwrap().undo, before.undo);
            client.doc_rename(id, "Bracket").await.unwrap();
            // made another file, nothing written, its name kept
            let moved = dir.join("moved.vola");
            std::fs::copy(&path, &moved).unwrap();
            let set = client.doc_set_file(id, &moved).await.unwrap();
            assert_eq!(set.path.as_deref(), Some(moved.as_path()));
            assert_eq!(set.label, "Bracket");
            assert!(
                client
                    .doc_set_file(id, &dir.join("nowhere.vola"))
                    .await
                    .is_err()
            );
            client.doc_set_file(id, &path).await.unwrap();
            // Save As keeping its name, and a file that names itself
            let kept = dir.join("kept").join("item.vola");
            let mut named = BTreeMap::new();
            named.insert(
                "file".to_owned(),
                json!({"kind": "part", "version": 1, "name": "Bracket"}),
            );
            let info = client
                .doc_save_with(doc::SaveParams {
                    doc: id,
                    path: Some(kept.clone()),
                    keep_name: true,
                    data: named,
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(info.label, "Bracket", "its name kept");
            assert_eq!(info.path.as_deref(), Some(kept.as_path()));
            client.doc_close(id).await.unwrap();
            let reopened = client.doc_open(&kept).await.unwrap();
            assert_eq!(
                reopened.label, "Bracket",
                "named by its file section, not item"
            );
            client.doc_close(reopened.id).await.unwrap();
            let opened = client.doc_open(&path).await.unwrap();
            let id = opened.id;
            // a copy leaves the document its file
            let copy = dir.join("copy.vola");
            let info = client
                .doc_save_with(doc::SaveParams {
                    doc: id,
                    path: Some(copy.clone()),
                    copy: true,
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(info.path.as_deref(), Some(path.as_path()));
            assert!(copy.is_file());
            client.doc_close(id).await.unwrap();

            let opened = client.doc_open(&path).await.unwrap();
            assert_eq!(opened.uid, saved.uid, "the same document");
            let after = client.doc_tree(opened.id).await.unwrap();
            assert_eq!(after.undo, Vec::<String>::new(), "nothing to undo");
            assert_eq!(after.objects, before.objects);
            assert_eq!(after.part, before.part);
            let data = client.doc_data(opened.id).await.unwrap();
            assert_eq!(data.sections["view"], json!({"planes": false}));
            let got = client.sketch_get(opened.id, &made.sketch).await.unwrap();
            assert_eq!(got.state.geometry.len(), 1);
            // open again: the same document, not a second one
            let again = client.doc_open(&path).await.unwrap();
            assert_eq!(again.id, opened.id);
            // a copy opened for recovery is the document it copies
            let recovered = client
                .doc_open_recovered(
                    &copy,
                    doc::Recovered {
                        file: None,
                        label: "Part7".into(),
                    },
                )
                .await
                .unwrap();
            assert_ne!(recovered.id, opened.id);
            assert_eq!((recovered.path, recovered.label), (None, "Part7".into()));
            assert_eq!(recovered.uid, saved.uid);
            let as_open = client
                .doc_open_recovered(
                    &copy,
                    doc::Recovered {
                        file: Some(path.clone()),
                        label: "Bracket".into(),
                    },
                )
                .await
                .unwrap();
            assert_eq!(as_open.id, opened.id, "that file is open already");
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    /// As the app's engine, the mock says so in its
    /// hello and saves under the engine's names alone, one per kind, any other path refused in the engine's words
    /// before anything changes; it opens a file by what it holds, whatever
    /// its name says.
    #[test]
    fn the_mock_keeps_to_the_engines_files() {
        let dir = scratch("own-files");
        let own = MockKernel::spawn().unwrap();
        let listed = |caps: &[String]| -> Vec<String> {
            caps.iter()
                .filter(|c| c.starts_with(doc::FILES_CAPABILITY_PREFIX))
                .cloned()
                .collect()
        };
        futures::executor::block_on(async {
            let hello = own.client.hello().await.unwrap();
            assert_eq!(
                listed(&hello.capabilities),
                ["files.volapart", "files.volaasm", "files.voladraw"]
            );

            let k = &own.client;
            let id = k.doc_new("Part1", true).await.unwrap().id;
            let refused = k
                .doc_save(id, Some(&dir.join("Bracket.FCStd")))
                .await
                .unwrap_err();
            assert_eq!(
                refused.rpc().unwrap().message,
                "This engine saves .volapart, .volaasm and .voladraw files. Name the file Bracket.volapart."
            );
            // an autosave's copy too, and nothing changed meanwhile
            let copy = k
                .doc_save_with(doc::SaveParams {
                    doc: id,
                    path: Some(dir.join("Part1-1.FCStd")),
                    copy: true,
                    data: [("view".to_owned(), json!({"planes": false}))].into(),
                    ..Default::default()
                })
                .await
                .unwrap_err();
            assert!(copy.rpc().unwrap().message.contains("Part1-1.volapart"));
            let tree = k.doc_tree(id).await.unwrap();
            assert_eq!((tree.path, tree.label.as_str()), (None, "Part1"));
            assert!(k.doc_data(id).await.unwrap().sections.is_empty());
            assert!(!dir.join("Bracket.FCStd").exists() && !dir.join("Part1-1.FCStd").exists());

            let path = dir.join("Bracket.volapart");
            let saved = k.doc_save(id, Some(&path)).await.unwrap();
            assert_eq!(saved.path.as_deref(), Some(path.as_path()));
            k.doc_close(id).await.unwrap();
            let opened = k.doc_open(&path).await.unwrap();
            assert_eq!(opened.label, "Bracket");
            k.doc_close(opened.id).await.unwrap();
            // a part named as a drawing opens as the part it is
            let named = dir.join("Other.voladraw");
            std::fs::copy(&path, &named).unwrap();
            // (read as the file it is, its label the saved part's; the
            // sample part would take the file's name)
            let other = k.doc_open(&named).await.unwrap();
            assert_eq!(other.label, "Bracket");
            // a file that is not one of its own is not opened
            let junk = dir.join("Notes.txt");
            std::fs::write(&junk, "not a part").unwrap();
            let refused = k.doc_open(&junk).await.unwrap_err();
            assert_eq!(
                refused.rpc().unwrap().message,
                format!(
                    "Notes.txt could not be read. It is not a {} file, or part of it is missing.",
                    cad_brand::APP
                )
            );
            // nor an algorithmic part, which it cannot run:
            // not made, not opened from its script, whatever the file is named,
            // no call of one answered, and none offered
            let algo_refused = format!(
                "Knob.{} is an algorithmic part. {NO_SCRIPTS}",
                cad_brand::ALGO_EXT
            );
            let script = dir.join(format!("Knob.{}", cad_brand::ALGO_EXT));
            std::fs::write(&script, "arg :d, 20.mm\npart_number \"K-#{d}\"\n").unwrap();
            let refused = k.doc_open(&script).await.unwrap_err();
            assert_eq!(refused.rpc().unwrap().message, algo_refused);
            let named = dir.join("Knob.volapart");
            std::fs::copy(&script, &named).unwrap();
            let refused = k.doc_open(&named).await.unwrap_err();
            assert!(
                refused
                    .rpc()
                    .unwrap()
                    .message
                    .contains(NO_SCRIPTS.english())
            );
            let made = k
                .call_typed::<doc::DocInfo>(
                    doc::NEW,
                    doc::NewParams {
                        label: "Knob".into(),
                        algorithmic: true,
                        ..Default::default()
                    },
                )
                .await
                .unwrap_err();
            assert_eq!(made.rpc().unwrap().message, NO_SCRIPTS);
            let run = k
                .call(
                    cad_protocol::methods::algo::SET_SCRIPT,
                    json!({"doc": 1, "script": ""}),
                )
                .await
                .unwrap_err();
            assert_eq!(run.rpc().unwrap().message, NO_SCRIPTS);
            assert!(
                !hello
                    .capabilities
                    .iter()
                    .any(|c| c == cad_protocol::methods::algo::CAPABILITY)
            );
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A sketch saved halfway through its edit: the file
    /// has what was drawn, the edit goes on, and Discard takes it back
    /// while the file and the name the save gave stay; kept unchanged, the
    /// edit leaves no undo step.
    #[test]
    fn a_save_halfway_through_an_edit_keeps_the_edit_going() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        let dir = scratch("mid-edit");
        futures::executor::block_on(async {
            let id = client.doc_new("Part1", true).await.unwrap().id;
            client
                .transaction_begin(id, cad_words::StepName::plain("New Sketch"))
                .await
                .unwrap();
            let made = client
                .sketch_create(sketch::CreateParams {
                    doc: id,
                    support: sketch::SketchSupport::BasePlane {
                        plane: sketch::BasePlane::Xy,
                    },
                    label: None,
                })
                .await
                .unwrap();
            client
                .sketch_apply(sketch::ApplyParams {
                    doc: id,
                    sketch: made.sketch.clone(),
                    name: cad_words::StepName::plain("Line"),
                    ops: vec![SketchOp::AddGeometry {
                        geometry: Geometry::Line {
                            start: [0.0, 0.0],
                            end: [10.0, 0.0],
                        },
                        construction: false,
                    }],
                    scope: Default::default(),
                })
                .await
                .unwrap();
            let path = dir.join("Bracket.vola");
            let saved = client
                .doc_save_with(doc::SaveParams {
                    doc: id,
                    path: Some(path.clone()),
                    ..Default::default()
                })
                .await
                .unwrap();
            assert_eq!(saved.label, "Bracket");
            // the edit goes on: a second transaction is refused
            assert!(
                client
                    .transaction_begin(id, cad_words::StepName::plain("Again"))
                    .await
                    .is_err()
            );
            client.transaction_abort(id).await.unwrap();
            let tree = client.doc_tree(id).await.unwrap();
            assert!(!tree.objects.contains_key(&made.sketch), "discarded");
            assert_eq!(tree.path.as_deref(), Some(path.as_path()), "its file stays");
            assert_eq!(tree.label, "Bracket");
            assert_eq!(tree.part.as_ref().unwrap().label, "Bracket");
            client.doc_close(id).await.unwrap();
            // the file has the sketch as it was drawn
            let opened = client.doc_open(&path).await.unwrap();
            let got = client.sketch_get(opened.id, &made.sketch).await.unwrap();
            assert_eq!(got.state.geometry.len(), 1);
            // saved in place mid-edit and kept as it was: no undo step
            let undo = client.doc_tree(opened.id).await.unwrap().undo;
            client
                .transaction_begin(opened.id, cad_words::StepName::plain("Edit Sketch1"))
                .await
                .unwrap();
            client.doc_save(opened.id, None).await.unwrap();
            client.transaction_commit(opened.id).await.unwrap();
            assert_eq!(client.doc_tree(opened.id).await.unwrap().undo, undo);
        });
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A commit or abort with no transaction open is refused, as
    /// the app's engine refuses it: an app that
    /// commits what it never opened fails its tests on the mock too.
    #[test]
    fn a_commit_or_abort_with_none_open_is_refused() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let id = client.doc_new("Part1", true).await.unwrap().id;
            for commit in [true, false] {
                let refused = if commit {
                    client.transaction_commit(id).await
                } else {
                    client.transaction_abort(id).await
                };
                let e = refused.unwrap_err().to_string();
                assert!(e.contains("No transaction is open"), "{e}");
            }
            // opened, it commits; once, as the engine's
            client
                .transaction_begin(id, cad_words::StepName::plain("Step"))
                .await
                .unwrap();
            client.transaction_commit(id).await.unwrap();
            assert!(client.transaction_commit(id).await.is_err());
        });
    }

    /// The bar between a feature and its sketch: the sketch
    /// a feature of its own above the bar, the feature below it; under the
    /// feature again, absorbed again.
    #[test]
    fn the_bar_between_a_feature_and_its_sketch() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client
                .doc_open(Path::new("/tmp/bracket.vola"))
                .await
                .unwrap();
            let tip = |feature: &str, before: bool| feature::SetTipParams {
                doc: info.id,
                feature: Some(feature.into()),
                before,
            };
            let rows = |tree: &DocumentState| {
                let part = tree.part.as_ref().unwrap();
                let rows: Vec<(String, Vec<String>)> = part
                    .features
                    .iter()
                    .map(|f| {
                        let children = f.children.iter().map(|c| c.to_string()).collect();
                        (f.name.to_string(), children)
                    })
                    .collect();
                (rows, part.tip.as_ref().map(|t| t.to_string()))
            };
            let tree = client.feature_set_tip(tip("Pad", true)).await.unwrap();
            let pad = |children: Vec<String>| ("Pad".to_owned(), children);
            assert_eq!(
                rows(&tree),
                (
                    vec![("Sketch".to_owned(), vec![]), pad(vec![])],
                    Some("Sketch".into())
                )
            );
            assert_eq!(tree.part.as_ref().unwrap().rollback_index(), 1);
            assert!(tree.objects[&ObjectName::from("Sketch")].visible, "shown");
            let tree = client.feature_set_tip(tip("Pad", false)).await.unwrap();
            assert_eq!(
                rows(&tree),
                (vec![pad(vec!["Sketch".into()])], Some("Pad".into()))
            );
        });
    }

    /// Mass Properties: each mock body is its cube, its
    /// inertia too.
    #[test]
    fn mass_properties_are_the_cubes() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client
                .doc_open(Path::new("/tmp/bracket.vola"))
                .await
                .unwrap();
            let r = client
                .part_mass_properties(evaluate::MassPropertiesParams::of(info.id))
                .await
                .unwrap();
            assert_eq!(r.bodies.len(), 1);
            assert_eq!(r.bodies[0].body, ObjectName::from("Pad"));
            assert_eq!(r.bodies[0].volume, Some(1000.0));
            // a 10 mm cube's about its centre at unit density, V·a²/6
            let i = r.bodies[0].inertia;
            assert!((i[0][0] - 1e5 / 6.0).abs() < 1e-9, "{i:?}");
            assert_eq!((i[1][1], i[2][2], i[0][1]), (i[0][0], i[0][0], 0.0));
            assert!(
                client
                    .shape_distance(evaluate::DistanceParams {
                        doc: info.id,
                        object: "Pad".into(),
                        a: cad_core::ids::ElementName("Face1".into()),
                        b: cad_core::ids::ElementName("Face2".into()),
                        object_b: None,
                        flat: false,
                        section: None,
                    })
                    .await
                    .is_err(),
                "no solids to measure"
            );
        });
    }

    /// Sections: the mock cuts the surface
    /// showcase's wing, whatever the part, as the first body asked.
    #[test]
    fn sections_are_the_showcases_wing() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client
                .doc_open(Path::new("/tmp/bracket.vola"))
                .await
                .unwrap();
            let r = client
                .part_sections(evaluate::SectionsParams {
                    doc: info.id,
                    bodies: Some(vec!["Nope".into(), "Pad".into()]),
                    span: Some([-2.0, 0.0, 0.0]),
                    stations: None,
                })
                .await
                .unwrap();
            assert_eq!(r.span, [-1.0, 0.0, 0.0]);
            assert_eq!(r.extent, [-450.0, 450.0]);
            let at: Vec<f64> = r.stations.iter().map(|s| s.at).collect();
            assert!(at.windows(2).all(|w| w[0] < w[1]), "{at:?}");
            for want in [0.0, -449.55, 449.55, 109.55, 110.45, -409.55] {
                assert!(
                    at.iter().any(|a| (a - want).abs() < 1e-9),
                    "{want} in {at:?}"
                );
            }
            let root = r.stations.iter().find(|s| s.at == 0.0).unwrap();
            assert_eq!(root.outlines.len(), 1);
            let o = &root.outlines[0];
            assert_eq!((o.body.as_str(), o.closed), ("Pad", true));
            let ys: Vec<f64> = o.points.iter().map(|p| p[1]).collect();
            let (le, te) = (
                ys.iter().copied().fold(f64::MAX, f64::min),
                ys.iter().copied().fold(f64::MIN, f64::max),
            );
            assert!(
                (le + 170.0).abs() < 1e-9 && (te - 150.0).abs() < 1e-9,
                "{le} {te}"
            );
            // at = 300 along -X is the part's x = -300
            let s = r.stations.iter().find(|s| (s.at - 300.0).abs() < 1e-9);
            assert!(s.is_none_or(|s| s.outlines[0].points.iter().all(|p| p[0] == -300.0)));
            let none = client
                .part_sections(evaluate::SectionsParams {
                    doc: info.id,
                    bodies: None,
                    span: Some([0.0, 0.0, 1.0]),
                    stations: Some(vec![0.0]),
                })
                .await
                .unwrap();
            assert!(
                none.stations[0].outlines.is_empty(),
                "the mock knows the span along X only"
            );
            assert!(
                !r.simplified,
                "the showcase's wing has no detail to pass over"
            );
            // the cap holds for stations asked for, as the engine's does; its own spacing is never refused
            let many = client
                .part_sections(evaluate::SectionsParams {
                    doc: info.id,
                    bodies: None,
                    span: None,
                    stations: Some((0..=evaluate::MAX_STATIONS).map(|i| i as f64).collect()),
                })
                .await;
            assert!(
                many.is_err(),
                "{} stations asked for",
                evaluate::MAX_STATIONS + 1
            );
            assert!(
                client
                    .part_sections(evaluate::SectionsParams {
                        doc: info.id,
                        bodies: Some(vec!["Nope".into()]),
                        ..Default::default()
                    })
                    .await
                    .is_err()
            );
        });
    }

    #[test]
    fn bodies_and_library_edits_are_undo_steps() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client
                .doc_open(Path::new("/tmp/bracket.vola"))
                .await
                .unwrap();
            let set = |change| part::SetBodiesParams {
                doc: info.id,
                bodies: vec!["Pad".into()],
                change,
                part: false,
                step: None,
            };
            let tree = client
                .part_set_bodies(set(part::BodyChange::Label(Some("Bracket".into()))))
                .await
                .unwrap();
            assert_eq!(tree.part.as_ref().unwrap().bodies[0].label, "Bracket");
            let tree = client
                .part_set_bodies(set(part::BodyChange::Material(Some("Steel".into()))))
                .await
                .unwrap();
            assert_eq!(tree.undo[..2], ["Apply Steel", "Rename Body"]);
            // a look: material and finish at once, one step
            client
                .part_set_bodies(set(part::BodyChange::Finish(Some("Gloss Paint".into()))))
                .await
                .unwrap();
            let tree = client
                .part_set_bodies(set(part::BodyChange::Look {
                    material: Some("Steel".into()),
                    finish: None,
                }))
                .await
                .unwrap();
            let b = &tree.part.as_ref().unwrap().bodies[0];
            assert_eq!(
                (b.material.as_deref(), b.finish.as_deref()),
                (Some("Steel"), None)
            );
            assert_eq!(tree.undo[..2], ["Apply Steel", "Apply Gloss Paint"]);
            let tree = client
                .part_library_step(part::LibraryStepParams {
                    doc: info.id,
                    step: 7,
                    name: cad_words::StepName::plain("Rename Material"),
                    renames: vec![part::LibraryRename {
                        kind: LookKind::Material,
                        from: "Steel".into(),
                        to: Some("Mild Steel".into()),
                    }],
                })
                .await
                .unwrap();
            let p = tree.part.as_ref().unwrap();
            assert_eq!(p.library_step, Some(7));
            assert_eq!(p.bodies[0].material.as_deref(), Some("Mild Steel"));
            let tree = client.doc_undo(info.id).await.unwrap();
            let p = tree.part.unwrap();
            assert_eq!(p.bodies[0].material.as_deref(), Some("Steel"));
            assert_eq!(p.library_step, None, "the step undone");
            let tree = client
                .part_set_bodies(set(part::BodyChange::Label(None)))
                .await
                .unwrap();
            assert_eq!(tree.part.unwrap().bodies[0].label, "Boss-Extrude1");
            client
                .object_set_label(info.id, &"Pad".into(), "Base")
                .await
                .unwrap();
            let tree = client.doc_tree(info.id).await.unwrap();
            assert_eq!(tree.part.unwrap().features[0].label, "Base");
            assert_eq!(tree.undo[0], "Rename");
        });
    }

    /// A mass typed over the material's is kept by the
    /// body as its material is: one undo step, named as the kernel names
    /// it; an empty one or null takes it off.
    #[test]
    fn a_mass_override_is_an_undo_step() {
        use cad_core::mass::MassOverride;
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client
                .doc_open(Path::new("/tmp/bracket.vola"))
                .await
                .unwrap();
            let set = |change| part::SetBodiesParams {
                doc: info.id,
                bodies: vec!["Pad".into()],
                change,
                part: false,
                step: None,
            };
            let typed = MassOverride {
                mass: Some(0.18),
                centre: [None, None, Some(12.0)],
                ..Default::default()
            };
            let tree = client
                .part_set_bodies(set(part::BodyChange::Mass(Some(typed))))
                .await
                .unwrap();
            assert_eq!(tree.part.as_ref().unwrap().bodies[0].mass, Some(typed));
            assert_eq!(tree.undo[0], "Override Mass");
            let tree = client.doc_undo(info.id).await.unwrap();
            assert_eq!(tree.part.as_ref().unwrap().bodies[0].mass, None);
            let tree = client.doc_redo(info.id).await.unwrap();
            assert_eq!(tree.part.as_ref().unwrap().bodies[0].mass, Some(typed));
            let tree = client
                .part_set_bodies(set(part::BodyChange::Mass(Some(MassOverride::default()))))
                .await
                .unwrap();
            assert_eq!(tree.part.as_ref().unwrap().bodies[0].mass, None);
            assert_eq!(tree.undo[0], "Remove Mass Override");
        });
    }

    #[test]
    fn sketch_ops_round_trip() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client.doc_new("Part1", true).await.unwrap();
            let created = client
                .sketch_create(sketch::CreateParams {
                    doc: info.id,
                    support: sketch::SketchSupport::BasePlane {
                        plane: sketch::BasePlane::Xy,
                    },
                    label: None,
                })
                .await
                .unwrap();
            let applied = client
                .sketch_apply(sketch::ApplyParams {
                    doc: info.id,
                    sketch: created.sketch.clone(),
                    name: cad_words::StepName::plain("Add lines"),
                    ops: vec![
                        SketchOp::AddGeometry {
                            geometry: Geometry::Line {
                                start: [0.0, 0.0],
                                end: [10.0, 0.0],
                            },
                            construction: false,
                        },
                        SketchOp::AddGeometry {
                            geometry: Geometry::Line {
                                start: [10.0, 0.0],
                                end: [10.0, 5.0],
                            },
                            construction: false,
                        },
                        SketchOp::AddConstraint {
                            kind: ConstraintKind::Coincident,
                            first: GeoRef {
                                geo: GeoId(0),
                                pos: PointPos::End,
                            },
                            second: Some(GeoRef {
                                geo: GeoId(1),
                                pos: PointPos::Start,
                            }),
                            third: None,
                            value: None,
                            driving: true,
                            picked_first: None,
                        },
                    ],
                    scope: Default::default(),
                })
                .await
                .unwrap();
            assert_eq!(applied.new_geometry, vec![GeoId(0), GeoId(1)]);
            assert_eq!(applied.state.geometry.len(), 2);
            assert_eq!(applied.state.constraints.len(), 1);
            assert_eq!(applied.state.solve.dof, 6, "8 params - coincident");
        });
    }

    #[test]
    fn drawings_over_the_wire() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let hello = client.hello().await.unwrap();
            assert!(hello.capabilities.iter().any(|c| c == drawing::CAPABILITY));
            let info = client.doc_new("Part1", true).await.unwrap();
            let front = drawing::ViewFrame {
                toward_viewer: [0.0, -1.0, 0.0],
                right: [1.0, 0.0, 0.0],
            };
            let view = client
                .drawing_project(drawing::ProjectParams {
                    hidden_at_most: None,
                    curves: None,
                    hide: vec![],
                    only: vec![],
                    configuration: None,
                    part: None,
                    doc: info.id,
                    object: "Part".into(),
                    frame: front,
                    section: None,
                    hidden: false,
                    tangent: true,
                    flat: None,
                    check: None,
                    state: None,
                    moves: vec![],
                    trails: vec![],
                })
                .await
                .unwrap();
            assert!(!view.curves.is_empty() && view.curves.iter().all(|c| c.visible));
            assert!(!view.revision.is_empty());
            let missing = client
                .drawing_project(drawing::ProjectParams {
                    hidden_at_most: None,
                    curves: None,
                    hide: vec![],
                    only: vec![],
                    configuration: None,
                    part: None,
                    doc: info.id,
                    object: "Nope".into(),
                    frame: front,
                    section: None,
                    hidden: true,
                    tangent: true,
                    flat: None,
                    check: None,
                    state: None,
                    moves: vec![],
                    trails: vec![],
                })
                .await
                .unwrap_err();
            assert_eq!(missing.rpc().unwrap().code, ErrorCode::ObjectNotFound);

            let source = view.curves[0].source.clone().unwrap();
            let added = client
                .drawing_reference_add(drawing::ReferenceAddParams {
                    doc: info.id,
                    object: "Part".into(),
                    holder: "Drawing1".into(),
                    elements: vec![source.clone(), ElementName("Vertex1".into())],
                    part: None,
                    flat: None,
                    component: None,
                    configuration: None,
                })
                .await
                .unwrap();
            assert_eq!(added.refs.len(), 2);
            let resolved = client
                .drawing_reference_resolve(info.id, added.refs.clone())
                .await
                .unwrap();
            assert_eq!(resolved.results[0].state, drawing::RefState::Ok);
            assert_eq!(resolved.results[0].element.as_ref(), Some(&source));
            assert!(matches!(
                resolved.results[1].geometry,
                Some(drawing::ElementGeometry::Point { .. })
            ));
            // by id: nothing written into the part; re-attaching adds anew
            assert!(!added.written);
            assert!(
                client
                    .drawing_reference_rebind(drawing::RebindParams {
                        doc: info.id,
                        reference: added.refs[1].clone(),
                        element: ElementName("Face1".into()),
                        part: None,
                    })
                    .await
                    .is_err()
            );
            client
                .drawing_reference_remove(info.id, vec![added.refs[0].clone()])
                .await
                .unwrap();
            let resolved = client
                .drawing_reference_resolve(info.id, added.refs.clone())
                .await
                .unwrap();
            assert_eq!(resolved.results[0].state, drawing::RefState::Ok);
            assert_eq!(
                resolved.results[1].element,
                Some(ElementName("Vertex1".into()))
            );
            // not an undo step
            assert!(client.doc_tree(info.id).await.unwrap().undo.is_empty());
            let unknown = client
                .drawing_reference_add(drawing::ReferenceAddParams {
                    doc: info.id,
                    object: "Part".into(),
                    holder: "Drawing1".into(),
                    elements: vec![ElementName("Edge9999".into())],
                    part: None,
                    flat: None,
                    component: None,
                    configuration: None,
                })
                .await
                .unwrap_err();
            assert_eq!(unknown.rpc().unwrap().code, ErrorCode::InvalidParams);
            // the selection's ids: one each, found again as
            // the element they name, an element the part lacks lost;
            // nothing written, no undo step
            let ids = client
                .part_element_ids(
                    info.id,
                    "Part".into(),
                    vec![source.clone(), ElementName("Face9999".into())],
                )
                .await
                .unwrap();
            let ids: Vec<String> = ids.into_iter().map(Option::unwrap).collect();
            let found = client
                .drawing_reference_resolve(info.id, ids)
                .await
                .unwrap()
                .results;
            assert_eq!(found[0].state, drawing::RefState::Ok);
            assert_eq!(found[0].element.as_ref(), Some(&source));
            assert_eq!(found[1].state, drawing::RefState::Lost);
            assert!(client.doc_tree(info.id).await.unwrap().undo.is_empty());
        });
    }

    /// The modelling features are calls the mock takes on
    /// the wire and refuses, as every solid feature: it has no geometry.
    /// Of the tools, it builds an Import and a Delete Body only.
    #[test]
    fn the_modelling_features_need_an_engine_that_builds_solids() {
        use cad_protocol::methods::feature::{CreateParams, ToolCall};
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let info = client
                .doc_open(Path::new("/tmp/bracket.vola"))
                .await
                .unwrap();
            for tool in cad_tools::ALL.iter().filter(|t| {
                t.id.starts_with("feature.")
                    && ![cad_tools::IMPORT.id, cad_tools::DELETE_BODY.id].contains(&t.id)
            }) {
                let err = client
                    .feature_create(CreateParams {
                        doc: info.id,
                        call: ToolCall::of(tool),
                        label: None,
                        scope: Default::default(),
                        expressions: Default::default(),
                        progress: None,
                    })
                    .await
                    .unwrap_err();
                assert_eq!(
                    err.rpc().unwrap().code,
                    ErrorCode::NotImplemented,
                    "{}",
                    tool.id
                );
            }
        });
    }

    /// Every method the protocol lists, the mock answers too: `sketch.solve` reports as `sketch.apply` does,
    /// and `object.properties` names nothing (the mock has no engine
    /// properties) but refuses an object that is not there.
    #[test]
    fn it_solves_a_sketch_and_lists_an_objects_properties() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(async {
            let id = client.doc_new("Part1", true).await.unwrap().id;
            let made = client
                .sketch_create(sketch::CreateParams {
                    doc: id,
                    support: sketch::SketchSupport::BasePlane {
                        plane: sketch::BasePlane::Xy,
                    },
                    label: None,
                })
                .await
                .unwrap();
            let applied = client
                .sketch_apply(sketch::ApplyParams {
                    doc: id,
                    sketch: made.sketch.clone(),
                    name: cad_words::StepName::plain("Line"),
                    ops: vec![SketchOp::AddGeometry {
                        geometry: Geometry::Line {
                            start: [0.0, 0.0],
                            end: [10.0, 0.0],
                        },
                        construction: false,
                    }],
                    scope: Default::default(),
                })
                .await
                .unwrap();
            let report = client.sketch_solve(id, &made.sketch).await.unwrap();
            assert_eq!(report, applied.state.solve);
            assert_eq!(report.dof, 4);
            let props = client.object_properties(id, &made.sketch).await.unwrap();
            assert!(props.properties.is_empty());
            let err = client
                .object_properties(id, &ObjectName("Nothing".into()))
                .await
                .unwrap_err();
            assert_eq!(err.rpc().unwrap().code, ErrorCode::ObjectNotFound);
        });
    }

    #[test]
    fn disconnect_fails_pending_calls() {
        let mock = MockKernel::spawn().unwrap();
        let client = mock.client.clone();
        futures::executor::block_on(client.shutdown()).unwrap();
        mock.server_thread.join().unwrap();
        let err = client.call_blocking(kernel::HELLO, json!({})).unwrap_err();
        assert!(matches!(
            err,
            KernelError::Disconnected(_) | KernelError::Transport(_)
        ));
    }
}
