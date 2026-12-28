//! Set Up on This Computer: the compose a cloud server runs, run in
//! whichever Docker-compatible engine is installed here
//! (`pdm_cloud::here`), then the account made and this computer signed in,
//! as Set Up in the Cloud does.
//!
//! The engine is looked for as the dialog opens, and again every few
//! seconds while there is none: installed and stopped, its Your turn starts
//! it; refusing this account, it says what lets the account in; not
//! installed, to get Rancher Desktop.
//!
//! The server's image: `PDM_SERVER_IMAGE`, else in a debug build the
//! newest built here (`scripts/server-image.sh`). A release waits for the
//! published image, and says so on Set Up.
//!
//! Scripts and tests never touch a container by themselves:
//! `debug.pdm_here` lets a script use the engine (`real`) or a
//! recorded one (`record`).

use crate::app_state::AppState;
use crate::pdm_link::{Server, http};
use crate::pdm_state::{Check, say};
use crate::pdm_worker::Apply;
use cad_brand::PDM;
use cad_words::ui::pdm_here as words;
use futures::FutureExt as _;
use pdm_cloud::StepKind;
use pdm_cloud::engine::{Allow, How, Start};
use pdm_cloud::here::{self, Engine, Found, Install};
use pdm_cloud::run::{Build, StepState};
use pdm_protocol::{HelloOrg, SignIn};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The dialog's fields, in `pdm.view.texts`, in Tab's order.
pub const ORG: &str = "here.org";
pub const NAME: &str = "here.name";
pub const EMAIL: &str = "here.email";
pub const PASSWORD: &str = "here.password";
pub const FIELDS: &[&str] = &[ORG, NAME, EMAIL, PASSWORD];
/// This computer's address on its network, while Computers on This
/// Network is chosen: after the others in Tab's order.
pub const ADDRESS: &str = "here.address";
/// The address a scripted run fills in, never the machine's own.
const SCRIPTED_ADDRESS: &str = "192.168.1.20";

/// Where Get Rancher Desktop goes: its page, in the browser.
const RANCHER: &str = "https://rancherdesktop.io/";
/// How often the engine is looked for while there is none.
const LOOK_EVERY: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct HereSetup {
    pub open: bool,
    /// The engine as last found; none until the first look ends.
    pub engine: Option<Found>,
    pub looking: bool,
    pub looked: Option<Instant>,
    pub error: Option<cad_words::Text>,
    /// The build as it stands, shared with the run; Set up's page once
    /// there is one.
    pub build: Option<Arc<Mutex<Build>>>,
    /// Signed in to it: the organisation, for Imbrex is running.
    pub ready: Option<String>,
    /// The address it was set up at, which Imbrex is running gives the
    /// other computers when they can connect.
    pub address: Option<String>,
    /// The scripts': the engine found is this one, and Set Up plays a
    /// recorded build.
    pub record: Option<Found>,
    /// The scripts': Set Up uses the engine, in this folder.
    pub real: Option<PathBuf>,
    /// The scripts': the next recorded build fails at Start the server.
    pub fail_once: bool,
    /// Start Imbrex running: what it is doing ("Starting Docker
    /// Desktop…"), for the banner while it waits.
    pub starting: Option<cad_words::Text>,
    /// The scripts': Start Imbrex may start the engine, as the app does (the
    /// harness never does by itself).
    pub open_engine: bool,
    /// Your turn's start of the engine, running: a service's waits for its
    /// password, and a second click would ask for it twice.
    pub engine_starting: bool,
    /// Why that start failed, shown in Your turn.
    pub engine_error: Option<cad_words::Text>,
    /// Computers on This Network chosen: the server reached at this
    /// computer's address on its network, by this computer too
    /// (`here::Reach`).
    pub network: bool,
    /// Start, Stop, Update or Delete running, as the sentence another says
    /// while it waits for it.
    pub busy: Option<cad_words::Msg>,
}

impl HereSetup {
    /// A copy of the build to draw.
    pub fn build(&self) -> Option<Build> {
        self.build
            .as_ref()
            .map(|b| b.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    /// Whether a step runs: the window redraws its time.
    pub fn building(&self) -> bool {
        self.build().is_some_and(|b| {
            b.steps
                .iter()
                .any(|(_, st)| matches!(st, StepState::Running { .. }))
        })
    }

    /// The engine, when one answers.
    pub fn ready_engine(&self) -> Option<&Engine> {
        match &self.engine {
            Some(Found::Ready(e)) => Some(e),
            _ => None,
        }
    }
}

/// What pdm-cloud says (the container engine's state, a server's
/// start and stop), shown as it is: its sentences are English until it
/// sends ids.
pub(crate) fn cloud_said(said: impl Into<String>) -> cad_words::Text {
    cad_words::Text::verbatim(said.into())
}

/// The install's folder: in the app's own folder (the database and the
/// files are in the engine's volumes; the folder holds the compose).
fn install_folder() -> Option<PathBuf> {
    crate::settings::support_dir().map(|d| d.join(concat!(cad_brand::pdm_id!(), "-server")))
}

/// The server's image as given, if it is: `PDM_SERVER_IMAGE`.
pub(crate) fn image_given() -> Option<String> {
    std::env::var("PDM_SERVER_IMAGE")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

impl AppState {
    /// Why Set Up waits, while it does.
    pub fn here_waits(&self) -> Option<cad_words::Text> {
        let h = &self.pdm.here;
        match &h.engine {
            None => return Some(words::LOOKING_FOR_A_CONTAINER_ENGINE_FOR.into()),
            Some(Found::Missing) => return Some(words::REQUIRES_RANCHER_DESKTOP.into()),
            Some(found) => {
                if let Some(must) = found.must() {
                    return Some(cloud_said(must.trim_end_matches('.')));
                }
            }
        }
        // a recorded build needs no image
        if h.record.is_none() && image_given().is_none() && !cfg!(debug_assertions) {
            return Some(words::WAITS_FOR_THE_IMBREX_SERVERS_IMAGE.into());
        }
        None
    }

    /// The build runs on Imbrex's worker, started alone: Imbrex is turned
    /// on once this computer is signed in (as Set Up in the Cloud).
    pub(crate) fn here_worker(&mut self) -> Result<(), cad_words::Text> {
        if self.pdm.worker.is_some() {
            return Ok(());
        }
        if self.pdm.debug_no_start {
            return Err(crate::pdm_state::COULD_NOT_START.into());
        }
        match crate::pdm_worker::PdmWorker::new() {
            Ok(w) => {
                self.pdm.worker = Some(w);
                Ok(())
            }
            Err(e) => {
                log::warn!("{PDM}'s worker did not start: {e}");
                Err(crate::pdm_state::COULD_NOT_START.into())
            }
        }
    }

    /// Looks for the engine, off the UI thread.
    fn here_look(&mut self) {
        let h = &mut self.pdm.here;
        if let Some(found) = h.record.clone() {
            h.engine = Some(found);
            h.looked = Some(Instant::now());
            return;
        }
        if h.looking {
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm.here.looking = true;
        let home = std::env::var_os("HOME").map(PathBuf::from);
        w.spawn_any(move |_| {
            async move {
                let found = tokio::task::spawn_blocking(move || here::find(home.as_deref()))
                    .await
                    .unwrap_or(Found::Missing);
                Box::new(move |s: &mut AppState| {
                    let h = &mut s.pdm.here;
                    h.looking = false;
                    h.looked = Some(Instant::now());
                    // what it said as it did not start is over once it is
                    // no longer stopped
                    if !matches!(found, Found::Stopped { .. }) {
                        h.engine_error = None;
                    }
                    h.engine = Some(found);
                }) as Apply
            }
            .boxed()
        });
    }

    /// Every tick: the engine looked for again while the dialog waits for
    /// one.
    pub(crate) fn pdm_here_tick(&mut self) {
        let h = &self.pdm.here;
        let waiting = h.open
            && h.build.is_none()
            && !h.looking
            && !matches!(h.engine, Some(Found::Ready(_)))
            && h.looked.is_none_or(|t| t.elapsed() >= LOOK_EVERY);
        if waiting {
            self.here_look();
        }
    }

    /// `pdm.set_up {"what": …}`: open, close (or cancel), go, retry,
    /// back (a failed build to the form), reach (`"value"`: `"this"` or
    /// `"network"`, which computers can connect),
    /// open_imbrex, get_engine (Rancher Desktop's page), start_engine (its
    /// application opened, or its service started), look.
    pub(crate) fn pdm_here(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let what = args.get("what").and_then(Value::as_str).unwrap_or("open");
        self.pdm_commit_field();
        match what {
            "open" => {
                if self.pdm.token.is_some() && self.pdm.me.is_some() {
                    let org = self
                        .pdm
                        .org_name()
                        .unwrap_or(words::AN_ORGANISATION.text())
                        .to_owned();
                    return Err(words::signed_in_to_org_sign_out(&org));
                }
                self.here_worker()?;
                self.settings_commit();
                self.settings_view = None;
                // one finished while the dialog was closed: begun afresh
                if self.pdm.here.ready.is_some() {
                    self.here_close();
                }
                let h = &mut self.pdm.here;
                h.open = true;
                h.error = None;
                if h.build.is_none() {
                    h.engine = None;
                    h.looked = None;
                }
                // an install made before keeps who can connect: Set Up
                // over it writes the form's choice, and This computer only
                // would cut the other computers off
                if self.pdm.here.build.is_none()
                    && let Some(folder) = self.here_folder()
                    && Install::is_made(&folder)
                    && let here::Reach::Network(host) = Install::new(folder).reach()
                {
                    self.pdm.here.network = true;
                    self.pdm.view.texts.insert(ADDRESS.into(), host);
                }
                let email = self.pdm.email.clone();
                let texts = &mut self.pdm.view.texts;
                if !email.trim().is_empty() {
                    texts.entry(EMAIL.into()).or_insert(email);
                }
                // the machine's own name only where nobody scripts it
                if !self.fixed_clock && !cfg!(test) {
                    let name = crate::pdm_local::full_name();
                    if !name.is_empty() {
                        self.pdm.view.texts.entry(NAME.into()).or_insert(name);
                    }
                }
                self.here_look();
                if self.pdm.here.build.is_none() {
                    self.run("pdm.edit", json!({ "key": ORG }));
                }
                Ok(())
            }
            "close" | "cancel" => {
                self.here_close();
                Ok(())
            }
            "reach" => {
                if self.pdm.here.build.is_some() {
                    return Err(words::IT_IS_BEING_SET_UP_BACK.into());
                }
                let network = match args.get("value").and_then(Value::as_str) {
                    Some("network") => true,
                    Some("this") => false,
                    _ => return Err(words::PDM_SET_UP_REACH_THIS_OR.into()),
                };
                self.pdm.here.network = network;
                self.pdm.here.error = None;
                // this computer's address on the network, found once, to
                // change if it is not the one
                if network && self.pdm.view.text(ADDRESS).trim().is_empty() {
                    let found = if self.fixed_clock || cfg!(test) {
                        Some(SCRIPTED_ADDRESS.to_owned())
                    } else {
                        here::network_address()
                    };
                    if let Some(a) = found {
                        self.pdm.view.texts.insert(ADDRESS.into(), a);
                    }
                }
                Ok(())
            }
            "go" | "retry" => self.here_go(what == "retry"),
            // a build that failed, back to the form: its password typed
            // again (a sign-in to an install made before refused it), the
            // steps done not done again
            "back" => {
                let h = &mut self.pdm.here;
                if h.building() {
                    return Err(words::IT_IS_BEING_SET_UP_WAIT.into());
                }
                h.build = None;
                h.error = None;
                self.pdm.view.texts.remove(PASSWORD);
                self.run("pdm.edit", json!({ "key": PASSWORD }));
                Ok(())
            }
            "open_imbrex" => {
                self.here_close();
                self.pdm_show_tab(None);
                Ok(())
            }
            "look" => {
                self.pdm.here.looked = None;
                self.here_look();
                Ok(())
            }
            "get_engine" => {
                self.files.dialogs.push(crate::files::FileDialog::OpenUrl {
                    url: RANCHER.to_owned(),
                });
                Ok(())
            }
            "start_engine" => {
                let h = &mut self.pdm.here;
                let Some(Found::Stopped {
                    start: Some(start), ..
                }) = h.engine.clone()
                else {
                    return Err(words::START_YOUR_CONTAINER_ENGINE_THEN_TRY.into());
                };
                // the user's own engine, never under the harness
                if !self.clipboard_writes || h.engine_starting {
                    return Ok(());
                }
                self.here_worker()?;
                let Some(w) = self.pdm.worker.as_mut() else {
                    return Err(crate::pdm_state::TURN_ON.into());
                };
                self.pdm.here.engine_starting = true;
                self.pdm.here.engine_error = None;
                w.spawn_any(move |_| {
                    async move {
                        let r =
                            tokio::task::spawn_blocking(move || start.run().map_err(cloud_said))
                                .await
                                .unwrap_or_else(|_| Err(words::IT_STOPPED_UNEXPECTEDLY.into()));
                        Box::new(move |s: &mut AppState| {
                            let h = &mut s.pdm.here;
                            h.engine_starting = false;
                            h.engine_error = r.err();
                            // looked for again at once
                            h.looked = None;
                        }) as Apply
                    }
                    .boxed()
                });
                Ok(())
            }
            other => Err(words::pdm_set_up_nothing_to_other(&other)),
        }
    }

    /// Closes the dialog: a build that runs carries on; done or never
    /// begun, it starts afresh next time.
    fn here_close(&mut self) {
        let h = &mut self.pdm.here;
        h.open = false;
        let begun = h.build.is_some() && h.ready.is_none();
        if !begun {
            // the scripts' choices, and a start under way, stay
            let (record, real, open_engine, starting, engine_starting, busy) = (
                h.record.take(),
                h.real.take(),
                h.open_engine,
                h.starting.take(),
                h.engine_starting,
                h.busy,
            );
            *h = HereSetup {
                record,
                real,
                open_engine,
                starting,
                engine_starting,
                busy,
                ..HereSetup::default()
            };
            for k in FIELDS.iter().chain([&ADDRESS]) {
                self.pdm.view.texts.remove(*k);
            }
        }
        if self
            .pdm
            .view
            .field
            .as_ref()
            .is_some_and(|f| f.key.starts_with("here."))
        {
            self.pdm.view.field = None;
        }
    }

    /// What stops Set Up, if anything.
    /// What the form still needs before Set Up can run, if anything: the
    /// button waits, greyed and saying it, until it is typed.
    pub(crate) fn here_refused(&self) -> Option<cad_words::Text> {
        let t = |k: &str| self.pdm.view.text(k).trim().to_owned();
        if t(ORG).is_empty() {
            return Some(words::NAME_THE_ORGANISATION_A_TEAM_A.into());
        }
        if t(NAME).is_empty() {
            return Some(words::TYPE_YOUR_NAME_FOR_YOUR_ACCOUNT.into());
        }
        if !t(EMAIL).contains('@') {
            return Some(words::TYPE_YOUR_EMAIL_YOU_SIGN_IN.into());
        }
        if self.pdm.view.text(PASSWORD).chars().count() < 8 {
            return Some(words::CHOOSE_A_PASSWORD_OF_AT_LEAST.into());
        }
        if self.pdm.here.network && self.here_reach().is_none() {
            return Some(words::type_this_computers_address_on_your(
                &SCRIPTED_ADDRESS,
            ));
        }
        None
    }

    /// Which computers can connect, as the form says; none when Computers
    /// on This Network is chosen and its address is not one.
    fn here_reach(&self) -> Option<here::Reach> {
        if self.pdm.here.network {
            here::Reach::network(self.pdm.view.text(ADDRESS))
        } else {
            Some(here::Reach::ThisComputer)
        }
    }

    /// The install's folder: a script's own, never the app's under the
    /// harness; none without a home folder.
    fn here_folder(&self) -> Option<PathBuf> {
        match (&self.pdm.here.real, self.fixed_clock) {
            (Some(f), _) => Some(f.clone()),
            // scripted runs never touch the app's own folder
            (None, true) => Some(std::env::temp_dir().join("cad-visual/imbrex-here")),
            (None, false) => install_folder(),
        }
    }

    /// Set Up's fields in Tab's order: the address last, while it shows.
    pub(crate) fn here_fields(&self) -> Vec<&'static str> {
        let mut order = FIELDS.to_vec();
        if self.pdm.here.network {
            order.push(ADDRESS);
        }
        order
    }

    /// Set Up, or Retry: the run from where the build stands.
    fn here_go(&mut self, retry: bool) -> Result<(), cad_words::Text> {
        let h = &self.pdm.here;
        if h.building() {
            return Err(words::IT_IS_BEING_SET_UP_WAIT.into());
        }
        if h.ready.is_some() {
            return Ok(());
        }
        let retry = retry || h.build.is_some();
        if !retry && let Some(why) = self.here_refused() {
            self.pdm.here.error = Some(why);
            return Ok(());
        }
        if let Some(why) = self.here_waits() {
            self.pdm.here.error = Some(cad_words::app::sentence(why));
            return Ok(());
        }
        self.here_worker()?;
        let recorded = self.pdm.here.record.is_some();
        let fail = std::mem::take(&mut self.pdm.here.fail_once);
        let engine = self.pdm.here.ready_engine().cloned();
        let folder = self.here_folder().ok_or(cad_words::Text::from(
            words::THIS_COMPUTER_HAS_NO_HOME_FOLDER,
        ))?;
        let install = Install::new(folder.clone());
        let Some(reach) = self.here_reach() else {
            return Err(words::type_this_computers_address_on_your(
                &SCRIPTED_ADDRESS,
            ));
        };
        let port = if Install::is_made(&folder) {
            install.port().unwrap_or_else(|| here::free_port(7380))
        } else {
            here::free_port(7380)
        };
        let address = reach.address(port);
        let build = match &self.pdm.here.build {
            Some(b) if retry => {
                let mut g = b.lock().unwrap_or_else(|e| e.into_inner());
                for (_, st) in g.steps.iter_mut() {
                    if matches!(st, StepState::Failed(_)) {
                        *st = StepState::Waiting;
                    }
                }
                drop(g);
                b.clone()
            }
            _ => Arc::new(Mutex::new(Build::here())),
        };
        self.pdm.here.build = Some(build.clone());
        self.pdm.here.error = None;
        let org = self.pdm.view.text(ORG).trim().to_owned();
        let name = self.pdm.view.text(NAME).trim().to_owned();
        let email = self.pdm.view.text(EMAIL).trim().to_owned();
        let password = self.pdm.view.text(PASSWORD).to_owned();
        let device = if self.fixed_clock {
            words::VOLASTRA_SCRIPTED.english().to_owned()
        } else {
            crate::pdm_state::device_name()
        };
        let engine_name = engine.as_ref().map(|e| e.name.clone()).unwrap_or_default();
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.spawn_any(move |_| {
            async move {
                let set = |k: StepKind, st: StepState| {
                    build.lock().unwrap_or_else(|e| e.into_inner()).set(k, st)
                };
                let done = |k: StepKind| build.lock().unwrap_or_else(|e| e.into_inner()).done(k);
                let nothing = || Box::new(|_: &mut AppState| {}) as Apply;
                // Download Imbrex and the compose started
                let started = match (&engine, recorded) {
                    (_, true) => here::run_recorded(build.clone(), 1.5, fail).await,
                    (Some(e), false) => {
                        let image = match image_given() {
                            Some(i) => Ok(i),
                            None => {
                                let e = e.clone();
                                tokio::task::spawn_blocking(move || {
                                    e.newest_local(cad_brand::SERVER_PROGRAM)
                                })
                                .await
                                .ok()
                                .flatten()
                                .ok_or_else(|| {
                                    words::NO_IMBREX_SERVER_IMAGE_IS_HERE.text().to_owned()
                                })
                            }
                        };
                        match image {
                            Ok(image) => {
                                here::run(
                                    e.clone(),
                                    install.clone(),
                                    image,
                                    port,
                                    reach,
                                    build.clone(),
                                )
                                .await
                            }
                            Err(why) => {
                                set(StepKind::Download, StepState::Failed(why.clone()));
                                Err(why)
                            }
                        }
                    }
                    (None, false) => Err(words::NO_CONTAINER_ENGINE_ANSWERS.text().into()),
                };
                if started.is_err() {
                    return nothing();
                }
                // Start the server: once it answers
                let server = match Server::parse(&address) {
                    Ok(s) => s,
                    Err(e) => {
                        set(StepKind::Start, StepState::Failed(e.to_string()));
                        return nothing();
                    }
                };
                let since = Instant::now();
                let hello = if recorded {
                    None
                } else {
                    let until = Instant::now() + Duration::from_secs(180);
                    loop {
                        match http::hello(&server).await {
                            Ok(h) => break Some(h),
                            Err(_) if Instant::now() < until => {
                                tokio::time::sleep(Duration::from_millis(500)).await
                            }
                            Err(_) => {
                                set(
                                    StepKind::Start,
                                    StepState::Failed(
                                        words::the_server_did_not_answer_at(&address).to_string(),
                                    ),
                                );
                                return nothing();
                            }
                        }
                    }
                };
                if !done(StepKind::Start) {
                    set(
                        StepKind::Start,
                        StepState::Done {
                            took: since.elapsed(),
                        },
                    );
                }
                // Make your account: with the setup secret init made, or,
                // the install made before, its account signs in
                let since = Instant::now();
                set(StepKind::Account, StepState::Running { since });
                let session = match &hello {
                    None => {
                        tokio::time::sleep(Duration::from_millis(600)).await;
                        Ok(None)
                    }
                    Some(h) if h.set_up => http::sign_in(
                        &server,
                        &SignIn {
                            email: email.clone(),
                            password,
                            device_name: device,
                        },
                    )
                    .await
                    .map(Some),
                    Some(_) => http::setup(
                        &server,
                        &pdm_protocol::Setup {
                            org_name: org.clone(),
                            email: email.clone(),
                            name,
                            password,
                            device_name: device,
                            store_location: String::new(),
                            secret: install.setup_secret(),
                        },
                    )
                    .await
                    .map(Some),
                };
                let session = match session {
                    Ok(s) => {
                        set(
                            StepKind::Account,
                            StepState::Done {
                                took: since.elapsed(),
                            },
                        );
                        s
                    }
                    Err(e) => {
                        set(
                            StepKind::Account,
                            StepState::Failed(say(&e).render().into_owned()),
                        );
                        return nothing();
                    }
                };
                let said = hello.map(|h| (h.server_version, h.protocol));
                Box::new(move |s: &mut AppState| {
                    let since = Instant::now();
                    if let Some(session) = session {
                        let org = session.me.org.clone();
                        let st = &mut s.settings.pdm;
                        st.local_address = address.clone();
                        st.server = address.clone();
                        st.local = folder.display().to_string();
                        st.local_engine = engine_name;
                        st.store = String::new();
                        s.pdm.check = Check::Found {
                            org: Some(org.name.clone()),
                            ms: 0,
                        };
                        s.pdm.hello = Some(HelloOrg {
                            name: org.name,
                            store_location: org.store_location,
                            id: Some(org.id),
                        });
                        s.pdm.server_said = said;
                        s.pdm.sign_in_error = None;
                        s.pdm.email = email.clone();
                        s.pdm_keep_session(session, email);
                        // Imbrex on, at the new server, signed in
                        if s.settings.pdm.enabled {
                            s.pdm_connect();
                        } else {
                            s.settings.pdm.enabled = true;
                            s.save_settings();
                            let _ = s.pdm_start();
                        }
                    }
                    if let Some(b) = &s.pdm.here.build {
                        b.lock().unwrap_or_else(|e| e.into_inner()).set(
                            StepKind::SignIn,
                            StepState::Done {
                                took: since.elapsed(),
                            },
                        );
                    }
                    s.pdm.here.ready = Some(org);
                    s.pdm.here.address = Some(address);
                    s.pdm.view.texts.remove(PASSWORD);
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    /// `debug.pdm_here` (scripts): `{"record": "missing" | "stopped" |
    /// "service" | "refused" | "log_in" | "refused_windows" | "ready"}` makes
    /// the engine found that one ("service" is Linux's, stopped; "refused"
    /// and "log_in" are Linux's too) and Set Up play a recorded build;
    /// `{"start_error": "…"}` shows its start as failed, saying that;
    /// `{"fail": true}` makes that build fail at Start the server;
    /// `{"open_engine": true}` lets Start Imbrex start the engine, as the app
    /// does;
    /// `{"real": "<folder>"}` makes Set Up use the engine, in that folder (a
    /// throwaway one); `{"update" | "start_server": "play" | "fail"}` shows
    /// Update Server's or Start Imbrex's dialog over a recorded one
    /// (`pdm_job_recorded`).
    pub(crate) fn harness_here(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if let Some(r) = args.get("record").and_then(Value::as_str) {
            // products' names, never translated, as `pdm_cloud::engine`
            // finds them; `MacApp`'s is the application the system opens
            let engine = Engine {
                docker: PathBuf::from("/usr/local/bin/docker"),
                context: None,
                name: "Docker Desktop".into(),
                compose: None,
            };
            self.pdm.here.record = Some(match r {
                "missing" => Found::Missing,
                "stopped" => Found::Stopped {
                    name: "Docker Desktop".into(),
                    start: Some(Start {
                        product: "Docker Desktop".into(),
                        how: How::MacApp("Docker".into()),
                    }),
                },
                "service" => Found::Stopped {
                    name: "Docker".into(),
                    start: Some(Start {
                        product: "Docker".into(),
                        how: How::Service {
                            unit: "docker.service",
                            own: false,
                        },
                    }),
                },
                "refused" => Found::Refused {
                    name: "Docker".into(),
                    allow: Allow::Join {
                        group: "docker".into(),
                    },
                },
                "log_in" => Found::Refused {
                    name: "Docker".into(),
                    allow: Allow::LogIn,
                },
                "refused_windows" => Found::Refused {
                    name: "Docker Desktop".into(),
                    allow: Allow::Windows,
                },
                _ => Found::Ready(engine),
            });
            self.pdm.here.looked = None;
            self.here_look();
        }
        if let Some(e) = args.get("start_error").and_then(Value::as_str) {
            // the harness's, as the engine would say it
            self.pdm.here.engine_error = Some(cloud_said(e));
        }
        if args.get("fail").and_then(Value::as_bool) == Some(true) {
            self.pdm.here.fail_once = true;
        }
        if let Some(o) = args.get("open_engine").and_then(Value::as_bool) {
            self.pdm.here.open_engine = o;
        }
        if let Some(f) = args.get("real").and_then(Value::as_str) {
            self.pdm.here.real = Some(PathBuf::from(f));
            self.pdm.here.record = None;
        }
        // the server job's dialog over a recorded update or start
        use crate::pdm_server_job::Kind;
        for (key, kind) in [("update", Kind::Update), ("start_server", Kind::Start)] {
            if let Some(u) = args.get(key).and_then(Value::as_str) {
                return self.pdm_job_recorded(kind, u == "fail");
            }
        }
        Ok(())
    }
}

/// Stop, Start, Update and Delete Server for the install Set Up on This
/// Computer made (`pdm_local` and `pdm_ways` ask here first).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Start,
    Stop,
    Update,
}

impl AppState {
    /// Whether the local server is one Set Up on This Computer made: a
    /// container install (never the harness's own, never one an older
    /// build ran without a container engine).
    pub(crate) fn pdm_local_is_container(&self) -> bool {
        let local = self.settings.pdm.local.trim();
        !local.is_empty() && Install::is_made(std::path::Path::new(local))
    }

    /// Why Update Server waits for the container install, before it is
    /// pressed: a release with no image given has none to update to until
    /// it is published. A debug build updates to the newest image built
    /// here, which only the engine can say, so it says after the press.
    pub(crate) fn here_update_waits(&self) -> Option<String> {
        (!cfg!(debug_assertions) && image_given().is_none() && self.pdm_local_is_container())
            .then(|| words::WAITS_FOR_THE_IMBREX_SERVERS_IMAGE.text().to_owned())
    }

    /// Starts, stops or updates the container install, off the UI thread;
    /// what the server says after is checked as ever. An update is given
    /// what is `left` of it and tells Update Server's dialog each step
    /// (`pdm_server_job`).
    pub(crate) fn pdm_here_server(
        &mut self,
        op: Op,
        left: Option<crate::pdm_server_job::Left>,
    ) -> Result<(), cad_words::Text> {
        let install = Install::new(self.settings.pdm.local.trim());
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let address = crate::pdm_state::server_url(&self.settings.pdm.server);
        // the engine started for Start Imbrex: the user's own, never by the
        // harness unless a script asks
        let may_open = self.clipboard_writes || self.pdm.here.open_engine;
        if self.pdm.worker.is_none() {
            return Err(crate::pdm_state::TURN_ON.into());
        }
        // one at a time: a Stop during a Start would otherwise do nothing
        // and say it was done, and a Start during a Stop run beside it
        if let Some(why) = self.pdm.here.busy {
            return Err(why.into());
        }
        // the engine it was set up in: one answering now may be another
        let expected = self.settings.pdm.local_engine.trim().to_owned();
        self.pdm.here.busy = Some(match op {
            Op::Start => words::WAIT_FOR_THE_LOCAL_IMBREX_SERVER,
            Op::Stop => words::WAIT_FOR_THE_LOCAL_IMBREX_SERVER_2,
            Op::Update => words::WAIT_FOR_THE_LOCAL_IMBREX_SERVER_3,
        });
        if op == Op::Stop {
            self.pdm.check = Check::None;
        } else {
            self.pdm.here.starting = Some(if op == Op::Update {
                words::UPDATING_IMBREX.into()
            } else {
                words::STARTING_IMBREX.into()
            });
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.spawn_any(move |progress| {
            async move {
                let blocking = |f: Box<dyn FnOnce() -> Result<(), cad_words::Text> + Send>| async move {
                    tokio::task::spawn_blocking(f)
                        .await
                        .unwrap_or_else(|_| Err(words::IT_STOPPED_UNEXPECTEDLY.into()))
                };
                // the engine: started first when it is installed and stopped, and this
                // app can (Start Imbrex is one click)
                let (h, want) = (home.clone(), expected.clone());
                let found =
                    tokio::task::spawn_blocking(move || here::find_as(h.as_deref(), Some(&want)))
                        .await
                        .unwrap_or(Found::Missing);
                let elsewhere = |name: &str| !expected.is_empty() && name != expected;
                let engine = match found {
                    // the engine it was set up in is not here at all:
                    // nothing of it runs, so there is nothing to stop
                    Found::Ready(e) if elsewhere(&e.name) && op == Op::Stop => Ok(None),
                    Found::Ready(e) if elsewhere(&e.name) => {
                        Err(words::this_server_runs_in_expected_start(&expected))
                    }
                    Found::Ready(e) => Ok(Some(e)),
                    // no engine running: nothing to stop
                    Found::Stopped { .. } | Found::Missing if op == Op::Stop => Ok(None),
                    Found::Refused { name, .. } if elsewhere(&name) && op == Op::Stop => Ok(None),
                    Found::Stopped { name, .. } | Found::Refused { name, .. }
                        if elsewhere(&name) =>
                    {
                        Err(words::this_server_runs_in_expected_start(&expected))
                    }
                    // it may run: nothing here can tell, or stop it
                    Found::Refused { name, allow } => Err(cloud_said(allow.sentence(&name))),
                    Found::Stopped {
                        start: Some(start), ..
                    } if may_open => {
                        let product = start.product.clone();
                        let shown = words::starting_product(&product);
                        let title = words::start_product(&product).to_string();
                        progress.say(move |s: &mut AppState| {
                            s.pdm.here.starting = Some(shown);
                            // its row in the job's dialog (Stop has none)
                            s.pdm
                                .server_job
                                .begin(crate::pdm_server_job::Step::Engine, Some(title));
                        });
                        let (h, want) = (home.clone(), expected.clone());
                        tokio::task::spawn_blocking(move || {
                            // a service is up as this returns, or says why not
                            start.run().map_err(cloud_said)?;
                            // an application takes a minute or two to start it
                            let until = std::time::Instant::now() + Duration::from_secs(240);
                            loop {
                                match here::find_as(h.as_deref(), Some(&want)) {
                                    Found::Ready(e) => break Ok(Some(e)),
                                    Found::Refused { name, allow } => {
                                        break Err(cloud_said(allow.sentence(&name)));
                                    }
                                    _ if std::time::Instant::now() < until => {}
                                    _ => {
                                        break Err(words::product_did_not_start_within_4(&product));
                                    }
                                }
                                std::thread::sleep(Duration::from_secs(3));
                            }
                        })
                        .await
                        .unwrap_or_else(|_| Err(words::IT_STOPPED_UNEXPECTEDLY.into()))
                    }
                    Found::Stopped { name, .. } => Err(words::name_must_be_started_first(&name)),
                    Found::Missing => Err(words::NO_CONTAINER_ENGINE_IS_INSTALLED_IMBREX.into()),
                };
                let r = match engine {
                    Err(e) => Err(e),
                    Ok(None) => Ok(()),
                    // Update Server: its steps, each told to its dialog
                    Ok(Some(engine)) if op == Op::Update => {
                        let left = left.unwrap_or_default();
                        crate::pdm_server_job::run(
                            engine,
                            install,
                            address.clone(),
                            left,
                            progress.clone(),
                        )
                        .await
                    }
                    // Start Imbrex: its step, told to its dialog
                    Ok(Some(engine)) if op == Op::Start => {
                        let shown = cad_words::Text::from(words::STARTING_IMBREX);
                        progress
                            .say(move |s: &mut AppState| s.pdm.here.starting = Some(shown));
                        crate::pdm_server_job::run_start(
                            engine,
                            install,
                            address.clone(),
                            progress.clone(),
                        )
                        .await
                    }
                    Ok(Some(engine)) => {
                        blocking(Box::new(move || here::stop(&engine, &install).map_err(cloud_said))).await
                    }
                };
                Box::new(move |s: &mut AppState| {
                    s.pdm.here.starting = None;
                    s.pdm.here.busy = None;
                    if op != Op::Stop {
                        // said in the job's dialog, or a toast
                        s.pdm_job_ran(r);
                    } else if let Err(e) = r {
                        s.pdm_say_failed(e);
                    }
                    s.pdm.check = Check::None;
                    let _ = s.pdm_check_server();
                    if op != Op::Stop {
                        s.pdm_connect();
                    }
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    /// Delete Server… for the container install: the compose and its
    /// volumes, then its files. `then` runs with what came of it.
    pub(crate) fn pdm_here_delete(
        &mut self,
        then: impl FnOnce(&mut AppState, Result<(), cad_words::Text>) + Send + 'static,
    ) -> Result<(), cad_words::Text> {
        let install = Install::new(self.settings.pdm.local.trim());
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let expected = self.settings.pdm.local_engine.trim().to_owned();
        // one at a time with Start, Stop and Update: a delete beside a
        // start would leave a server running that the app has forgotten
        if let Some(why) = self.pdm.here.busy {
            return Err(why.into());
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        self.pdm.here.busy = Some(words::WAIT_FOR_THE_LOCAL_IMBREX_SERVER_4);
        w.spawn_any(move |_| {
            async move {
                let r = tokio::task::spawn_blocking(move || {
                    match here::find_as(home.as_deref(), Some(&expected)) {
                        // another engine than the one it was set up in holds none
                        // of its data: deleting there would remove its settings
                        // and leave its database behind
                        Found::Ready(e) if !expected.is_empty() && e.name != expected => {
                            Err(words::this_server_runs_in_expected_start_2(&expected))
                        }
                        Found::Ready(e) => install.delete(&e).map_err(cloud_said),
                        Found::Stopped { name, .. } => {
                            Err(words::name_must_be_started_first_nothing(&name))
                        }
                        Found::Refused { name, allow } => {
                            Err(words::name_nothing_was_deleted(&allow.sentence(&name)))
                        }
                        Found::Missing => {
                            Err(words::NO_CONTAINER_ENGINE_IS_INSTALLED_NOTHING.into())
                        }
                    }
                })
                .await
                .unwrap_or_else(|_| Err(words::DELETING_THE_SERVER_FAILED.into()));
                Box::new(move |s: &mut AppState| {
                    s.pdm.here.busy = None;
                    then(s, r)
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }
}
