//! One open document: its model, its built results, what the app keeps in
//! its file, its journal, and the undo rules of the protocol over them.

use crate::part::{self, PartBodies, Upto};
use crate::{fail, refuse};
use cad_core::ids::{DocId, ObjectName};
use cad_features::{Bodies, Built, Feature, Library};
use cad_model::journal::{Entry, JournalWriter};
use cad_model::{Model, ObjectId, Progress, RebuildReport, Results, Run, Suppressed, Watched};
use cad_occt::Cancel;
use cad_protocol::envelope::{ErrorCode, RpcError};
use cad_protocol::methods::doc as pdoc;
use cad_words::engine::doc as words;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The names of the part's own objects.
pub const PART: &str = "Part";
pub const PLANES: [&str; 3] = ["XY_Plane", "XZ_Plane", "YZ_Plane"];
pub const ORIGIN: &str = "Origin001";
pub const AXES: [&str; 3] = ["X_Axis", "Y_Axis", "Z_Axis"];

/// The sentence a request gets while the app's transaction is open and it
/// may not run inside it (the app's `FINISH_FIRST`).
pub const FINISH_FIRST: cad_words::Msg = words::FINISH_WHAT_YOU_ARE_DOING_FIRST;

/// How long a rebuild of a part runs before it says how far it is: an
/// ordinary edit's ends first and says nothing.
const SAY_AFTER: Duration = Duration::from_millis(cad_protocol::methods::events::SAY_AFTER_MS);

/// Runs `f`, a rebuild of document `doc` whose objects `model` names,
/// telling `events` how far it is as `doc.progress`: what
/// it builds, what is built and what builds now. Said once it has run
/// `after` (at once, with `after` zero, when it knows what it builds), then
/// at most every tenth of a second while objects start and finish, from a
/// ticker thread so a feature that takes long is said to be building while
/// it does, and once more at the end if it said anything. A rebuild that
/// ends before `after` says nothing.
pub(crate) fn reporting<R>(
    events: &crate::Events,
    doc: DocId,
    model: &cad_model::Document<Feature>,
    after: Duration,
    f: impl FnOnce(&(dyn Fn(Watched) + Sync)) -> R,
) -> R {
    use cad_protocol::methods::events::{DOC_PROGRESS, RebuildProgress};
    use std::sync::Mutex;
    use std::sync::mpsc::RecvTimeoutError;
    #[derive(Default)]
    struct Seen {
        planned: Vec<ObjectId>,
        built: Vec<ObjectId>,
        building: Vec<ObjectId>,
        /// Something changed since it was last said.
        dirty: bool,
        said: bool,
    }
    let seen = Mutex::new(Seen::default());
    let name = |id: &ObjectId| model.get(*id).map_or_else(String::new, |o| o.name.clone());
    let say = |s: &mut Seen| {
        let p = RebuildProgress {
            doc,
            total: s.planned.len() as u32,
            planned: s.planned.iter().map(name).collect(),
            built: s.built.iter().map(name).collect(),
            building: s.building.iter().map(name).collect(),
        };
        events(DOC_PROGRESS, serde_json::json!(p), vec![]);
        s.dirty = false;
        s.said = true;
    };
    let lock = || {
        seen.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let watch = |w: Watched| {
        let mut s = lock();
        match w {
            Watched::Planned(ids) => {
                s.planned = ids;
                if after.is_zero() {
                    say(&mut s);
                }
            }
            Watched::Started(id) => {
                s.building.push(id);
                s.dirty = true;
            }
            Watched::Finished(id) => {
                s.building.retain(|b| *b != id);
                s.built.push(id);
                s.dirty = true;
            }
        }
    };
    let started = Instant::now();
    let (lock, say) = (&lock, &say);
    // dropped when the rebuild ends: the ticker stops at once, never a
    // tenth of a second later
    let (done, ended) = std::sync::mpsc::channel::<()>();
    let out = std::thread::scope(|scope| {
        scope.spawn(move || {
            while let Err(RecvTimeoutError::Timeout) = ended.recv_timeout(TICK) {
                if started.elapsed() < after {
                    continue;
                }
                let mut s = lock();
                if (s.dirty || !s.said) && !s.planned.is_empty() {
                    say(&mut s);
                }
            }
        });
        let out = f(&watch);
        drop(done);
        out
    });
    let mut s = lock();
    if s.said {
        say(&mut s);
    }
    out
}

/// How often a rebuild that says how far it is says it again.
const TICK: Duration = Duration::from_millis(100);

pub struct Doc {
    pub id: DocId,
    pub label: String,
    pub path: Option<PathBuf>,
    pub uid: String,
    pub modified: bool,
    pub model: Model<Feature>,
    pub results: Results<Built>,
    /// What each configuration was last built from and how it came out: its status is read off this without building.
    /// A cache: never undone, and one that is missing is out of date.
    pub built: BTreeMap<cad_core::ids::ConfigurationId, crate::configurations::Kept>,
    /// How many objects its rebuilds have built anew so far (not taken back
    /// from the cache): what a test of "this builds nothing" reads.
    pub built_anew: u64,
    /// What a part opened with its rebuild later must still build: until `doc.rebuild` builds it, the part shows its
    /// saved shapes and takes nothing but a look (`files::due_refuses`).
    pub due: Option<Vec<ObjectId>>,
    /// The geometry engine version its file's results were built by, as
    /// read (none: a file from before it was kept, or a new part).
    pub built_by: Option<u32>,
    /// While a file from an older geometry engine waits to be built again: its
    /// pieces are the saved ones' by their shapes.
    pub upgrade: Option<Arc<cad_features::saved_ids::Upgrade>>,
    /// Its file kept results (what shows while it rebuilds).
    pub saved_results: bool,
    /// The flats of the sheet bodies of its configurations that are not
    /// showing, each worked out once: shared with a save
    /// under way.
    pub(crate) flats_as: Arc<crate::sheets::FlatsAs>,
    /// The versions its bodies were last sent under to what uses it.
    pub(crate) versions: crate::published::Versions,
    /// The app's sections (`doc.save`'s `data`): kept with the file,
    /// never undone.
    pub data: BTreeMap<String, Value>,
    /// The app opened a transaction (`doc.transaction_begin`): what it
    /// asks joins it.
    pub app_open: bool,
    /// Copies of other parts' items that undoing a sketch's step took out in
    /// the app's transaction, each with its place, for its Redo
    /// (`interface::apply`).
    pub(crate) copies_out: Vec<(cad_model::Object<Feature>, usize)>,
    /// The last save's stamp (its manifest's): a journal started there
    /// names it.
    pub stamp: Option<String>,
    /// Where the document's changes are written as they happen (the
    /// engine's options give a folder): a crash loses nothing.
    pub journal: Option<JournalWriter>,
    /// The entries written since each save in flight took its snapshot, by
    /// its stamp: the journal a save begins carries them, as they came
    /// after its snapshot (each save its own).
    pub(crate) in_flight: Vec<(String, Vec<Entry<Feature>>)>,
    /// The app's transactions begun so far: which one a save was taken in.
    pub(crate) sessions: u64,
    /// A save was made in the app's transaction open now: its file holds
    /// the transaction's changes so far, so an abort leaves the document
    /// unlike its file.
    pub(crate) saved_in_session: bool,
    /// The engine's own entries for the journal (a rename, a file set).
    pub(crate) notes: Vec<Value>,
    /// How far the rebuild in flight is.
    pub progress: Arc<Progress>,
    /// Where its rebuilds say how far they are (`doc.progress`): the engine's events, set as it is adopted.
    pub(crate) events: Option<crate::Events>,
    /// The engine's pool (its options' threads), none: the global one.
    pub(crate) pool: Option<Arc<rayon::ThreadPool>>,
    /// The copies of its Imports' files, by hash, and their last reads:
    /// saved with it, never undone (the model names them by hash).
    pub imports: cad_features::Imports,
    /// Its Rebuilds so far (`doc.recompute`, forced): in its meshes' keys
    /// ([`Doc::built_as`]), as a rebuild can give a feature another shape
    /// from the same inputs, the engine's OCCT changed since the results
    /// were made.
    pub(crate) rebuilds: u64,
    /// An assembly document's: its parts' results and how defined it is;
    /// none: a part.
    pub assembly: Option<crate::assembly::State>,
    /// A sketch entity template's document: one sketch
    /// and its variables, saved as a template file.
    pub template: bool,
    /// An algorithmic part's document: its features are
    /// what its script makes (`algo`), saved as its script alone
    /// (`cad_brand::algo_ext!`).
    pub algo: bool,
    /// A drawing's document's (`drawing.published`): the parts it draws as
    /// their published results, sent by their engines or read from their
    /// files, by their file else their uid; none for a part's own.
    pub(crate) drawing_parts: BTreeMap<String, Arc<crate::published::Published>>,
    /// Where the history stood when the store last let go of what nothing
    /// names (`base::forget_unnamed`): it looks again once that moves.
    pub(crate) store_mark: Option<(usize, usize, bool, u64)>,
    /// Each body shape's key and the checks of the bodies' numbers as the
    /// document last stood: a cache, never saved.
    pub(crate) body_keys: crate::body_numbers::Cache,
    /// Its file keeps no checks of its bodies' numbers (saved before they
    /// were kept): the first worked out as it was saved are kept beside the
    /// results of that save instead (`body_numbers::checks_told`), so an
    /// assembly reading the file has them without opening it.
    pub(crate) checks_unkept: std::sync::atomic::AtomicBool,
    /// Where the parts and sub-assemblies an assembly keeps in its own file
    /// lie while it is open; none until it has one.
    pub(crate) inside: Option<Arc<crate::inside::Folder>>,
    /// The branch being merged into it in the app's transaction: dropped as the transaction ends.
    pub(crate) merge: Option<Box<crate::merge::Open>>,
}

impl Doc {
    pub fn new(id: DocId, label: &str) -> Doc {
        Doc {
            id,
            label: label.to_owned(),
            path: None,
            uid: uuid::Uuid::now_v7().to_string(),
            modified: false,
            model: Model::new(),
            results: Results::default(),
            built: BTreeMap::new(),
            built_anew: 0,
            due: None,
            built_by: None,
            upgrade: None,
            saved_results: false,
            flats_as: Arc::default(),
            versions: Default::default(),
            data: BTreeMap::new(),
            app_open: false,
            copies_out: vec![],
            stamp: None,
            journal: None,
            in_flight: vec![],
            sessions: 0,
            saved_in_session: false,
            notes: vec![],
            progress: Arc::new(Progress::default()),
            events: None,
            pool: None,
            imports: cad_features::Imports::default(),
            rebuilds: 0,
            assembly: None,
            template: false,
            algo: false,
            drawing_parts: BTreeMap::new(),
            store_mark: None,
            body_keys: Default::default(),
            checks_unkept: Default::default(),
            inside: None,
            merge: None,
        }
    }

    /// Which build of `id` its result is, as its meshes' keys name it: its
    /// inputs' fingerprint, and the Rebuilds since the document was opened.
    pub(crate) fn built_as(&self, id: ObjectId) -> u128 {
        let f = self.results.get(id).map_or(0, |x| x.fingerprint);
        f ^ (u128::from(self.rebuilds) << 64)
    }

    /// Whether the document as it is now is only passing: an edit is open
    /// and has changed it, so no undo step holds this state unless the edit
    /// ends at it. Before its first change it is the state undo goes back to.
    pub(crate) fn passing(&self) -> bool {
        self.app_open
            && self
                .model
                .history
                .open
                .as_ref()
                .is_some_and(|s| !s.is_empty())
    }

    /// Whether the document is as the file it was opened from has it: opened
    /// from a save, and no step taken since that is not undone.
    pub(crate) fn as_saved(&self) -> bool {
        let history = &self.model.history;
        self.stamp.as_deref().is_some_and(|s| !s.is_empty())
            && history.done.is_empty()
            && history.open.is_none()
    }

    pub fn info(&self) -> pdoc::DocInfo {
        pdoc::DocInfo {
            id: self.id,
            label: self.label.clone(),
            path: self.path.clone(),
            modified: self.modified,
            uid: Some(self.uid.clone()),
            made_in: None,
            // a.vola is read whole or refused by name
            partly_read: false,
            rebuild: self.due.as_ref().map(|ids| pdoc::RebuildDue {
                objects: ids
                    .iter()
                    .map(|id| self.name_of(*id).as_str().to_owned())
                    .collect(),
                built_by: self.built_by,
                engine: cad_features::GEOMETRY_ENGINE,
                saved: self.saved_results,
            }),
            template: self.template,
            algorithmic: self.algo,
        }
    }

    /// An object of the model by its protocol name.
    pub fn object_id(&self, name: &ObjectName) -> Result<ObjectId, RpcError> {
        self.model
            .doc
            .by_name(name.as_str())
            .map(|o| o.id)
            .ok_or_else(|| RpcError {
                data: Some(serde_json::json!({ "object": name.as_str() })),
                ..RpcError::new(
                    ErrorCode::ObjectNotFound,
                    words::SOMETHING_IT_USES_IS_NO_LONGER,
                )
            })
    }

    pub fn name_of(&self, id: ObjectId) -> ObjectName {
        ObjectName(
            self.model
                .doc
                .get(id)
                .map_or_else(String::new, |o| o.name.clone()),
        )
    }

    pub fn label_of(&self, id: ObjectId) -> String {
        self.model
            .doc
            .get(id)
            .map_or_else(String::new, |o| o.label.clone())
    }

    /// A change the protocol makes one undo step called `name`, unless the
    /// app has a transaction open, which it joins. Refused part way, its
    /// own changes are taken back: the whole step, or inside the app's
    /// transaction what it changed since it began (an edit session's
    /// earlier requests stay).
    pub fn step<T>(
        &mut self,
        name: &str,
        f: impl FnOnce(&mut Model<Feature>) -> Result<T, RpcError>,
    ) -> Result<T, RpcError> {
        if self.app_open {
            let at = self.model.savepoint();
            return match f(&mut self.model) {
                Ok(v) => {
                    self.modified = true;
                    Ok(v)
                }
                Err(e) => {
                    self.model.rollback(at);
                    Err(e)
                }
            };
        }
        self.model.begin(name).map_err(|_| refuse(FINISH_FIRST))?;
        match f(&mut self.model) {
            Ok(v) => {
                let kept = self
                    .model
                    .history
                    .open
                    .as_ref()
                    .is_some_and(|s| !s.is_empty());
                self.model
                    .commit()
                    .map_err(|e| fail(ErrorCode::Internal, e.text()))?;
                self.modified |= kept;
                Ok(v)
            }
            Err(e) => {
                let _ = self.model.abort();
                Err(e)
            }
        }
    }

    /// [`Doc::step`] with the part rebuilt inside the step, and `then`
    /// finishing it with what the build said, outside the rebuild's
    /// fingerprints (a feature named for what it built: Cut-Extrude1 for
    /// an extrude that cut): one undo steps features in the transaction
    /// that builds them.
    pub fn step_built<T>(
        &mut self,
        name: &str,
        cancel: &Cancel,
        f: impl FnOnce(&mut Model<Feature>) -> Result<T, RpcError>,
        then: impl FnOnce(&mut Doc, &T),
    ) -> Result<(T, RebuildReport), RpcError> {
        self.step_built_upto(name, cancel, None, f, then)
    }

    /// [`Doc::step_built`], its rebuild only as far as `upto` where given
    /// ([`Doc::rebuild_upto`]): a feature edited rolled back to it.
    pub fn step_built_upto<T>(
        &mut self,
        name: &str,
        cancel: &Cancel,
        upto: Option<ObjectId>,
        f: impl FnOnce(&mut Model<Feature>) -> Result<T, RpcError>,
        then: impl FnOnce(&mut Doc, &T),
    ) -> Result<(T, RebuildReport), RpcError> {
        let own = !self.app_open;
        let at = if own {
            self.model.begin(name).map_err(|_| refuse(FINISH_FIRST))?;
            None
        } else {
            Some(self.model.savepoint())
        };
        let v = match f(&mut self.model) {
            Ok(v) => v,
            Err(e) => {
                match at {
                    Some(at) => self.model.rollback(at),
                    None => {
                        let _ = self.model.abort();
                    }
                }
                return Err(e);
            }
        };
        let report = match upto {
            Some(id) => self.rebuild_upto(cancel, id),
            None => self.rebuild(cancel),
        };
        // stopped inside the app's transaction: the step is taken back, so
        // what the app asks next starts from the part as it was, never from
        // a feature half made (asked again, it was made twice)
        if let Some(at) = at
            && cancel.is_cancelled()
        {
            self.model.rollback(at);
            return Err(fail(ErrorCode::Stopped, cad_words::engine::lib::STOPPED));
        }
        then(self, &v);
        if own {
            let kept = self
                .model
                .history
                .open
                .as_ref()
                .is_some_and(|s| !s.is_empty());
            self.model
                .commit()
                .map_err(|e| fail(ErrorCode::Internal, e.text()))?;
            self.modified |= kept;
        } else {
            self.modified = true;
        }
        Ok((v, report))
    }

    /// Refuses while the app's transaction is open.
    pub fn no_session(&self) -> Result<(), RpcError> {
        if self.app_open {
            Err(refuse(FINISH_FIRST))
        } else {
            Ok(())
        }
    }

    /// Shows or hides an object, outside the undo history (what shows is
    /// the view's).
    pub fn set_visible(&mut self, id: ObjectId, visible: bool) {
        let _ = self.model.set_visible(id, visible);
    }

    /// Rebuilds what is out of date, on the engine's pool.
    pub fn rebuild(&mut self, cancel: &Cancel) -> RebuildReport {
        self.rebuild_with(cancel, false)
    }

    /// Rebuilds, everything with `force` (Rebuild).
    pub fn rebuild_with(&mut self, cancel: &Cancel, force: bool) -> RebuildReport {
        self.rebuild_watched(cancel, force, None)
    }

    /// [`Doc::rebuild_with`], `watch` told what it builds as it goes
    /// (`doc.rebuild`'s progress). Without one, a rebuild
    /// that runs long says how far it is all the same ([`Doc::reporter`]).
    pub fn rebuild_watched(
        &mut self,
        cancel: &Cancel,
        force: bool,
        watch: Option<&(dyn Fn(cad_model::Watched) + Sync)>,
    ) -> RebuildReport {
        let doc = self.model.doc.clone();
        let upgrade = self.upgrade.clone();
        let upgrade = upgrade.as_ref();
        let report = match (watch, self.reporter()) {
            (None, Some(events)) => reporting(&events, self.id, &doc, SAY_AFTER, |w| {
                self.run_watched(&doc, cancel, force, None, Some(w), upgrade)
            }),
            _ => self.run_watched(&doc, cancel, force, None, watch, upgrade),
        };
        if let Some(upgrade) = upgrade.filter(|_| !report.cancelled) {
            let found = upgrade.found();
            self.keep_ids(&found.ids);
            self.keep_apart(&found.apart);
            self.upgrade = None;
        }
        if self.assembly.is_some() {
            crate::assembly::refresh(self);
        }
        // the configuration showing is built as the document now is
        crate::configurations::note_built(self, cancel);
        report
    }

    /// Which piece of each object in `found` has which id
    /// ([`cad_features::saved_ids::SAVED_IDS`]), none where the rules say
    /// it: what its results are already, so nothing of it is built or undone.
    pub(crate) fn keep_ids(&mut self, found: &BTreeMap<ObjectId, Option<serde_json::Value>>) {
        use cad_features::saved_ids::SAVED_IDS;
        for (id, table) in found {
            let now = self.model.doc.get(*id).map(|o| o.attrs.get(SAVED_IDS));
            if now.is_none_or(|now| now == table.as_ref()) {
                continue;
            }
            self.model.outside(|m| {
                let _ = m.set(*id, |o| {
                    match table.clone() {
                        Some(table) => o.attrs.insert(SAVED_IDS.into(), table),
                        None => o.attrs.remove(SAVED_IDS),
                    };
                });
            });
        }
    }

    /// The Knits of an older file that keep surfaces apart
    /// ([`cad_features::saved_ids::SEWN_APART`]), noted on each.
    pub(crate) fn keep_apart(&mut self, apart: &BTreeMap<ObjectId, serde_json::Value>) {
        use cad_features::saved_ids::SEWN_APART;
        for (id, surfaces) in apart {
            self.model.outside(|m| {
                let _ = m.set(*id, |o| {
                    o.attrs.insert(SEWN_APART.into(), surfaces.clone());
                });
            });
        }
    }

    /// Rebuilds what is out of date up to `id` alone, what comes after
    /// waiting for the next rebuild: a feature edited with the part rolled
    /// back to it (`Scope::Feature`). The configuration
    /// showing is not noted built, as it is not yet.
    pub fn rebuild_upto(&mut self, cancel: &Cancel, id: ObjectId) -> RebuildReport {
        let doc = self.model.doc.clone();
        match self.reporter() {
            Some(events) => reporting(&events, self.id, &doc, SAY_AFTER, |w| {
                self.run_watched(&doc, cancel, false, Some(id), Some(w), None)
            }),
            None => self.run_on(&doc, cancel, false, Some(id)),
        }
    }

    /// Where a rebuild of this part that runs long says how far it is: the app shows it in its hold. None for an
    /// assembly, which builds nothing of its own, or with no events.
    fn reporter(&self) -> Option<crate::Events> {
        if self.assembly.is_some() {
            return None;
        }
        self.events.clone()
    }

    /// Builds `doc` into the results: the document itself, or a copy of
    /// it as another configuration (`configuration.build`), which shares
    /// every result the two have in common by its fingerprint; only as
    /// far as `upto` where given ([`Doc::rebuild_upto`]).
    pub(crate) fn run_on(
        &mut self,
        doc: &cad_model::Document<Feature>,
        cancel: &Cancel,
        force: bool,
        upto: Option<ObjectId>,
    ) -> RebuildReport {
        self.run_watched(doc, cancel, force, upto, None, None)
    }

    fn run_watched(
        &mut self,
        doc: &cad_model::Document<Feature>,
        cancel: &Cancel,
        force: bool,
        upto: Option<ObjectId>,
        watch: Option<&(dyn Fn(cad_model::Watched) + Sync)>,
        upgrade: Option<&Arc<cad_features::saved_ids::Upgrade>>,
    ) -> RebuildReport {
        if force {
            cad_occt::surfaces::forget_kept();
        }
        // a sketch that loses its face or a link keeps what it had
        let mut library = Library::after(cancel.clone(), &self.results);
        library.imports = self.imports.clone();
        library.upgrade = upgrade.cloned();
        let stop = cancel.clone();
        let stopped = move || stop.is_cancelled();
        let progress = self.progress.clone();
        let results = &mut self.results;
        let mut go = || {
            cad_model::run(
                doc,
                &library,
                results,
                &Run {
                    cancelled: &stopped,
                    progress: Some(&progress),
                    force,
                    published: None,
                    upto,
                    timings: None,
                    watch,
                },
            )
        };
        let report = match &self.pool {
            Some(pool) => pool.install(go),
            None => go(),
        };
        self.built_anew += report.built.len() as u64;
        report
    }

    /// What `id`'s curves came to, where its result does not say (one opened
    /// from a file has its shapes alone): built again apart, what it uses as
    /// it stands, and only what it says of its curves taken into its result.
    /// Its shapes, its fingerprint and everything after it stay as they are.
    pub(crate) fn tell_again(&mut self, cancel: &Cancel, id: ObjectId) {
        let silent = matches!(
            self.results.ok(id).map(|b| &**b),
            Some(Built::Solid { met, .. }) if met.is_empty()
        );
        if !silent {
            return;
        }
        let mut library = Library::after(cancel.clone(), &self.results);
        library.imports = self.imports.clone();
        let stop = cancel.clone();
        let stopped = move || stop.is_cancelled();
        let mut apart = Results::default();
        apart.built = self.results.built.clone();
        apart.built.remove(&id);
        let mut go = || {
            cad_model::run(
                &self.model.doc,
                &library,
                &mut apart,
                &Run {
                    cancelled: &stopped,
                    upto: Some(id),
                    ..Run::default()
                },
            )
        };
        match &self.pool {
            Some(pool) => pool.install(go),
            None => go(),
        };
        let Some(Built::Solid { met: told, .. }) = apart.ok(id).map(|b| &**b) else {
            return;
        };
        if let Some(kept) = self.results.built.get_mut(&id)
            && let Ok(result) = &mut kept.result
        {
            let mut now = (**result).clone();
            if let Built::Solid { met, .. } = &mut now {
                met.clone_from(told);
            }
            *result = std::sync::Arc::new(now);
        }
    }

    /// The document rebuilt whole into a store of its own, each object's
    /// build timed into `timings` (Part Performance): its
    /// own results, the cache and every version stay as they are, so
    /// nothing using the part rebuilds. What failed.
    pub(crate) fn time_rebuild(
        &self,
        cancel: &Cancel,
        timings: &cad_model::Timings,
    ) -> Vec<ObjectId> {
        cad_occt::surfaces::forget_kept();
        let mut library = Library::after(cancel.clone(), &self.results);
        library.imports = self.imports.clone();
        let stop = cancel.clone();
        let stopped = move || stop.is_cancelled();
        let mut apart = Results::default();
        let mut go = || {
            cad_model::run(
                &self.model.doc,
                &library,
                &mut apart,
                &Run {
                    cancelled: &stopped,
                    force: true,
                    timings: Some(timings),
                    ..Run::default()
                },
            )
        };
        let report = match &self.pool {
            Some(pool) => pool.install(go),
            None => go(),
        };
        report.failed
    }

    /// A rebuild's report as the protocol says it.
    pub fn recompute_result(&self, report: &RebuildReport) -> pdoc::RecomputeResult {
        let mut failures = vec![];
        for id in &report.failed {
            if let Some(Err(e)) = self.results.get(*id).map(|b| &b.result) {
                let message = crate::features::sentence(self, *id, &e.message);
                let (raw, occt) = crate::features::detail_said(&e.detail, &message.english());
                let object = self.name_of(*id);
                // OCCT's words, for the log alone
                for line in occt {
                    eprintln!("kernel WARNING {} did not build: {line}", object.0);
                }
                failures.push(pdoc::RecomputeFailure {
                    object,
                    message,
                    raw,
                    elements: vec![],
                });
            }
        }
        let mut changed: Vec<ObjectName> = report
            .changed
            .iter()
            .map(|id| self.name_of(*id))
            .filter(|n| !n.as_str().is_empty())
            .collect();
        let solids = report
            .changed
            .iter()
            .any(|id| self.model.doc.get(*id).is_none_or(|o| !o.data.is_sketch()));
        if solids {
            changed.push(ObjectName(PART.into()));
        }
        pdoc::RecomputeResult {
            ok: failures.is_empty(),
            failures,
            changed,
            tree: crate::tree::tree(self),
        }
    }

    /// Why object `id` is left out of the build, when it is: as the last rebuild left it out above the bar; below it,
    /// where nothing builds, suppressed by the user or not at all.
    pub fn suppressed(&self, id: ObjectId) -> Option<Suppressed> {
        if let Some(b) = self.results.get(id) {
            return b.suppressed();
        }
        self.model
            .doc
            .get(id)
            .is_some_and(|o| o.suppressed || o.left_out)
            .then_some(Suppressed::Own)
    }

    /// The part's bodies at `upto`, folded along the timeline.
    pub fn bodies(&self, upto: Upto) -> PartBodies<'_> {
        part::bodies(self, upto)
    }

    /// The bodies at the bar, as owned values (for tests and the oracle;
    /// the engine itself borrows them, [`Doc::bodies`]). None: no body.
    pub fn bodies_at_bar(&self) -> Option<Bodies> {
        let b = self.bodies(Upto::Bar);
        (!b.is_empty()).then(|| Bodies(b.iter().cloned().collect()))
    }

    /// Where a new object goes in the timeline: just after the bar.
    pub fn at_bar(&self) -> usize {
        self.model.doc.rollback_index()
    }

    /// The file its journal is written to, when it has one.
    pub fn journal_file(&self) -> Option<&std::path::Path> {
        self.journal.as_ref().map(|j| j.path())
    }

    /// The app's transaction open now, by number.
    pub(crate) fn session(&self) -> Option<u64> {
        self.app_open.then_some(self.sessions)
    }

    /// Notes something of the engine's own for the journal.
    pub(crate) fn note(&mut self, v: Value) {
        if self.journal.is_some() {
            self.notes.push(v);
        }
    }

    /// Writes what changed since the last request to the journal (one
    /// write); without a journal, drops the model's records.
    pub fn flush_journal(&mut self) -> std::io::Result<()> {
        let mut entries: Vec<Entry<Feature>> = self
            .notes
            .drain(..)
            .map(|note| Entry::Note { note })
            .collect();
        entries.extend(
            self.model
                .take_records()
                .into_iter()
                .map(|record| Entry::Record { record }),
        );
        let Some(j) = self.journal.as_mut() else {
            return Ok(());
        };
        if entries.is_empty() {
            return Ok(());
        }
        for (_, since) in &mut self.in_flight {
            since.extend(entries.iter().cloned());
        }
        j.append(&entries)
    }
}
