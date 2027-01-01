//! The release queue: a final release's outputs (STEP, PDF, DXF,
//! thumbnails) made on the computer that submitted it, each attached once.
//! No GPUI; the views are `pdm_queue_views`.
//!
//! The app never makes them itself: a helper does, `cad --outputs`, an AppState of its own with its
//! own engine and no window, so a big export never holds the user's engine (`perf::BUDGET`) and the
//! queue goes on with the app closed when Settings says so. The app starts the helper when its
//! outputs wait, shows their states as the server says them and their progress as the helper writes
//! it (`<cache>/outputs.json`), retries and saves them, and asks before quitting while they are on
//! their way. The helper is `Queue::maker`: it claims each output, opens the version as the release
//! froze it (everything it uses at the version the release holds, `Client::open_released`), makes
//! the file, writes it into the store and says it is done; it stops once nothing is left. Each item
//! gets its STEP, or a drawing its PDF and DXF, a thumbnail and a large picture (256 and 1024 px).

use crate::app_state::{AppState, KernelReply, block, human_text};
use crate::pdm_dialogs::Dialog;
use crate::pdm_link::Error as ClientError;
use crate::pdm_link::outputs::output_name_of;
use crate::pdm_worker::Apply;
use cad_core::ids::DocId;
use cad_words::ui::pdm_queue as words;
use futures::FutureExt as _;
use pdm_protocol::methods::{GetRelease, ListOutputs, SetOutput as SetOutputMethod};
use pdm_protocol::{
    ItemId, ItemKind, OnRelease, Output, OutputFile, OutputId, OutputKind, OutputQuery,
    OutputState, Release, ReleaseId, SetOutput,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The helper's progress file, in the cache.
pub const STATUS_FILE: &str = "outputs.json";
/// How long before a helper gone while outputs wait is started again.
const HELPER_AGAIN: Duration = Duration::from_secs(60);
/// What the helper says while it runs (its log, from its last start): it
/// has no window, and what goes wrong in it must be found somewhere.
pub const LOG_FILE: &str = "outputs.log";
/// Held (`flock`) by the one helper of this computer while it runs: a
/// second one leaves at once, and the app knows one runs by it (a pid in
/// the status file may be another process's by now).
pub const LOCK_FILE: &str = "outputs.lock";
/// How long a model or a drawing may take to open and project.
const OPEN_LIMIT: Duration = Duration::from_secs(30 * 60);
/// The helper stops this long after its queue emptied.
const LINGER: Duration = Duration::from_secs(5);

/// What the helper says it is doing (`outputs.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HelperStatus {
    pub pid: u32,
    /// The output being made, and how far (0 to 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<OutputId>,
    #[serde(default)]
    pub progress: f32,
    /// When it last wrote (ms since the epoch).
    pub at: i64,
}

/// One output being made (the helper only).
#[derive(Clone, Debug)]
pub(crate) struct Making {
    pub output: Output,
    pub step: Step,
    pub started: Instant,
    /// The version's file in the cache, once fetched.
    pub path: Option<PathBuf>,
    /// What it opened to make it, closed after.
    pub doc: Option<DocId>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Step {
    /// Claimed and fetched from the store.
    Fetching,
    /// Opened in the engine, waiting for it to settle (a thumbnail's model,
    /// a PDF's drawing).
    Opening,
    /// The engine writes the STEP; the renderer draws the thumbnail.
    Writing,
    /// Into the store, then done.
    Uploading,
}

impl Step {
    fn progress(&self) -> f32 {
        match self {
            Step::Fetching => 0.1,
            Step::Opening => 0.3,
            Step::Writing => 0.6,
            Step::Uploading => 0.9,
        }
    }
}

/// The queue: the outputs of releases submitted here, as the server last
/// said; what the helper is doing.
#[derive(Debug, Default)]
pub struct Queue {
    pub outputs: Vec<Output>,
    pub releases: HashMap<ReleaseId, Release>,
    pub loaded: bool,
    /// When the list was last asked for: never come, it is asked for again
    /// after a while (`pdm_keep_green`).
    pub(crate) asked: Option<Instant>,
    /// The helper's word, read now and then.
    pub status: Option<HelperStatus>,
    pub(crate) status_read: Option<Instant>,
    /// The helper this app started.
    pub(crate) helper: Option<std::process::Child>,
    /// When this app last started one: a helper gone while outputs still
    /// wait is started again, once a minute at most.
    pub(crate) helper_started: Option<Instant>,
    /// This process is the helper.
    pub maker: bool,
    pub(crate) making: Option<Making>,
    pub(crate) idle_since: Option<Instant>,
    /// The helper is done: nothing left to make.
    pub finished: bool,
    /// The status bar's popover is open.
    pub popover: bool,
    /// Quitting with outputs on their way was answered.
    pub(crate) quit_ok: bool,
    /// Rendered pictures come back on this (the helper only): the one asked
    /// for, and the version's other one drawn with it.
    pub(crate) drawn: Option<std::sync::mpsc::Receiver<(OutputId, Drawn)>>,
    /// A version's other output, made with the one its release asked for
    /// (`made_with`: one open, one device), kept in the temporary folder
    /// for its own output: `(release, version, kind)`.
    pub(crate) drawn_too:
        HashMap<(ReleaseId, pdm_protocol::VersionId, OutputKind, Option<u64>), PathBuf>,
    /// The helper's lock, held while it runs (`LOCK_FILE`).
    pub(crate) lock: Option<std::fs::File>,
    /// Each released version's outputs, for its item page's Files.
    pub by_version: HashMap<pdm_protocol::VersionId, Vec<Output>>,
    /// Outputs whose taking the server refused (another computer has it,
    /// no right to): not tried again while they stay as they were then,
    /// or the helper would ask every tick.
    pub(crate) refused: HashMap<OutputId, OutputState>,
}

impl Queue {
    /// Outputs still to come (not done).
    pub fn open(&self) -> impl Iterator<Item = &Output> {
        self.outputs.iter().filter(|o| o.state != OutputState::Done)
    }

    /// Releases with an output not done, newest first.
    pub fn busy_releases(&self) -> Vec<ReleaseId> {
        let mut out: Vec<ReleaseId> = Vec::new();
        for o in self.open() {
            if !out.contains(&o.release) {
                out.push(o.release);
            }
        }
        out
    }

    /// Done and all of the busy releases' outputs: the pill's "5 of 9".
    pub fn counts(&self) -> (usize, usize) {
        let busy = self.busy_releases();
        let of: Vec<&Output> = self
            .outputs
            .iter()
            .filter(|o| busy.contains(&o.release))
            .collect();
        let done = of.iter().filter(|o| o.state == OutputState::Done).count();
        (done, of.len())
    }

    /// The helper's progress on `o`, when it is the one being made.
    pub fn progress(&self, o: OutputId) -> Option<f32> {
        self.status
            .as_ref()
            .filter(|s| s.output == Some(o))
            .map(|s| s.progress)
    }
}

/// The line a release is named by: the top of its composition, an
/// assembly or part before a drawing.
pub fn release_top(r: &Release) -> Option<&pdm_protocol::ReleaseLine> {
    let used: std::collections::BTreeSet<ItemId> = r.uses.iter().map(|u| u.uses).collect();
    r.lines
        .iter()
        .filter(|l| !used.contains(&l.item))
        .min_by_key(|l| match l.kind {
            ItemKind::Assembly => 0,
            ItemKind::Part => 1,
            ItemKind::Drawing => 2,
        })
        .or(r.lines.first())
}

/// An output's file made, and the version's other one made with it
/// (`made_with`).
pub(crate) type Drawn = Result<(PathBuf, Option<PathBuf>), cad_words::Text>;

/// `thumb` drawn as `kind`'s picture and as the version's other one, on
/// one device, into the temporary folder.
fn draw_pictures(thumb: &crate::pdm_docs::Thumb, kind: OutputKind) -> Drawn {
    let px = picture_px(kind).ok_or(cad_words::Text::from(words::NOT_A_PICTURE))?;
    let sizes: Vec<u32> = std::iter::once(px)
        .chain(made_with(kind).and_then(picture_px))
        .collect();
    let pngs = thumb.pngs(&sizes)?;
    let write = |png: &[u8]| {
        let p = std::env::temp_dir().join(format!("cad-output-{}.png", uuid::Uuid::new_v4()));
        match std::fs::write(&p, png) {
            Ok(()) => Ok(p),
            Err(e) => Err(cad_kernel::written::why_not_written(&p, &e)),
        }
    };
    let first = write(&pngs[0])?;
    // the other is a saving, not a need: not written, it is drawn again
    let other = pngs.get(1).and_then(|png| write(png).ok());
    Ok((first, other))
}

/// How big a picture output is drawn; `None`, not a picture.
fn picture_px(k: OutputKind) -> Option<u32> {
    match k {
        OutputKind::Thumbnail => Some(crate::pdm_docs::THUMB_PX),
        OutputKind::Picture => Some(crate::pdm_docs::PICTURE_PX),
        _ => None,
    }
}

/// The version's other output made with this one (one open, one device):
/// a picture's other size, a drawing's DXF with its PDF and its PDF with
/// its DXF; kept for its own output (`Queue::drawn_too`).
fn made_with(k: OutputKind) -> Option<OutputKind> {
    match k {
        OutputKind::Thumbnail => Some(OutputKind::Picture),
        OutputKind::Picture => Some(OutputKind::Thumbnail),
        OutputKind::Pdf => Some(OutputKind::Dxf),
        OutputKind::Dxf => Some(OutputKind::Pdf),
        _ => None,
    }
}

/// The words an output's kind goes by.
pub fn kind_word(k: OutputKind) -> &'static str {
    match k {
        OutputKind::Step => words::STEP.text(),
        OutputKind::Pdf => words::PDF.text(),
        OutputKind::Dxf => words::DXF.text(),
        OutputKind::Thumbnail => words::THUMBNAIL.text(),
        OutputKind::Picture => words::PICTURE.text(),
        OutputKind::Geometry => words::GEOMETRY.text(),
        OutputKind::Other => words::OTHER.text(),
    }
}

/// An output as the queue names it before it has a file: its kind, and
/// the configuration it is of (`STEP · 80 mm`), or the set of arguments it
/// bakes by its part number (`Geometry · PL-120-3`).
pub fn output_word(o: &Output) -> String {
    match (&o.configuration, &o.set) {
        (Some(c), _) => cad_words::app::clauses(&kind_word(o.kind), &c.name).to_string(),
        (None, Some(x)) => {
            let named = match (&x.part_number, x.label.is_empty()) {
                (Some(n), _) => n.clone(),
                (None, false) => x.label.clone(),
                (None, true) => words::ITS_DEFAULTS.text().to_owned(),
            };
            cad_words::app::clauses(&kind_word(o.kind), &named).to_string()
        }
        (None, None) => kind_word(o.kind).to_owned(),
    }
}

/// Whether process `pid` is alive.
fn alive(pid: u32) -> bool {
    crate::process::alive(pid)
}

impl AppState {
    fn queue_status_path(&self) -> Option<PathBuf> {
        let dir = self.settings.pdm.cache.trim();
        (!dir.is_empty()).then(|| PathBuf::from(dir).join(STATUS_FILE))
    }

    /// The outputs of releases submitted here, asked for again.
    pub(crate) fn pdm_queue_load(&mut self) {
        self.pdm.queue.asked = Some(Instant::now());
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            |c| {
                async move {
                    let r = c
                        .call::<ListOutputs>(&OutputQuery {
                            release: None,
                            here: true,
                        })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(list) => s.queue_listed(list),
                        Err(e) => {
                            // the helper has only its log to say it in
                            if !matches!(e, ClientError::Offline(_)) {
                                log::warn!("the release queue could not be read: {e}");
                            }
                            s.pdm_load_failed(e);
                        }
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    /// `debug.pdm_queue {"done", "making", "uploading"}` (scripts):
    /// the outputs listed, a real release's, set that far along in their
    /// order, the rest pending, as a maker part way through would leave
    /// them; for a picture of the queue that a maker's pace cannot spoil.
    /// Nothing is sent to the server, and the app stops making outputs
    /// (`make_here`), else it would make what is pending again at once.
    pub(crate) fn harness_queue(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let n = |k: &str| args.get(k).and_then(Value::as_u64).unwrap_or(0) as usize;
        let (done, making, uploading) = (n("done"), n("making"), n("uploading"));
        let q = &mut self.pdm.queue;
        q.maker = false;
        if q.outputs.is_empty() {
            return Err(words::NO_OUTPUTS_LISTED_RELEASE_SOMETHING_FIRST.into());
        }
        for (k, o) in q.outputs.iter_mut().enumerate() {
            o.error = None;
            o.state = if k < done {
                OutputState::Done
            } else if k < done + making {
                OutputState::Making
            } else if k < done + making + uploading {
                OutputState::Uploading
            } else {
                OutputState::Pending
            };
        }
        Ok(())
    }

    fn queue_listed(&mut self, list: Vec<Output>) {
        let q = &mut self.pdm.queue;
        q.outputs = list;
        q.loaded = true;
        let missing: Vec<ReleaseId> = {
            let mut v: Vec<ReleaseId> = Vec::new();
            for o in &q.outputs {
                if !q.releases.contains_key(&o.release) && !v.contains(&o.release) {
                    v.push(o.release);
                }
            }
            v
        };
        for r in missing {
            self.queue_load_release(r);
        }
        if !self.pdm.queue.maker {
            self.queue_start_helper();
        }
    }

    fn queue_load_release(&mut self, release: ReleaseId) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c.call::<GetRelease>(&OnRelease { release }).await;
                    Box::new(move |s: &mut AppState| {
                        if let Ok(r) = r {
                            s.pdm.queue.releases.insert(r.id, r);
                        }
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    /// A released item's files, for its page: the outputs of each release
    /// it was released in.
    pub(crate) fn pdm_queue_load_files(&mut self, releases: Vec<ReleaseId>) {
        for release in releases {
            let Some(w) = self.pdm.worker.as_mut() else {
                return;
            };
            w.with_client(
                move |c| {
                    async move {
                        let r = c
                            .call::<ListOutputs>(&OutputQuery {
                                release: Some(release),
                                here: false,
                            })
                            .await;
                        Box::new(move |s: &mut AppState| {
                            if let Ok(list) = r {
                                for o in list {
                                    let v = s.pdm.queue.by_version.entry(o.version).or_default();
                                    match v.iter_mut().find(|x| x.id == o.id) {
                                        Some(x) => *x = o,
                                        None => v.push(o),
                                    }
                                }
                            }
                        }) as Apply
                    }
                    .boxed()
                },
                |_| {},
            );
        }
    }

    /// A release made final here: its outputs join the queue.
    pub(crate) fn pdm_queue_release(&mut self, rel: &Release) {
        self.pdm.queue.releases.insert(rel.id, rel.clone());
        self.pdm_queue_load();
    }

    /// An output moved on (`output_changed`): kept as the server says it.
    pub(crate) fn pdm_queue_heard(&mut self, o: &Output) {
        // made here: by this computer, whoever's event it came in
        let mut o = o.clone();
        if let Some(me) = self.pdm.me.as_ref() {
            o.here = o.made_on_device == Some(me.device.id);
        }
        let o = &o;
        let q = &mut self.pdm.queue;
        // another release's (its project's) is ours only if listed
        if let Some(x) = q.outputs.iter_mut().find(|x| x.id == o.id) {
            *x = o.clone();
        }
        if let Some(x) = q
            .by_version
            .get_mut(&o.version)
            .and_then(|v| v.iter_mut().find(|x| x.id == o.id))
        {
            *x = o.clone();
        }
        if self.pdm.queue.maker {
            return;
        }
        // retried from elsewhere: the helper takes it up
        if o.state == OutputState::Pending && self.pdm.queue.outputs.iter().any(|x| x.id == o.id) {
            self.queue_start_helper();
        }
    }

    /// Whether outputs of releases submitted here wait to be made.
    pub fn pdm_outputs_waiting(&self) -> bool {
        self.pdm.queue.outputs.iter().any(|o| {
            matches!(
                o.state,
                OutputState::Pending | OutputState::Making | OutputState::Uploading
            )
        })
    }

    /// The helper's pid, if one runs (this app's, or one left running):
    /// one runs while its lock is held, its pid from its status.
    fn queue_helper_pid(&mut self) -> Option<u32> {
        if let Some(child) = self.pdm.queue.helper.as_mut() {
            match child.try_wait() {
                Ok(None) => return Some(child.id()),
                _ => self.pdm.queue.helper = None,
            }
        }
        if !self.queue_helper_running() {
            return None;
        }
        let path = self.queue_status_path()?;
        let text = std::fs::read(path).ok()?;
        let st: HelperStatus = serde_json::from_slice(&text).ok()?;
        alive(st.pid).then_some(st.pid)
    }

    fn queue_lock_path(&self) -> Option<PathBuf> {
        let dir = self.settings.pdm.cache.trim();
        (!dir.is_empty()).then(|| PathBuf::from(dir).join(LOCK_FILE))
    }

    /// Whether a helper holds this computer's lock now (taking it, it
    /// is let go at once).
    fn queue_helper_running(&self) -> bool {
        let Some(path) = self.queue_lock_path() else {
            return false;
        };
        let Ok(f) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
        else {
            return false;
        };
        !try_lock(&f)
    }

    /// Takes the helper's lock for this process; false when another holds
    /// it (that one makes the outputs).
    fn queue_take_lock(&mut self) -> bool {
        if self.pdm.queue.lock.is_some() {
            return true;
        }
        let Some(path) = self.queue_lock_path() else {
            return true;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let Ok(f) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
        else {
            return true;
        };
        if !try_lock(&f) {
            return false;
        }
        self.pdm.queue.lock = Some(f);
        true
    }

    /// Starts the helper when outputs wait and none runs. Not under the
    /// harness or in tests (no keychain: the helper could not sign in);
    /// their queue is made in place (`pdm_queue_make_here`).
    fn queue_start_helper(&mut self) {
        if !self.pdm_outputs_waiting() || !self.pdm.helpers {
            return;
        }
        // one holding the lock is running, its pid known or not: another
        // would only empty its log and leave
        if self.queue_helper_pid().is_some() || self.queue_helper_running() {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        // its log beside its lock, from this start
        let log = self
            .queue_lock_path()
            .and_then(|p| std::fs::File::create(p.with_file_name(LOG_FILE)).ok())
            .map_or_else(std::process::Stdio::null, std::process::Stdio::from);
        self.pdm.queue.helper_started = Some(Instant::now());
        match std::process::Command::new(exe)
            .arg("--outputs")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(log)
            .spawn()
        {
            Ok(child) => self.pdm.queue.helper = Some(child),
            Err(e) => log::warn!("the outputs helper did not start: {e}"),
        }
    }

    /// Reads the helper's progress now and then (the app only).
    fn queue_read_status(&mut self) -> bool {
        if self.pdm.queue.maker || !self.pdm_outputs_waiting() {
            return false;
        }
        let now = Instant::now();
        if self
            .pdm
            .queue
            .status_read
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(700))
        {
            return false;
        }
        self.pdm.queue.status_read = Some(now);
        // the helper gone (it stopped, or never got going) while outputs
        // still wait: another, not more than once a minute
        if self
            .pdm
            .queue
            .helper_started
            .is_none_or(|t| now.duration_since(t) > HELPER_AGAIN)
        {
            self.queue_start_helper();
        }
        let st = self
            .queue_status_path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|t| serde_json::from_slice::<HelperStatus>(&t).ok());
        let changed = st != self.pdm.queue.status;
        self.pdm.queue.status = st;
        changed
    }

    /// Every tick: the app reads the helper's progress; the helper makes.
    pub(crate) fn pdm_queue_tick(&mut self) -> bool {
        if !self.pdm.queue.maker {
            return self.queue_read_status();
        }
        self.queue_make_tick()
    }

    // ------------------------------------------------------------ commands

    /// The queue's commands; `None` when `id` is not one.
    pub(crate) fn pdm_queue_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        let r = match id {
            "pdm.queue" => {
                // scripts make the queue in place, as the helper would
                // (the harness has no keychain to start one with)
                if args.get("make_here").and_then(Value::as_bool) == Some(true) {
                    // started as the helper is: nothing listed yet, the
                    // cache shared, and not connected
                    if args.get("as_helper").and_then(Value::as_bool) == Some(true) {
                        self.pdm.queue = Queue::default();
                        self.pdm.helper = true;
                        if let Some(w) = self.pdm.worker.as_mut() {
                            w.reset();
                        }
                        self.pdm_become_maker();
                        self.pdm_connect();
                        return Some(Ok(()));
                    }
                    self.pdm_become_maker();
                    return Some(Ok(()));
                }
                if args.get("popover").and_then(Value::as_bool) == Some(true) {
                    self.pdm.queue.popover = !self.pdm.queue.popover;
                } else {
                    self.pdm.queue.popover = false;
                    self.run("pdm.show", json!({ "page": "queue" }));
                }
                self.pdm_queue_load();
                Ok(())
            }
            "pdm.retry_output" => self.queue_retry(args),
            "pdm.save_output" => self.queue_save(args),
            _ => return None,
        };
        Some(r)
    }

    /// Retry (`{"output"}`), or Retry Failed (`{"release"}`): pending
    /// again, made here.
    fn queue_retry(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let uid = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
        };
        let ids: Vec<OutputId> = match (uid("output"), uid("release")) {
            (Some(o), _) => vec![OutputId(o)],
            (None, Some(r)) => self
                .pdm
                .queue
                .outputs
                .iter()
                .filter(|o| o.release.0 == r && o.state == OutputState::Failed)
                .map(|o| o.id)
                .collect(),
            _ => self
                .pdm
                .queue
                .outputs
                .iter()
                .filter(|o| o.state == OutputState::Failed)
                .map(|o| o.id)
                .collect(),
        };
        if ids.is_empty() {
            return Err(words::NOTHING_FAILED_TO_RETRY.into());
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let mut out = Vec::new();
                    for id in ids {
                        out.push(
                            c.call::<SetOutputMethod>(&SetOutput {
                                output: id,
                                state: OutputState::Pending,
                                error: None,
                                file: None,
                                refuses: false,
                            })
                            .await,
                        );
                    }
                    Box::new(move |s: &mut AppState| {
                        for r in out {
                            match r {
                                Ok(o) => s.pdm_queue_heard(&o),
                                Err(e) => s.pdm_failed(e),
                            }
                        }
                        s.pdm_queue_load();
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    /// Save: a done output's file out of the store (`{"output", "path"?}`),
    /// or every one of an item's version (`{"item", "version"}`), into the
    /// Download Location, a folder for the item and one for the revision
    /// (`queue_save_folder`); a file saved there before is left as it is,
    /// never one of the user's written over.
    fn queue_save(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let uid = |k: &str| {
            args.get(k)
                .and_then(Value::as_str)
                .and_then(|s| uuid::Uuid::parse_str(s).ok())
        };
        let q = &self.pdm.queue;
        let known = || q.outputs.iter().chain(q.by_version.values().flatten());
        let mut picked: Vec<Output> = match uid("output") {
            Some(id) => vec![
                known()
                    .find(|o| o.id.0 == id)
                    .cloned()
                    .ok_or(cad_words::Text::from(words::THAT_OUTPUT_IS_NOT_KNOWN_HERE))?,
            ],
            None => {
                let item = uid("item")
                    .map(ItemId)
                    .ok_or(cad_words::Text::from(words::WHICH_OUTPUT))?;
                let version = uid("version").map(pdm_protocol::VersionId);
                known()
                    .filter(|o| o.item == item && version.is_none_or(|v| o.version == v))
                    .filter(|o| o.file.is_some())
                    .cloned()
                    .collect()
            }
        };
        picked.sort_by_key(|o| o.id);
        picked.dedup_by_key(|o| o.id);
        if picked.is_empty() {
            return Err(words::NONE_OF_ITS_FILES_IS_MADE.into());
        }
        let path = args.get("path").and_then(Value::as_str).map(PathBuf::from);
        let mut jobs = Vec::new();
        for o in &picked {
            let file = o
                .file
                .clone()
                .ok_or(cad_words::Text::from(words::IT_IS_NOT_MADE_YET))?;
            let to = match (&path, picked.len()) {
                (Some(p), 1) => Target::Exact(p.clone()),
                _ => Target::In(self.queue_save_folder(o)),
            };
            jobs.push((o.item, o.version, file, to));
        }
        let folder = match &jobs[..] {
            [(_, _, _, Target::In(f)), ..] => Some(f.clone()),
            _ => None,
        };
        let n = jobs.len();
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.with_client(
            move |c| {
                async move {
                    let mut last = None;
                    let mut r = Ok(());
                    for (item, version, file, to) in jobs {
                        let (dst, there) = match to {
                            Target::Exact(p) => (p, false),
                            Target::In(dir) => {
                                let f = file.clone();
                                match tokio::task::spawn_blocking(move || save_target(&dir, &f))
                                    .await
                                {
                                    Ok(t) => t,
                                    Err(e) => {
                                        r = Err(ClientError::Protocol(
                                            words::where_to_save_name_was_not(
                                                &e.to_string(),
                                                &file.name,
                                            )
                                            .to_string(),
                                        ));
                                        break;
                                    }
                                }
                            }
                        };
                        if !there && let Err(e) = c.save_output(item, version, &file, &dst).await {
                            r = Err(e);
                            break;
                        }
                        last = Some(dst);
                    }
                    Box::new(move |s: &mut AppState| match (r, last) {
                        (Ok(()), Some(dst)) => {
                            let at = folder.unwrap_or_else(|| dst.clone());
                            let title = if n == 1 {
                                words::saved_dst(&(crate::files::file_name(&dst)))
                            } else {
                                words::saved_n_files(&n)
                            };
                            // where, as a person reads it: ~/Downloads/…
                            let at = crate::file_views::home_relative(&at);
                            let at = cad_words::Text::verbatim(at);
                            s.toast(true, title, Some(at), Some(dst));
                        }
                        (Err(e), _) => s.pdm_failed(e),
                        (Ok(()), None) => {}
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm_say_failed(s.pdm.away()),
        );
        Ok(())
    }

    /// The folder an output's file is saved in:
    /// the Download Location, then the item's part number (its title when
    /// it has none) and the release's revision, as a person looks for it:
    /// `~/Downloads/Pdm/PL-1001/C/`. Scripts and tests keep to a
    /// scratch folder, never the user's.
    fn queue_save_folder(&self, o: &Output) -> PathBuf {
        use crate::pdm_link::outputs::clean_name;
        let root = if self.files.native {
            let d = self.settings.pdm.downloads.trim();
            if d.is_empty() {
                crate::settings::default_downloads()
            } else {
                PathBuf::from(d)
            }
        } else {
            std::env::temp_dir().join("cad-outputs")
        };
        // the release's line where this computer heard of it (its own
        // releases), else the item's history (a release made elsewhere,
        // saved from its page)
        let line = self
            .pdm
            .queue
            .releases
            .get(&o.release)
            .and_then(|r| r.lines.iter().find(|l| l.item == o.item));
        let revision = line.map(|l| l.revision.clone()).or_else(|| {
            self.pdm
                .details
                .get(&o.item)?
                .revisions
                .iter()
                .find(|r| r.release == o.release)
                .map(|r| r.label.clone())
        });
        let title = line
            .map(|l| l.title.clone())
            .or_else(|| self.pdm.summary(o.item).map(|s| s.title.clone()));
        let name = self
            .pdm
            .summary(o.item)
            .and_then(|s| s.part_number.as_deref())
            .map(clean_name)
            .filter(|n| !n.is_empty())
            .or_else(|| title.as_deref().map(clean_name))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| words::ITEM.text().into());
        let rev = revision
            .as_deref()
            .map(clean_name)
            .filter(|r| !r.is_empty())
            .unwrap_or_else(|| words::RELEASED.text().into());
        root.join(name).join(rev)
    }

    // ------------------------------------------------------------ quitting

    /// Quitting while outputs are on their way asks first; whether it
    /// asked.
    pub(crate) fn pdm_quit_asks(&mut self) -> bool {
        if self.pdm.queue.quit_ok || self.pdm.queue.maker || !self.pdm_outputs_waiting() {
            return false;
        }
        self.pdm.view.dialog = Some(Dialog::Outputs);
        true
    }

    /// The quit question's answer: quit (the helper going on, or stopped
    /// when Settings says not to go on with the app closed).
    pub(crate) fn pdm_quit_anyway(&mut self) {
        self.pdm.view.dialog = None;
        self.pdm.queue.quit_ok = true;
        // the helper stops when the app really closes (`clean_exit`), not
        // before the question of unsaved work, which may be cancelled
        let update = self.updates.after_quit;
        self.run("file.quit", serde_json::json!({ "update": update }));
    }

    /// The app closes: the helper stops with it unless Settings says to go
    /// on with the app closed. For an update it always stops, as it runs
    /// from the folder replaced: the new version starts it again, the output
    /// it was making first.
    pub(crate) fn pdm_queue_exiting(&mut self) {
        let goes_on = self.settings.pdm.background_outputs && !self.updates.begun;
        if goes_on || self.pdm.queue.maker {
            return;
        }
        if let Some(mut child) = self.pdm.queue.helper.take() {
            let _ = child.kill();
        } else if let Some(pid) = self.queue_helper_pid() {
            // the helper this app's cache names
            crate::process::stop(pid);
        }
    }

    // ------------------------------------------------------------ making

    /// The next output to make here: one this computer claimed and did not
    /// finish (it stopped), else the oldest pending.
    fn queue_next(&self) -> Option<Output> {
        let q = &self.pdm.queue;
        // a kind a newer server makes, this one cannot
        let open =
            |o: &&Output| q.refused.get(&o.id) != Some(&o.state) && o.kind != OutputKind::Other;
        q.outputs
            .iter()
            .filter(open)
            .find(|o| o.here && matches!(o.state, OutputState::Making | OutputState::Uploading))
            .or_else(|| {
                q.outputs
                    .iter()
                    .rev()
                    .filter(open)
                    .find(|o| o.state == OutputState::Pending)
            })
            .cloned()
    }

    fn queue_write_status(&self) {
        let Some(path) = self.queue_status_path() else {
            return;
        };
        let m = self.pdm.queue.making.as_ref();
        let st = HelperStatus {
            pid: std::process::id(),
            output: m.map(|m| m.output.id),
            progress: m.map_or(0.0, |m| m.step.progress()),
            at: crate::pdm_time::now_ms(),
        };
        if let Ok(text) = serde_json::to_vec(&st) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(tmp, path);
            }
        }
    }

    /// The helper's step: start the next output, or carry the one being
    /// made on. Whether anything changed.
    fn queue_make_tick(&mut self) -> bool {
        if !self.pdm.online() || !self.pdm.queue.loaded {
            return false;
        }
        let now = Instant::now();
        // a thumbnail drawn on its thread
        let drawn = self
            .pdm
            .queue
            .drawn
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some((id, r)) = drawn {
            self.pdm.queue.drawn = None;
            if let Some(o) = self
                .pdm
                .queue
                .making
                .as_ref()
                .filter(|m| m.output.id == id)
                .map(|m| m.output.clone())
            {
                self.queue_drawn(&o, r);
            }
            return true;
        }
        let Some(m) = self.pdm.queue.making.clone() else {
            match self.queue_next() {
                Some(o) => {
                    self.pdm.queue.idle_since = None;
                    self.queue_claim(o);
                    return true;
                }
                None => {
                    let since = *self.pdm.queue.idle_since.get_or_insert(now);
                    if now.duration_since(since) > LINGER {
                        self.pdm.queue.finished = true;
                    }
                    return false;
                }
            }
        };
        if m.step != Step::Opening {
            return false;
        }
        if now.duration_since(m.started) > OPEN_LIMIT {
            self.queue_fail(words::IT_TOOK_TOO_LONG_TO_OPEN.into());
            return true;
        }
        // opened: wait for the engine and the drawing to settle
        if self.is_animating() {
            return false;
        }
        let Some(path) = m.path.clone() else {
            return false;
        };
        // a drawing's thumbnail or picture: its first sheet
        if picture_px(m.output.kind).is_some()
            && let Some(i) = self.drawings.iter().position(|d| {
                d.path
                    .as_deref()
                    .is_some_and(|p| crate::files::same_path(p, &path))
            })
        {
            if !self.drawings[i].stale_views().is_empty()
                || !self.drawing_release_read(i, m.output.release)
            {
                return false;
            }
            let thumb = self.drawings[i]
                .layout()
                .sheets
                .first()
                .cloned()
                .map(crate::pdm_docs::Thumb::Sheet);
            if let Some(m) = self.pdm.queue.making.as_mut() {
                m.step = Step::Writing;
            }
            let r = thumb
                .ok_or_else(|| cad_words::Text::from(words::THE_DRAWING_HAS_NO_SHEET))
                .and_then(|t| draw_pictures(&t, m.output.kind));
            self.queue_drawn(&m.output, r);
            return true;
        }
        match m.output.kind {
            OutputKind::Pdf | OutputKind::Dxf => {
                let Some(i) = self.drawings.iter().position(|d| {
                    d.path
                        .as_deref()
                        .is_some_and(|p| crate::files::same_path(p, &path))
                }) else {
                    return false;
                };
                if !self.drawings[i].stale_views().is_empty() {
                    return false;
                }
                // its REV and its table's row are this release's
                if !self.drawing_release_read(i, m.output.release) {
                    return false;
                }
                let r = self.queue_sheets(i, m.output.kind);
                self.queue_drawn(&m.output, r);
                true
            }
            _ => {
                let Some(d) = self.documents.iter().find(|d| {
                    d.state
                        .path
                        .as_deref()
                        .is_some_and(|p| crate::files::same_path(p, &path))
                }) else {
                    return false;
                };
                let doc = d.id;
                // one configuration's picture: the version shown as it
                // first (a copy opened for this), drawn once that settles;
                // the item whole as its default
                let default = (picture_px(m.output.kind).is_some() && d.many_configurations())
                    .then(|| {
                        d.configurations()
                            .iter()
                            .find(|c| c.default)
                            .map(|c| c.id.0)
                    })
                    .flatten();
                if let Some(want) = m.output.configuration.as_ref().map(|c| c.id).or(default) {
                    let showing = d.configuration_showing().map(|c| c.id.0);
                    let has = d.configurations().iter().any(|c| c.id.0 == want);
                    if !has {
                        self.queue_fail(words::THE_VERSION_HAS_NO_SUCH_CONFIGURATION.into());
                        return true;
                    }
                    if showing != Some(want) {
                        if let Some(i) = self.documents.iter().position(|x| x.id == doc) {
                            self.show_part(i);
                        }
                        if let Err(e) = self.run_result("configuration.show", json!({ "id": want }))
                        {
                            self.queue_fail(e);
                        }
                        return true;
                    }
                }
                let Some(d) = self.documents.iter().find(|d| d.id == doc) else {
                    return false;
                };
                // as its default display state shows it, in its bodies'
                // materials and finishes
                let scene = d.default_picture();
                if let Some(m) = self.pdm.queue.making.as_mut() {
                    m.doc = Some(doc);
                    m.step = Step::Writing;
                }
                self.queue_write_status();
                if scene.objects.is_empty() {
                    self.queue_fail(words::THERE_IS_NOTHING_TO_DRAW_IT.into());
                    return true;
                }
                let id = m.output.id;
                let (tx, rx) = std::sync::mpsc::channel();
                self.pdm.queue.drawn = Some(rx);
                let kind = m.output.kind;
                std::thread::spawn(move || {
                    let thumb = crate::pdm_docs::Thumb::Model(Box::new(scene));
                    let _ = tx.send((id, draw_pictures(&thumb, kind)));
                });
                true
            }
        }
    }

    /// What was made for output `o`: uploaded, the version's other one
    /// made with it kept for its own output.
    fn queue_drawn(&mut self, o: &Output, r: Drawn) {
        match r {
            Ok((file, other)) => {
                if let (Some(p), Some(k)) = (other, made_with(o.kind)) {
                    self.pdm.queue.drawn_too.insert(
                        (
                            o.release,
                            o.version,
                            k,
                            o.configuration.as_ref().map(|c| c.id),
                        ),
                        p,
                    );
                }
                self.queue_upload(file)
            }
            Err(e) => self.queue_fail(e.into()),
        }
    }

    /// A drawing's sheets as PDF and as DXF (Export's, drawn as on paper),
    /// into the temporary folder: `kind`'s first, the other made with it.
    fn queue_sheets(&mut self, index: usize, kind: OutputKind) -> Drawn {
        use cad_drawing::export::{self, ExportOptions, TextMode};
        let e = &self.drawings[index];
        let layout = e.layout().clone();
        if layout.sheets.is_empty() {
            return Err(words::THE_DRAWING_HAS_NO_SHEET.into());
        }
        let opts = ExportOptions {
            monochrome: false,
            text: TextMode::Embedded,
            line_weights: true,
        };
        let name = e.drawing.name.clone();
        if let Some(m) = self.pdm.queue.making.as_mut() {
            m.step = Step::Writing;
        }
        let write = |k: OutputKind| {
            let bytes = match k {
                OutputKind::Pdf => export::pdf(&layout.sheets, &opts, &name),
                OutputKind::Dxf => export::dxf(&layout.sheets, &opts).into_bytes(),
                _ => return Err(cad_words::Text::from(words::NOT_A_DRAWINGS_SHEETS)),
            };
            let p = std::env::temp_dir().join(format!(
                "cad-output-{}.{}",
                uuid::Uuid::new_v4(),
                k.ext()
            ));
            match std::fs::write(&p, bytes) {
                Ok(()) => Ok(p),
                Err(e) => Err(cad_kernel::written::why_not_written(&p, &e)),
            }
        };
        let first = write(kind)?;
        // the other is a saving, not a need: not written, it is made again
        let other = made_with(kind).and_then(|k| write(k).ok());
        Ok((first, other))
    }

    /// Claims `o` for this computer and lays its version out as the release
    /// froze it; a part's thumbnail or picture committed with the version
    /// is the release's at once (what it shows cannot have moved on).
    fn queue_claim(&mut self, o: Output) {
        self.pdm.queue.making = Some(Making {
            output: o.clone(),
            step: Step::Fetching,
            started: Instant::now(),
            path: None,
            doc: None,
        });
        self.queue_write_status();
        // drawn already with the version's other picture
        let stashed = self.pdm.queue.drawn_too.remove(&(
            o.release,
            o.version,
            o.kind,
            o.configuration.as_ref().map(|c| c.id),
        ));
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let stash = stashed.clone();
                    let r = async {
                        if !(o.here && o.state == OutputState::Making) {
                            c.call::<SetOutputMethod>(&SetOutput {
                                output: o.id,
                                state: OutputState::Making,
                                error: None,
                                file: None,
                                refuses: false,
                            })
                            .await?;
                        }
                        let rel = c
                            .call::<GetRelease>(&OnRelease { release: o.release })
                            .await?;
                        let v = c
                            .call::<pdm_protocol::methods::GetVersion>(
                                &pdm_protocol::methods::OnVersion { version: o.version },
                            )
                            .await?;
                        // the version's own picture, where nothing in it can
                        // differ from release to release: it uses nothing
                        // (of the item whole: one configuration's is drawn
                        // showing it)
                        let kept = match (o.kind, &o.configuration) {
                            (OutputKind::Thumbnail, None) => {
                                Some(crate::pdm_link::layout::THUMBNAIL.to_owned())
                            }
                            (OutputKind::Picture, None) => {
                                Some(crate::pdm_link::layout::PICTURE.to_owned())
                            }
                            // a configuration baked for an earlier release of
                            // this version: the version's, never built again
                            (OutputKind::Geometry, Some(c)) => Some(pdm_protocol::baked_name(c.id)),
                            // a set baked for an earlier release of this
                            // version
                            (OutputKind::Geometry, None) => {
                                o.set.as_ref().map(|x| pdm_protocol::baked_set_name(&x.key))
                            }
                            _ => None,
                        };
                        let committed = match (stashed, kept) {
                            (Some(p), _) => Some(p),
                            (None, Some(name))
                                if v.manifest.references.is_empty()
                                    || o.kind == OutputKind::Geometry =>
                            {
                                c.output_in_store(o.item, o.version, &name).await?
                            }
                            _ => None,
                        };
                        // what it uses at the versions the release holds,
                        // whatever main or a branch did since; nothing to
                        // open for a picture there already
                        let path = match committed {
                            Some(_) => c.file_path(o.item, o.version).await?,
                            None => c.open_released(&rel, o.item, o.version).await?,
                        };
                        Ok::<_, ClientError>((path, committed, rel))
                    }
                    .await;
                    if r.is_err()
                        && let Some(p) = stash
                    {
                        let _ = std::fs::remove_file(p);
                    }
                    Box::new(move |s: &mut AppState| match r {
                        Ok((path, committed, rel)) => {
                            // named by it when uploaded (`queue_upload`)
                            s.pdm.queue.releases.insert(rel.id, rel);
                            s.queue_fetched(path, committed)
                        }
                        // another computer took it, or this one may not:
                        // on to the next, this one left until it changes
                        Err(ClientError::Api(e))
                            if matches!(
                                e.code,
                                pdm_protocol::ErrorCode::Conflict
                                    | pdm_protocol::ErrorCode::Forbidden
                            ) =>
                        {
                            s.pdm.queue.refused.insert(o.id, o.state);
                            s.pdm.queue.making = None;
                            s.pdm_queue_load();
                        }
                        Err(e) => s.queue_fail(e.text()),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm.queue.making = None,
        );
    }

    fn queue_fetched(&mut self, path: PathBuf, committed: Option<PathBuf>) {
        let Some(m) = self.pdm.queue.making.as_mut() else {
            return;
        };
        m.path = Some(path.clone());
        let kind = m.output.kind;
        let id = m.output.id;
        if let Some(p) = committed {
            // the version's own thumbnail, already in the store
            m.step = Step::Uploading;
            self.queue_upload(p);
            return;
        }
        let configuration = m
            .output
            .configuration
            .as_ref()
            .map(|c| cad_core::ids::ConfigurationId(c.id));
        match kind {
            // one configuration baked: built where the
            // version's file does not keep it, its geometry written whole;
            // one that does not build refuses the release, saying which
            // feature and why
            // one set of an algorithmic part's arguments baked: its script run with it, its bodies written
            // whole; a set that does not build refuses the release, saying
            // its line and why
            OutputKind::Geometry if m.output.set.is_some() => {
                let values = m
                    .output
                    .set
                    .as_ref()
                    .map(|x| x.values.clone())
                    .unwrap_or_default();
                m.step = Step::Writing;
                self.queue_write_status();
                let out = std::env::temp_dir().join(format!(
                    "cad-output-{}.{}",
                    uuid::Uuid::new_v4(),
                    cad_brand::PART_EXT
                ));
                let spare = self.worker.spare();
                self.worker
                    .submit_as(crate::busy::Task::Background, move |k| {
                        use cad_protocol::methods::algo as pa;
                        let k = spare.as_ref().unwrap_or(k);
                        let r = block(k.call_typed::<pa::BakeResult>(
                            pa::BAKE,
                            pa::BakeParams {
                                path,
                                arguments: values,
                                out: out.clone(),
                            },
                        ));
                        let (made, refuses) = match r {
                            Ok(b) => match b.failed {
                                None => (Ok(out), false),
                                Some(f) => (
                                    Err(match f.line {
                                        Some(l) => words::its_script_fails_at_line_l(
                                            &l,
                                            &f.message.trim_end_matches('.'),
                                        )
                                        .english(),
                                        None => words::its_script_fails_trim_end_matches(
                                            &f.message.trim_end_matches('.'),
                                        )
                                        .english(),
                                    }),
                                    true,
                                ),
                            },
                            Err(e) => (Err(human_text(&e).english()), false),
                        };
                        KernelReply::OutputMade {
                            output: id,
                            made,
                            refuses,
                        }
                    });
            }
            OutputKind::Geometry => {
                let Some(configuration) = configuration else {
                    return self.queue_fail(words::IT_NAMES_NO_CONFIGURATION.into());
                };
                m.step = Step::Writing;
                self.queue_write_status();
                let out = std::env::temp_dir().join(format!(
                    "cad-output-{}.{}",
                    uuid::Uuid::new_v4(),
                    cad_brand::PART_EXT
                ));
                let spare = self.worker.spare();
                self.worker
                    .submit_as(crate::busy::Task::Background, move |k| {
                        let k = spare.as_ref().unwrap_or(k);
                        let r = block(async {
                            let before: Vec<_> =
                                k.doc_list().await?.into_iter().map(|d| d.id).collect();
                            let info = k.doc_open(&path).await?;
                            let ours = !before.contains(&info.id);
                            let baked = k
                                .configuration_bake(
                                    cad_protocol::methods::configuration::BakeParams {
                                        doc: info.id,
                                        id: configuration,
                                        path: out.clone(),
                                    },
                                )
                                .await;
                            if ours {
                                let _ = k.doc_close(info.id).await;
                            }
                            baked
                        });
                        let (made, refuses) = match r {
                            Ok(b) if b.failures.is_empty() => (Ok(out), false),
                            Ok(b) => {
                                let first = &b.failures[0];
                                let more = match b.failures.len() - 1 {
                                    0 => String::new(),
                                    n => words::and_n_more_features(&n).english(),
                                };
                                (
                                    Err(format!("{}: {}{more}", first.label, first.message)),
                                    true,
                                )
                            }
                            Err(e) => (Err(human_text(&e).english()), false),
                        };
                        KernelReply::OutputMade {
                            output: id,
                            made,
                            refuses,
                        }
                    });
            }
            OutputKind::Step => {
                m.step = Step::Writing;
                self.queue_write_status();
                let out =
                    std::env::temp_dir().join(format!("cad-output-{}.step", uuid::Uuid::new_v4()));
                // a release's outputs, written behind the work: they
                // never hold the app
                let spare = self.worker.spare();
                self.worker
                    .submit_as(crate::busy::Task::Background, move |k| {
                        // the spare borrowed, else an engine of its own
                        let k = spare.as_ref().unwrap_or(k);
                        let r = block(async {
                            let before: Vec<_> =
                                k.doc_list().await?.into_iter().map(|d| d.id).collect();
                            let info = k.doc_open(&path).await?;
                            let ours = !before.contains(&info.id);
                            // of one configuration: the document shown as
                            // it (a copy of the version opened for this, so
                            // nothing of the user's changes)
                            if let Some(id) = configuration.filter(|_| ours) {
                                k.configuration_show(
                                    cad_protocol::methods::configuration::IdParams {
                                        doc: info.id,
                                        id,
                                    },
                                )
                                .await?;
                            }
                            let made = k
                                .part_export(cad_protocol::methods::part::ExportParams {
                                    doc: info.id,
                                    path: out.clone(),
                                    format: cad_protocol::methods::part::ExportFormat::Step,
                                    bodies: vec![],
                                    tolerance: None,
                                    per_body: false,
                                    looks: vec![],
                                    // a file of its own, new
                                    replace: true,
                                })
                                .await;
                            if ours {
                                let _ = k.doc_close(info.id).await;
                            }
                            made.map(|r| (out, r.skipped))
                        });
                        // a released STEP holds all of it: a component whose
                        // part was not found fails it, saying which
                        let made = match r {
                            Ok((out, skipped)) if skipped.is_empty() => Ok(out),
                            Ok((_, skipped)) => Err(words::join_could_not_be_found_so(
                                &skipped.join(cad_words::app::LIST_SEPARATOR.text()),
                            )
                            .english()),
                            Err(e) => Err(human_text(&e).english()),
                        };
                        KernelReply::OutputMade {
                            output: id,
                            made,
                            refuses: false,
                        }
                    });
            }
            OutputKind::Other => {
                self.queue_fail(words::THIS_VOLASTRA_CANNOT_MAKE_THAT_OUTPUT.into())
            }
            OutputKind::Thumbnail | OutputKind::Picture | OutputKind::Pdf | OutputKind::Dxf => {
                m.step = Step::Opening;
                m.started = Instant::now();
                self.queue_write_status();
                if let Err(e) = self.open_path(path) {
                    self.queue_fail(e);
                }
            }
        }
    }

    /// The engine's STEP came back (`KernelReply::OutputMade`).
    pub(crate) fn pdm_output_made(
        &mut self,
        output: OutputId,
        made: Result<PathBuf, String>,
        refuses: bool,
    ) {
        if !self
            .pdm
            .queue
            .making
            .as_ref()
            .is_some_and(|m| m.output.id == output)
        {
            return;
        }
        match made {
            Ok(p) => self.queue_upload(p),
            Err(e) => self.queue_failed(e, refuses),
        }
    }

    /// Into the store beside its version, then done.
    fn queue_upload(&mut self, file: PathBuf) {
        let Some(m) = self.pdm.queue.making.as_mut() else {
            return;
        };
        m.step = Step::Uploading;
        let o = m.output.clone();
        self.queue_write_status();
        // named by its release's line, which the claim brought: never a
        // name another release of the version could hold; a set of an
        // algorithmic part's arguments by its key alone
        let line = self
            .pdm
            .queue
            .releases
            .get(&o.release)
            .and_then(|r| r.lines.iter().find(|l| l.item == o.item))
            .map(|l| (l.title.clone(), l.revision.clone()));
        let name = match (&o.set, line) {
            (Some(set), _) if o.kind == OutputKind::Geometry => {
                pdm_protocol::baked_set_name(&set.key)
            }
            (_, Some((title, revision))) => {
                output_name_of(o.kind, &title, &revision, o.configuration.as_ref())
            }
            (_, None) => {
                return self.queue_fail(words::ITS_RELEASE_IS_NOT_KNOWN_HERE.into());
            }
        };
        let temp = file.starts_with(std::env::temp_dir());
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = async {
                        c.call::<SetOutputMethod>(&SetOutput {
                            output: o.id,
                            state: OutputState::Uploading,
                            error: None,
                            file: None,
                            refuses: false,
                        })
                        .await?;
                        // held here, and no file recorded for it yet: one left
                        // by an attempt that stopped is replaced
                        let unrecorded = o.file.is_none();
                        let put: OutputFile = c
                            .put_output(o.item, o.version, &name, &file, unrecorded)
                            .await?;
                        c.call::<SetOutputMethod>(&SetOutput {
                            output: o.id,
                            state: OutputState::Done,
                            error: None,
                            file: Some(put),
                            refuses: false,
                        })
                        .await
                    }
                    .await;
                    if temp {
                        let _ = std::fs::remove_file(&file);
                    }
                    Box::new(move |s: &mut AppState| match r {
                        Ok(done) => {
                            s.pdm_queue_heard(&done);
                            s.queue_finish_one();
                        }
                        Err(e) => s.queue_fail(e.text()),
                    }) as Apply
                }
                .boxed()
            },
            |s| s.pdm.queue.making = None,
        );
    }

    /// Failed, saying why; on to the next.
    /// `why` goes to the server too, in English.
    fn queue_fail(&mut self, why: cad_words::Text) {
        let why = why.english();
        self.queue_failed(why, false)
    }

    /// [`Self::queue_fail`]; `refuses`: a configuration's geometry that does
    /// not build, so its release is not made.
    fn queue_failed(&mut self, why: String, refuses: bool) {
        let Some(m) = self.pdm.queue.making.as_ref() else {
            return;
        };
        let id = m.output.id;
        let was = m.output.state;
        if let Some(o) = self.pdm.queue.outputs.iter_mut().find(|o| o.id == id) {
            o.state = OutputState::Failed;
            o.error = Some(why.clone());
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c
                        .call::<SetOutputMethod>(&SetOutput {
                            output: id,
                            state: OutputState::Failed,
                            error: Some(why),
                            file: None,
                            refuses,
                        })
                        .await;
                    Box::new(move |s: &mut AppState| {
                        match r {
                            Ok(o) => s.pdm_queue_heard(&o),
                            // refused (not this computer's, no right): left
                            // alone until it changes, not tried every tick
                            Err(_) => {
                                s.pdm.queue.refused.insert(id, was);
                            }
                        }
                        s.queue_finish_one();
                    }) as Apply
                }
                .boxed()
            },
            |s| s.queue_finish_one(),
        );
    }

    /// One output over: what was opened for it closes; the next comes.
    fn queue_finish_one(&mut self) {
        let Some(m) = self.pdm.queue.making.take() else {
            return;
        };
        if let Some(path) = &m.path {
            if let Some(i) = self.drawings.iter().position(|d| {
                d.path
                    .as_deref()
                    .is_some_and(|p| crate::files::same_path(p, path))
            }) {
                let _ = self.close_drawing(i, true);
            }
            let docs: Vec<DocId> = self
                .documents
                .iter()
                .filter(|d| {
                    d.state
                        .path
                        .as_deref()
                        .is_some_and(|p| crate::files::same_path(p, path))
                })
                .map(|d| d.id)
                .collect();
            for d in docs.into_iter().chain(m.doc) {
                if self.doc(d).is_some() {
                    let _ = self.run_result("file.close", json!({ "doc": d.0, "force": true }));
                }
            }
        }
        self.queue_write_status();
        self.pdm_queue_load();
    }

    /// The helper stopping: its progress file goes, so the app does not
    /// take a stopped helper for a running one, and so do the released
    /// versions it laid out.
    pub fn pdm_queue_helper_done(&mut self) {
        // refused the lock: they are the running helper's, in use
        if !self.pdm.queue.maker {
            return;
        }
        if let Some(p) = self.queue_status_path() {
            let _ = std::fs::remove_file(p);
        }
        if let Some(root) = self.pdm_cache_root() {
            let _ = std::fs::remove_dir_all(crate::pdm_link::outputs::released_root(&root));
        }
        // pictures drawn for outputs not made after all
        for (_, p) in self.pdm.queue.drawn_too.drain() {
            let _ = std::fs::remove_file(p);
        }
    }

    /// Makes this AppState the helper (`cad --outputs`, and tests).
    pub fn pdm_become_maker(&mut self) {
        // one helper a computer: another running makes them
        if !self.queue_take_lock() {
            self.pdm.queue.finished = true;
            return;
        }
        self.pdm.queue.maker = true;
        // its pid, for an app opened while it runs
        self.queue_write_status();
        self.pdm_queue_load();
    }
}

/// Takes `f`'s exclusive lock without waiting; whether it was had (held
/// until the file is closed, or the process ends).
fn try_lock(f: &std::fs::File) -> bool {
    // flock on Unix, LockFileEx on Windows
    f.try_lock().is_ok()
}

/// Where Save puts one file.
enum Target {
    /// Exactly here (a path the script or the panel gave).
    Exact(PathBuf),
    /// In this folder, by its own name.
    In(PathBuf),
}

/// Where `file` goes in `dir`, and whether it is there already (saved
/// before: the same hash, under its name or a free one taken beside a file
/// of the user's); a file of another under its name keeps its place, and
/// this one takes the first free name.
fn save_target(dir: &std::path::Path, file: &OutputFile) -> (PathBuf, bool) {
    for p in names(dir, &file.name) {
        if !p.exists() {
            return (p, false);
        }
        if crate::pdm_link::outputs::hash(&p).is_ok_and(|h| h == file.file) {
            return (p, true);
        }
    }
    (free_name(dir, &file.name), false)
}

/// `name` in `dir`, then `name (2)`, `(3)`… as `free_name` gives them, a
/// hundred at most.
fn names(dir: &std::path::Path, name: &str) -> impl Iterator<Item = PathBuf> {
    let p = std::path::Path::new(name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let (dir, name) = (dir.to_path_buf(), name.to_owned());
    std::iter::once(dir.join(&name))
        .chain((2..=100).map(move |n| dir.join(format!("{stem} ({n}){ext}"))))
}

/// `name` in `dir`, or `name (2)`, `(3)`… when it is taken.
fn free_name(dir: &std::path::Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let p = std::path::Path::new(name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_helper_holds_the_lock() {
        let dir = std::env::temp_dir().join(format!("cad-lock-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        let open = || {
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(dir.join(LOCK_FILE))
                .unwrap()
        };
        let first = open();
        assert!(try_lock(&first));
        assert!(!try_lock(&open()), "held by the first");
        drop(first);
        assert!(try_lock(&open()), "let go with it");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_saved_output_never_goes_over_a_file() {
        let dir = std::env::temp_dir().join(format!("cad-free-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free_name(&dir, "Pump C.step"), dir.join("Pump C.step"));
        std::fs::write(dir.join("Pump C.step"), b"mine").unwrap();
        assert_eq!(free_name(&dir, "Pump C.step"), dir.join("Pump C (2).step"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Saved beside a file of the user's under its name, the output is
    /// found there again: a second Save adds no third copy.
    #[test]
    fn a_file_saved_beside_one_of_the_user_s_is_found_again() {
        let dir = std::env::temp_dir().join(format!("cad-again-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Pump C.step"), b"mine").unwrap();
        let ours = dir.join("ours");
        std::fs::write(&ours, b"released").unwrap();
        let file = OutputFile {
            name: "Pump C.step".into(),
            file: pdm_client::files::hash(&ours).unwrap(),
        };
        assert_eq!(
            save_target(&dir, &file),
            (dir.join("Pump C (2).step"), false)
        );
        std::fs::rename(&ours, dir.join("Pump C (2).step")).unwrap();
        assert_eq!(
            save_target(&dir, &file),
            (dir.join("Pump C (2).step"), true)
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
