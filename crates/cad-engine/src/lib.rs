//! # cad-engine
//!
//! The app's own engine, the program the app talks to through the protocol, started by
//! `cad-kernel`'s launcher. A method it does not build answers `not_implemented`.
//!
//! - [`Engine`]: the documents and the dispatch of a request to its
//!   handler (in-process, so tests and the speed gate drive it without a
//!   pipe); a save answers later, from a worker ([`Reply::Later`]);
//! - the document model's side: `doc.*` over transactions, undo and
//!   redo, the journal ([`Engine::recover`]); `object.*`; `variable.*`;
//!   the timeline's `feature.move`, `feature.set_tip` and
//!   `feature.suppress`; multi-body parts (`part`: bodies folded along
//!   the timeline);
//! - `.vola` (`files`): saved from a snapshot on a worker, opened
//!   whole or refused, building nothing;
//! - `server`: the program's loop: frames in, frames out, a stop reaching
//!   the request in flight, a panic failing its request and not the engine.
//!
//! ## Licence
//!
//! LGPL-2.1-or-later. Copyright (C) 2026 The Volastra authors.
//!
//! Parts are ported from FreeCAD (its `src/App`) and changed since. FreeCAD's code in them is
//! copyright (c) Juergen Riegel, Werner Mayer, Victor Titov (DeepSOIC), Nathan Miller,
//! Jan Rheinländer, Zheng Lei (realthunder), Uwe Stöhr, Eivind Kvedalen, the FreeCAD
//! Project Association and FreeCAD's other authors.

use cad_words::engine::lib as words;
pub mod algo;
pub mod assembly;
mod base;
mod bodies;
mod body_numbers;
mod calls;
mod configurations;
mod doc;
mod drawing_components;
mod drawings;
mod export;
pub mod fcstd;
mod features;
mod files;
mod free;
mod geometry;
pub(crate) mod hole_callouts;
mod hole_positions;
mod import;
pub(crate) mod inside;
mod interface;
mod interference;
mod measuring;
mod merge;
pub(crate) mod mesh_cache;
mod near;
mod objects;
mod opens;
pub mod part;
mod part_templates;
mod printed;
mod properties;
pub mod published;
mod refgeom;
pub(crate) mod results_cache;
pub mod script;
mod section_faces;
mod sections;
mod server;
mod shapes;
pub(crate) mod shared_mesh;
mod sheets;
mod side_by_side;
mod sketch_model;
mod sketches;
mod surfaceops;
mod surfaces;
mod templates;
mod tree;
mod underlay;
mod variables;
mod weight_cache;

pub use cad_model::Options;
pub use doc::Doc;
pub use files::Snapshot;
pub use server::{leave, serve};

use cad_core::ids::DocId;
use cad_model::journal::{Base, Entry, JournalWriter};
use cad_occt::Cancel;
use cad_protocol::assembly as passembly;
use cad_protocol::envelope::{AttachmentMeta, ErrorCode, RpcError};
use cad_protocol::methods::{
    configuration, doc as pdoc, drawing, feature, kernel, object, part as ppart, property, shape,
    sketch, variable,
};
use cad_protocol::{PROTOCOL_VERSION, evaluate};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

/// What a handler answers: the result, and its binary attachments.
pub type Answer = Result<(Value, Vec<(AttachmentMeta, Vec<u8>)>), RpcError>;

/// What finishes a request back on the engine's thread, after its work
/// on a worker: it gives the answer.
pub type Finish = Box<dyn FnOnce(&mut Engine) -> Answer + Send>;

/// Work a request does on a worker thread (a save writing its file),
/// then finished on the engine's thread.
pub type Later = Box<dyn FnOnce() -> Finish + Send>;

/// Where an event goes (an Import's `feature.progress`): its name, its
/// params and attachments, written before the request's answer.
pub type Events = Arc<dyn Fn(&str, Value, Vec<(AttachmentMeta, Vec<u8>)>) + Send + Sync>;

/// A request answered now, or later from a worker while the engine goes
/// on with the next ones.
pub enum Reply {
    Now(Answer),
    Later(Later),
}

/// The engine's name, as `kernel.hello` gives it to people: the product's
/// (Settings' About names it as the Engine, a file as what wrote it).
pub const NAME: &str = cad_brand::APP;

/// A failure in the protocol's terms: a message of the catalogue goes by its
/// id and arguments, which the app draws in its language,
/// with its English beside them.
pub(crate) fn fail(code: ErrorCode, message: impl Into<cad_words::Text>) -> RpcError {
    RpcError::new(code, message)
}

pub(crate) fn refuse(message: impl Into<cad_words::Text>) -> RpcError {
    fail(ErrorCode::InvalidParams, message)
}

/// `e` said of one pick: the one at `index` among input `input`'s picks,
/// by its tool contract's id (feature.create's `refused`). The app lights that
/// entry of the tool's box refused, `e`'s
/// sentence its reason, as it lights a pick a build could not use: a
/// refusal of the whole call left the box all fine beside the sentence,
/// with no word of which pick it meant.
pub(crate) fn of_pick(mut e: RpcError, input: &str, index: usize) -> RpcError {
    let said = cad_protocol::methods::feature::PicksRefused {
        refused: vec![cad_protocol::methods::feature::PickAt {
            input: input.to_owned(),
            index,
        }],
    };
    e.data = serde_json::to_value(said).ok();
    e
}

pub(crate) fn not_built(what: cad_words::Msg) -> RpcError {
    fail(
        ErrorCode::NotImplemented,
        words::what_is_not_built_in_this(what),
    )
}

pub(crate) fn params<T: serde::de::DeserializeOwned>(p: Value) -> Result<T, RpcError> {
    serde_json::from_value(p).map_err(|e| refuse(cad_words::Text::verbatim(e.to_string())))
}

pub(crate) fn plain(v: impl serde::Serialize) -> Answer {
    Ok((json!(v), vec![]))
}

/// Every open document, and what the engine keeps between requests.
pub struct Engine {
    pub docs: BTreeMap<DocId, Doc>,
    next_doc: u32,
    /// The start's own value, in every mesh key (keys name one mesh for
    /// the engine's life).
    nonce: u64,
    /// The meshes made, by key.
    pub(crate) meshes: shapes::MeshStore,
    /// The meshes an Interference Analysis under way tells bodies apart by.
    pub(crate) skins: near::Skins,
    /// Each body weighed for Mass Properties, kept while its build is.
    pub(crate) weighed: measuring::Weighings,
    /// Drawings' projections, and the references they took.
    pub(crate) drawings: drawings::Store,
    /// References through an assembly's components.
    pub(crate) drawing_components: drawing_components::Store,
    /// The request in flight's cancel token (`kernel.stop`).
    pub cancel: Cancel,
    pub shutdown: bool,
    /// Each sketch's solver, kept between requests (a cache).
    pub(crate) sketches: sketches::Solvers,
    /// What the engine was started with.
    pub options: Options,
    /// Its rebuilds' pool, when the options size one.
    pub(crate) pool: Option<Arc<rayon::ThreadPool>>,
    /// Where events go while a request runs (the server's frames; a test
    /// listening); none: nowhere.
    pub events: Option<Events>,
    /// The request in flight's attachments (a part's result sent over).
    pub attachments: Vec<Vec<u8>>,
    /// Where documents whose files moved are now, by uid
    /// (`assembly.found_parts`): a part whose file went to
    /// Imbrex, for every assembly here to find.
    pub(crate) found: Arc<BTreeMap<String, std::path::PathBuf>>,
}

impl Default for Engine {
    fn default() -> Self {
        Engine::new(0)
    }
}

impl Engine {
    /// An engine numbering its documents after `base` (the app runs an
    /// engine per document, each numbering apart: `CAD_DOC_BASE`).
    pub fn new(base: u32) -> Engine {
        Engine::with_options(base, Options::from_env())
    }

    /// An engine with these options rather than the environment's.
    pub fn with_options(base: u32, options: Options) -> Engine {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64)
            ^ (std::process::id() as u64) << 32;
        let pool = (options.threads > 0)
            .then(|| {
                rayon::ThreadPoolBuilder::new()
                    .num_threads(options.threads)
                    .thread_name(|k| format!("cad-engine-{k}"))
                    .build()
                    .ok()
                    .map(Arc::new)
            })
            .flatten();
        // an Import of an algorithmic part runs its script with this engine's
        // results cache
        let (cache, budget) = (options.results_cache.clone(), options.results_cache_budget);
        cad_features::import::read_scripts_with(Arc::new(move |script, values, cancel| {
            let reads = algo::Reads {
                cache: cache.clone(),
                budget,
                cancel: cancel.clone(),
                found: Arc::default(),
            };
            algo::script_found(script, values, &reads)
        }));
        Engine {
            docs: BTreeMap::new(),
            next_doc: base,
            nonce,
            meshes: shapes::MeshStore::default(),
            skins: near::Skins::default(),
            weighed: measuring::Weighings::default(),
            drawings: drawings::Store::default(),
            drawing_components: drawing_components::Store::default(),
            cancel: Cancel::new(),
            shutdown: false,
            sketches: sketches::Solvers::default(),
            options,
            pool,
            events: None,
            attachments: vec![],
            found: Arc::default(),
        }
    }

    /// A document made or opened becomes the engine's: its pool, its undo
    /// budget and results kept, and its journal from `base`.
    pub(crate) fn adopt(&self, d: &mut Doc, base: Base) {
        d.pool = self.pool.clone();
        d.events = self.events.clone();
        d.results.keep = self.options.results_kept;
        d.model.set_budget(self.options.undo_budget);
        d.model.take_records();
        if let Some(dir) = &self.options.journal_dir {
            let saved = matches!(base, Base::Saved { .. });
            let mut first = vec![Entry::Start {
                uid: d.uid.clone(),
                base,
            }];
            if saved {
                first.push(Entry::History {
                    history: d.model.history.clone(),
                });
            }
            let path = files::journal_path(dir, &d.uid, self.nonce, d.id);
            match JournalWriter::create(&path, &first) {
                Ok(w) => d.journal = Some(w),
                Err(err) => log::warn!("{} has no journal: {err}", d.label),
            }
        }
    }

    /// Reopens a document from its journal (its last save, or a new part,
    /// and every change after): what an engine started again after a crash
    /// does for its tab. The journal goes on from there.
    pub fn recover(&mut self, journal: &std::path::Path) -> Result<DocId, cad_words::Text> {
        files::recover(self, journal)
    }

    /// Writes every document's changes since the last request to its
    /// journal.
    pub fn flush_journals(&mut self) {
        for d in self.docs.values_mut() {
            // the Base's blobs no step names any longer, freed
            base::forget_unnamed(d);
            if let Err(err) = d.flush_journal() {
                log::warn!("{}'s journal could not be written: {err}", d.label);
            }
        }
    }

    /// The folders of what its assemblies keep in their own files, off the
    /// disk: the engine leaves without dropping its documents
    /// (`server::leave`).
    pub(crate) fn forget_inside(&self) {
        for own in self.docs.values().filter_map(|d| d.inside.as_ref()) {
            own.remove();
        }
    }

    pub(crate) fn doc(&self, id: DocId) -> Result<&Doc, RpcError> {
        self.docs.get(&id).ok_or_else(|| {
            fail(
                ErrorCode::DocumentNotFound,
                cad_words::engine::lib::THAT_DOCUMENT_IS_NOT_OPEN,
            )
        })
    }

    pub(crate) fn doc_mut(&mut self, id: DocId) -> Result<&mut Doc, RpcError> {
        self.docs.get_mut(&id).ok_or_else(|| {
            fail(
                ErrorCode::DocumentNotFound,
                cad_words::engine::lib::THAT_DOCUMENT_IS_NOT_OPEN,
            )
        })
    }

    pub(crate) fn new_id(&mut self) -> DocId {
        self.next_doc += 1;
        DocId(self.next_doc)
    }

    /// How many body meshes it has made since it started: a body whose mesh
    /// is kept is not meshed again (a fold meshes only what it changed).
    pub fn meshes_made(&self) -> u64 {
        self.meshes.made()
    }

    /// How many body meshes it keeps: what a test reads to know that one
    /// nothing can ask for again is let go of.
    pub fn meshes_kept(&self) -> usize {
        self.meshes.kept()
    }

    /// Answers one request, all of it here (a save's work too): what tests
    /// and the speed gate call. Never panics on what it is sent; a panic
    /// in a handler is the caller's to catch. The journal has every change
    /// when it returns.
    pub fn handle(&mut self, method: &str, p: Value) -> Answer {
        self.handle_with(method, p, vec![])
    }

    /// [`Engine::handle`] of a request with attachments.
    pub fn handle_with(&mut self, method: &str, p: Value, attachments: Vec<Vec<u8>>) -> Answer {
        self.attachments = attachments;
        let answer = match self.dispatch(method, p) {
            Reply::Now(a) => a,
            Reply::Later(work) => work()(self),
        };
        self.flush_journals();
        answer
    }

    /// Starts answering one request: now, or a [`Reply::Later`] whose work
    /// runs on a worker (the server's) and whose finish comes back here.
    pub fn dispatch(&mut self, method: &str, p: Value) -> Reply {
        match method {
            pdoc::SAVE => match params(p) {
                Ok(p) => files::save(self, p),
                Err(e) => Reply::Now(Err(e)),
            },
            _ => Reply::Now(self.answer(method, p)),
        }
    }

    fn answer(&mut self, method: &str, p: Value) -> Answer {
        // what Free mode has none of, refused by name before anything is done
        if let Some(err) = free::refused(self, method, &p) {
            return Err(err);
        }
        // what an algorithmic part's script makes, refused by name
        if let Some(err) = algo::refused(self, method, &p) {
            return Err(err);
        }
        // a part whose open left its rebuild for later takes only a look
        // until it is built
        if let Some(err) = files::due_refuses(self, method, &p) {
            return Err(err);
        }
        match method {
            kernel::HELLO => plain(kernel::HelloResult {
                protocol_version: PROTOCOL_VERSION,
                engine: NAME.into(),
                engine_version: cad_brand::VERSION.into(),
                components: [
                    ("OCCT".to_owned(), "8.0.1".to_owned()),
                    ("Rust".to_owned(), "2024".to_owned()),
                ]
                .into_iter()
                .collect(),
                platform: std::env::consts::OS.into(),
                capabilities: vec![
                    "solids".into(),
                    // the files it saves, one extension per kind
                    // (`files.<extension>`)
                    concat!("files.", cad_brand::part_ext!()).into(),
                    concat!("files.", cad_brand::assembly_ext!()).into(),
                    concat!("files.", cad_brand::drawing_ext!()).into(),
                    concat!("files.", cad_brand::algo_ext!()).into(),
                    // a part written as a script
                    cad_protocol::methods::algo::CAPABILITY.into(),
                    sketch::SOLVE_STATE_CAPABILITY.into(),
                    sketch::SPACE_CAPABILITY.into(),
                    // STEP read into an Import, saying how far it is, and written
                    // by part.export with STL and 3MF
                    pdoc::IMPORT_STEP_CAPABILITY.into(),
                    pdoc::IMPORT_PROGRESS_CAPABILITY.into(),
                    // a CAD part's bodies into an Import, as a reference
                    pdoc::IMPORT_CAD_CAPABILITY.into(),
                    ppart::EXPORT_CAPABILITY.into(),
                    ppart::SHEET_METAL_CAPABILITY.into(),
                    // the Base, Collapse and Free mode
                    ppart::FREE_CAPABILITY.into(),
                    cad_protocol::methods::configuration::CAPABILITY.into(),
                    cad_protocol::methods::property::CAPABILITY.into(),
                    cad_protocol::methods::feature::SPLIT_SURFACE_CAPABILITY.into(),
                    // Assemblies, over their parts' published results
                    passembly::CAPABILITY.into(),
                    ppart::RESULT_CAPABILITY.into(),
                    // Drawings' views, exact hidden lines and sections
                    drawing::CAPABILITY.into(),
                    drawing::PUBLISHED_CAPABILITY.into(),
                ],
                // every tool's contract: it builds them all
                tools: kernel::ToolVersion::every(),
            }),
            kernel::SHUTDOWN => {
                self.shutdown = true;
                plain(Value::Null)
            }
            // answered after what it stops (the server's)
            kernel::STOP => plain(Value::Null),
            pdoc::NEW => {
                let p: pdoc::NewParams = params(p)?;
                let id = self.new_id();
                // a template's one sketch, empty
                let mut d = if p.template {
                    templates::doc_of(
                        id,
                        &p.label,
                        p.content.as_deref().unwrap_or(&Default::default()),
                    )?
                } else {
                    Doc::new(id, &p.label)
                };
                if p.assembly {
                    d.assembly = Some(assembly::State::default());
                    assembly::refresh(&mut d);
                }
                // a part its script makes, the script empty
                // or the one given, run
                d.algo = p.algorithmic && !p.assembly && !p.template;
                let kind = match (p.template, p.assembly, d.algo) {
                    (true, _, _) => "template",
                    (_, true, _) => "assembly",
                    (_, _, true) => files::ALGO_KIND,
                    _ => "part",
                };
                let base = match p.script.filter(|_| d.algo) {
                    Some(text) => algo::start(self, &mut d, &text)?,
                    None => Base::New {
                        kind: kind.into(),
                        label: p.label.clone(),
                        content: p
                            .content
                            .as_ref()
                            .and_then(|c| serde_json::to_value(c).ok()),
                    },
                };
                self.adopt(&mut d, base);
                let info = d.info();
                self.docs.insert(id, d);
                plain(info)
            }
            pdoc::OPEN => files::open(self, params(p)?),
            cad_protocol::methods::algo::SET_SCRIPT => algo::set_script(self, params(p)?),
            cad_protocol::methods::algo::SET_ARGUMENTS => algo::set_arguments(self, params(p)?),
            cad_protocol::methods::algo::DECLARED => algo::declared(self, params(p)?),
            cad_protocol::methods::algo::RESULT => algo::file_result(self, params(p)?),
            cad_protocol::methods::algo::BAKE => algo::bake(self, params(p)?),
            cad_protocol::methods::algo::CHECK => algo::check(self, params(p)?),
            cad_protocol::methods::algo::FUNCTIONS => algo::functions(self),
            cad_protocol::methods::algo::RELOAD => algo::reload(self, params(p)?),
            cad_protocol::methods::algo::BUILD_TO => algo::build_to(self, params(p)?),
            cad_protocol::methods::algo::QUERY_OF => algo::query_of(self, params(p)?),
            pdoc::DATA => {
                let p: pdoc::DocParams = params(p)?;
                plain(pdoc::DataResult {
                    sections: self.doc(p.doc)?.data.clone(),
                })
            }
            pdoc::CLOSE => {
                let p: pdoc::DocParams = params(p)?;
                if let Some(mut d) = self.docs.remove(&p.doc) {
                    // closed whole: nothing to recover
                    let _ = d.flush_journal();
                    if let Some(j) = d.journal.take() {
                        let _ = std::fs::remove_file(j.path());
                        let _ = std::fs::remove_file(files::next_journal(j.path()));
                        // an algorithmic part's base
                        let _ = std::fs::remove_file(j.path().with_extension("base"));
                        let _ = std::fs::remove_dir_all(import::files_beside(j.path()));
                    }
                }
                self.sketches.forget(p.doc);
                self.weighed.forget(p.doc);
                self.drawings.forget(p.doc);
                self.drawing_components.forget(p.doc);
                self.meshes.forget(p.doc);
                self.skins = near::Skins::default();
                if self.docs.is_empty() {
                    cad_occt::surfaces::forget_kept();
                    cad_occt::forget_faces();
                }
                plain(Value::Null)
            }
            pdoc::LIST => plain(self.docs.values().map(Doc::info).collect::<Vec<_>>()),
            pdoc::RENAME => {
                let p: pdoc::RenameParams = params(p)?;
                let name = p.name.trim().to_owned();
                if name.is_empty() {
                    return Err(refuse(words::TYPE_A_NAME));
                }
                let d = self.doc_mut(p.doc)?;
                d.label = name.clone();
                // one an assembly keeps in its file is called what its `file`
                // section says, and is told so at once
                if let Some(own) = d.data.get_mut("file").and_then(Value::as_object_mut)
                    && own.contains_key("name")
                    && d.path
                        .as_deref()
                        .is_some_and(cad_core::assembly::kept_inside)
                {
                    own.insert("name".into(), name.clone().into());
                }
                // the document's name, outside its history
                d.note(json!({ "label": name }));
                plain(d.info())
            }
            pdoc::SET_FILE => {
                let p: pdoc::SetFileParams = params(p)?;
                let d = self.doc_mut(p.doc)?;
                if !p.path.is_file() {
                    return Err(refuse(words::THAT_FILE_IS_NOT_THERE));
                }
                d.note(json!({ "file": p.path }));
                d.path = Some(p.path);
                plain(d.info())
            }
            pdoc::TREE => {
                let p: pdoc::DocParams = params(p)?;
                plain(tree::tree(self.doc(p.doc)?))
            }
            pdoc::RECOMPUTE => {
                // Rebuild: everything, unless asked otherwise (`force`)
                let force = p.get("force").and_then(Value::as_bool).unwrap_or(true);
                let p: pdoc::DocParams = params(p)?;
                let cancel = self.cancel.clone();
                let d = self.doc_mut(p.doc)?;
                let report = d.rebuild_with(&cancel, force);
                if force {
                    // what it built may differ from the same inputs' before:
                    // every mesh named anew, the client keeping none
                    d.rebuilds += 1;
                }
                let answer = plain(d.recompute_result(&report));
                if force {
                    self.meshes.rebuilt(p.doc);
                }
                answer
            }
            pdoc::REBUILD => files::rebuild(self, params(p)?),
            pdoc::UNDO | pdoc::REDO => {
                let p: pdoc::DocParams = params(p)?;
                let cancel = self.cancel.clone();
                let d = self.doc_mut(p.doc)?;
                d.no_session()?;
                let own = assembly::own::used(d);
                let done = if method == pdoc::UNDO {
                    d.model.undo()
                } else {
                    d.model.redo()
                }
                .map_err(|e| refuse(e.text()))?;
                if done.is_some() {
                    // an algorithmic part is unsaved where its script is not
                    // its file's
                    d.modified = !d.algo || algo::unsaved(d);
                }
                assembly::own::carry(d, &own);
                d.rebuild(&cancel);
                plain(tree::tree(d))
            }
            pdoc::TRANSACTION_BEGIN => {
                let p: pdoc::TransactionParams = params(p)?;
                let d = self.doc_mut(p.doc)?;
                d.no_session()?;
                d.model
                    .begin(p.name.as_str())
                    .map_err(|_| refuse(doc::FINISH_FIRST))?;
                d.app_open = true;
                d.sessions += 1;
                d.copies_out.clear();
                d.saved_in_session = false;
                plain(Value::Null)
            }
            pdoc::TRANSACTION_COMMIT | pdoc::TRANSACTION_ABORT => {
                let p: pdoc::DocParams = params(p)?;
                let cancel = self.cancel.clone();
                let d = self.doc_mut(p.doc)?;
                if !d.app_open {
                    return Err(refuse(words::NO_TRANSACTION_IS_OPEN));
                }
                if method == pdoc::TRANSACTION_COMMIT {
                    // a Velar the preview solved coarse, now in full: in the step being committed
                    crate::surfaces::settle(&mut d.model);
                    // in Free mode what the tool made folds into the Base
                    // first; refused, the transaction stays open
                    if crate::free::folds(d) {
                        crate::free::fold(d, &cancel)?;
                    }
                    d.app_open = false;
                    let kept = d.model.history.open.as_ref().is_some_and(|s| !s.is_empty());
                    d.model.commit().map_err(|e| refuse(e.text()))?;
                    d.modified |= kept;
                    // a merged script: its file's or not
                    if d.algo {
                        d.modified = algo::unsaved(d);
                    }
                } else {
                    d.app_open = false;
                    d.model.abort().map_err(|e| refuse(e.text()))?;
                    // a save in the transaction wrote what is now taken
                    // back: the file is not the document
                    d.modified |= d.saved_in_session;
                    if let Some(merge) = d.merge.take() {
                        merge.given_up(d);
                    }
                }
                d.saved_in_session = false;
                d.merge = None;
                d.rebuild(&cancel);
                if let Some(d) = self.docs.get(&p.doc) {
                    self.meshes.settle(d);
                }
                plain(Value::Null)
            }
            object::SET_VISIBLE => {
                let p: object::SetVisibleParams = params(p)?;
                let d = self.doc_mut(p.doc)?;
                let id = d.object_id(&p.object)?;
                // what shows is the view's: no undo step
                d.set_visible(id, p.visible);
                plain(Value::Null)
            }
            object::SET_LABEL => {
                let p: object::SetLabelParams = params(p)?;
                let d = self.doc_mut(p.doc)?;
                let id = d.object_id(&p.object)?;
                if !p.label.trim().is_empty() {
                    let label = p.label.clone();
                    d.step("Rename", |m| {
                        m.set(id, |o| o.label = label).map_err(|e| refuse(e.text()))
                    })?;
                }
                plain(Value::Null)
            }
            object::PROPERTIES => objects::properties(self, params(p)?),
            object::DELETE => objects::delete(self, params(p)?),
            ppart::DELETE_FEATURES => objects::delete_features(self, params(p)?),
            // every feature folded into the Base
            ppart::COLLAPSE => base::collapse(self, params(p)?),
            // Free mode and back
            ppart::SET_MODE => free::set_mode(self, params(p)?),
            // Edit of a body a tool made
            ppart::REMAKE => free::remake(self, params(p)?),
            ppart::LIBRARY_STEP => objects::library_step(self, params(p)?),
            // what the user gives a body: its name, material, finish, mass
            ppart::SET_BODIES => bodies::set_bodies(self, params(p)?),
            variable::SET => variables::set(self, params(p)?),
            variable::RENAME => variables::rename(self, params(p)?),
            variable::DELETE => variables::delete(self, params(p)?),
            configuration::ADD => configurations::add(self, params(p)?),
            configuration::RENAME => configurations::rename(self, params(p)?),
            configuration::DELETE => configurations::delete(self, params(p)?),
            configuration::SET_DEFAULT => configurations::set_default(self, params(p)?),
            configuration::SET_DISPLAY_ONLY => configurations::set_display_only(self, params(p)?),
            configuration::MOVE => configurations::move_to(self, params(p)?),
            configuration::SHOW => configurations::show(self, params(p)?),
            configuration::VARY => configurations::vary(self, params(p)?),
            configuration::SET_VALUE => configurations::set_value(self, params(p)?),
            configuration::LEAVE_OUT => configurations::leave_out(self, params(p)?),
            configuration::VARY_MATERIAL => configurations::vary_material(self, params(p)?),
            configuration::SET_MATERIAL => configurations::set_material(self, params(p)?),
            configuration::BUILD => configurations::build(self, params(p)?),
            configuration::BAKE => configurations::bake(self, params(p)?),
            configuration::MESH => configurations::mesh(self, params(p)?),
            configuration::TABLE => configurations::table(self, params(p)?),
            configuration::SET_USE => assembly::set_use(self, params(p)?),
            configuration::SET_PROPERTY => configurations::set_property(self, params(p)?),
            configuration::SET_BODY => body_numbers::set_body(self, params(p)?),
            // a model's properties
            property::ADD => properties::add(self, params(p)?),
            property::RENAME => properties::rename(self, params(p)?),
            property::DELETE => properties::delete(self, params(p)?),
            property::MOVE => properties::move_to(self, params(p)?),
            property::SET => properties::set(self, params(p)?),
            property::SET_REQUIRED => properties::set_required(self, params(p)?),
            property::SET_KIND => properties::set_kind(self, params(p)?),
            property::USE_TEMPLATE => properties::use_template(self, params(p)?),
            property::REMOVE_TEMPLATE => properties::remove_template(self, params(p)?),
            property::SET_BODY_RULE => body_numbers::set_rule(self, params(p)?),
            property::SET_BODY_ROLE => body_numbers::set_role(self, params(p)?),
            sketch::CREATE => sketches::create(self, params(p)?),
            sketch::GET => sketches::get(self, params(p)?),
            sketch::STATES => sketches::states(self, params(p)?),
            sketch::APPLY => sketches::apply(self, params(p)?),
            sketch::SOLVE => sketches::solve(self, params(p)?),
            sketch::MOVE_POINT => sketches::move_point(self, params(p)?),
            sketch::SOLVE_STATE => sketches::solve_state(self, params(p)?),
            sketch::SAVE_TEMPLATE => templates::save(self, params(p)?),
            sketch::READ_TEMPLATE => templates::read(self, params(p)?),
            sketch::PART_TEMPLATE => part_templates::get(self, params(p)?),
            sketch::KEEP_TEMPLATE => part_templates::keep_copy(self, params(p)?),
            sketch::RENAME_TEMPLATE => part_templates::rename(self, params(p)?),
            sketch::DELETE_TEMPLATE => part_templates::delete(self, params(p)?),
            sketch::UPDATE_COPIES => part_templates::update_copies(self, params(p)?),
            sketch::HELD_TEMPLATE => part_templates::held(self, params(p)?),
            sketch::TAKE_TEMPLATE => part_templates::take(self, params(p)?),
            sketch::WRITE_TEMPLATE => part_templates::write(self, params(p)?),
            // Edit Sketch Plane, and the model and the other sketches under
            // a sketch, to snap to and relate
            sketch::SET_SUPPORT => sketch_model::set_support(self, params(p)?),
            sketch::UNDERLAY => underlay::underlay(self, params(p)?),
            // a tool's call
            feature::CREATE => features::create(self, params(p)?),
            feature::UPDATE => features::update(self, params(p)?),
            feature::GET => features::get(self, params(p)?),
            feature::SET_TIP => features::set_tip(self, params(p)?),
            feature::MOVE => features::move_feature(self, params(p)?),
            feature::SUPPRESS => features::suppress(self, params(p)?),
            // the sketches and planes parts offer each other
            // one branch of a part merged into another
            cad_protocol::merge::SET => merge::set(self, params(p)?),
            cad_protocol::merge::LOOK => merge::look(self, params(p)?),
            cad_protocol::interface::OFFER => interface::offer(self, params(p)?),
            cad_protocol::interface::USE => interface::use_item(self, params(p)?),
            cad_protocol::interface::APPLY => interface::apply(self, params(p)?),
            cad_protocol::interface::BREAK => interface::break_link(self, params(p)?),
            cad_protocol::interface::OFFERED => interface::offered_in_each(self, params(p)?),
            cad_protocol::interface::READ => interface::read(self, params(p)?),
            shape::TESSELLATE => shapes::tessellate(self, params(p)?),
            shape::MEASURE => shapes::measure(self, params(p)?),
            shape::EDGE_RUN => shapes::edge_run(self, params(p)?),
            shape::RELATED => shapes::related(self, params(p)?),
            evaluate::MASS_PROPERTIES => measuring::mass_properties(self, params(p)?),
            // Part Performance
            evaluate::PERFORMANCE => measuring::performance(self, params(p)?),
            // a wing's stations, for Flow's flight engines
            evaluate::SECTIONS => sections::sections(self, params(p)?),
            // what the geometry tests compare
            cad_protocol::geometry::GEOMETRY => geometry::part_geometry(self, params(p)?),
            // Measure, and where a tool's references are
            evaluate::DISTANCE => crate::measuring::distance(self, params(p)?),
            evaluate::INTERFERENCES => crate::interference::interferences(self, params(p)?),
            evaluate::INTERFERENCE_MESH => crate::interference::mesh(self, params(p)?),
            evaluate::SECTION_FACES => crate::section_faces::faces(self, params(p)?),
            shape::LOCATE => crate::measuring::locate(self, params(p)?),
            ppart::ELEMENT_IDS => shapes::element_ids(self, params(p)?),
            // drawings' views and references
            drawing::PROJECT => drawings::project(self, params(p)?),
            // an assembly's lines through their components
            drawing::REFERENCE_ADD => {
                let p: drawing::ReferenceAddParams = params(p)?;
                if p.component.is_some() {
                    drawing_components::reference_add(self, p)
                } else {
                    drawings::reference_add(self, p)
                }
            }
            drawing::REFERENCE_RESOLVE => {
                let p: drawing::ReferencesParams = params(p)?;
                if p.refs.iter().any(|r| drawing_components::is_through(r)) {
                    drawing_components::reference_resolve(self, p)
                } else {
                    drawings::reference_resolve(self, p)
                }
            }
            drawing::REFERENCE_REBIND => drawings::reference_rebind(self, params(p)?),
            drawing::REFERENCE_REMOVE => {
                let mut p: drawing::ReferencesParams = params(p)?;
                drawing_components::forget(self, &p);
                p.refs.retain(|r| !drawing_components::is_through(r));
                drawings::reference_remove(self, p)
            }
            // the parts a drawing's own document draws
            drawing::PART_HELD => drawings::part_held(self, params(p)?),
            drawing::PART_RESULT => {
                let attachments = std::mem::take(&mut self.attachments);
                drawings::part_result(self, params(p)?, attachments)
            }
            drawing::PART_CLOSED => drawings::part_closed(self, params(p)?),
            // what an assembly in another engine takes of the part
            ppart::RESULT => published::result(self, params(p)?),
            passembly::INSERT => assembly::insert(self, params(p)?),
            passembly::COPY => assembly::copy(self, params(p)?),
            passembly::SPLIT => assembly::split(self, params(p)?),
            passembly::SPLIT_PLAN => assembly::split_plan(self, params(p)?),
            passembly::NEW_INSIDE => assembly::own::new_part(self, params(p)?),
            passembly::SAVE_OUT => assembly::own::save_out(self, params(p)?),
            passembly::TAKE_IN => assembly::own::take_in(self, params(p)?),
            passembly::RENAME_INSIDE => assembly::own::rename(self, params(p)?),
            passembly::MAKE_SUB => assembly::sub::make(self, params(p)?),
            passembly::MAKE_SUB_PLAN => assembly::sub::make_plan(self, params(p)?),
            passembly::DISSOLVE_SUB => assembly::sub::dissolve(self, params(p)?),
            passembly::DISSOLVE_SUB_PLAN => assembly::sub::dissolve_plan(self, params(p)?),
            passembly::REPLACE => assembly::replace(self, params(p)?),
            passembly::RELINK => assembly::own::relink(self, params(p)?),
            passembly::SET_HIDDEN => assembly::set_hidden(self, params(p)?),
            passembly::SET_VISIBLE => assembly::set_visible(self, params(p)?),
            passembly::SET_MESH => assembly::set_mesh(self, params(p)?),
            passembly::REORDER => assembly::reorder(self, params(p)?),
            passembly::PATTERN => assembly::pattern(self, params(p)?),
            passembly::MOVE => assembly::move_component(self, params(p)?),
            passembly::FIX => assembly::fix(self, params(p)?),
            passembly::SET_FLEXIBLE => assembly::flexible::set(self, params(p)?),
            passembly::MATE_CREATE => assembly::mate_create(self, params(p)?),
            passembly::MATE_UPDATE => assembly::mate_update(self, params(p)?),
            passembly::MATE_SUPPRESS => assembly::mate_suppress(self, params(p)?),
            passembly::COMPONENT_SUPPRESS => assembly::component_suppress(self, params(p)?),
            passembly::UPDATE => assembly::update(self, params(p)?),
            passembly::ENTITIES => assembly::entities(self, params(p)?),
            passembly::PART_RESULT => {
                let attachments = std::mem::take(&mut self.attachments);
                assembly::part_result(self, params(p)?, attachments)
            }
            passembly::PART_HELD => assembly::part_held(self, params(p)?),
            passembly::SET_ARGUMENTS => assembly::set_arguments(self, params(p)?),
            passembly::PART_CLOSED => assembly::part_closed(self, params(p)?),
            passembly::FOUND_PARTS => assembly::found_parts(self, params(p)?),
            // STEP, STL and 3MF
            ppart::EXPORT => export::export(self, params(p)?),
            ppart::FLAT => sheets::flat(self, params(p)?),
            ppart::BENDS => sheets::bends(self, params(p)?),
            ppart::SET_BEND => sheets::set_bend(self, params(p)?),
            ppart::SET_SHEET_RULE => sheets::set_sheet_rule(self, params(p)?),
            ppart::SHEET_CHECKS => sheets::checks(self, params(p)?),
            ppart::SET_SHEET_LIMITS => sheets::set_limits(self, params(p)?),
            // a failure in the engine's own code, for the test that it
            // fails its request and not the engine (debug builds only)
            #[cfg(debug_assertions)]
            "debug.panic" => panic!("debug.panic asked for"),
            other => Err(fail(
                ErrorCode::NotImplemented,
                words::other_is_not_built_in_this(other),
            )),
        }
    }
}
