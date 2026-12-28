//! Engines in a pool: a document
//! runs in an engine of its own, so a long rebuild of one part holds that
//! part's tab alone and every other part answers meanwhile, in whichever
//! window. Engines have nothing to do with windows or tabs: a tab moved to
//! another window keeps its engine.
//!
//! Each engine numbers its documents after its own base
//! ([`DOC_BLOCK`] apart, `CAD_DOC_BASE`), so a document's id says
//! which engine holds it, and one client fronts them all
//! (`KernelClient::routed`): a request naming a document goes to that
//! document's engine, one making a document (`doc.new`, `doc.open`) to a
//! spare started ahead, and the rest to the first engine. The first holds
//! no document: the app starts it
//! and never stops it, so a document there could not be stopped with its
//! engine (Stop on a file's Loading card, on a part's hold), and what names
//! no document (a drawing's sketch solved) would wait behind its reads and
//! rebuilds. An engine starts in about 45 ms on a Mac. A part
//! in an assembly stays in its own engine: the engine publishes each
//! part's result (`part.result`), the app carrying it to the assembly's
//! engine, and no document ever moves. An engine
//! whose documents all closed stops;
//! a spare waits for the next. `CAD_ENGINES=1` keeps everything in
//! the first. One that stops by itself takes only its own documents with
//! it: another starts under its number, after their numbers, so each has
//! the number it had (`restarted`, `recovery`).
//!
//! No GPUI. The app's side (a lane of jobs an engine, holds a lane) is
//! `app_state::KernelWorker`'s.

use crate::engine::{Started, Starter};
use cad_core::ids::DocId;
use cad_kernel::Output;
use cad_kernel::client::Route;
use cad_kernel::launcher::StartFailure;
use cad_kernel::{KernelClient, KernelMessage};
use cad_protocol::methods::doc;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::Mutex;

/// How far apart engines number their documents.
pub const DOC_BLOCK: u32 = 100_000;

/// The engine holding a document.
pub fn engine_of(doc: DocId) -> u32 {
    doc.0 / DOC_BLOCK
}

/// What starts the engines after the first: the mock or the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Mock,
    Engine,
}

struct Running {
    client: KernelClient,
    process: Option<std::process::Child>,
    /// Its last words, for when it stops (the first's are the app's own,
    /// `AppState::engine_output`).
    output: Option<Output>,
    /// It publishes parts' results: nothing moves into it or out of it, a
    /// part staying in an engine of its own.
    publishes: bool,
    /// A drawing's own document there draws a part's published result.
    draws: bool,
}

#[derive(Default)]
struct State {
    engines: BTreeMap<u32, Running>,
    next: u32,
    /// Started ahead, holding nothing, for the next document.
    spare: Option<u32>,
    /// A spare is being started.
    starting: bool,
    /// Engines given a document (the first only with one engine for
    /// everything, or when no other could start).
    taken: BTreeSet<u32>,
    /// The engine the job running on each lane was given for a new
    /// document, while it runs: Stop on that lane's hold stops it, where
    /// the work is (`AppState::kill_kernel`; a showcase built from the
    /// Start page holds the page's lane, which has no engine).
    making: HashMap<u32, u32>,
    /// Files an open assembly has loaded, by the engine that has them.
    open_in: HashMap<PathBuf, u32>,
    /// Files being opened, by the engine each was sent to:
    /// one whose tab closed meanwhile stops that engine where it holds
    /// nothing else (`AppState::stop_reading`).
    reading: HashMap<PathBuf, u32>,
    /// The highest number each engine has given a document of the app's:
    /// one started in its place gives none of them to another.
    numbered: BTreeMap<u32, u32>,
    /// What `open_in` was made from, so an unchanged list is not resolved
    /// on the file system again.
    parts_seen: Vec<(PathBuf, DocId)>,
    /// Stopped for good (`stop_all`): an engine starting now stops as it
    /// comes, or it would run on, the app's no longer.
    closed: bool,
}

struct Shared {
    state: Mutex<State>,
    kind: Kind,
    /// Every engine's events as one stream (`Disconnected` only from an
    /// engine holding documents: one stopped on purpose, or a spare, is
    /// no loss).
    events: crossbeam_channel::Sender<KernelMessage>,
    /// One engine for everything (`CAD_ENGINES=1`).
    single: bool,
}

impl Shared {
    /// The state; a thread that panicked holding it left it as it was.
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The engines and where each request goes. Cheap to clone.
#[derive(Clone)]
pub(crate) struct Pool(Arc<Shared>);

impl Pool {
    /// A pool whose first engine `first` has started; every engine's
    /// events come out of the receiver returned, and the routed client
    /// fronts them all.
    pub(crate) fn new(
        first: &Started,
        kind: Kind,
    ) -> (
        Pool,
        KernelClient,
        crossbeam_channel::Receiver<KernelMessage>,
    ) {
        let (tx, rx) = crossbeam_channel::unbounded();
        let pool = Pool(Arc::new(Shared {
            state: Mutex::new(State {
                next: 1,
                ..State::default()
            }),
            kind,
            events: tx,
            single: std::env::var("CAD_ENGINES").as_deref() == Ok("1"),
        }));
        pool.0.lock().engines.insert(
            0,
            Running {
                client: first.client.clone(),
                process: None,
                output: None,
                publishes: first.publishes,
                draws: first.draws,
            },
        );
        pool.forward(0, first.events.clone());
        let routed = first.client.routed(Arc::new(pool.clone()));
        (pool, routed, rx)
    }

    /// The numbers given so far, kept by the engines started after all of
    /// these stop (`start_engine`), so that none is another document's in
    /// the same session: the first's highest, and the next engine's.
    pub(crate) fn numbers(&self) -> (u32, u32) {
        let s = self.0.lock();
        (s.numbered.get(&0).copied().unwrap_or(0), s.next)
    }

    /// Its engines after the first are numbered from `next`.
    pub(crate) fn number_from(&self, next: u32) {
        let mut s = self.0.lock();
        s.next = s.next.max(next);
    }

    /// The app has these documents open.
    pub(crate) fn saw(&self, docs: impl Iterator<Item = DocId>) {
        let mut s = self.0.lock();
        for d in docs.filter(|d| !crate::recovery::reopening(*d)) {
            let high = s.numbered.entry(engine_of(d)).or_default();
            *high = d.0.max(*high);
        }
    }

    /// The highest number engine `number` has given.
    pub(crate) fn highest(&self, number: u32) -> u32 {
        let s = self.0.lock();
        s.numbered
            .get(&number)
            .copied()
            .unwrap_or(number * DOC_BLOCK)
    }

    /// Engine `number`'s own client (not routed).
    pub(crate) fn client(&self, number: u32) -> Option<KernelClient> {
        self.0.lock().engines.get(&number).map(|r| r.client.clone())
    }

    /// Whether engine `number` publishes parts' results, so an assembly
    /// there takes them from a part's own engine.
    pub(crate) fn publishes(&self, number: u32) -> bool {
        self.0
            .lock()
            .engines
            .get(&number)
            .is_some_and(|r| r.publishes)
    }

    /// Whether a drawing's own document in engine `number` draws a part's
    /// published result (`drawing.published`), so a drawing of a part there
    /// projects in an engine of its own.
    pub(crate) fn draws(&self, number: u32) -> bool {
        self.0.lock().engines.get(&number).is_some_and(|r| r.draws)
    }

    /// How many engines run, a spare among them.
    #[cfg(test)]
    pub(crate) fn running(&self) -> usize {
        self.0.lock().engines.len()
    }

    /// The files open assemblies have loaded, with the assembly holding
    /// each: such a file opens in that assembly's engine.
    pub(crate) fn set_assembly_parts(&self, parts: Vec<(PathBuf, DocId)>) {
        if self.0.lock().parts_seen == parts {
            return;
        }
        let map = parts
            .iter()
            .map(|(p, d)| (canonical(p), engine_of(*d)))
            .collect();
        let mut s = self.0.lock();
        s.open_in = map;
        s.parts_seen = parts;
    }

    /// An engine to borrow for a document of its own made only to be
    /// written and closed at once (a drawing's file, its autosave): the
    /// spare waiting, else the first engine; none taken for it, none
    /// started, as a document there links nothing.
    pub(crate) fn scratch(&self) -> Option<KernelClient> {
        let s = self.0.lock();
        s.spare
            .or_else(|| s.engines.keys().next().copied())
            .and_then(|n| s.engines.get(&n))
            .map(|r| r.client.clone())
    }

    /// The spare waiting, borrowed for a file opened only to be read and
    /// closed (a version read for the PDM, a release's STEP): kept apart
    /// from the documents open, as an assembly read would link the parts
    /// it finds open. None waiting, the file goes to an engine of its own.
    pub(crate) fn spare_client(&self) -> Option<KernelClient> {
        let s = self.0.lock();
        s.spare
            .and_then(|n| s.engines.get(&n))
            .map(|r| r.client.clone())
    }

    /// Engines holding none of the app's documents (`hosting`) and doing
    /// nothing (`busy`) stop, the first kept, as what names no document is
    /// asked of it; a spare starts when none waits.
    pub(crate) fn settle(&self, hosting: &BTreeSet<u32>, busy: &BTreeSet<u32>) {
        let stop: Vec<Running> = {
            let mut s = self.0.lock();
            let idle: Vec<u32> = s
                .taken
                .iter()
                .copied()
                .filter(|n| !hosting.contains(n) && !busy.contains(n))
                .collect();
            idle.into_iter()
                .filter_map(|n| {
                    s.taken.remove(&n);
                    if n == 0 { None } else { s.engines.remove(&n) }
                })
                .collect()
        };
        for r in stop {
            stop_engine(r);
        }
        self.keep_spare();
    }

    /// The engines holding documents that have stopped (the first always
    /// counts).
    pub(crate) fn lost(&self) -> BTreeSet<u32> {
        let s = self.0.lock();
        s.engines
            .iter()
            .filter(|(n, r)| (**n == 0 || s.taken.contains(n)) && r.client.is_closed())
            .map(|(n, _)| *n)
            .collect()
    }

    /// What engine `number` last said.
    pub(crate) fn last_words(&self, number: u32) -> Option<String> {
        let s = self.0.lock();
        let words = s.engines.get(&number)?.output.as_ref()?.text();
        (!words.trim().is_empty()).then_some(words)
    }

    /// The engine the file at `path` was sent to be opened in, while its
    /// open has not answered.
    pub(crate) fn reading(&self, path: &Path) -> Option<u32> {
        self.0.lock().reading.get(&canonical(path)).copied()
    }

    /// The open of the file at `path` has answered.
    pub(crate) fn read_done(&self, path: &Path) {
        self.0.lock().reading.remove(&canonical(path));
    }

    /// Engine `number` stopped, and nothing it held opens again: it goes.
    pub(crate) fn forget(&self, number: u32) {
        let gone = {
            let mut s = self.0.lock();
            s.taken.remove(&number);
            s.engines.remove(&number)
        };
        if let Some(r) = gone {
            stop_engine(r);
        }
    }

    /// Engine `number`, started in place of the one of that number that
    /// stopped, its documents numbered after `base`: the one that runs
    /// where that is done already. Blocks while it starts, so never on the
    /// window's thread.
    pub(crate) fn restarted(&self, number: u32, base: u32) -> Result<KernelClient, StartFailure> {
        // the one that stopped is not what this job asks
        ASKED.with_borrow_mut(Vec::clear);
        let runs = self.client(number).filter(|c| !c.is_closed());
        if runs.is_none() {
            let dead = {
                let mut s = self.0.lock();
                // taken, so its own stop is a loss too
                s.taken.insert(number);
                s.engines.remove(&number)
            };
            if let Some(r) = dead {
                stop_engine(r);
            }
            self.start_after(number, base)?;
        }
        note_asked(self.client(number)).ok_or(StartFailure::Stopped)
    }

    /// Kills engine `number` as a crash would (Stop on its part's hold):
    /// its documents are lost with it, and `recovery` starts it again.
    /// Whether it runs here.
    pub(crate) fn kill(&self, number: u32) -> bool {
        let mut s = self.0.lock();
        let Some(r) = s.engines.get_mut(&number) else {
            return false;
        };
        match r.process.as_mut() {
            Some(child) => {
                let _ = child.kill();
            }
            None => {
                let client = r.client.clone();
                let _ = std::thread::Builder::new()
                    .name("cad-engine-stop".into())
                    .spawn(move || {
                        let _ = futures::executor::block_on(client.shutdown());
                    });
            }
        }
        true
    }

    /// Whether engine `number`'s process is the pool's to kill: the first's
    /// is the app's own, until another takes its place.
    pub(crate) fn kills(&self, number: u32) -> bool {
        self.0
            .lock()
            .engines
            .get(&number)
            .is_some_and(|r| number != 0 || r.process.is_some())
    }

    /// Stops every engine but the first as the app started it (all start
    /// again, `recovery`).
    pub(crate) fn stop_all(&self) {
        let rest: Vec<Running> = {
            let mut s = self.0.lock();
            s.closed = true;
            s.spare = None;
            s.taken.clear();
            let first = match s.engines.get(&0) {
                Some(r) if r.process.is_none() => s.engines.remove(&0),
                _ => None,
            };
            let rest = std::mem::take(&mut s.engines).into_values().collect();
            if let Some(first) = first {
                s.engines.insert(0, first);
            }
            rest
        };
        for r in rest {
            stop_engine(r);
        }
    }

    /// Starts a spare in the background when none waits.
    fn keep_spare(&self) {
        if self.0.single {
            return;
        }
        let number = {
            let mut s = self.0.lock();
            if s.spare.is_some() || s.starting || s.closed {
                return;
            }
            s.starting = true;
            let n = s.next;
            s.next += 1;
            n
        };
        let pool = self.clone();
        let spawned = std::thread::Builder::new()
            .name("cad-engine-spare".into())
            .spawn(move || {
                let started = pool.start(number);
                let mut s = pool.0.lock();
                s.starting = false;
                if started {
                    s.spare = Some(number);
                }
            });
        if spawned.is_err() {
            self.0.lock().starting = false;
        }
    }

    /// Starts engine `number` (blocks); whether it did.
    fn start(&self, number: u32) -> bool {
        match self.start_after(number, number * DOC_BLOCK) {
            Ok(()) => true,
            Err(StartFailure::Stopped) => false,
            Err(failure) => {
                log::warn!("an engine for a document could not start: {failure}");
                false
            }
        }
    }

    /// Starts engine `number`, its documents numbered after `base` (blocks).
    fn start_after(&self, number: u32, base: u32) -> Result<(), StartFailure> {
        let starter = match self.0.kind {
            Kind::Mock => Starter::Mock,
            Kind::Engine => Starter::Engine,
        };
        let started = starter.run_numbered(base, &crossbeam_channel::never())?;
        let running = Running {
            client: started.client,
            process: started.process,
            output: started.output,
            publishes: started.publishes,
            draws: started.draws,
        };
        let mut s = self.0.lock();
        // the pool stopped while it started: it stops too
        if s.closed {
            drop(s);
            stop_engine(running);
            return Err(StartFailure::Stopped);
        }
        s.engines.insert(number, running);
        drop(s);
        self.forward(number, started.events.clone());
        Ok(())
    }

    /// The engine a new document goes to: the spare, started now when
    /// none waits (the request waits for it, about 45 ms on a Mac); the first only
    /// with one engine for everything, or when no other starts. Noted as the lane's whose job asks (`making`).
    fn for_new(&self) -> u32 {
        let n = self.engine_for_new();
        if let Some(lane) = LANE.get() {
            self.0.lock().making.insert(lane, n);
        }
        n
    }

    fn engine_for_new(&self) -> u32 {
        let number = {
            let mut s = self.0.lock();
            if self.0.single {
                s.taken.insert(0);
                return 0;
            }
            if let Some(n) = s.spare.take() {
                s.taken.insert(n);
                drop(s);
                self.keep_spare();
                return n;
            }
            let n = s.next;
            s.next += 1;
            n
        };
        let n = if self.start(number) { number } else { 0 };
        self.0.lock().taken.insert(n);
        self.keep_spare();
        n
    }

    /// The engine the job running on lane `lane` was given for a new
    /// document, while that job runs.
    pub(crate) fn making(&self, lane: u32) -> Option<u32> {
        self.0.lock().making.get(&lane).copied()
    }

    /// The job running on lane `lane` has answered.
    pub(crate) fn job_done(&self, lane: u32) {
        self.0.lock().making.remove(&lane);
    }

    /// Passes engine `number`'s events on to the pool's stream.
    fn forward(&self, number: u32, events: crossbeam_channel::Receiver<KernelMessage>) {
        let shared = Arc::downgrade(&self.0);
        let to = self.0.events.clone();
        let _ = std::thread::Builder::new()
            .name(format!("cad-engine-{number}-events"))
            .spawn(move || {
                for m in events {
                    if matches!(m, KernelMessage::Disconnected(_)) {
                        // only an engine with documents is a loss
                        let holds = shared
                            .upgrade()
                            .is_some_and(|s| number == 0 || s.lock().taken.contains(&number));
                        if !holds {
                            continue;
                        }
                    }
                    if to.send(m).is_err() {
                        break;
                    }
                }
            });
    }
}

impl Route for Pool {
    /// An engine holding documents stopped (the first always counts): a
    /// spare, or one stopped on purpose (gone from the pool first), does
    /// not.
    fn any_closed(&self) -> bool {
        let s = self.0.lock();
        s.engines
            .iter()
            .any(|(n, r)| (*n == 0 || s.taken.contains(n)) && r.client.is_closed())
    }

    fn engine_for(&self, method: &str, params: &Value) -> Option<KernelClient> {
        if let Some(d) = params.get("doc").and_then(Value::as_u64) {
            return note_asked(self.client(engine_of(DocId(d as u32))));
        }
        let n = match method {
            doc::OPEN => {
                // a part an open assembly has loaded: that engine's
                let path = params.get("path").and_then(Value::as_str)?;
                let file = params
                    .get("recovered")
                    .and_then(|r| r.get("file"))
                    .and_then(Value::as_str)
                    .unwrap_or(path);
                // (an engine that runs: while documents reopen, their ids
                // are no engine's)
                let held = {
                    let s = self.0.lock();
                    s.open_in
                        .get(&canonical(Path::new(file)))
                        .copied()
                        // (one that publishes hosts no part for an assembly)
                        .filter(|n| s.engines.get(n).is_some_and(|r| !r.publishes))
                };
                let n = match held {
                    Some(n) => n,
                    None => self.for_new(),
                };
                // (a file reopened by recovery is not read for a tab)
                if params.get("recovered").is_none_or(Value::is_null) {
                    self.0.lock().reading.insert(canonical(Path::new(path)), n);
                }
                log::info!(
                    "{}: read in engine {n}",
                    Path::new(path)
                        .file_name()
                        .map_or_else(|| path.to_owned(), |f| f.to_string_lossy().into_owned())
                );
                n
            }
            doc::NEW => self.for_new(),
            // what names no document, the first answers: the one that runs
            // now, where another took its place
            _ => 0,
        };
        note_asked(self.client(n))
    }
}

thread_local! {
    /// The lane whose jobs this thread runs (`on_lane`).
    static LANE: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
    /// The engines the job on this thread has asked, each with whether it
    /// had stopped already.
    static ASKED: std::cell::RefCell<Vec<(KernelClient, bool)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// This thread runs lane `lane`'s jobs: an engine given to one of them for
/// a new document is that lane's (`Pool::making`).
pub(crate) fn on_lane(lane: u32) {
    LANE.set(Some(lane));
}

/// Notes that this thread's job asks `engine`, and passes it on.
fn note_asked(engine: Option<KernelClient>) -> Option<KernelClient> {
    if let Some(e) = &engine {
        ASKED.with_borrow_mut(|asked| {
            if !asked.iter().any(|(a, _)| a.same_engine(e)) {
                asked.push((e.clone(), e.is_closed()));
            }
        });
    }
    engine
}

/// What a lane's job met of the engines it asked and of its lane's own,
/// `own`: whether they ran as it began or asked (`reached`), and whether one
/// stopped while it did (`stopped`). Another engine's stop is nothing to it.
pub(crate) struct Met {
    pub reached: bool,
    pub stopped: bool,
}

/// Runs a lane's job, and says what it met.
pub(crate) fn met<R>(own: Option<KernelClient>, job: impl FnOnce() -> R) -> (R, Met) {
    ASKED.with_borrow_mut(Vec::clear);
    note_asked(own);
    let reply = job();
    let asked = ASKED.with_borrow_mut(std::mem::take);
    let met = Met {
        reached: asked.iter().all(|(_, gone)| !gone),
        stopped: asked.iter().any(|(e, gone)| !gone && e.is_closed()),
    };
    (reply, met)
}

/// A file's path as compared: resolved where it can be.
fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned())
}

fn stop_engine(r: Running) {
    match r.process {
        Some(mut child) => {
            let _ = child.kill();
            let _ = child.wait();
        }
        None => {
            // the mock: told to stop, its thread ends
            let client = r.client;
            let _ = std::thread::Builder::new()
                .name("cad-engine-stop".into())
                .spawn(move || {
                    let _ = futures::executor::block_on(client.shutdown());
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started() -> Started {
        Starter::Mock
            .run_numbered(0, &crossbeam_channel::never())
            .unwrap()
    }

    /// Waits for the spare a document taken started in the background, so
    /// the engines counted next are what the test did.
    fn spare_waits(pool: &Pool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while pool.spare_client().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(pool.spare_client().is_some(), "a spare started");
    }

    #[test]
    fn a_document_goes_to_an_engine_of_its_own_and_its_requests_follow_it() {
        let first = started();
        let (pool, client, _events) = Pool::new(&first, Kind::Mock);
        let (a, b, c) = futures::executor::block_on(async {
            let a = client.doc_new("A", true).await.unwrap();
            let b = client.doc_new("B", true).await.unwrap();
            let c = client.doc_new("C", true).await.unwrap();
            // none in the first engine, the first document neither: each can be stopped with its engine
            assert_ne!(engine_of(a.id), 0);
            assert!(
                pool.kills(engine_of(a.id)),
                "A's engine is the pool's to stop"
            );
            assert_ne!(engine_of(b.id), engine_of(a.id));
            assert_ne!(engine_of(c.id), engine_of(b.id));
            // each request goes to its document's engine
            assert_eq!(client.doc_tree(a.id).await.unwrap().label, "A");
            assert_eq!(client.doc_tree(b.id).await.unwrap().label, "B");
            assert!(
                pool.client(0).unwrap().doc_tree(a.id).await.is_err(),
                "A is not in the first engine"
            );
            (a, b, c)
        });
        spare_waits(&pool);
        // B and C closed: their engines stop; A's and the first stay
        let hosting: BTreeSet<u32> = [engine_of(a.id)].into_iter().collect();
        let before = pool.running();
        pool.settle(&hosting, &BTreeSet::new());
        assert_eq!(pool.running(), before - 2);
        assert!(pool.client(engine_of(b.id)).is_none());
        assert!(pool.client(engine_of(c.id)).is_none());
        assert!(pool.client(engine_of(a.id)).is_some());
        assert!(pool.client(0).is_some());
    }

    /// A showcase built from the Start page holds the page's lane, which no
    /// engine is: Stop there stops the engine its job made the part in.
    #[test]
    fn the_engine_a_lane_job_makes_a_document_in_is_known_while_it_runs() {
        let first = started();
        let (pool, client, _events) = Pool::new(&first, Kind::Mock);
        let lane = u32::MAX;
        on_lane(lane);
        let a = futures::executor::block_on(client.doc_new("A", true)).unwrap();
        assert_eq!(pool.making(lane), Some(engine_of(a.id)));
        assert_eq!(pool.making(engine_of(a.id)), None, "only the lane asking");
        pool.job_done(lane);
        assert_eq!(pool.making(lane), None);
        LANE.set(None);
    }

    #[test]
    fn a_document_only_written_borrows_an_engine_and_starts_none() {
        let first = started();
        let (pool, client, _events) = Pool::new(&first, Kind::Mock);
        futures::executor::block_on(async {
            client.doc_new("A", true).await.unwrap();
            spare_waits(&pool);
            let running = pool.running();
            // a drawing's file, made, saved and closed, ten times
            for _ in 0..10 {
                let k = pool.scratch().expect("an engine to borrow");
                let d = k.doc_new("Sheet", false).await.unwrap();
                k.doc_close(d.id).await.unwrap();
            }
            assert_eq!(pool.running(), running, "no engine started for them");
        });
    }

    #[test]
    fn an_engine_stopped_with_documents_closes_the_client_fronting_them() {
        let first = started();
        let (pool, client, _events) = Pool::new(&first, Kind::Mock);
        let b = futures::executor::block_on(async {
            client.doc_new("A", true).await.unwrap();
            client.doc_new("B", true).await.unwrap()
        });
        assert!(!client.is_closed());
        assert!(pool.kill(engine_of(b.id)));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !client.is_closed() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(client.is_closed(), "B's engine stopping is seen");
    }

    #[test]
    fn a_pool_stopped_starts_no_engine() {
        let first = started();
        let (pool, _client, _events) = Pool::new(&first, Kind::Mock);
        pool.stop_all();
        assert!(!pool.start(7), "an engine starting after the stop stops");
        assert!(pool.client(7).is_none());
    }
}
