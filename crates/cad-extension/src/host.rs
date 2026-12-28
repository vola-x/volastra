//! The extensions the app knows and their processes: found at
//! startup, started on a thread the first time one is needed, watched,
//! and reported on through [`Host::poll`], which the app calls from its
//! tick. Nothing here blocks: a start that hangs is the starting thread's
//! problem, a crash is a [`HostEvent::Stopped`].

use crate::connection::{Connection, Incoming};
use crate::manifest::Manifest;
use crate::process::{ExtensionProcess, StartError, StartOptions};
use cad_words::extension::host as words;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// After a crash the host starts an extension again by itself once in
/// this long; more often, the user asks (`Start again`).
pub const RESTART_EVERY: Duration = Duration::from_secs(60);

/// Where one extension is.
pub enum Status {
    Idle,
    Starting(crossbeam_channel::Receiver<Result<ExtensionProcess, StartError>>),
    Running(Box<ExtensionProcess>),
    /// It stopped or could not start; why, in plain words.
    Stopped(cad_words::Text),
}

pub struct Slot {
    pub manifest: Manifest,
    pub status: Status,
    /// When it was last started by the host after a crash.
    restarted: Option<Instant>,
    /// What the system or the extension itself said when it stopped or
    /// could not start (its last lines, the error): kept for a Details
    /// disclosure, never the words the user reads first.
    pub detail: Option<String>,
}

/// What [`Host::poll`] saw.
#[derive(Debug)]
pub enum HostEvent {
    Started(String),
    /// Could not start, or stopped; the extension's id and why.
    Stopped(String, cad_words::Text),
    /// A request or an event from it.
    Message(String, Incoming),
}

#[derive(Default)]
pub struct Host {
    pub slots: Vec<Slot>,
}

impl Host {
    /// The extensions in `dirs` (each an `extensions/` folder). Bad
    /// manifests are logged and left out.
    pub fn discover(dirs: &[PathBuf]) -> Self {
        let mut slots: Vec<Slot> = Vec::new();
        for m in crate::discovery::manifests(dirs) {
            if slots.iter().any(|s| s.manifest.id == m.id) {
                log::warn!("extension {} found twice; keeping the first", m.id);
                continue;
            }
            slots.push(Slot {
                manifest: m,
                status: Status::Idle,
                restarted: None,
                detail: None,
            });
        }
        Self { slots }
    }

    pub fn manifests(&self) -> impl Iterator<Item = &Manifest> {
        self.slots.iter().map(|s| &s.manifest)
    }

    pub fn manifest(&self, id: &str) -> Option<&Manifest> {
        self.slot(id).map(|s| &s.manifest)
    }

    fn slot(&self, id: &str) -> Option<&Slot> {
        self.slots.iter().find(|s| s.manifest.id == id)
    }

    fn slot_mut(&mut self, id: &str) -> Option<&mut Slot> {
        self.slots.iter_mut().find(|s| s.manifest.id == id)
    }

    /// Starts it unless it runs or is starting. `again`: also after it
    /// stopped (the user's Start again).
    pub fn ensure(&mut self, id: &str, options: &StartOptions, again: bool) {
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        match slot.status {
            Status::Running(_) | Status::Starting(_) => return,
            Status::Stopped(_) if !again => return,
            _ => {}
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let manifest = slot.manifest.clone();
        let options = options.clone();
        std::thread::Builder::new()
            .name(format!("extension-{id}-start"))
            .spawn(move || {
                let _ = tx.send(ExtensionProcess::start(&manifest, &options));
            })
            .expect("spawn extension start thread");
        slot.status = Status::Starting(rx);
    }

    /// The connection of a running extension.
    pub fn connection(&self, id: &str) -> Option<&Connection> {
        match &self.slot(id)?.status {
            Status::Running(p) => Some(&p.connection),
            _ => None,
        }
    }

    pub fn running(&self, id: &str) -> bool {
        self.connection(id).is_some()
    }

    pub fn starting(&self, id: &str) -> bool {
        matches!(self.slot(id).map(|s| &s.status), Some(Status::Starting(_)))
    }

    /// Why it stopped, if it did.
    pub fn stopped(&self, id: &str) -> Option<&cad_words::Text> {
        match &self.slot(id)?.status {
            Status::Stopped(why) => Some(why),
            _ => None,
        }
    }

    /// What the system or the extension said as it stopped, while it is
    /// stopped: for the Details under the plain words.
    pub fn stopped_detail(&self, id: &str) -> Option<&str> {
        let slot = self.slot(id)?;
        match slot.status {
            Status::Stopped(_) => slot.detail.as_deref(),
            _ => None,
        }
    }

    /// Requests sent to running extensions and not answered yet (the
    /// harness waits for them).
    pub fn in_flight(&self) -> usize {
        self.slots
            .iter()
            .map(|s| match &s.status {
                Status::Running(p) => p.connection.in_flight(),
                Status::Starting(_) => 1,
                _ => 0,
            })
            .sum()
    }

    /// Whether a running extension has sent what has not been polled yet
    /// (a view or a layer on its way to the screen).
    pub fn has_messages(&self) -> bool {
        self.slots.iter().any(|s| match &s.status {
            Status::Running(p) => !p.incoming.is_empty(),
            _ => false,
        })
    }

    /// Starts finished, messages that came, and stops. After a crash the
    /// host starts it again by itself once in [`RESTART_EVERY`]
    /// (`options` says how, per extension), reporting the stop either way.
    pub fn poll(&mut self, options: &dyn Fn(&str) -> StartOptions) -> Vec<HostEvent> {
        let mut out = Vec::new();
        let mut restart = Vec::new();
        for slot in &mut self.slots {
            let id = slot.manifest.id.clone();
            if let Status::Starting(rx) = &slot.status {
                match rx.try_recv() {
                    Ok(Ok(p)) => {
                        slot.status = Status::Running(Box::new(p));
                        out.push(HostEvent::Started(id.clone()));
                    }
                    Ok(Err(e)) => {
                        let why = match &e {
                            // its program is not here: what it needs and
                            // where to get it
                            StartError::Program(crate::manifest::ManifestRule::NotFound(p)) => {
                                slot.manifest.missing_words(p)
                            }
                            _ => words::name_could_not_start_start_again(&slot.manifest.name),
                        };
                        log::warn!("{} could not start: {e}", slot.manifest.name);
                        slot.detail = Some(e.to_string());
                        slot.status = Status::Stopped(why.clone());
                        out.push(HostEvent::Stopped(id.clone(), why));
                        continue;
                    }
                    Err(crossbeam_channel::TryRecvError::Empty) => continue,
                    Err(crossbeam_channel::TryRecvError::Disconnected) => {
                        let why = words::name_could_not_start(&slot.manifest.name);
                        slot.status = Status::Stopped(why.clone());
                        out.push(HostEvent::Stopped(id.clone(), why));
                        continue;
                    }
                }
            }
            let Status::Running(p) = &slot.status else {
                continue;
            };
            let mut closed = None;
            while let Ok(m) = p.incoming.try_recv() {
                match m {
                    Incoming::Closed(reason) => {
                        closed = Some(reason);
                        break;
                    }
                    m => out.push(HostEvent::Message(id.clone(), m)),
                }
            }
            if let Some(reason) = closed {
                // its last words reach the tail a moment after it closes
                std::thread::sleep(Duration::from_millis(30));
                let words = p.last_words();
                let why = words::name_stopped_unexpectedly_what_is_saved(&slot.manifest.name);
                log::warn!(
                    "{} ({reason}); its last lines:\n{}",
                    why.english(),
                    words.join("\n")
                );
                slot.detail = Some(if words.is_empty() {
                    reason
                } else {
                    words.join("\n")
                });
                slot.status = Status::Stopped(why.clone());
                out.push(HostEvent::Stopped(id.clone(), why));
                let recent = slot.restarted.is_some_and(|t| t.elapsed() < RESTART_EVERY);
                if !recent {
                    slot.restarted = Some(Instant::now());
                    restart.push(id);
                }
            }
        }
        for id in restart {
            self.ensure(&id, &options(&id), true);
        }
        out
    }

    /// Starts a running extension again (what the user told it in
    /// Settings changed: it reads its environment once). The old process
    /// is let go on a thread of its own, so its grace to exit never holds
    /// the window; one not running starts with `options` when next needed.
    pub fn restart(&mut self, id: &str, options: &StartOptions) {
        let Some(slot) = self.slot_mut(id) else {
            return;
        };
        if !matches!(slot.status, Status::Running(_)) {
            return;
        }
        if let Status::Running(p) = std::mem::replace(&mut slot.status, Status::Idle) {
            let _ = std::thread::Builder::new()
                .name(format!("extension-{id}-stop"))
                .spawn(move || p.stop(Duration::from_secs(1)));
        }
        self.ensure(id, options, true);
    }

    /// Kills one (tests: a crash).
    pub fn kill(&self, id: &str) {
        if let Some(Slot {
            status: Status::Running(p),
            ..
        }) = self.slot(id)
        {
            p.kill();
        }
    }

    /// Shuts every running extension down (quitting).
    pub fn stop_all(&mut self) {
        for slot in &mut self.slots {
            if let Status::Running(p) = &slot.status {
                p.stop(Duration::from_secs(1));
            }
            slot.status = Status::Idle;
        }
    }
}

/// `CAD_EXTENSIONS_DIR`, else the packaged app's `extensions/`, else
/// the repository's when running from the workspace.
pub fn default_dirs() -> Vec<PathBuf> {
    if let Some(dir) = std::env::var_os("CAD_EXTENSIONS_DIR") {
        return std::env::split_paths(&dir).collect();
    }
    if let Some(dir) = packaged_dir() {
        return vec![dir.join("extensions")];
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = manifest.join("../../extensions");
    vec![dir.canonicalize().unwrap_or(dir)]
}

/// Where a packaged app keeps what it runs (`scripts/release`): the
/// app bundle's `Contents/Resources` on macOS, the executable's own folder
/// elsewhere. The same rule as `cad_kernel::launcher::packaged_dir`,
/// which this crate does not depend on.
pub fn packaged_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let dir = if cfg!(target_os = "macos") {
        dir.parent()?.join("Resources")
    } else {
        dir.to_path_buf()
    };
    (dir.join("extensions").is_dir() && dir.join("NOTICES.txt").is_file()).then_some(dir)
}
