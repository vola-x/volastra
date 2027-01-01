//! Update Server's and Start Imbrex's dialog (drafts). Pressing either for the local Imbrex server
//! (the container install Set Up on This Computer made), on a toast, in Settings or on the Imbrex
//! tab, opens a dialog that shows the job as it runs: a bar of the steps done, each step with its
//! mark and time, a failed step's reason under it with Retry, and how it ended. Before, a line in
//! Settings' banner was the only sign, and the user was not looking there.
//!
//! A server with the updater is updated by the same dialog, which first asks:
//! the updater there does the steps, and the dialog follows what it says
//! (`pdm_updating`).
//!
//! The local server's steps run in `pdm_here_server` (`Op::Update`, `Op::Start`),
//! which calls [`run`] or [`run_start`] once the container engine answers.
//! Each step is told here as it begins and ends. Closing the dialog never
//! stops the job: the banners' Show Progress opens it again, and if it ends
//! while closed, a toast says how. An update's Retry, or Update Server
//! pressed again after a failure, goes on from the step that failed, the
//! image and the backup kept; a start's starts again. No GPUI.

use crate::app_state::AppState;
use crate::pdm_link::{Server, http};
use crate::pdm_state::Link;
use crate::pdm_worker::Progress;
use cad_brand::PDM;
use cad_words::ui::pdm_server_job as words;
use pdm_cloud::StepState;
use pdm_cloud::here::{self, Engine, Install};
use pdm_protocol::PROTOCOL;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// How long Start the server waits for it to answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(90);
/// How long Connect to the server waits for this computer to connect.
const CONNECT_WITHIN: Duration = Duration::from_secs(30);
/// A recorded job's pace, for scripts.
const RECORDED_PACE: Duration = Duration::from_millis(1500);

/// What the job is: the button pressed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// Update Server: the install moved to this Volastra's image.
    #[default]
    Update,
    /// Start Imbrex: the install's compose started again.
    Start,
    /// Update Server, on a server that has the updater.
    Remote,
}

impl Kind {
    /// The dialog's title: the button pressed.
    pub fn title(self) -> cad_words::Msg {
        match self {
            Kind::Update | Kind::Remote => words::UPDATE_SERVER,
            Kind::Start => words::START_IMBREX,
        }
    }

    /// What the dialog and the toast say once it is done.
    pub fn done(self) -> cad_words::Msg {
        match self {
            Kind::Update => words::THE_LOCAL_IMBREX_SERVER_IS_UPDATED,
            Kind::Start => words::THE_LOCAL_IMBREX_SERVER_IS_RUNNING,
            Kind::Remote => words::THE_IMBREX_SERVER_WAS_UPDATED,
        }
    }

    /// What the toast says when it failed while the dialog was closed.
    fn failed(self) -> cad_words::Msg {
        match self {
            Kind::Update => words::THE_LOCAL_IMBREX_SERVER_WAS_NOT,
            Kind::Start => words::THE_LOCAL_IMBREX_SERVER_DID_NOT,
            Kind::Remote => words::THE_IMBREX_SERVER_WAS_NOT_UPDATED,
        }
    }
}

/// A job's steps, in the order they run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The container engine started, when it was stopped and this app can
    /// start it: only listed then.
    Engine,
    /// The new server's image downloaded: dropped once it is found to be on
    /// this computer already (an image built here always is).
    Download,
    /// A copy of the database, which the new server migrates as it starts.
    Backup,
    /// The compose started (an update's on the new image), until the
    /// server answers (an update's as this Volastra's API).
    Start,
    /// This computer connected to it again, so sync works.
    Connect,
}

/// The job as it stands: none begun when `steps` is empty.
#[derive(Default)]
pub struct ServerJob {
    pub kind: Kind,
    /// The dialog shows.
    pub open: bool,
    /// Nothing is begun yet: the dialog says what will happen, and asks.
    pub asking: bool,
    /// Each step with its title and state.
    pub steps: Vec<(Step, String, StepState)>,
    /// The image the update moves to, once found: a retry uses it again.
    pub image: Option<String>,
    /// The server's version and API before the update, and after.
    pub from: Option<(String, u32)>,
    pub to: Option<(String, u32)>,
    /// A refusal of the dialog's own buttons (Retry by someone not an Admin).
    pub error: Option<cad_words::Text>,
    /// The failure's toast, said while the dialog was closed: Imbrex's
    /// trouble toasts wait while it shows, so one thing is said at a time.
    pub(crate) told: Option<u64>,
    /// When Connect to the server began: one that failed on its time limit
    /// is done after all if this computer connects later.
    connect_since: Option<Instant>,
    /// The scripts' recorded job, played by the tick, and whether it fails
    /// at Start the server.
    recorded: bool,
    recorded_fail: bool,
}

/// What a run is given of the update before it: the image and the steps
/// done, which a retry does not do again.
#[derive(Clone, Default)]
pub(crate) struct Left {
    image: Option<String>,
    done: Vec<Step>,
}

impl Left {
    fn done(&self, step: Step) -> bool {
        self.done.contains(&step)
    }
}

impl ServerJob {
    /// A new job of `kind`, its dialog open at its steps.
    fn new(kind: Kind, from: Option<(String, u32)>) -> ServerJob {
        let steps: &[(Step, &str)] = match kind {
            Kind::Update | Kind::Remote => &[
                (Step::Download, words::DOWNLOAD_THE_NEW_SERVER.text()),
                (Step::Backup, words::BACK_UP_THE_DATABASE.text()),
                (Step::Start, words::START_THE_NEW_SERVER.text()),
                (Step::Connect, words::CONNECT_TO_THE_SERVER.text()),
            ],
            Kind::Start => &[
                (Step::Start, words::START_THE_SERVER.text()),
                (Step::Connect, words::CONNECT_TO_THE_SERVER.text()),
            ],
        };
        ServerJob {
            kind,
            open: true,
            steps: steps
                .iter()
                .map(|(s, t)| (*s, (*t).to_owned(), StepState::Waiting))
                .collect(),
            from,
            ..ServerJob::default()
        }
    }

    /// The failed steps to run again (an update's retry).
    fn again(&mut self) {
        for (_, _, st) in self.steps.iter_mut() {
            if matches!(st, StepState::Failed(_)) {
                *st = StepState::Waiting;
            }
        }
        self.open = true;
        self.error = None;
    }

    /// A job was begun and its dialog not yet closed after its end.
    pub fn begun(&self) -> bool {
        !self.steps.is_empty()
    }

    /// Under way: begun, nothing failed, not every step done.
    pub fn running(&self) -> bool {
        self.begun() && !self.asking && self.failed().is_none() && !self.finished()
    }

    /// Whether what the server says of its update is this dialog's.
    pub(crate) fn follows(&self) -> bool {
        matches!(self.kind, Kind::Remote | Kind::Update) && self.running()
    }

    /// Whether every step is done.
    pub fn finished(&self) -> bool {
        self.begun()
            && self
                .steps
                .iter()
                .all(|(_, _, st)| matches!(st, StepState::Done { .. }))
    }

    /// The step that failed, and why.
    pub fn failed(&self) -> Option<(&str, &cad_words::Text)> {
        self.steps.iter().find_map(|(_, title, st)| match st {
            StepState::Failed(why) => Some((title.as_str(), why)),
            _ => None,
        })
    }

    fn state(&self, step: Step) -> Option<&StepState> {
        self.steps
            .iter()
            .find(|(s, _, _)| *s == step)
            .map(|(_, _, st)| st)
    }

    fn left(&self) -> Left {
        Left {
            image: self.image.clone(),
            done: self
                .steps
                .iter()
                .filter(|(_, _, st)| matches!(st, StepState::Done { .. }))
                .map(|(s, _, _)| *s)
                .collect(),
        }
    }

    /// `step` running from now. Engine is listed first when it begins,
    /// titled `title`; the others are in the plan.
    pub(crate) fn begin(&mut self, step: Step, title: Option<String>) {
        let now = Instant::now();
        if step == Step::Connect {
            self.connect_since = Some(now);
        }
        let running = StepState::Running { since: now };
        if let Some((_, t, st)) = self.steps.iter_mut().find(|(s, _, _)| *s == step) {
            if let Some(title) = title {
                *t = title;
            }
            *st = running;
        } else if step == Step::Engine {
            self.steps
                .insert(0, (step, title.unwrap_or_default(), running));
        }
    }

    /// The container engine answers: its row done if it was starting it,
    /// else taken out (a retry after it failed to start, and it runs now).
    fn engine_answers(&mut self) {
        match self.state(Step::Engine) {
            Some(StepState::Running { .. }) => self.end(Step::Engine),
            Some(StepState::Done { .. }) | None => {}
            Some(_) => self.drop_step(Step::Engine),
        }
    }

    /// Connect to the server done: once it runs, or after it failed on its
    /// time limit, if this computer connects later.
    fn connected(&mut self) {
        let since = self.connect_since.unwrap_or_else(Instant::now);
        if let Some((_, _, st)) = self.steps.iter_mut().find(|(s, _, _)| *s == Step::Connect)
            && matches!(st, StepState::Running { .. } | StepState::Failed(_))
        {
            *st = StepState::Done {
                took: since.elapsed(),
            };
        }
    }

    /// `step` done, if it ran.
    fn end(&mut self, step: Step) {
        if let Some((_, _, st)) = self.steps.iter_mut().find(|(s, _, _)| *s == step)
            && let StepState::Running { since } = st
        {
            *st = StepState::Done {
                took: since.elapsed(),
            };
        }
    }

    /// The steps before `step` are done: what the server says may pass over a
    /// short one.
    fn reached(&mut self, step: Step) {
        for (s, _, st) in &mut self.steps {
            if *s == step {
                break;
            }
            let took = match st {
                StepState::Running { since } => since.elapsed(),
                StepState::Done { .. } => continue,
                _ => Duration::ZERO,
            };
            *st = StepState::Done { took };
        }
    }

    /// The first step not begun.
    fn next(&self) -> Option<Step> {
        self.steps
            .iter()
            .find(|(_, _, st)| matches!(st, StepState::Waiting))
            .map(|(s, _, _)| *s)
    }

    /// `step` taken out: it was not needed.
    fn drop_step(&mut self, step: Step) {
        self.steps.retain(|(s, _, _)| *s != step);
    }

    /// The step running failed, or, none running, the first not done.
    fn fail(&mut self, why: &cad_words::Text) {
        let at = self
            .steps
            .iter()
            .position(|(_, _, st)| matches!(st, StepState::Running { .. }))
            .or_else(|| {
                self.steps
                    .iter()
                    .position(|(_, _, st)| !matches!(st, StepState::Done { .. }))
            });
        if let Some(i) = at {
            self.steps[i].2 = StepState::Failed(why.clone());
        }
    }
}

/// Tells the update something from a run, applied on the UI thread in
/// order with the rest of what the run sends.
fn tell(progress: &Progress, f: impl FnOnce(&mut ServerJob) + Send + 'static) {
    progress.say(move |s: &mut AppState| f(&mut s.pdm.server_job));
}

/// What a step does, off the async thread.
async fn blocking<T: Send + 'static, E: Into<cad_words::Text> + Send + 'static>(
    f: impl FnOnce() -> Result<T, E> + Send + 'static,
) -> Result<T, cad_words::Text> {
    match tokio::task::spawn_blocking(f).await {
        Ok(r) => r.map_err(Into::into),
        Err(_) => Err(words::IT_STOPPED_UNEXPECTEDLY.into()),
    }
}

/// The image the install moves to: the one named (`image_given`), else the
/// newest built here (`scripts/server-image.sh`), refused when it is the one
/// running, which would restart the same server and change nothing.
fn image_for(engine: &Engine, install: &Install) -> Result<String, cad_words::Text> {
    if let Some(image) = crate::pdm_here::image_given() {
        return Ok(image);
    }
    let newest = engine
        .newest_local(cad_brand::SERVER_PROGRAM)
        .ok_or(words::BUILD_THE_IMBREX_SERVERS_IMAGE_FIRST)?;
    if engine.runs(install, &newest) {
        return Err(words::BUILD_A_NEWER_IMBREX_SERVER_IMAGE.into());
    }
    Ok(newest)
}

/// The update's steps, from Download to Start the new server, those `left`
/// says are done skipped. Each step is told as it begins and ends; an error
/// is the step running's, which the job's answer marks failed.
pub(crate) async fn run(
    engine: Engine,
    install: Install,
    address: String,
    left: Left,
    progress: Progress,
) -> Result<(), cad_words::Text> {
    // the engine answers: started, if it had to be
    tell(&progress, |u| u.engine_answers());
    let image = match left.image.clone() {
        Some(image) => image,
        None => {
            let (e, i) = (engine.clone(), install.clone());
            let image = blocking(move || image_for(&e, &i)).await?;
            let kept = image.clone();
            tell(&progress, move |u| u.image = Some(kept));
            image
        }
    };
    if !left.done(Step::Download) {
        let (e, img) = (engine.clone(), image.clone());
        if blocking(move || Ok::<_, cad_words::Text>(e.has_image(&img))).await? {
            tell(&progress, |u| u.drop_step(Step::Download));
        } else {
            tell(&progress, |u| u.begin(Step::Download, None));
            let (e, img) = (engine.clone(), image.clone());
            blocking(move || here::pull(&e, &img)).await?;
            tell(&progress, |u| u.end(Step::Download));
        }
    }
    // everyone else is told before the server stops
    progress.say(|s: &mut AppState| s.pdm_announce_update());
    if !left.done(Step::Backup) {
        tell(&progress, |u| u.begin(Step::Backup, None));
        let (e, i) = (engine.clone(), install.clone());
        let at = blocking(move || here::back_up(&e, &i)).await?;
        log::info!("{PDM}'s database is backed up to {}", at.display());
        tell(&progress, |u| u.end(Step::Backup));
    }
    tell(&progress, |u| u.begin(Step::Start, None));
    let (e, i, img) = (engine.clone(), install.clone(), image.clone());
    blocking(move || here::switch(&e, &i, &img)).await?;
    // until it answers; the server it answers as is the new one, or the
    // step fails
    let hello = answers(&address).await?;
    let to = (hello.server_version.clone(), hello.protocol);
    tell(&progress, move |u| u.to = Some(to));
    if hello.protocol < PROTOCOL {
        return Err(words::the_server_started_but_it_is(
            &hello.protocol,
            &PROTOCOL,
        ));
    }
    tell(&progress, |u| u.end(Step::Start));
    Ok(())
}

/// Start Imbrex's step: the compose started, until the server answers. A
/// server of another API is started all the same; Connect to the server
/// then says it is out of date.
pub(crate) async fn run_start(
    engine: Engine,
    install: Install,
    address: String,
    progress: Progress,
) -> Result<(), cad_words::Text> {
    tell(&progress, |u| u.engine_answers());
    tell(&progress, |u| u.begin(Step::Start, None));
    blocking(move || here::start(&engine, &install)).await?;
    let hello = answers(&address).await?;
    let to = (hello.server_version.clone(), hello.protocol);
    tell(&progress, move |u| u.to = Some(to));
    tell(&progress, |u| u.end(Step::Start));
    Ok(())
}

/// What the server at `address` says once it answers, within
/// `ANSWER_WITHIN`.
async fn answers(address: &str) -> Result<pdm_protocol::Hello, cad_words::Text> {
    let server = Server::parse(address).map_err(|e| e.text())?;
    let until = Instant::now() + ANSWER_WITHIN;
    loop {
        match http::hello(&server).await {
            Ok(h) => return Ok(h),
            Err(_) if Instant::now() < until => {
                tokio::time::sleep(Duration::from_millis(500)).await
            }
            Err(_) => {
                return Err(words::the_server_did_not_answer_at(
                    &ANSWER_WITHIN.as_secs(),
                    &server.authority(),
                ));
            }
        }
    }
}

impl AppState {
    /// Whether an update or start of the local server is under way: the
    /// banners show Show Progress in place of their button.
    pub fn server_job_running(&self) -> bool {
        self.pdm.server_job.running()
    }

    /// Update Server pressed (`pdm.local_server` over an older
    /// server, Retry, or the banners' button after a failure): the dialog
    /// opened at its steps, the update run. A failed one goes on from the
    /// step that failed.
    pub(crate) fn pdm_update_server(&mut self) -> Result<(), cad_words::Text> {
        // pressed again while it runs: its dialog
        if self.server_job_running() {
            self.pdm.server_job.open = true;
            return Ok(());
        }
        if let Some(why) = self.pdm.here.busy {
            return Err(why.into());
        }
        let u = &mut self.pdm.server_job;
        if u.kind == Kind::Update && u.failed().is_some() {
            u.again();
        } else {
            *u = ServerJob::new(Kind::Update, self.pdm.server_said.clone());
        }
        let left = self.pdm.server_job.left();
        if let Err(e) = self.pdm_here_server(crate::pdm_here::Op::Update, Some(left)) {
            self.pdm.server_job.fail(&e);
        }
        Ok(())
    }

    /// Update Server on a server with the updater: the dialog, which asks.
    pub(crate) fn pdm_ask_remote_update(&mut self) {
        self.pdm.server_job = ServerJob {
            asking: true,
            ..ServerJob::new(Kind::Remote, self.pdm.server_said.clone())
        };
    }

    /// Its Update Server, and Retry after a failure: the server asked, its
    /// steps followed from there.
    fn pdm_start_remote_update(&mut self) {
        let mut job = ServerJob::new(Kind::Remote, self.pdm.server_said.clone());
        job.begin(Step::Download, None);
        self.pdm.server_job = job;
        if let Err(e) = self.pdm_ask_update() {
            self.pdm.server_job.fail(&e);
        }
    }

    /// What the server says of its update, in the dialog's steps. An update
    /// of the local server tells its own.
    pub(crate) fn pdm_job_follow(&mut self, u: &pdm_protocol::ServerUpdate) {
        use pdm_protocol::{UpdatePart, UpdateState};
        if self.pdm.server_job.kind != Kind::Remote {
            return;
        }
        let at = match u.part {
            UpdatePart::Download => Step::Download,
            UpdatePart::Backup => Step::Backup,
            _ => Step::Start,
        };
        let job = &mut self.pdm.server_job;
        job.reached(at);
        match u.state {
            UpdateState::Running => {
                let title = (u.part == UpdatePart::PutBack)
                    .then(|| words::PUT_THE_EARLIER_VERSION_BACK.text().to_owned());
                if title.is_some() || !matches!(job.state(at), Some(StepState::Running { .. })) {
                    job.begin(at, title);
                }
            }
            UpdateState::Done => {
                job.end(at);
                job.to = Some((u.to.clone(), PROTOCOL));
                self.pdm_job_ran(Ok(()));
            }
            UpdateState::Failed => {
                let why = match u.part {
                    _ if !u.put_back => words::the_earlier_version_could_not_be(&cad_brand::PDM_ID),
                    UpdatePart::Download => words::THE_NEW_VERSION_COULD_NOT_BE.into(),
                    UpdatePart::Backup => words::THE_DATABASE_COULD_NOT_BE_COPIED.into(),
                    _ => words::THE_NEW_VERSION_DID_NOT_START.into(),
                };
                self.pdm_job_ran(Err(why));
            }
        }
    }

    /// Start Imbrex pressed (`pdm.local_server` over the stopped
    /// install, or Retry): the dialog opened at its steps, the compose
    /// started. Never for a start nobody pressed.
    pub(crate) fn pdm_start_server(&mut self) -> Result<(), cad_words::Text> {
        if self.server_job_running() {
            self.pdm.server_job.open = true;
            return Ok(());
        }
        if let Some(why) = self.pdm.here.busy {
            return Err(why.into());
        }
        self.pdm.server_job = ServerJob::new(Kind::Start, None);
        if let Err(e) = self.pdm_here_server(crate::pdm_here::Op::Start, None) {
            self.pdm.server_job.fail(&e);
        }
        Ok(())
    }

    /// The run's end, as the job answers: failed, the step running marked
    /// so (and said in a toast when the dialog is closed); else Connect to
    /// the server runs until this computer connects.
    pub(crate) fn pdm_job_ran(&mut self, r: Result<(), cad_words::Text>) {
        match r {
            Err(e) => {
                self.pdm_updating_stopped();
                self.pdm.server_job.fail(&e);
                if !self.pdm.server_job.open {
                    let title = self.pdm.server_job.kind.failed();
                    self.pdm.server_job.told = self.pdm_alert(
                        title,
                        Some(e),
                        vec![(
                            words::SHOW_PROGRESS.into(),
                            "pdm.server_job",
                            json!({ "what": "open" }),
                        )],
                    );
                }
            }
            Ok(()) => self.pdm.server_job.begin(Step::Connect, None),
        }
    }

    /// Every tick: Connect to the server ends once this computer is
    /// connected, or fails when it has not within `CONNECT_WITHIN`; a
    /// recorded update's steps are played. True when what shows changed.
    pub(crate) fn pdm_job_tick(&mut self) -> bool {
        if self.pdm.server_job.recorded {
            return self.pdm_job_recorded_tick();
        }
        let u = &self.pdm.server_job;
        // failed on its time limit, and connected since
        if matches!(u.state(Step::Connect), Some(StepState::Failed(_)))
            && self.pdm.link == Link::Online
        {
            self.pdm_job_connected();
            return true;
        }
        let Some(StepState::Running { since }) = u.state(Step::Connect) else {
            return false;
        };
        let since = *since;
        if self.pdm.link == Link::Online {
            self.pdm_job_connected();
            return true;
        }
        // started, and it answered as another API: out of date, said now
        // (its link is this start's, never one from before it)
        let other_api = u.to.as_ref().is_some_and(|(_, n)| *n != PROTOCOL);
        let mismatch = matches!(self.pdm.link, Link::Mismatch { .. });
        if since.elapsed() < CONNECT_WITHIN && !(other_api && mismatch) {
            return false;
        }
        let why: cad_words::Text = match &self.pdm.link {
            Link::Mismatch { .. } => self
                .pdm_mismatch_words()
                .map(|m| m.title)
                .unwrap_or_else(|| words::THE_SERVER_SPEAKS_ANOTHER_VERSION.into()),
            Link::Offline { why, .. } if why.ends_with(".") => why.clone(),
            Link::Offline { why, .. } => cad_words::app::sentence(why.clone()),
            Link::SignedOut => words::THIS_COMPUTER_WAS_SIGNED_OUT_OF.into(),
            _ => words::this_computer_did_not_connect_within(&CONNECT_WITHIN.as_secs()),
        };
        self.pdm_job_ran(Err(why));
        true
    }

    /// Connect to the server done, and with it the job: said in a toast
    /// when the dialog is closed, which then starts afresh next time.
    fn pdm_job_connected(&mut self) {
        let u = &mut self.pdm.server_job;
        u.connected();
        // the failure's toast, if it was said, is not true any more
        if let Some(id) = u.told.take() {
            self.toasts.retain(|t| t.id != id);
        }
        let u = &mut self.pdm.server_job;
        if u.to.is_none() {
            u.to = self.pdm.server_said.clone();
        }
        if u.open {
            return;
        }
        let kind = u.kind;
        let detail = (kind != Kind::Start)
            .then(|| {
                u.to.as_ref()
                    .map(|(v, n)| crate::pdm_version::both(v, Some(*n)))
            })
            .flatten();
        self.pdm.server_job = ServerJob::default();
        self.toast(true, kind.done(), detail, None);
    }

    /// `pdm.server_job {"what": "open" | "close" | "go" | "retry"}`: the
    /// dialog shown again (Show Progress), closed (the job carries on; one
    /// ended starts afresh next time), what it asked answered, or run again
    /// (the local server's update from the step that failed).
    pub(crate) fn pdm_job_command(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        match args.get("what").and_then(Value::as_str).unwrap_or("open") {
            "open" => {
                if !self.pdm.server_job.begun() {
                    return Err(words::THERE_IS_NO_PROGRESS_TO_SHOW.into());
                }
                self.pdm.server_job.open = true;
                Ok(())
            }
            "close" => {
                let u = &mut self.pdm.server_job;
                u.open = false;
                u.error = None;
                if !u.running() {
                    *u = ServerJob::default();
                }
                Ok(())
            }
            "go" if self.pdm.server_job.asking => {
                self.pdm_start_remote_update();
                Ok(())
            }
            "retry" => {
                let kind = self.pdm.server_job.kind;
                if self.pdm.server_job.recorded {
                    return self.pdm_job_recorded(kind, false);
                }
                if kind == Kind::Remote {
                    self.pdm_start_remote_update();
                    return Ok(());
                }
                if !self.pdm_local_is_container() {
                    return Err(words::NO_LOCAL_IMBREX_SERVER_IS_SET.into());
                }
                if kind == Kind::Start {
                    return self.pdm_start_server();
                }
                // run again from here, not from the link, which may read
                // Offline after a failed start: an Admin's alone still
                if !self.pdm.org_admin() {
                    return Err(words::ONLY_AN_ADMIN_CAN_UPDATE_THE.into());
                }
                self.pdm_update_server()
            }
            other => Err(words::pdm_server_job_nothing_to_other(&other)),
        }
    }

    /// `debug.pdm_here {"update" | "start_server": "play" | "fail"}`
    /// (scripts): the dialog over a recorded update or start, nothing run.
    /// Its steps are played by the tick, a step each `RECORDED_PACE`, never
    /// as a job, so a script's screenshot (which waits for Imbrex's jobs)
    /// can show one running; "fail" fails it at Start the server, and Retry
    /// goes on from there.
    pub(crate) fn pdm_job_recorded(
        &mut self,
        kind: Kind,
        fail: bool,
    ) -> Result<(), cad_words::Text> {
        // the tick runs only with Imbrex's worker
        self.here_worker()?;
        let u = &mut self.pdm.server_job;
        if u.recorded && u.kind == kind && u.failed().is_some() {
            u.again();
        } else {
            let from =
                (kind == Kind::Update).then(|| ("0.0.1".to_owned(), PROTOCOL.saturating_sub(1)));
            *u = ServerJob {
                recorded: true,
                ..ServerJob::new(kind, from)
            };
        }
        u.recorded_fail = fail;
        // a start plays the slow case: the engine opened first
        if kind == Kind::Start && u.state(Step::Engine).is_none() {
            u.begin(
                Step::Engine,
                Some(words::START_RANCHER_DESKTOP.text().into()),
            );
        } else if let Some(next) = u.next() {
            u.begin(next, None);
        }
        Ok(())
    }

    /// A recorded job's step played: the one running ends once it has
    /// run `RECORDED_PACE`, and the next begins.
    fn pdm_job_recorded_tick(&mut self) -> bool {
        let u = &mut self.pdm.server_job;
        let Some((step, since)) = u.steps.iter().find_map(|(s, _, st)| match st {
            StepState::Running { since } => Some((*s, *since)),
            _ => None,
        }) else {
            return false;
        };
        if since.elapsed() < RECORDED_PACE {
            return false;
        }
        match step {
            Step::Start if u.recorded_fail => {
                u.recorded_fail = false;
                self.pdm_job_ran(Err(words::THE_SERVER_DID_NOT_ANSWER_AT_2.into()));
            }
            Step::Connect => self.pdm_job_connected(),
            _ => {
                u.end(step);
                if step == Step::Start {
                    u.to = Some((cad_brand::VERSION.to_owned(), PROTOCOL));
                }
                if let Some(next) = u.next() {
                    u.begin(next, None);
                }
            }
        }
        true
    }
}
