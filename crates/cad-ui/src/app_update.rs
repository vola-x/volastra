//! The app's side of its own updates: a release looked for and made ready off
//! the UI thread, the person told that it is, Quit with the update after it,
//! and the new version saying that it opened. Its dialog is `app_update_views`.
//! No GPUI.
//!
//! It is looked for as the app starts and once a day, and downloaded; nothing is
//! installed until the person says so. Two ways: Restart to Update, or a
//! setting that installs what is ready the next time the app starts, before it
//! opens ([`install_at_start`]), so that Quit stays a Quit.
//!
//! Restart to Update goes through Quit and never past it: `file.quit {"update":
//! true}` asks about unsaved work as any Quit does, and only when the app
//! goes ([`AppState::update_leaves`]) is the installer started. Every Quit
//! says anew whether the update goes in after it, so one cancelled leaves
//! nothing behind for the next.

use crate::app_state::AppState;
use crate::pdm_state::Link;
use crate::pdm_version::shown;
use cad_update::fetch::Stop;
use cad_update::install::{self, Came, Cannot, Outcome, Plan};
use cad_update::memory::Memory;
use cad_update::news::News;
use cad_update::{Offer, Source, Version, Why, stage, work};
use cad_words::ui::app_update as words;
use pdm_protocol::PROTOCOL;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub use cad_update::install::FLAG;

/// The first look, once the app has opened and its engine has started, and
/// each one after it.
const FIRST_LOOK: Duration = Duration::from_secs(15);
const NEXT_LOOK: Duration = Duration::from_secs(24 * 60 * 60);

/// Where the update is.
#[derive(Clone, Debug, Default)]
pub enum Stage {
    /// Not looked for yet, or a look nobody asked for came to nothing.
    #[default]
    None,
    Looking,
    /// This version is the newest.
    Newest,
    /// Downloading and checking `offer`: `had` bytes are here.
    Coming {
        offer: Offer,
        had: u64,
    },
    /// Downloaded and checked: Restart to Update is offered.
    Ready {
        offer: Offer,
    },
    /// Restart was asked: checked once more, then Quit.
    Checking {
        offer: Offer,
    },
    /// A newer release that this copy of the app cannot install itself.
    ByHand {
        offer: Offer,
        why: Cannot,
    },
    Failed {
        why: cad_words::Text,
        /// The release it was about, where the list was read.
        offer: Option<Offer>,
    },
}

/// What the thread at work sends.
enum Said {
    Offer(Option<Offer>),
    Had(u64),
    Ready(Plan),
    /// Ready, and other copies of the app that run from the folder the
    /// update replaces.
    Restart(Plan, Vec<u32>),
    Failed(Why),
}

#[derive(Default)]
pub struct Updates {
    /// The app's data folder; none for a script or a test, which touch
    /// nothing of the user's.
    root: Option<PathBuf>,
    pub stage: Stage,
    said: Option<mpsc::Receiver<Said>>,
    stop: Stop,
    /// What the installer is to do once the app ends.
    plan: Option<Plan>,
    /// The Quit under way installs it.
    pub(crate) after_quit: bool,
    /// The installer waits for this app to end.
    pub(crate) begun: bool,
    /// This version has said that it opened.
    opened: bool,
    /// It was opened by an update: the installer is asked for what came of
    /// it until then.
    awaited: Option<Instant>,
    /// The other copies of the app that kept the last restart from going on.
    pub others: Vec<u32>,
    /// Its dialog is open.
    pub open: bool,
    /// What's New, over its dialog where that is open too.
    pub news: Option<Showing>,
    /// The person asked for the look or the download under way: what came of it
    /// is said, whatever it is.
    asked: bool,
    /// When the list is asked next; none where this copy looks for nothing.
    next: Option<Instant>,
    /// The toast that says an update is ready.
    toast: Option<u64>,
    /// A script shows it, in a copy that looks for nothing (`debug.update`).
    shown: bool,
}

/// What's New as it shows.
pub struct Showing {
    pub news: News,
    /// It is the release offered, not the version that runs.
    pub offered: bool,
    /// Bug Fixes & Misc is unfolded.
    pub fixes: bool,
}

impl Stage {
    pub fn offer(&self) -> Option<&Offer> {
        match self {
            Stage::None | Stage::Looking | Stage::Newest => None,
            Stage::Coming { offer, .. }
            | Stage::Ready { offer }
            | Stage::Checking { offer }
            | Stage::ByHand { offer, .. } => Some(offer),
            Stage::Failed { offer, .. } => offer.as_ref(),
        }
    }
}

/// `FLAG <plan>`, the new version's program started by the old one: waits,
/// exchanges the two and opens the app. No window. The program's exit code.
pub fn install(plan: &Path) -> i32 {
    match install::install(plan) {
        Ok(o) => {
            log::info!("{} to {}: {:?} {}", o.from, o.to, o.came, o.why);
            0
        }
        Err(e) => {
            log::error!("the update was not installed: {e}");
            1
        }
    }
}

/// First thing as the app starts: heard by the installer that opened it,
/// when one did.
pub fn started() {
    if let Some(root) = crate::settings::support_dir() {
        install::started(&root);
    }
}

/// An update made ready earlier, installed as the app starts where the person
/// chose that: true when its installer waits for this process to end. Asked
/// before the app opens anything. `open`: the file it was started with.
pub(crate) fn install_at_start(open: Option<&Path>) -> bool {
    let Some(root) = crate::settings::support_dir() else {
        return false;
    };
    // the quick question first: there is none at nearly every start
    if Memory::read(&root).ready.is_none() || cad_kernel::launcher::packaged_dir().is_none() {
        return false;
    }
    let chosen = crate::settings::Settings::path()
        .map(|p| crate::settings::Settings::load_from(&p))
        .is_some_and(|l| {
            use crate::settings::Loaded;
            matches!(l, Loaded::Read(s) | Loaded::Partly { settings: s, .. } if s.install_updates)
        });
    // an invitation's link is as good as a password: never written in a plan
    if !chosen || crate::pdm_join::link_waits() {
        return false;
    }
    let Some(app) = std::env::current_exe()
        .ok()
        .and_then(|exe| install::installed(&exe).ok())
    else {
        return false;
    };
    let Some(mut plan) = work::waiting(&root, &app) else {
        return false;
    };
    if !others(&app).is_empty() {
        return false;
    }
    let later = crate::single_instance::take_files();
    plan.open = open.map(Path::to_owned).into_iter().chain(later).collect();
    Memory::change(&root, |m| m.tried = Some(plan.to.clone()));
    match install::begin(&root, &plan) {
        Ok(()) => {
            log::info!("starting again to install {}", plan.to);
            true
        }
        Err(why) => {
            log::error!("updates: the installer did not start: {why}");
            // opened here after all
            for file in plan.open.into_iter().filter(|f| Some(f.as_path()) != open) {
                crate::single_instance::open_later(file);
            }
            false
        }
    }
}

/// A failure as a person reads it.
fn said_of(why: &Why) -> cad_words::Text {
    match why {
        Why::Offline { .. } => words::CHECK_YOUR_INTERNET_CONNECTION.into(),
        Why::CutOff { .. } => words::THE_DOWNLOAD_STOPPED.into(),
        Why::NotOurs(_) | Why::Unpack(_) => words::THE_DOWNLOAD_IS_DAMAGED.into(),
        Why::NoRoom => words::NOT_ENOUGH_SPACE.into(),
        Why::NewerFormat(_) => words::THIS_VERSION_IS_TOO_OLD.into(),
        _ => words::TRY_AGAIN_LATER.into(),
    }
}

/// Why this copy does not install the new version itself, and what to do.
pub fn by_hand(why: Cannot) -> cad_words::Msg {
    match why {
        Cannot::Translocated => words::MOVE_VOLASTRA_TO_APPLICATIONS,
        Cannot::NotWritable => words::THIS_ACCOUNT_CANNOT_CHANGE_THE_FOLDER,
        Cannot::NotInstalled => words::THIS_COPY_CANNOT_UPDATE_ITSELF,
    }
}

impl AppState {
    /// The app's data folder is `root`: what came of the last update is read,
    /// older downloads go, and newer releases are looked for.
    pub(crate) fn update_root(&mut self, root: PathBuf) {
        self.updates.root = Some(root);
        self.update_outcome();
        if self.update_looks() {
            self.updates.next = Some(Instant::now() + FIRST_LOOK);
        }
    }

    /// Whether this copy of the app looks for updates: a release, or a debug
    /// build given a list on this computer. Never one run from its source.
    fn update_looks(&self) -> bool {
        if self.updates.shown {
            return true;
        }
        self.updates.root.is_some()
            && (cad_kernel::launcher::packaged_dir().is_some()
                || (cfg!(debug_assertions) && std::env::var_os("CAD_UPDATES").is_some()))
    }

    /// Reads what came of the last update, once it is there, and says it.
    fn update_outcome(&mut self) -> bool {
        let Some(root) = self.updates.root.clone() else {
            return false;
        };
        let outcome = install::outcome(&root);
        if let Some(o) = &outcome {
            log::info!("update {} to {}: {:?} {}", o.from, o.to, o.came, o.why);
            self.update_came(o);
            Memory::change(&root, |m| {
                let offer = m.ready.take();
                match o.came {
                    Came::Installed => m.news = offer.map(|o| o.news),
                    Came::PutBack => m.put_back = Some(o.to.clone()),
                    _ => {}
                }
            });
        } else if self.updates.awaited.is_some() {
            return false;
        }
        // the version before is kept there until this one has opened
        if stage::updates(&root).is_dir() && !install::under_way(&root) {
            let this = Version::this();
            std::thread::spawn(move || {
                stage::tidy(&root, |v| this.as_ref().is_some_and(|this| v > this));
                install::kept::forget(&stage::updates(&root));
            });
        }
        outcome.is_some()
    }

    /// Says what came of an update.
    fn update_came(&mut self, o: &Outcome) {
        let (from, to) = (shown(&o.from.to_string()), shown(&o.to.to_string()));
        if o.came == Came::Installed {
            self.toast(true, words::volastra_was_updated_to(&to), None, None);
            if let Some(t) = self.toasts.last_mut() {
                t.actions = vec![(words::WHATS_NEW.into(), "app.whats_new", json!({}))];
            }
            return;
        }
        let detail = match o.came {
            Came::PutBack => words::the_new_version_did_not_open(&to, &from),
            _ => words::the_new_version_could_not_be_installed(&from),
        };
        self.update_trouble(detail, Some(o.why.clone()));
    }

    /// An update that failed, where the person did not stay to see it.
    fn update_trouble(&mut self, detail: cad_words::Text, raw: Option<String>) {
        let again = (
            words::CHECK_FOR_UPDATES.into(),
            "app.check_updates",
            json!({}),
        );
        let id = self.pdm_alert(words::VOLASTRA_WAS_NOT_UPDATED, Some(detail), vec![again]);
        if let Some(t) = self.toasts.iter_mut().find(|t| Some(t.id) == id) {
            t.raw = raw.filter(|r| !r.is_empty());
        }
    }

    /// Takes what the thread at work sent; says that the app has opened once
    /// its engine answers. Whether anything changed.
    pub(crate) fn update_tick(&mut self) -> bool {
        if !self.updates.opened && self.kernel_status.running() {
            self.update_opened();
        }
        let mut changed = false;
        if let Some(until) = self.updates.awaited
            && let Some(root) = &self.updates.root
        {
            let over = Instant::now() > until;
            if over || !install::under_way(root) {
                changed = self.update_outcome();
                if over || changed {
                    self.updates.awaited = None;
                }
            }
        }
        if self.updates.next.is_some_and(|at| Instant::now() > at) {
            self.updates.next = Some(Instant::now() + NEXT_LOOK);
            if self.settings.check_updates
                && matches!(
                    self.updates.stage,
                    Stage::None | Stage::Newest | Stage::Failed { .. }
                )
            {
                self.update_look(false);
            }
        }
        while let Some(said) = &self.updates.said {
            match said.try_recv() {
                Ok(said) => self.update_said(said),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.updates.said = None;
                    // its thread ended without saying what came of it
                    if matches!(
                        self.updates.stage,
                        Stage::Looking | Stage::Coming { .. } | Stage::Checking { .. }
                    ) {
                        self.update_failed(words::TRY_AGAIN_LATER.into(), String::new());
                    }
                }
            }
            changed = true;
        }
        changed
    }

    /// This version works: the installer keeps it. Said on a Quit too,
    /// which is no failure of the version's.
    pub(crate) fn update_opened(&mut self) {
        if !std::mem::replace(&mut self.updates.opened, true)
            && let Some(root) = &self.updates.root
        {
            if install::under_way(root) {
                self.updates.awaited = Some(Instant::now() + Duration::from_secs(5));
            }
            install::opened(root);
        }
    }

    fn update_said(&mut self, said: Said) {
        let stage = std::mem::take(&mut self.updates.stage);
        self.updates.stage = match (said, stage) {
            (Said::Offer(None), _) => {
                log::info!("updates: this is the newest version");
                Stage::Newest
            }
            (Said::Offer(Some(offer)), _) => {
                let to = offer.release.version.clone();
                log::info!("updates: {to} is out");
                // it did not open here once: only for someone who asks
                let put_back = self
                    .updates
                    .root
                    .as_ref()
                    .and_then(|r| Memory::read(r).put_back);
                if !self.updates.asked && put_back == Some(to) {
                    return;
                }
                self.update_fetch(offer);
                return;
            }
            (Said::Had(had), Stage::Coming { offer, .. }) => Stage::Coming { offer, had },
            (Said::Ready(plan), Stage::Coming { offer, .. }) => {
                log::info!("updates: {} is ready to install", plan.to);
                self.updates.plan = Some(plan);
                self.updates.stage = Stage::Ready { offer };
                self.update_notice();
                return;
            }
            (Said::Restart(plan, others), Stage::Checking { offer }) => {
                self.updates.plan = Some(plan);
                self.updates.stage = Stage::Ready { offer };
                self.update_quit(others);
                return;
            }
            (Said::Failed(why), stage) => {
                self.updates.stage = stage;
                self.update_failed(said_of(&why), why.to_string());
                return;
            }
            (_, stage) => stage,
        };
    }

    /// The look, the download or the last check failed. Said in the dialog to
    /// someone who asked, and otherwise only in the log: the next look is
    /// tomorrow's.
    fn update_failed(&mut self, why: cad_words::Text, raw: String) {
        log::warn!("updates: {raw}");
        let offer = self.updates.stage.offer().cloned();
        let restarting = matches!(self.updates.stage, Stage::Checking { .. });
        self.updates.plan = None;
        self.updates.stage = if self.updates.asked || restarting {
            Stage::Failed { why, offer }
        } else {
            Stage::None
        };
    }

    /// Says that an update is ready, unless its dialog says so already.
    fn update_notice(&mut self) {
        let Some(offer) = self.updates.stage.offer() else {
            return;
        };
        if self.updates.open {
            return;
        }
        let version = shown(&offer.release.version.to_string());
        let notes = (
            words::WHATS_NEW.into(),
            "app.whats_new",
            json!({ "offered": true }),
        );
        let (title, detail, action) = match &self.updates.stage {
            Stage::Ready { offer } => (
                words::volastra_is_ready_to_install(&version),
                if offer.stops_sync {
                    words::INSTALLING_IT_DISABLES_SYNC
                } else {
                    words::RESTART_WHEN_IT_SUITS_YOU
                },
                (words::RESTART_TO_UPDATE.into(), "app.update", json!({})),
            ),
            Stage::ByHand { why, .. } => (
                words::volastra_is_available(&version),
                by_hand(*why),
                match why {
                    // moved, it updates itself: nothing to download
                    Cannot::Translocated => notes.clone(),
                    _ => (
                        words::DOWNLOAD.into(),
                        "app.update_ui",
                        json!({ "what": "page" }),
                    ),
                },
            ),
            _ => return,
        };
        let stays = matches!(self.updates.stage, Stage::Ready { .. });
        self.toast(true, title, Some(detail.into()), None);
        if let Some(t) = self.toasts.last_mut() {
            t.stays = stays;
            t.actions = if stays {
                vec![action, notes]
            } else {
                vec![action]
            };
            self.updates.toast = Some(t.id);
        }
    }

    fn update_toast_gone(&mut self) {
        if let Some(id) = self.updates.toast.take() {
            self.toasts.retain(|t| t.id != id);
        }
    }

    /// Quits with the update after it, unless another copy of the app runs
    /// from the folder it replaces.
    fn update_quit(&mut self, others: Vec<u32>) {
        self.updates.others = others;
        if !self.updates.others.is_empty() {
            log::warn!(
                "updates: not installed while others are open: {:?}",
                self.updates.others
            );
            self.updates.open = true;
            return;
        }
        // Quit's own questions come where it was
        self.updates.open = false;
        self.run("file.quit", json!({ "update": true }));
    }

    /// Asks the list whether there is a newer release, and downloads it.
    /// `asked`: by the person, who is told what came of it.
    fn update_look(&mut self, asked: bool) {
        let (Some(source), Some(root)) = (Source::here(), self.updates.root.clone()) else {
            return;
        };
        self.updates.asked = asked;
        // the API its Imbrex server speaks, once the server has said
        let server = match self.pdm.link {
            Link::Mismatch { server } => server,
            Link::Online => Some(PROTOCOL),
            _ => None,
        };
        self.updates.stage = Stage::Looking;
        self.update_work(move |say| {
            let _ = say.send(match work::look(&source, &root, PROTOCOL, server) {
                Ok(offer) => Said::Offer(offer),
                Err(why) => Said::Failed(why),
            });
        });
    }

    fn update_fetch(&mut self, offer: Offer) {
        let (root, app) = match self.update_place() {
            Ok(place) => place,
            Err(why) => {
                self.updates.stage = Stage::ByHand { offer, why };
                self.update_notice();
                return;
            }
        };
        self.updates.stage = Stage::Coming {
            offer: offer.clone(),
            had: 0,
        };
        self.updates.stop = Stop::default();
        let stop = self.updates.stop.clone();
        self.update_work(move |say| {
            // a hundredth at a time: every piece of it would wake the window
            let step = (offer.file.size / 100).max(1);
            let mut told = 0;
            let had = say.clone();
            let moved = move |n: u64| {
                if n >= told + step {
                    told = n;
                    let _ = had.send(Said::Had(n));
                }
            };
            let _ = say.send(match work::ready(&offer, &root, &app, &stop, moved) {
                Ok(plan) => Said::Ready(plan),
                Err(why) => Said::Failed(why),
            });
        });
    }

    /// Restart to Update: the download is checked once more, as it may be
    /// days old, and the app quits as Quit does.
    fn update_restart(&mut self) {
        let Stage::Ready { offer } = &self.updates.stage else {
            return;
        };
        let (root, app) = match self.update_place() {
            Ok(place) => place,
            Err(why) => {
                let offer = offer.clone();
                self.updates.stage = Stage::ByHand { offer, why };
                self.updates.open = true;
                return;
            }
        };
        let offer = offer.clone();
        self.updates.stage = Stage::Checking {
            offer: offer.clone(),
        };
        self.updates.others.clear();
        self.updates.news = None;
        self.update_toast_gone();
        // it takes a moment, and says so
        self.updates.open = true;
        self.update_work(move |say| {
            let _ = say.send(
                match work::ready(&offer, &root, &app, &Stop::default(), |_| {}) {
                    Ok(plan) => {
                        let others = others(&plan.installed);
                        Said::Restart(plan, others)
                    }
                    Err(why) => Said::Failed(why),
                },
            );
        });
    }

    /// The app's data folder, and the installed app when this is one that
    /// can be replaced.
    fn update_place(&self) -> Result<(PathBuf, PathBuf), Cannot> {
        let root = self.updates.root.clone().ok_or(Cannot::NotInstalled)?;
        let exe = std::env::current_exe().map_err(|_| Cannot::NotInstalled)?;
        install::installed(&exe)
            .map(|app| (root, app))
            .inspect_err(|why| {
                log::warn!("updates: {} cannot be replaced: {why:?}", exe.display());
            })
    }

    fn update_work(&mut self, work: impl FnOnce(mpsc::Sender<Said>) + Send + 'static) {
        let (say, said) = mpsc::channel();
        self.updates.said = Some(said);
        std::thread::spawn(move || work(say));
    }

    /// The app may quit now ([`AppState::take_quit`]): the installer is
    /// started when this Quit is for the update. False when it could not be:
    /// the app stays open, on the version it has.
    pub(crate) fn update_leaves(&mut self) -> bool {
        if !std::mem::take(&mut self.updates.after_quit) {
            return true;
        }
        let (Some(root), Some(plan)) = (&self.updates.root, &self.updates.plan) else {
            return true;
        };
        match install::begin(root, plan) {
            Ok(()) => {
                log::info!("quitting to install {}", plan.to);
                self.updates.begun = true;
                true
            }
            Err(why) => {
                self.updates.plan = None;
                self.updates.stage = Stage::None;
                let from = shown(cad_brand::VERSION);
                self.update_trouble(
                    words::the_new_version_could_not_be_installed(&from),
                    Some(why.to_string()),
                );
                false
            }
        }
    }

    /// Whether a Quit asked with `update` has one to install after it.
    pub(crate) fn update_can_follow(&self) -> bool {
        self.updates.plan.is_some()
    }

    /// The commands of the app's own updates.
    pub(crate) fn update_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        Some(match id {
            "app.check_updates" => self.update_check(),
            "app.update" => match self.updates.stage {
                Stage::Ready { .. } => {
                    self.update_restart();
                    Ok(())
                }
                Stage::Checking { .. } => Ok(()),
                _ => Err(words::NO_UPDATE_IS_READY.into()),
            },
            "app.whats_new" => {
                self.update_news(args.get("offered").and_then(Value::as_bool) == Some(true));
                Ok(())
            }
            "app.update_ui" => {
                match args.get("what").and_then(Value::as_str).unwrap_or_default() {
                    "close" => match self.updates.news.take() {
                        Some(_) => {}
                        None => self.updates.open = false,
                    },
                    "retry" => return Some(self.update_check()),
                    "fixes" => {
                        if let Some(n) = &mut self.updates.news {
                            n.fixes = !n.fixes;
                        }
                    }
                    "page" => self.update_page(),
                    _ => {}
                }
                Ok(())
            }
            _ => return None,
        })
    }

    /// Why this copy does not look for updates, where it does not.
    pub fn update_refused(&self) -> Option<cad_words::Msg> {
        (!self.update_looks()).then_some(words::ONLY_AN_INSTALLED_COPY)
    }

    /// Check for Updates…: its dialog, and the list asked unless what it shows
    /// is under way or ready already.
    fn update_check(&mut self) -> Result<(), cad_words::Text> {
        if let Some(why) = self.update_refused() {
            return Err(why.into());
        }
        self.updates.open = true;
        self.updates.news = None;
        self.updates.asked = true;
        self.updates.others.clear();
        self.update_toast_gone();
        if matches!(
            self.updates.stage,
            Stage::None | Stage::Newest | Stage::Failed { .. } | Stage::ByHand { .. }
        ) {
            self.update_look(true);
        }
        Ok(())
    }

    /// What's New: in the release `offered`, or in this version. Where nothing
    /// is known of it, as in one installed by hand that has not looked for
    /// updates yet, the web page opens instead.
    fn update_news(&mut self, offered: bool) {
        let news = if offered {
            self.updates.stage.offer().map(|o| o.news.clone())
        } else {
            let kept = self.updates.root.as_deref().map(Memory::read);
            kept.and_then(|m| m.news)
                .filter(|n| Version::this().is_some_and(|this| n.to == this))
        };
        match news.filter(|n| !n.notes.is_empty()) {
            Some(news) => self.update_show(news, offered),
            None => self.update_page(),
        }
    }

    fn update_show(&mut self, news: News, offered: bool) {
        // folded, unless there is nothing else to read
        let fixes = news.notes.features.is_empty() && news.notes.minor.is_empty();
        self.updates.news = Some(Showing {
            news,
            offered,
            fixes,
        });
    }

    /// The web page of the release What's New shows, or else of the one
    /// offered, to download it from; the page of them all where there is none.
    fn update_page(&mut self) {
        let shown = self.updates.news.as_ref().map(|n| &n.news.to);
        let offered = || self.updates.stage.offer().map(|o| &o.release.version);
        let url = match shown.or_else(offered) {
            Some(version) => cad_update::list::page_of(version),
            None => format!("{}/releases", cad_brand::SOURCE),
        };
        if self.files.native {
            self.files
                .dialogs
                .push(crate::files::FileDialog::OpenUrl { url });
        }
    }

    /// Esc closes its dialog, whose work goes on; Enter is its main button.
    pub(crate) fn update_key(&mut self, key: &str) -> bool {
        if let Some(n) = &self.updates.news {
            let goes = n.offered && matches!(self.updates.stage, Stage::Ready { .. });
            match key {
                "enter" if goes => self.run("app.update", Value::Null),
                "enter" | "escape" => self.updates.news = None,
                _ => {}
            }
            return true;
        }
        if !self.updates.open {
            return false;
        }
        match (key, &self.updates.stage) {
            ("escape", _)
            | (
                "enter",
                Stage::Newest
                | Stage::ByHand {
                    why: Cannot::Translocated,
                    ..
                },
            ) => self.updates.open = false,
            ("enter", Stage::Ready { .. }) => self.run("app.update", Value::Null),
            ("enter", Stage::ByHand { .. }) => {
                self.run("app.update_ui", json!({ "what": "page" }));
            }
            ("enter", Stage::Failed { .. }) => {
                self.run("app.update_ui", json!({ "what": "retry" }));
            }
            _ => {}
        }
        true
    }

    /// `debug.update`: `{"look": true}` asks the list of `Source::here` (a
    /// debug build's from the environment, on this computer alone) and
    /// downloads what it offers, into `"root"` where a script has no folder; `{"root", "staged", "installed", "from",
    /// "to"}` quits to install the app at `staged`, no list or download asked
    /// for; `{"stage": …, "open"?, "stops_sync"?, "had"?}` shows a stage with a
    /// made-up release, nothing asked for or done; `{"came": …}` says what came
    /// of one; `{"root"}` alone starts with that data folder, as the app does;
    /// `{"news": {"from", "to", "notes"}, "offered"?}` shows What's New.
    pub(crate) fn debug_update(&mut self, args: &Value) {
        let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
        let text = |k: &str| args.get(k).and_then(Value::as_str);
        let version = |k: &str| text(k).and_then(Version::parse);
        if flag("look") {
            if let Some(root) = text("root") {
                self.updates.root = Some(root.into());
            }
            self.update_look(true);
        } else if let Some(came) = args.get("came") {
            let outcome = json!({ "from": "0.1.1-beta", "to": "0.1.2-beta", "came": came });
            if let Ok(o) = serde_json::from_value(outcome) {
                self.update_came(&o);
            }
        } else if let Some(news) = args.get("news") {
            if let Ok(news) = serde_json::from_value(news.clone()) {
                self.update_show(news, flag("offered"));
            }
        } else if let Some(stage) = text("stage") {
            let offer = made_up(flag("stops_sync"));
            self.updates.shown = true;
            self.updates.open = flag("open");
            self.updates.others.clear();
            self.update_toast_gone();
            self.updates.stage = match (stage, offer) {
                ("looking", _) => Stage::Looking,
                ("newest", _) => Stage::Newest,
                ("coming", Some(offer)) => Stage::Coming {
                    offer,
                    had: args.get("had").and_then(Value::as_u64).unwrap_or(0),
                },
                ("ready", Some(offer)) => Stage::Ready { offer },
                ("others", Some(offer)) => {
                    self.updates.others = vec![1];
                    Stage::Ready { offer }
                }
                ("checking", Some(offer)) => Stage::Checking { offer },
                ("moved", Some(offer)) => Stage::ByHand {
                    offer,
                    why: Cannot::Translocated,
                },
                ("failed", offer) => Stage::Failed {
                    why: words::CHECK_YOUR_INTERNET_CONNECTION.into(),
                    offer: offer.filter(|_| flag("offer")),
                },
                _ => Stage::None,
            };
            self.update_notice();
        } else if let (Some(root), Some(staged), Some(installed), Some(from), Some(to)) = (
            text("root"),
            text("staged"),
            text("installed"),
            version("from"),
            version("to"),
        ) {
            self.updates.root = Some(root.into());
            self.updates.plan = Some(Plan {
                ends: std::process::id(),
                installed: installed.into(),
                staged: staged.into(),
                from,
                to,
                open: Vec::new(),
            });
            self.update_quit(others(Path::new(installed)));
        } else if let Some(root) = text("root") {
            self.update_root(root.into());
        }
    }
}

/// A release for a script to show.
fn made_up(stops_sync: bool) -> Option<Offer> {
    let file = json!({ "url": "https://example.com/", "size": 104_981_769, "sha256": "" });
    serde_json::from_value(json!({
        "release": {
            "version": "0.1.2-beta", "api": PROTOCOL, "engine": 1, "files": {},
        },
        "file": file,
        "stops_sync": stops_sync,
        "news": { "from": cad_brand::VERSION, "to": "0.1.2-beta", "notes": {} },
    }))
    .ok()
}

/// The other copies of the app open from the folder `installed`: replaced
/// under them, they would start the new version's engine and helpers. Its
/// programs without a window are not counted: the release outputs helper and
/// the command line.
#[cfg(unix)]
fn others(installed: &Path) -> Vec<u32> {
    let Ok(out) = std::process::Command::new("/bin/ps")
        .args(["-axww", "-o", "pid=,args="])
        .output()
    else {
        return Vec::new();
    };
    let whole = installed
        .canonicalize()
        .unwrap_or_else(|_| installed.into());
    let no_window = ["--outputs", cad_script::cli::FLAG];
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.trim().split_once(' '))
        .filter(|(_, args)| !args.split(' ').any(|a| no_window.contains(&a)))
        .filter_map(|(pid, _)| pid.parse().ok())
        .filter(|pid| *pid != std::process::id())
        .filter(|pid| {
            crate::pdm_others::program(*pid)
                .is_some_and(|exe| crate::pdm_others::is_cad(&exe) && exe.starts_with(&whole))
        })
        .collect()
}

/// Windows keeps to one app at a time (`single_instance`).
#[cfg(not(unix))]
fn others(_: &Path) -> Vec<u32> {
    Vec::new()
}
