//! The rebuild: every object a function of its fields and its links'
//! results; what changed builds again in dependency order, each object as
//! soon as what it uses is done, on the thread pool.
//!
//! - **Out of date is exact.** An object's fingerprint is its content's
//!   hash and its links' fingerprints, so a change anywhere upstream
//!   reaches everything downstream, however deep (FreeCAD's touch went one
//!   level, so "up to date" lied; Document.cpp:2985, 2994). Working out
//!   what is out of date builds nothing.
//! - **A DAG, not levels.** An object starts the moment its own inputs are
//!   built, so a slow fillet on one body never holds another body's chain.
//! - **A failure is skipped, visibly.** A failed object keeps its error,
//!   never its old result (FreeCAD kept the stale shape, Document.cpp:2855-
//!   3062); what uses it builds on what it passes on ([`Data::passes`]: a
//!   fillet's body as it was before it; [`Builder::without`]: the part as
//!   it is without it), as the kernel's `health.py` did,
//!   and fails only on its own. A rebuild never clears
//!   another object's error (FreeCAD's partial recompute did,
//!   Document.cpp:2898).
//! - **A suppressed object is left out** (Suppress,
//!   [`Object::suppressed`]): never built, it leaves in its place the part
//!   as it is without it ([`Builder::without`]), and what does not build
//!   without it is suppressed with it ([`Suppressed::With`], its
//!   children), not failed.
//! - **A cancel token per task** ([`Run::cancelled`]): asked before each
//!   object; what a stop leaves unbuilt is marked so and built next time.
//! - **Progress** ([`Progress`]): how many objects of how many, readable
//!   from another thread while it runs.
//! - **Results back from the cache**: a result built before for the same
//!   inputs (an undo, a redo) comes back instead of being built again.
//! - **A panic is one object's failure**: caught at the object, the rest
//!   builds.

use crate::document::Document;
use crate::link::Target;
use crate::object::{Data, Object, ObjectId};
use cad_words::Text;
use cad_words::model::rebuild as words;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// Why an object did not build, in the words a feature's card says.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct BuildError {
    /// A few words: "missing geometry".
    pub summary: Text,
    /// The sentence. Both are the catalogue's where they can be, so the app
    /// draws them in its language.
    pub message: Text,
    /// What the engine below said, for the details.
    pub detail: String,
    /// The build was cancelled, not failed.
    pub cancelled: bool,
    /// Left out of the build, not failed: suppressed.
    pub suppressed: Option<Suppressed>,
    /// The picks it could not use, each by its input and place
    /// (`Refused`): what the tool's boxes light.
    pub refused: Vec<Refused>,
}

/// A pick a build could not use (`Verdict::Refused`): its input, by its tool
/// contract's id, its place
/// among that input's picks, and why, in the app's voice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub input: String,
    pub index: usize,
    pub reason: cad_words::Text,
}

/// Why an object is left out of the build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suppressed {
    /// The user suppressed it ([`Object::suppressed`]).
    Own,
    /// It does not build without this object, which the user suppressed:
    /// suppressed with it, as a feature's children are, so suppressing
    /// never fails the features after.
    With(ObjectId),
}

impl BuildError {
    pub fn new(summary: impl Into<Text>, message: impl Into<Text>) -> Self {
        BuildError {
            summary: summary.into(),
            message: message.into(),
            detail: String::new(),
            cancelled: false,
            suppressed: None,
            refused: vec![],
        }
    }

    /// With the picks it could not use.
    pub fn refused(mut self, refused: Vec<Refused>) -> Self {
        self.refused = refused;
        self
    }

    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn cancelled() -> Self {
        BuildError {
            summary: words::STOPPED.into(),
            message: words::IT_WAS_STOPPED.into(),
            detail: String::new(),
            cancelled: true,
            suppressed: None,
            refused: vec![],
        }
    }

    pub fn suppressed(why: Suppressed) -> Self {
        BuildError {
            summary: words::SUPPRESSED.into(),
            message: match why {
                Suppressed::Own => words::IT_IS_SUPPRESSED.into(),
                Suppressed::With(_) => words::IT_IS_SUPPRESSED_WITH_WHAT_IT.into(),
            },
            detail: String::new(),
            cancelled: false,
            suppressed: Some(why),
            refused: vec![],
        }
    }

    /// Whether it failed: neither stopped nor suppressed.
    pub fn is_failure(&self) -> bool {
        !self.cancelled && self.suppressed.is_none()
    }

    /// Whether the code that built it broke (a panic): a fault of the app's,
    /// not an answer about the object.
    pub fn broke(&self) -> bool {
        self.message == words::VOLASTRA_COULD_NOT_BUILD_IT
    }
}

/// An object's result as built: from these inputs (`fingerprint`), what it
/// made or why it failed, and, failed, what it passes on in its place.
#[derive(Debug)]
pub struct Built<R> {
    pub fingerprint: u128,
    pub result: Result<Arc<R>, BuildError>,
    /// A failed object's stand-in: the result of the link it passes on
    /// ([`Data::passes`]), as that link has it now. Never its own old
    /// result.
    pub passed: Option<Arc<R>>,
}

impl<R> Clone for Built<R> {
    fn clone(&self) -> Self {
        Built {
            fingerprint: self.fingerprint,
            result: self.result.clone(),
            passed: self.passed.clone(),
        }
    }
}

impl<R> Built<R> {
    /// What it gives what uses it: its result, or failed or suppressed,
    /// what it passes.
    pub fn effective(&self) -> Option<&Arc<R>> {
        match &self.result {
            Ok(r) => Some(r),
            Err(_) => self.passed.as_ref(),
        }
    }

    /// Why it is left out of the build, when it is suppressed.
    pub fn suppressed(&self) -> Option<Suppressed> {
        self.result.as_ref().err().and_then(|e| e.suppressed)
    }
}

/// What an object is built from: its links' results, in its links' order
/// ([`Data::links`]), and its other dependencies'.
pub struct Inputs<'a, R> {
    pub links: Vec<(ObjectId, Option<&'a Built<R>>)>,
    /// Global links' (a drawing's references), by id.
    pub others: Vec<(ObjectId, Option<&'a Built<R>>)>,
    /// The object's own last good result (the last rebuild's, or, failed
    /// since, the newest the cache keeps): what it keeps between builds
    /// outside the model, as a feature its references' last geometry. None the first time, or once the results are
    /// dropped (a file opened builds nothing and keeps none). Never the
    /// document: nothing changes unless the user changed it.
    pub last: Option<&'a Arc<R>>,
}

/// What an object was built from when it was last built, where its own
/// content is as it was then ([`Builder::kept`]).
pub struct Was<'a, D: Data, R> {
    /// The document as it was.
    pub doc: &'a Document<D>,
    /// Its links' results as they were; `last` is the object's own.
    pub inputs: Inputs<'a, R>,
    /// What it came to.
    pub result: &'a Arc<R>,
}

impl<R> Inputs<'_, R> {
    fn find(&self, id: ObjectId) -> Option<&Built<R>> {
        self.links
            .iter()
            .chain(&self.others)
            .find(|(l, _)| *l == id)
            .and_then(|(_, b)| *b)
    }

    /// What link `id` gives: its result, or when it failed, what it passed
    /// on (a fillet built on a failed fillet takes the body before it).
    pub fn of(&self, id: ObjectId) -> Option<&Arc<R>> {
        self.find(id).and_then(Built::effective)
    }

    /// Link `id`'s own result, only when it built.
    pub fn built(&self, id: ObjectId) -> Option<&Arc<R>> {
        self.find(id).and_then(|b| b.result.as_ref().ok())
    }

    /// Why link `id` did not build, when it failed (or is suppressed).
    pub fn failure(&self, id: ObjectId) -> Option<&BuildError> {
        self.find(id).and_then(|b| b.result.as_ref().err())
    }

    /// Why link `id` is left out of the build, when it is suppressed.
    pub fn suppressed(&self, id: ObjectId) -> Option<Suppressed> {
        self.find(id).and_then(Built::suppressed)
    }
}

/// What an object passes on in its place, failed or suppressed, by
/// default ([`Builder::without`]): the result of the link [`Data::passes`]
/// names, as that link has it now.
pub fn passed_on<D: Data, R>(object: &Object<D>, inputs: &Inputs<'_, R>) -> Option<Arc<R>> {
    object
        .data
        .passes()
        .filter(|p| *p != object.id)
        .and_then(|p| inputs.of(p).cloned())
}

/// What builds an object of `D` into an `Output`.
pub trait Builder<D: Data>: Sync {
    type Output: Send + Sync + 'static;
    fn build(
        &self,
        doc: &Document<D>,
        object: &Object<D>,
        inputs: &Inputs<'_, Self::Output>,
    ) -> Result<Self::Output, BuildError>;

    /// What `object` comes to without building it, where nothing it reads of
    /// what it is built from has changed since it was last built, whatever
    /// else of that has: `was` is what it was built from then, its own
    /// content the same. None builds it. What it gives is to be what
    /// [`Builder::build`] would, to the bit: an object is
    /// out of date when anything it links to changed, so an edit built every
    /// feature after it again, most of them to what they were.
    fn kept(
        &self,
        _doc: &Document<D>,
        _object: &Object<D>,
        _inputs: &Inputs<'_, Self::Output>,
        _was: &Was<'_, D, Self::Output>,
    ) -> Option<Arc<Self::Output>> {
        None
    }

    /// `new`, just built from `inputs`, or what the object was where the two
    /// are the same to the bit, so that what builds on it can tell that it has
    /// not changed ([`Builder::kept`]).
    fn settled(
        &self,
        _doc: &Document<D>,
        _object: &Object<D>,
        _inputs: &Inputs<'_, Self::Output>,
        _was: &Was<'_, D, Self::Output>,
        new: Self::Output,
    ) -> Arc<Self::Output> {
        Arc::new(new)
    }

    /// Told, before a rebuild builds anything, what it is to build, in the
    /// timeline's order: what a builder may prepare for.
    fn planned(&self, _ids: Vec<ObjectId>) {}

    /// Told, before a rebuild builds anything, what each of `ids`, to be
    /// built, was built from last (`was`; none where its result is no longer
    /// of what its links gave, or nothing is to be kept): a build may take
    /// those parts of the last result whose own inputs have not changed. The
    /// object's own content may have.
    fn earlier<'w>(
        &self,
        _ids: &[ObjectId],
        _was: &dyn Fn(ObjectId) -> Option<Was<'w, D, Self::Output>>,
    ) where
        Self::Output: 'w,
    {
    }

    /// Told that `id` is decided: which objects still to come are worth
    /// trying now ([`Builder::try_ahead`]), `ready` saying whether an
    /// object's result can be had. Each is tried once at most, on a thread
    /// with nothing else to do.
    fn worth_trying(
        &self,
        _doc: &Document<D>,
        _id: ObjectId,
        _ready: &dyn Fn(ObjectId) -> bool,
    ) -> Vec<ObjectId> {
        vec![]
    }

    /// Works out ahead of `object`'s turn what its build will want, from the
    /// results `got` gives. Nothing comes of it but what the builder keeps
    /// for itself: the object is built at its turn all the same.
    fn try_ahead<'r>(
        &self,
        _doc: &Document<D>,
        _object: &Object<D>,
        _got: &dyn Fn(ObjectId) -> Option<&'r Built<Self::Output>>,
        _last: Option<&'r Arc<Self::Output>>,
    ) {
    }

    /// Told that every object is decided: a try still running is for
    /// nothing now, and the rebuild waits for it to end.
    fn decided(&self) {}

    /// How long `id` took ([`Run::timings`]), its own build `own` of it:
    /// with what was worked out for it ahead of its turn.
    fn took(&self, _id: ObjectId, own: std::time::Duration) -> std::time::Duration {
        own
    }

    /// What a failed or suppressed object leaves in its place for what
    /// builds on it: the part as it is without it. By default what its
    /// [`Data::passes`] link gives ([`passed_on`]: a fillet's body as it
    /// was before it); none, nothing (a sketch, or what makes a body of
    /// its own).
    fn without(
        &self,
        _doc: &Document<D>,
        object: &Object<D>,
        inputs: &Inputs<'_, Self::Output>,
    ) -> Option<Arc<Self::Output>> {
        passed_on(object, inputs)
    }
}

/// A result kept for later, and when it was last wanted.
struct Kept<R> {
    built: Built<R>,
    used: u64,
}

/// The results of a document's objects, and a cache of results built
/// before (an undo finds them here instead of building again).
pub struct Results<R> {
    pub built: BTreeMap<ObjectId, Built<R>>,
    cache: HashMap<ObjectId, Vec<(u128, Kept<R>)>>,
    /// How many results the cache keeps per object.
    pub keep: usize,
    clock: u64,
    /// The document the last rebuild saw (a [`Seen`] of it): the next one
    /// compares with it to find what changed, never the whole document.
    seen: Option<Arc<dyn std::any::Any + Send + Sync>>,
    /// Objects a stop left undecided: decided next time.
    pending: HashSet<ObjectId>,
    /// Objects gone from the document whose results the cache keeps (an
    /// undo may bring them back), the latest last: only the last
    /// [`KEEP_GONE`] keep theirs, or a session of adds and deletes grows
    /// the cache for ever.
    gone: std::collections::VecDeque<ObjectId>,
}

/// How many objects gone from the document keep their cached results.
pub const KEEP_GONE: usize = 64;

/// What the last rebuild saw: the document, and what it wanted built in
/// timeline order.
struct Seen<D: Data> {
    doc: Document<D>,
    wanted: Arc<Vec<ObjectId>>,
    place: Arc<HashMap<ObjectId, usize>>,
}

impl<R> Default for Results<R> {
    fn default() -> Self {
        Results {
            built: BTreeMap::new(),
            cache: HashMap::new(),
            keep: 8,
            clock: 0,
            seen: None,
            pending: HashSet::new(),
            gone: std::collections::VecDeque::new(),
        }
    }
}

impl<R> Clone for Results<R> {
    fn clone(&self) -> Self {
        Results {
            built: self.built.clone(),
            cache: self
                .cache
                .iter()
                .map(|(k, v)| {
                    (
                        *k,
                        v.iter()
                            .map(|(f, kept)| {
                                (
                                    *f,
                                    Kept {
                                        built: kept.built.clone(),
                                        used: kept.used,
                                    },
                                )
                            })
                            .collect(),
                    )
                })
                .collect(),
            keep: self.keep,
            clock: self.clock,
            seen: self.seen.clone(),
            pending: self.pending.clone(),
            gone: self.gone.clone(),
        }
    }
}

impl<R> Results<R> {
    /// Forgets what the last rebuild saw: the next one looks at the whole
    /// document for what is out of date and builds all of it, keeping no
    /// part of a result ([`Builder::kept`]). What keeping is held to.
    pub fn keep_nothing(&mut self) {
        self.seen = None;
    }

    pub fn get(&self, id: ObjectId) -> Option<&Built<R>> {
        self.built.get(&id)
    }

    /// `id`'s own result, when it built.
    pub fn ok(&self, id: ObjectId) -> Option<&Arc<R>> {
        self.built.get(&id).and_then(|b| b.result.as_ref().ok())
    }

    /// What `id` gives what uses it: its result, or what it passes on.
    pub fn effective(&self, id: ObjectId) -> Option<&Arc<R>> {
        self.built.get(&id).and_then(Built::effective)
    }

    /// The objects that failed (not stopped, nor suppressed), by id.
    pub fn failed(&self) -> impl Iterator<Item = (ObjectId, &BuildError)> {
        self.built.iter().filter_map(|(id, b)| match &b.result {
            Err(e) if e.is_failure() => Some((*id, e)),
            _ => None,
        })
    }

    /// Why `id` is left out of the build, when the last rebuild left it
    /// out (suppressed above the bar).
    pub fn suppressed(&self, id: ObjectId) -> Option<Suppressed> {
        self.built.get(&id).and_then(Built::suppressed)
    }

    /// A result set from outside (a file's cached result), as if built.
    pub fn insert(&mut self, id: ObjectId, fingerprint: u128, result: Arc<R>) {
        let built = Built {
            fingerprint,
            result: Ok(result),
            passed: None,
        };
        self.keep_result(id, &built);
        self.built.insert(id, built);
        // set from outside: the next rebuild looks at everything
        self.seen = None;
    }

    /// A result built before put where a rebuild finds it again (a
    /// configuration's, kept apart or read from the file): what is built stays as it is.
    pub fn warm(&mut self, id: ObjectId, built: &Built<R>) {
        self.keep_result(id, built);
    }

    /// How many results the cache holds, all objects together.
    pub fn cached(&self) -> usize {
        self.cache.values().map(Vec::len).sum()
    }

    /// Forgets every result and the cache: the next rebuild builds all.
    pub fn clear(&mut self) {
        self.built.clear();
        self.cache.clear();
        self.seen = None;
        self.pending.clear();
        self.gone.clear();
    }

    /// `id` left the document: its results stay while it is among the
    /// latest gone.
    fn note_gone(&mut self, id: ObjectId) {
        self.gone.retain(|g| *g != id);
        self.gone.push_back(id);
        while self.gone.len() > KEEP_GONE {
            if let Some(old) = self.gone.pop_front() {
                self.cache.remove(&old);
            }
        }
    }

    fn keep_result(&mut self, id: ObjectId, built: &Built<R>) {
        if matches!(&built.result, Err(e) if e.cancelled) {
            return;
        }
        self.clock += 1;
        let used = self.clock;
        let v = self.cache.entry(id).or_default();
        match v.iter_mut().find(|(f, _)| *f == built.fingerprint) {
            Some((_, kept)) => kept.used = used,
            None => v.push((
                built.fingerprint,
                Kept {
                    built: built.clone(),
                    used,
                },
            )),
        }
        // the newest few stay, the one in use always among them
        let keep = self.keep.max(1);
        if v.len() > keep {
            v.sort_by_key(|(_, k)| std::cmp::Reverse(k.used));
            v.truncate(keep);
        }
    }

    /// `id`'s own last good result: its result when it built, else the
    /// newest good one the cache keeps for it.
    pub fn last_good(&self, id: ObjectId) -> Option<&Arc<R>> {
        if let Some(r) = self.ok(id) {
            return Some(r);
        }
        self.cache
            .get(&id)?
            .iter()
            .filter(|(_, k)| k.built.result.is_ok())
            .max_by_key(|(_, k)| k.used)
            .and_then(|(_, k)| k.built.result.as_ref().ok())
    }

    fn cached_for(&mut self, id: ObjectId, fingerprint: u128) -> Option<Built<R>> {
        self.clock += 1;
        let used = self.clock;
        let v = self.cache.get_mut(&id)?;
        let (_, kept) = v.iter_mut().find(|(f, _)| *f == fingerprint)?;
        kept.used = used;
        Some(kept.built.clone())
    }
}

/// How far a rebuild is: objects done of objects to build, readable from
/// another thread while it runs (the busy pill's "Rebuilding 12 of 90").
#[derive(Debug, Default)]
pub struct Progress {
    pub total: AtomicUsize,
    pub done: AtomicUsize,
    /// The object built last (its id, 0 before any).
    pub last: AtomicU64,
}

impl Progress {
    pub fn get(&self) -> (usize, usize) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }
}

/// Another document's published result's version, by the link to
/// it, none when it has none.
pub type PublishedVersion<'a> = &'a (dyn Fn(&crate::External) -> Option<u128> + Sync);

/// How long each object's own build took in a rebuild that records it
/// (Part Performance): its builder's time alone, not the
/// wait for what it uses, nor what came from the cache (not built, so not
/// timed). Builds run side by side where they can, so the times add up to
/// more than the rebuild.
#[derive(Debug, Default)]
pub struct Timings(std::sync::Mutex<Vec<(ObjectId, std::time::Duration)>>);

impl Timings {
    fn note(&self, id: ObjectId, took: std::time::Duration) {
        // a panic elsewhere while it was held leaves the times good
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((id, took));
    }

    /// Each object built, with its time, in the order they finished.
    pub fn take(&self) -> Vec<(ObjectId, std::time::Duration)> {
        std::mem::take(
            &mut *self
                .0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

/// How a rebuild runs.
pub struct Run<'a> {
    /// The task's cancel token, asked before each object.
    pub cancelled: &'a (dyn Fn() -> bool + Sync),
    pub progress: Option<&'a Progress>,
    /// Builds everything above the bar, nothing taken from the cache or
    /// left as it is: Rebuild.
    pub force: bool,
    /// Another document's published result's version, none when it has
    /// none: goes into the fingerprints of what takes it.
    pub published: Option<PublishedVersion<'a>>,
    /// Builds only what is out of date up to this object in the timeline,
    /// and what it uses: a feature edited with the part rolled back to it
    /// (the protocol's `Scope::Feature`). What comes
    /// after it waits, as a stop leaves it ([`Results`]' pending), and the
    /// next rebuild builds it.
    pub upto: Option<ObjectId>,
    /// Where each object's build time goes, when it is asked for.
    pub timings: Option<&'a Timings>,
    /// Told what the rebuild is to build, then each object as it starts
    /// and finishes building, from whichever thread builds it: a part
    /// rebuilding as it opens shows which features are done. Objects taken from the cache are never told.
    pub watch: Option<&'a (dyn Fn(Watched) + Sync)>,
}

/// What a rebuild tells its [`Run::watch`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Watched {
    /// The objects it is to build, in timeline order (as many as
    /// [`Progress::total`]).
    Planned(Vec<ObjectId>),
    Started(ObjectId),
    Finished(ObjectId),
}

fn never() -> bool {
    false
}

impl Default for Run<'_> {
    fn default() -> Self {
        Run {
            cancelled: &never,
            progress: None,
            force: false,
            published: None,
            upto: None,
            timings: None,
            watch: None,
        }
    }
}

/// What a rebuild did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RebuildReport {
    /// Objects built anew, by id.
    pub built: Vec<ObjectId>,
    /// Objects whose result came back from the cache.
    pub reused: Vec<ObjectId>,
    /// Objects that failed (built anew, or back from the cache failed).
    pub failed: Vec<ObjectId>,
    /// Objects left out, suppressed (by the user, or with what they do
    /// not build without).
    pub suppressed: Vec<ObjectId>,
    /// Objects whose result changed (built, reused, failed or dropped).
    pub changed: Vec<ObjectId>,
    /// Stopped before it finished.
    pub cancelled: bool,
    /// Objects a stop left unbuilt (marked stopped: built next time).
    pub unreached: Vec<ObjectId>,
}

/// Rebuilds what is out of date above the rollback bar (and whatever is
/// outside the timeline), asking `cancelled` before each object.
pub fn rebuild<D: Data, B: Builder<D>>(
    doc: &Document<D>,
    builder: &B,
    results: &mut Results<B::Output>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> RebuildReport {
    run(
        doc,
        builder,
        results,
        &Run {
            cancelled,
            ..Run::default()
        },
    )
}

/// The objects a rebuild builds: the timeline above the bar, then what is
/// outside the timeline, in id order.
pub fn wanted<D: Data>(doc: &Document<D>) -> Vec<ObjectId> {
    let in_order: HashSet<ObjectId> = doc.order().iter().copied().collect();
    doc.built()
        .iter()
        .copied()
        .chain(
            doc.objects()
                .map(|o| o.id)
                .filter(|id| !in_order.contains(id)),
        )
        .collect()
}

/// What a rebuild of `doc` would build, worked out without building
/// anything: each wanted object whose fingerprint is not that of its result
/// (nor of one the cache keeps, built or failed: a failure's stand-in alone
/// is worked out again; nor one the user suppressed, which builds nothing), in
/// timeline order. A part opened with its rebuild later says from this how much
/// it must rebuild. An object in a cycle is counted as out of
/// date; the rebuild itself ([`Watched::Planned`]) is the exact list.
pub fn out_of_date<D: Data, R>(doc: &Document<D>, results: &Results<R>) -> Vec<ObjectId> {
    let wanted = wanted(doc);
    let place: HashSet<ObjectId> = wanted.iter().copied().collect();
    let mut fps: HashMap<ObjectId, u128> = HashMap::with_capacity(wanted.len());
    let mut cyclic: HashSet<ObjectId> = HashSet::new();
    fn fp_rec<D: Data>(
        doc: &Document<D>,
        id: ObjectId,
        place: &HashSet<ObjectId>,
        fps: &mut HashMap<ObjectId, u128>,
        on_way: &mut Vec<ObjectId>,
        cyclic: &mut HashSet<ObjectId>,
    ) -> u128 {
        if !place.contains(&id) {
            return 0;
        }
        if let Some(f) = fps.get(&id) {
            return *f;
        }
        if on_way.contains(&id) {
            cyclic.extend(on_way.iter().skip_while(|o| **o != id).copied());
            return 0;
        }
        let Some(o) = doc.get(id) else { return 0 };
        on_way.push(id);
        let links: Vec<ObjectId> = o
            .data
            .links()
            .into_iter()
            .chain(
                o.data
                    .other_links()
                    .into_iter()
                    .filter(|l| l.depends())
                    .filter_map(|l| match &l.target {
                        Target::Object(id) => Some(*id),
                        Target::External(_) => None,
                    }),
            )
            .collect();
        let got: HashMap<ObjectId, u128> = links
            .iter()
            .map(|l| (*l, fp_rec(doc, *l, place, fps, on_way, cyclic)))
            .collect();
        on_way.pop();
        let f = fingerprint(o, &|l| got.get(&l).copied().unwrap_or(0), None);
        fps.insert(id, f);
        f
    }
    let mut on_way = vec![];
    for &id in &wanted {
        fp_rec(doc, id, &place, &mut fps, &mut on_way, &mut cyclic);
    }
    wanted
        .into_iter()
        .filter(|id| {
            if doc.get(*id).is_some_and(|o| o.suppressed || o.left_out) {
                return false;
            }
            let fp = fps.get(id).copied().unwrap_or(0);
            if cyclic.contains(id) || fp == 0 {
                return true;
            }
            let built = results.built.get(id).is_some_and(|b| b.fingerprint == fp);
            let cached = results
                .cache
                .get(id)
                .is_some_and(|v| v.iter().any(|(f, _)| *f == fp));
            !built && !cached
        })
        .collect()
}

/// What makes a fingerprint: the content, the id, each link's fingerprint
/// in order, then the global ones' and other documents' results'.
fn fingerprint<D: Data>(
    o: &Object<D>,
    fp_of: &dyn Fn(ObjectId) -> u128,
    published: Option<PublishedVersion<'_>>,
) -> u128 {
    let mut bytes = Vec::with_capacity(64);
    bytes.extend_from_slice(&o.content_hash().to_le_bytes());
    bytes.extend_from_slice(&o.id.0.to_le_bytes());
    for l in o.data.links() {
        bytes.extend_from_slice(&fp_of(l).to_le_bytes());
    }
    for l in o.data.other_links() {
        if !l.depends() {
            continue;
        }
        let f = match &l.target {
            Target::Object(id) => fp_of(*id),
            Target::External(e) => published.and_then(|p| p(e)).unwrap_or(0),
        };
        bytes.extend_from_slice(&f.to_le_bytes());
    }
    xxhash_rust::xxh3::xxh3_128(&bytes)
}

fn panic_text(p: &(dyn std::any::Any + Send)) -> String {
    p.downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| p.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| words::A_FAILURE.text().into())
}

/// The objects in cycles of the dependency graph (Tarjan's, without
/// recursion), each with its cycle's number (its strongly connected
/// component's): each fails, saying it uses itself; what uses them builds
/// after them as after any failure.
fn cycles(deps: &[Vec<usize>]) -> HashMap<usize, usize> {
    let n = deps.len();
    let mut index = vec![usize::MAX; n];
    let mut low = vec![0usize; n];
    let mut on_stack = vec![false; n];
    let mut stack: Vec<usize> = vec![];
    let mut out = HashMap::new();
    let mut next = 0;
    for root in 0..n {
        if index[root] != usize::MAX {
            continue;
        }
        // (node, next edge to look at)
        let mut work: Vec<(usize, usize)> = vec![(root, 0)];
        index[root] = next;
        low[root] = next;
        next += 1;
        stack.push(root);
        on_stack[root] = true;
        while let Some(&mut (v, ref mut e)) = work.last_mut() {
            if *e < deps[v].len() {
                let w = deps[v][*e];
                *e += 1;
                if index[w] == usize::MAX {
                    index[w] = next;
                    low[w] = next;
                    next += 1;
                    stack.push(w);
                    on_stack[w] = true;
                    work.push((w, 0));
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                let mut component = vec![];
                while let Some(w) = stack.pop() {
                    on_stack[w] = false;
                    component.push(w);
                    if w == v {
                        break;
                    }
                }
                if component.len() > 1 || deps[v].contains(&v) {
                    let number = component.iter().copied().min().unwrap_or(v);
                    out.extend(component.into_iter().map(|w| (w, number)));
                }
            }
        }
    }
    out
}

fn uses_itself() -> BuildError {
    BuildError::new(words::IT_USES_ITSELF, words::IT_USES_ITSELF_THROUGH_WHAT_IT)
}

/// One object a rebuild decides: built, or a failure the cache kept whose
/// stand-in is worked out again (what it passes on may have changed).
struct Job {
    id: ObjectId,
    fingerprint: u128,
    kept: Option<BuildError>,
}

/// Everything as the last rebuild left it.
struct Earlier<'a, D: Data, R> {
    /// The document it saw; none where nothing of it is to be kept.
    doc: Option<&'a Document<D>>,
    results: &'a BTreeMap<ObjectId, Built<R>>,
    /// The results this rebuild took others from the cache for.
    replaced: &'a HashMap<ObjectId, Built<R>>,
}

impl<'a, D: Data, R> Earlier<'a, D, R> {
    fn result(&self, id: ObjectId) -> Option<&'a Built<R>> {
        self.replaced.get(&id).or_else(|| self.results.get(&id))
    }

    /// What `id` was built from when it was last built. None where its result
    /// is not made of the very results its links had then, which its
    /// fingerprint says (a rebuild was stopped between), or it reads another
    /// document.
    fn was(&self, id: ObjectId) -> Option<Was<'a, D, R>> {
        let doc = self.doc?;
        let then = doc.get(id)?;
        let built = self.result(id)?;
        let result = built.result.as_ref().ok()?;
        let others = then.data.other_links();
        if others
            .iter()
            .any(|l| l.depends() && !matches!(l.target, Target::Object(_)))
        {
            return None;
        }
        let of = |l: ObjectId| self.result(l).map_or(0, |b| b.fingerprint);
        if built.fingerprint == 0 || fingerprint(then, &of, None) != built.fingerprint {
            return None;
        }
        Some(Was {
            doc,
            inputs: Inputs {
                links: then
                    .data
                    .links()
                    .into_iter()
                    .map(|l| (l, self.result(l)))
                    .collect(),
                others: others
                    .iter()
                    .filter(|l| l.depends())
                    .filter_map(|l| l.object())
                    .map(|l| (l, self.result(l)))
                    .collect(),
                last: Some(result),
            },
            result,
        })
    }
}

/// What the parallel part of a rebuild shares.
struct Shared<'a, D: Data, B: Builder<D>> {
    doc: &'a Document<D>,
    builder: &'a B,
    old: &'a BTreeMap<ObjectId, Built<B::Output>>,
    earlier: Earlier<'a, D, B::Output>,
    /// Each job's own last good result, taken before the run
    /// ([`Inputs::last`]).
    last: HashMap<ObjectId, Arc<B::Output>>,
    jobs: Vec<Job>,
    index: HashMap<ObjectId, usize>,
    /// Objects in cycles, by their cycle.
    cycle: &'a HashMap<ObjectId, usize>,
    /// Each job's jobs that wait for it.
    users: Vec<Vec<usize>>,
    waiting: Vec<AtomicUsize>,
    out: Vec<OnceLock<Built<B::Output>>>,
    /// Whether each job has begun, or been tried: neither is tried again.
    begun: Vec<AtomicBool>,
    /// How many are not decided yet.
    left: AtomicUsize,
    run: &'a Run<'a>,
}

impl<D: Data, B: Builder<D>> Shared<'_, D, B> {
    /// Whether `a` and `b` are in one cycle (a cycle member takes nothing
    /// in place of itself from another of its own cycle, whichever is
    /// decided first; from anything else it does).
    fn same_cycle(&self, a: ObjectId, b: ObjectId) -> bool {
        matches!((self.cycle.get(&a), self.cycle.get(&b)), (Some(x), Some(y)) if x == y)
    }

    /// What `id` gives now: decided in this rebuild, else as it was.
    fn input(&self, id: ObjectId) -> Option<&Built<B::Output>> {
        match self.index.get(&id) {
            Some(&k) => self.out[k].get(),
            None => self.old.get(&id),
        }
    }

    fn build_one(&self, k: usize) -> Built<B::Output> {
        let job = &self.jobs[k];
        let (id, fp) = (job.id, job.fingerprint);
        let stopped = || Built {
            fingerprint: 0,
            result: Err(BuildError::cancelled()),
            passed: None,
        };
        let Some(o) = self.doc.get(id) else {
            return stopped();
        };
        // what a stop left unbuilt stops what uses it: built from nothing in
        // its place it would be kept failed for good
        let input_stopped = o.depends_on().into_iter().any(|l| {
            l != id
                && !self.same_cycle(id, l)
                && self
                    .input(l)
                    .is_some_and(|b| matches!(&b.result, Err(e) if e.cancelled))
        });
        let inputs = || Inputs {
            links: o
                .data
                .links()
                .into_iter()
                .map(|l| (l, self.input(l)))
                .collect(),
            others: o
                .data
                .other_links()
                .into_iter()
                .filter(|l| l.depends())
                .filter_map(|l| l.object())
                .map(|l| (l, self.input(l)))
                .collect(),
            last: self.last.get(&id),
        };
        let done = || {
            if let Some(p) = self.run.progress {
                p.done.fetch_add(1, Ordering::Relaxed);
                p.last.store(id.0, Ordering::Relaxed);
            }
        };
        let result: Result<Arc<B::Output>, BuildError> = if let Some(e) = &job.kept {
            Err(e.clone())
        } else if input_stopped || (self.run.cancelled)() {
            return stopped();
        } else if o.suppressed || o.left_out {
            done();
            Err(BuildError::suppressed(Suppressed::Own))
        } else if let Some(f) = &o.bindings.failure {
            let (summary, message) = f.words(&o.bindings.exprs);
            Err(BuildError::new(summary, message))
        } else if self.cycle.contains_key(&id) {
            Err(uses_itself())
        } else {
            let inputs = inputs();
            // nothing it reads has changed: what it was. One that panics
            // over it builds
            let was = self.earlier.was(id).filter(|was| {
                let then = was.doc.get(id);
                then.is_some_and(|then| then.content_hash() == o.content_hash())
            });
            let kept = was.as_ref().and_then(|was| {
                std::panic::catch_unwind(AssertUnwindSafe(|| {
                    self.builder.kept(self.doc, o, &inputs, was)
                }))
                .ok()
                .flatten()
            });
            if let Some(kept) = kept {
                done();
                return Built {
                    fingerprint: fp,
                    result: Ok(kept),
                    passed: None,
                };
            }
            let started = std::time::Instant::now();
            let r = std::panic::catch_unwind(AssertUnwindSafe(|| {
                self.builder.build(self.doc, o, &inputs)
            }));
            if let Some(t) = self.run.timings {
                t.note(id, self.builder.took(id, started.elapsed()));
            }
            let r = r.unwrap_or_else(|p| {
                Err(BuildError::new(
                    words::COULD_NOT_BE_BUILT,
                    words::VOLASTRA_COULD_NOT_BUILD_IT,
                )
                .detail(panic_text(&*p)))
            });
            done();
            // what does not build without something suppressed is
            // suppressed with it (its children), not failed
            match r {
                Err(e) if e.is_failure() => match self.suppressed_input(o) {
                    Some(root) => Err(BuildError::suppressed(Suppressed::With(root))),
                    None => Err(e),
                },
                Err(e) => Err(e),
                Ok(r) => Ok(match &was {
                    Some(was) => self.builder.settled(self.doc, o, &inputs, was, r),
                    None => Arc::new(r),
                }),
            }
        };
        match result {
            Ok(r) => Built {
                fingerprint: fp,
                result: Ok(r),
                passed: None,
            },
            Err(e) if e.cancelled => stopped(),
            // failed or suppressed, the part as it is without it; in a
            // cycle, what it passes on from outside the cycle
            Err(e) => Built {
                fingerprint: fp,
                passed: if self.cycle.contains_key(&id) {
                    o.data
                        .passes()
                        .filter(|p| *p != id && !self.same_cycle(id, *p))
                        .and_then(|p| self.input(p))
                        .and_then(|b| b.effective().cloned())
                } else {
                    self.builder.without(self.doc, o, &inputs())
                },
                result: Err(e),
            },
        }
    }

    /// The object the user suppressed that `o` does not build without: the
    /// first of its inputs left out, or what that one is left out with.
    fn suppressed_input(&self, o: &Object<D>) -> Option<ObjectId> {
        o.depends_on()
            .into_iter()
            .filter(|l| *l != o.id && !self.same_cycle(o.id, *l))
            .find_map(|l| match self.input(l)?.suppressed()? {
                Suppressed::Own => Some(l),
                Suppressed::With(root) => Some(root),
            })
    }

    /// Decides job `k`, then starts each job that waited only for it.
    /// [`Shared::build_one`], told to the run's watch: every job, built,
    /// failed or passed over, starts and finishes.
    fn watched_one(&self, k: usize) -> Built<B::Output> {
        let id = self.jobs[k].id;
        let told = self.run.watch.filter(|_| self.jobs[k].kept.is_none());
        if let Some(w) = told {
            w(Watched::Started(id));
        }
        let built = self.build_one(k);
        if let Some(w) = told {
            w(Watched::Finished(id));
        }
        built
    }

    /// Tries job `k` ahead of its turn, unless it has begun or was tried.
    fn try_one(&self, k: usize) {
        if self.begun[k].swap(true, Ordering::Relaxed) || (self.run.cancelled)() {
            return;
        }
        let id = self.jobs[k].id;
        let Some(o) = self.doc.get(id) else { return };
        let got = |l: ObjectId| self.input(l);
        // one that panics is its own build's to fail
        let _ = std::panic::catch_unwind(AssertUnwindSafe(|| {
            self.builder
                .try_ahead(self.doc, o, &got, self.last.get(&id));
        }));
    }

    fn go<'s>(&'s self, scope: &rayon::Scope<'s>, k: usize) {
        self.begun[k].store(true, Ordering::Relaxed);
        let built = self.watched_one(k);
        let worked = built.result.is_ok();
        let _ = self.out[k].set(built);
        if self.left.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.builder.decided();
        } else if worked {
            // (queued before what waited for it, which this thread then takes
            // up first: only a thread with nothing to do tries)
            let ready = |id| self.input(id).is_some();
            for id in self.builder.worth_trying(self.doc, self.jobs[k].id, &ready) {
                if let Some(&u) = self.index.get(&id) {
                    scope.spawn(move |_| self.try_one(u));
                }
            }
        }
        for &u in &self.users[k] {
            if self.waiting[u].fetch_sub(1, Ordering::AcqRel) == 1 {
                scope.spawn(move |s| self.go(s, u));
            }
        }
    }
}

/// Rebuilds what is out of date above the rollback bar (and whatever is
/// outside the timeline): every object's fingerprint first, from its
/// content and its inputs' (nothing is built for it); then each object
/// out of date from the cache when it was built before for the same
/// inputs, else built, each as soon as what it uses is, on the current
/// thread pool. What is below the bar, or gone, loses its result.
pub fn run<D: Data, B: Builder<D>>(
    doc: &Document<D>,
    builder: &B,
    results: &mut Results<B::Output>,
    run: &Run<'_>,
) -> RebuildReport {
    let mut report = RebuildReport::default();
    let mut plan = plan(doc, results, run);
    // rolled back to `upto`: what comes after it waits for the next rebuild
    let mut waits: Vec<ObjectId> = vec![];
    if let Some(upto) = run.upto
        && let Some(&at) = plan.place.get(&upto)
    {
        let uses = used_by(doc, upto);
        let (now, later): (Vec<ObjectId>, Vec<ObjectId>) = plan
            .decide
            .iter()
            .partition(|id| plan.place[*id] <= at || uses.contains(*id));
        plan.decide = now;
        waits = later;
    }
    for id in &plan.gone {
        if results.built.remove(id).is_some() {
            report.changed.push(*id);
        }
    }
    for id in &plan.removed {
        results.note_gone(*id);
    }
    // what came back (an undo) keeps its results as any object does
    if !results.gone.is_empty() {
        results.gone.retain(|g| doc.get(*g).is_none());
    }
    // what is decided, in timeline order: everything (the first rebuild,
    // or a forced one), else what changed since the last and what depends
    // on it
    let wanted = &plan.decide;
    let place: HashMap<ObjectId, usize> =
        wanted.iter().enumerate().map(|(k, id)| (*id, k)).collect();

    // the graph among them; cycles found and cut
    let deps: Vec<Vec<usize>> = wanted
        .iter()
        .map(|id| {
            doc.get(*id).map_or_else(Vec::new, |o| {
                o.depends_on()
                    .into_iter()
                    .filter_map(|d| place.get(&d).copied())
                    .collect()
            })
        })
        .collect();
    let cycle_at = cycles(&deps);
    let cycle: HashMap<ObjectId, usize> = cycle_at.iter().map(|(&k, &c)| (wanted[k], c)).collect();
    // an edge inside one cycle is cut; one between two cycles, or into or
    // out of one, orders as any other
    let edge = |k: usize, d: usize| {
        d != k && !matches!((cycle_at.get(&k), cycle_at.get(&d)), (Some(x), Some(y)) if x == y)
    };
    // dependency order (Kahn's), ties by the timeline
    let mut users: Vec<Vec<usize>> = vec![vec![]; wanted.len()];
    let mut waiting: Vec<usize> = vec![0; wanted.len()];
    for (k, ds) in deps.iter().enumerate() {
        for &d in ds {
            if edge(k, d) {
                users[d].push(k);
                waiting[k] += 1;
            }
        }
    }
    let mut ready: std::collections::BinaryHeap<std::cmp::Reverse<usize>> = (0..wanted.len())
        .filter(|k| waiting[*k] == 0)
        .map(std::cmp::Reverse)
        .collect();
    let mut sorted: Vec<usize> = Vec::with_capacity(wanted.len());
    while let Some(std::cmp::Reverse(k)) = ready.pop() {
        sorted.push(k);
        for &u in &users[k] {
            waiting[u] -= 1;
            if waiting[u] == 0 {
                ready.push(std::cmp::Reverse(u));
            }
        }
    }
    debug_assert_eq!(sorted.len(), wanted.len(), "cut cycles leave an order");

    // their fingerprints, from their inputs' (nothing built for it): an
    // input decided here has its new one, any other the one it was built
    // for (it is up to date), one not wanted none
    let mut fps: HashMap<ObjectId, u128> = HashMap::with_capacity(sorted.len());
    for &k in &sorted {
        if let Some(o) = doc.get(wanted[k]) {
            let fp_of = |l: ObjectId| -> u128 {
                match fps.get(&l) {
                    Some(f) => *f,
                    None if plan.place.contains_key(&l) => {
                        results.built.get(&l).map_or(0, |b| b.fingerprint)
                    }
                    None => 0,
                }
            };
            let fp = match cycle.get(&o.id) {
                // its own kind of fingerprint: the same while it stays in the
                // same cycle with the same inputs from outside it, never one
                // it could have out of it (a cycle broken whose links read 0
                // either way); its stand-in follows what it takes from
                // outside, and what uses it with it
                Some(c) => {
                    let mut bytes = Vec::with_capacity(64);
                    bytes.extend_from_slice(&o.content_hash().to_le_bytes());
                    bytes.extend_from_slice(&o.id.0.to_le_bytes());
                    bytes.extend_from_slice(b"in a cycle");
                    for l in o.depends_on() {
                        if cycle.get(&l) != Some(c) {
                            bytes.extend_from_slice(&fp_of(l).to_le_bytes());
                        }
                    }
                    xxhash_rust::xxh3::xxh3_128(&bytes)
                }
                None => fingerprint(o, &fp_of, run.published),
            };
            fps.insert(o.id, fp);
        }
    }

    // the document as the last rebuild saw it, for what is kept of its
    // results; a forced rebuild keeps nothing
    let seen = results
        .seen
        .clone()
        .and_then(|s| s.downcast::<Seen<D>>().ok())
        .filter(|_| !run.force);
    // what is out of date: from the cache, or decided again
    let mut replaced: HashMap<ObjectId, Built<B::Output>> = HashMap::new();
    let mut jobs: Vec<Job> = vec![];
    for &k in &sorted {
        let id = wanted[k];
        let fp = fps[&id];
        if !run.force
            && results
                .built
                .get(&id)
                .is_some_and(|b| b.fingerprint == fp && fp != 0)
        {
            continue;
        }
        let kept = if run.force {
            None
        } else {
            results.cached_for(id, fp)
        };
        match kept {
            Some(b) if b.result.is_ok() => {
                if let Some(old) = results.built.insert(id, b) {
                    replaced.insert(id, old);
                }
                report.reused.push(id);
                report.changed.push(id);
            }
            Some(b) => jobs.push(Job {
                id,
                fingerprint: fp,
                kept: b.result.err(),
            }),
            None => jobs.push(Job {
                id,
                fingerprint: fp,
                kept: None,
            }),
        }
    }

    if let Some(p) = run.progress {
        p.total.store(
            jobs.iter().filter(|j| j.kept.is_none()).count(),
            Ordering::Relaxed,
        );
        p.done.store(0, Ordering::Relaxed);
    }
    if let Some(w) = run.watch {
        w(Watched::Planned(
            jobs.iter()
                .filter(|j| j.kept.is_none())
                .map(|j| j.id)
                .collect(),
        ));
    }
    if jobs.len() > 1 {
        let mut ahead: Vec<ObjectId> = jobs
            .iter()
            .filter(|j| j.kept.is_none())
            .map(|j| j.id)
            .collect();
        ahead.sort_by_key(|id| place.get(id));
        builder.planned(ahead);
    }
    let earlier = || Earlier {
        doc: seen.as_ref().map(|s| &s.doc),
        results: &results.built,
        replaced: &replaced,
    };
    if seen.is_some() {
        let ids: Vec<ObjectId> = jobs
            .iter()
            .filter(|j| j.kept.is_none())
            .map(|j| j.id)
            .collect();
        let earlier = earlier();
        builder.earlier(&ids, &|id| earlier.was(id));
    }
    let index: HashMap<ObjectId, usize> = jobs.iter().enumerate().map(|(k, j)| (j.id, k)).collect();
    let mut job_users: Vec<Vec<usize>> = vec![vec![]; jobs.len()];
    let mut job_waiting: Vec<usize> = vec![0; jobs.len()];
    for (k, j) in jobs.iter().enumerate() {
        let at = place[&j.id];
        for &d in &deps[at] {
            if !edge(at, d) {
                continue;
            }
            if let Some(&i) = index.get(&wanted[d]) {
                job_users[i].push(k);
                job_waiting[k] += 1;
            }
        }
    }
    let starts: Vec<usize> = (0..jobs.len()).filter(|k| job_waiting[*k] == 0).collect();
    let last: HashMap<ObjectId, Arc<B::Output>> = jobs
        .iter()
        .filter(|j| j.kept.is_none())
        .filter_map(|j| results.last_good(j.id).map(|r| (j.id, r.clone())))
        .collect();
    let begun = jobs.iter().map(|_| AtomicBool::new(false)).collect();
    let left = AtomicUsize::new(jobs.len());
    let mut shared = Shared {
        doc,
        builder,
        old: &results.built,
        earlier: earlier(),
        last,
        jobs,
        index,
        cycle: &cycle,
        users: job_users,
        waiting: job_waiting.into_iter().map(AtomicUsize::new).collect(),
        out: vec![],
        begun,
        left,
        run,
    };
    shared.out = (0..shared.jobs.len()).map(|_| OnceLock::new()).collect();
    if shared.jobs.len() == 1 {
        // one object: no hop onto the pool
        let built = shared.watched_one(0);
        let _ = shared.out[0].set(built);
    } else if !shared.jobs.is_empty() {
        let sh = &shared;
        rayon::scope(|s| {
            for &k in &starts {
                s.spawn(move |s| sh.go(s, k));
            }
        });
    }
    let Shared { jobs, out, .. } = shared;
    for (job, slot) in jobs.into_iter().zip(out) {
        let id = job.id;
        let built = slot.into_inner().unwrap_or_else(|| Built {
            fingerprint: 0,
            result: Err(uses_itself()),
            passed: None,
        });
        match &built.result {
            Ok(_) => report.built.push(id),
            Err(e) if e.cancelled => {
                report.cancelled = true;
                report.unreached.push(id);
            }
            Err(e) if e.suppressed.is_some() => {
                report.suppressed.push(id);
                if job.kept.is_some() {
                    report.reused.push(id);
                }
            }
            Err(_) => {
                report.failed.push(id);
                if job.kept.is_some() {
                    report.reused.push(id);
                }
            }
        }
        report.changed.push(id);
        results.keep_result(id, &built);
        results.built.insert(id, built);
    }
    results.pending = report.unreached.iter().chain(&waits).copied().collect();
    results.seen = Some(Arc::new(Seen {
        doc: doc.clone(),
        wanted: plan.wanted,
        place: plan.place,
    }));
    report.built.sort();
    report.reused.sort();
    report.failed.sort();
    report.suppressed.sort();
    report.unreached.sort();
    report.changed.sort();
    report.changed.dedup();
    report
}

/// `id` and everything it uses, however deep.
fn used_by<D: Data>(doc: &Document<D>, id: ObjectId) -> HashSet<ObjectId> {
    let mut seen = HashSet::new();
    let mut todo = vec![id];
    while let Some(id) = todo.pop() {
        if seen.insert(id)
            && let Some(o) = doc.get(id)
        {
            todo.extend(o.depends_on());
        }
    }
    seen
}

/// What a rebuild decides, and what loses its result.
struct Plan {
    /// The objects to decide, in timeline order.
    decide: Vec<ObjectId>,
    /// Objects not wanted any more.
    gone: Vec<ObjectId>,
    /// Everything wanted, in timeline order, and where each is.
    wanted: Arc<Vec<ObjectId>>,
    place: Arc<HashMap<ObjectId, usize>>,
    /// Objects gone from the document since the last rebuild (all those
    /// the cache holds results of, the first time).
    removed: Vec<ObjectId>,
}

fn places(wanted: &[ObjectId]) -> Arc<HashMap<ObjectId, usize>> {
    Arc::new(wanted.iter().enumerate().map(|(k, id)| (*id, k)).collect())
}

/// Everything, the first time or when forced (or when another document's
/// results may have changed); else what changed since the document the
/// last rebuild saw (compared chunk by chunk), what joined the wanted,
/// what a stop left, and everything that depends on them, through the
/// in-lists.
fn plan<D: Data, R>(doc: &Document<D>, results: &Results<R>, run: &Run<'_>) -> Plan {
    let seen: Option<Arc<Seen<D>>> = results
        .seen
        .clone()
        .and_then(|s| s.downcast::<Seen<D>>().ok());
    let seen = match seen {
        Some(s) if !run.force && run.published.is_none() => s,
        _ => {
            let wanted = Arc::new(wanted(doc));
            let place = places(&wanted);
            let gone = results
                .built
                .keys()
                .copied()
                .filter(|id| !place.contains_key(id))
                .collect();
            let removed = results
                .cache
                .keys()
                .copied()
                .filter(|id| doc.get(*id).is_none() && !results.gone.contains(id))
                .collect();
            return Plan {
                decide: (*wanted).clone(),
                gone,
                wanted,
                place,
                removed,
            };
        }
    };
    let changed = doc.changed_since(&seen.doc);
    let mut seeds: Vec<ObjectId> = vec![];
    let mut gone: Vec<ObjectId> = vec![];
    let (wanted, place) = if changed.order || changed.tip {
        let wanted = Arc::new(wanted(doc));
        let place = places(&wanted);
        seeds.extend(wanted.iter().filter(|id| !seen.place.contains_key(id)));
        gone.extend(seen.wanted.iter().filter(|id| !place.contains_key(id)));
        (wanted, place)
    } else {
        // the timeline and the bar as they were: what joined or left is
        // outside the timeline
        let joined: Vec<ObjectId> = changed
            .ids
            .iter()
            .copied()
            .filter(|id| doc.get(*id).is_some() && seen.doc.get(*id).is_none())
            .collect();
        let left: Vec<ObjectId> = changed
            .ids
            .iter()
            .copied()
            .filter(|id| doc.get(*id).is_none() && seen.place.contains_key(id))
            .collect();
        if joined.is_empty() && left.is_empty() {
            (seen.wanted.clone(), seen.place.clone())
        } else {
            let mut w: Vec<ObjectId> = seen
                .wanted
                .iter()
                .copied()
                .filter(|id| !left.contains(id))
                .collect();
            w.extend(&joined);
            gone.extend(&left);
            let w = Arc::new(w);
            let p = places(&w);
            (w, p)
        }
    };
    // everything that changed, joined or left, and what a stop left; then
    // what uses any of them (what used an object gone or below the bar
    // too: its input is none now), through the in-lists
    seeds.extend(&changed.ids);
    seeds.extend(&gone);
    seeds.extend(results.pending.iter().copied());
    let mut todo = seeds;
    let mut visited: HashSet<ObjectId> = HashSet::new();
    let mut decide: HashSet<ObjectId> = HashSet::new();
    while let Some(id) = todo.pop() {
        if !visited.insert(id) {
            continue;
        }
        if place.contains_key(&id) {
            decide.insert(id);
        }
        for u in doc.users(id) {
            if u.depends && !visited.contains(&u.id) {
                todo.push(u.id);
            }
        }
    }
    let mut decide: Vec<ObjectId> = decide.into_iter().collect();
    decide.sort_by_key(|id| place[id]);
    let removed = changed
        .ids
        .iter()
        .copied()
        .filter(|id| doc.get(*id).is_none())
        .collect();
    Plan {
        decide,
        gone,
        wanted,
        place,
        removed,
    }
}
