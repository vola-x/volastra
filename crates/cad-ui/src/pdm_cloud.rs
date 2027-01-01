//! Set Up on DigitalOcean…: the questions over the window, then the build, run
//! by `pdm_cloud` in the user's DigitalOcean account. A script runs a recorded
//! cloud instead (`debug.pdm_cloud {"record": true}`), and makes nothing there.
//!
//! The token is asked for last, when the choices say what it must allow, and
//! DigitalOcean is asked what it allows as soon as it is in its field, so that
//! nothing is billed by a build that cannot finish. The token and the password are kept in this process alone,
//! in the dialog's fields, and dropped as it closes; the password goes to
//! the new server alone, over TLS, as Set Up on This Computer sends it.

use crate::app_state::AppState;
use crate::pdm_link::{Server, http};
use crate::pdm_state::{device_name, say};
use crate::pdm_worker::Apply;
use cad_words::ui::pdm_cloud as words;
use futures::FutureExt as _;
use pdm_cloud::run::{Build, Given, StepState};
use pdm_cloud::{
    Address, Choices, CloudError, Database, Files, REGIONS, Recorded, StepKind, choices,
};
use pdm_protocol::{NewProject, Setup, methods::AddProject};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// The dialog's pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Server,
    Where,
    You,
    Token,
    Build,
}

impl Page {
    pub fn number(self) -> usize {
        match self {
            Page::Server => 1,
            Page::Where => 2,
            Page::You => 3,
            Page::Token => 4,
            Page::Build => 5,
        }
    }
}

/// What DigitalOcean says of the token in the field.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum TokenSays {
    /// Not asked: there is no whole token.
    #[default]
    Nothing,
    Asking,
    /// What it may do (`droplet:create`).
    Allows(Vec<String>),
    /// It is no token of an account.
    Refused,
    /// DigitalOcean could not be asked.
    Failed(cad_words::Text),
}

/// Where Open DigitalOcean goes: its API tokens page, which asks the user
/// to sign in first. A page in the user's browser, never a call from here.
const DIGITALOCEAN_TOKENS: &str = "https://cloud.digitalocean.com/account/api/tokens";

/// The dialog's text fields, in `pdm.view.texts`.
pub const TOKEN: &str = "cloud.token";
pub const DOMAIN: &str = "cloud.domain";
pub const ORG: &str = "cloud.org";
pub const NAME: &str = "cloud.name";
pub const EMAIL: &str = "cloud.email";
pub const PASSWORD: &str = "cloud.password";
pub const CONFIRM: &str = "cloud.confirm";
pub const PROJECT: &str = "cloud.project";
pub(crate) const FIELDS: &[&str] = &[TOKEN, DOMAIN, ORG, NAME, EMAIL, PASSWORD, CONFIRM, PROJECT];

#[derive(Default)]
pub struct CloudSetup {
    pub open: bool,
    pub page: Page,
    /// The token may delete what is made too, and is kept in the keychain for it.
    pub delete_later: bool,
    /// Open DigitalOcean was pressed: its step ticked.
    pub opened: bool,
    pub region: usize,
    /// The user adds the DNS record, wherever the domain is.
    pub own_dns: bool,
    pub files: Files,
    pub database: Database,
    pub error: Option<cad_words::Text>,
    /// The build as it stands, shared with the run.
    pub build: Option<Arc<Mutex<Build>>>,
    /// What it was built from.
    pub choices: Option<Choices>,
    /// The harness's: Build It runs the recorded cloud.
    pub record: bool,
    pub recorded: Option<Arc<Recorded>>,
    /// Signed in to the new server: the address.
    pub ready: Option<String>,
    /// This build's setup code, kept for every Retry: the server is made
    /// with it, and the account is made with it once the server answers.
    pub secret: Option<String>,
    /// Filled from a build the app was quit during (Settings'
    /// `cloud_resume`): Build It carries on with what it made.
    pub resumed: bool,
    /// Its token and setup code are being read from the keychain (which
    /// may ask to be unlocked): Build It waits for them.
    pub reading_keychain: bool,
    /// How near each region is, in milliseconds (`REGIONS`' order), once
    /// measured; empty before.
    pub timings: Vec<Option<u32>>,
    /// The regions are being measured.
    pub measuring: bool,
    /// The user picked a region: measuring no longer picks the nearest.
    pub region_picked: bool,
    pub token: TokenSays,
    /// The token that was asked about.
    pub(crate) asked: String,
    /// The harness's: this window may call DigitalOcean, and is billed.
    pub real: bool,
    /// The harness's: scopes the recorded cloud's token does not have.
    pub(crate) lacks: Vec<String>,
}

/// The recorded cloud's times (`REGIONS`' order).
const RECORDED_TIMES: [u32; 6] = [18, 24, 29, 92, 151, 178];

impl CloudSetup {
    /// The page's fields, in Tab's order.
    pub fn fields(&self) -> &'static [&'static str] {
        match self.page {
            Page::Where => &[DOMAIN],
            Page::You => &[ORG, NAME, EMAIL, PASSWORD, CONFIRM, PROJECT],
            Page::Token => &[TOKEN],
            Page::Server | Page::Build => &[],
        }
    }

    /// The region nearest, once measured.
    pub fn nearest(&self) -> Option<usize> {
        self.timings
            .iter()
            .enumerate()
            .filter_map(|(i, t)| t.map(|t| (i, t)))
            .min_by_key(|(_, t)| *t)
            .map(|(i, _)| i)
    }

    /// The regions in the order shown: nearest first once measured, those
    /// not reached last, else as listed.
    pub fn region_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..REGIONS.len()).collect();
        if !self.timings.is_empty() {
            order.sort_by_key(|&i| self.timings.get(i).copied().flatten().unwrap_or(u32::MAX));
        }
        order
    }
}

/// The keychain's names for what a cloud build keeps there: the token, when
/// it is to delete the server later, and the setup code until the account
/// is made.
pub(crate) const TOKEN_ACCOUNT: &str = "DigitalOcean API token";
pub(crate) const SECRET_ACCOUNT: &str = "Cloud server setup code";

/// Why `token` cannot be used for what it `needs` to do, if it cannot: `asked`
/// is the one DigitalOcean was asked about, and `says` what it said.
pub(crate) fn token_wrong(
    token: &str,
    asked: &str,
    says: &TokenSays,
    needs: &[choices::Scope],
) -> Option<cad_words::Text> {
    if !choices::whole_token(token) {
        return Some(words::PASTE_THE_WHOLE_TOKEN.into());
    }
    match says {
        _ if asked != token => Some(words::CHECKING_THE_TOKEN.into()),
        TokenSays::Nothing | TokenSays::Asking => Some(words::CHECKING_THE_TOKEN.into()),
        TokenSays::Refused => Some(words::DIGITALOCEAN_DOES_NOT_ACCEPT_THIS_TOKEN.into()),
        TokenSays::Failed(why) => Some(why.clone()),
        TokenSays::Allows(has) if !choices::allows_all(has, needs) => {
            Some(words::THE_TOKEN_IS_MISSING_SCOPES.into())
        }
        TokenSays::Allows(_) => None,
    }
}

impl CloudSetup {
    /// A copy of the build to draw.
    pub fn build(&self) -> Option<Build> {
        self.build
            .as_ref()
            .map(|b| b.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    /// Whether something is being made: the window redraws.
    pub fn building(&self) -> bool {
        self.build().is_some_and(|b| {
            b.steps
                .iter()
                .any(|(_, st)| matches!(st, StepState::Running { .. } | StepState::NeedsYou { .. }))
        })
    }
}

impl AppState {
    fn cloud_text(&self, key: &str) -> String {
        self.pdm.view.text(key).trim().to_owned()
    }

    /// The choices as the pages stand.
    pub fn cloud_choices(&self) -> Choices {
        let cs = &self.pdm.cloud;
        Choices {
            region: REGIONS[cs.region.min(REGIONS.len() - 1)],
            address: Address::Domain(self.cloud_text(DOMAIN)),
            own_dns: cs.own_dns,
            files: cs.files,
            database: cs.database,
            delete_later: cs.delete_later,
            org: self.cloud_text(ORG),
            name: self.cloud_text(NAME),
            email: self.cloud_text(EMAIL),
            first_project: self.cloud_text(PROJECT),
        }
    }

    /// What stops the page from going on, if anything: its button waits,
    /// greyed and saying it, until it is typed.
    pub(crate) fn cloud_refused(&self, page: Page) -> Option<cad_words::Text> {
        let t = |k| self.cloud_text(k);
        match page {
            Page::Where if t(DOMAIN).is_empty() => {
                Some(words::TYPE_THE_DOMAIN_PEOPLE_WILL_REACH.into())
            }
            Page::Where => choices::domain_refused(&t(DOMAIN)).map(Into::into),
            Page::Token if t(TOKEN).is_empty() => {
                Some(words::PASTE_YOUR_DIGITALOCEAN_API_TOKEN.into())
            }
            Page::Token => self.cloud_token_wrong(),
            Page::You if t(ORG).is_empty() => Some(words::NAME_YOUR_ORGANISATION.into()),
            Page::You if t(NAME).is_empty() => Some(words::TYPE_YOUR_NAME.into()),
            Page::You if !t(EMAIL).contains('@') => Some(words::TYPE_YOUR_EMAIL.into()),
            Page::You if self.pdm.view.text(PASSWORD).chars().count() < 8 => {
                Some(words::CHOOSE_A_PASSWORD_OF_AT_LEAST.into())
            }
            Page::You if self.pdm.view.text(PASSWORD) != self.pdm.view.text(CONFIRM) => {
                Some(words::THE_PASSWORDS_ARE_NOT_THE_SAME.into())
            }
            _ => None,
        }
    }

    /// Why the token that is typed cannot be built with, if it cannot.
    pub(crate) fn cloud_token_wrong(&self) -> Option<cad_words::Text> {
        let cs = &self.pdm.cloud;
        token_wrong(
            &self.cloud_text(TOKEN),
            &cs.asked,
            &cs.token,
            &choices::scopes(&self.cloud_choices()),
        )
    }

    /// Asks DigitalOcean what the token in the field may do, once for each token:
    /// as soon as it is pasted, or read from the keychain. On every tick while
    /// the dialog is open; whether anything changed.
    pub(crate) fn cloud_token_tick(&mut self) -> bool {
        let cs = &self.pdm.cloud;
        if !cs.open || cs.build.is_some() {
            return false;
        }
        let token = self.pdm.view.text(TOKEN).trim();
        if token == cs.asked {
            return false;
        }
        let token = token.to_owned();
        let cs = &mut self.pdm.cloud;
        cs.asked = token.clone();
        cs.error = None;
        self.pdm.cloud.token = self.cloud_ask(token, |s, token, says| {
            let cs = &mut s.pdm.cloud;
            // another may be pasted, or the dialog closed, meanwhile
            if cs.asked == token {
                cs.token = says;
            }
        });
        true
    }

    /// What the recorded cloud's token may do.
    pub(crate) fn cloud_recorded_scopes(&self) -> Vec<String> {
        pdm_cloud::cloud::RECORDED_SCOPES
            .iter()
            .map(|s| (*s).to_owned())
            .filter(|s| !self.pdm.cloud.lacks.contains(s))
            .collect()
    }

    /// Asks DigitalOcean what `token` may do, off the UI thread, and gives
    /// the answer to `then`; what to show until it comes.
    pub(crate) fn cloud_ask(
        &mut self,
        token: String,
        then: impl FnOnce(&mut AppState, &str, TokenSays) + Send + 'static,
    ) -> TokenSays {
        if !choices::whole_token(&token) {
            return TokenSays::Nothing;
        }
        if self.pdm.cloud.record {
            return TokenSays::Allows(self.cloud_recorded_scopes());
        }
        if self.scripted_cloud() {
            return TokenSays::Failed(crate::pdm_state::COULD_NOT_START.into());
        }
        if let Err(why) = self.here_worker() {
            return TokenSays::Failed(why);
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return TokenSays::Nothing;
        };
        w.spawn_any(move |_| {
            async move {
                let says = match pdm_cloud::digitalocean::DigitalOcean::new(token.clone())
                    .scopes()
                    .await
                {
                    Ok(has) => TokenSays::Allows(has),
                    Err(CloudError::Refused(_)) => TokenSays::Refused,
                    Err(e) => TokenSays::Failed(e.text()),
                };
                Box::new(move |s: &mut AppState| then(s, &token, says)) as Apply
            }
            .boxed()
        });
        TokenSays::Asking
    }

    /// DigitalOcean's tokens page, in the user's browser.
    pub(crate) fn cloud_open_tokens_page(&mut self) {
        self.files.dialogs.push(crate::files::FileDialog::OpenUrl {
            url: DIGITALOCEAN_TOKENS.to_owned(),
        });
    }

    /// `pdm.cloud {"what": …}`: open, next, back, close, region
    /// (`value` its place), dns (`auto`, `own`), files (`server`, `spaces`),
    /// database (`server`, `managed`), ask (about the token again),
    /// delete_later (a bool), build, retry, delete (what it made).
    pub(crate) fn pdm_cloud_command(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let what = args.get("what").and_then(Value::as_str).unwrap_or("open");
        let value = args.get("value");
        let word = value.and_then(Value::as_str).unwrap_or_default();
        self.pdm_commit_field();
        // read before the match holds the setup mutably
        let made_any = self.cloud_made_any();
        let cs = &mut self.pdm.cloud;
        match what {
            "open" => {
                // signed in, setting up another server would move this
                // computer off its own (Join's rule)
                if self.pdm.token.is_some() && self.pdm.me.is_some() && cs.build.is_none() {
                    let org = self
                        .pdm
                        .org_name()
                        .unwrap_or(words::AN_ORGANISATION.text())
                        .to_owned();
                    return Err(words::signed_in_to_org_sign_out(&org));
                }
                self.settings_view = None;
                // one is being deleted: that first
                if self.pdm.cloud_delete.as_ref().is_some_and(|d| d.running()) {
                    return self.pdm_cloud_delete_command(&json!({}));
                }
                // what stopped is on its page
                let said = cad_words::Text::from(words::THE_SERVER_COULD_NOT_BE_SET_UP);
                self.toasts.retain(|t| t.title != said);
                let cs = &mut self.pdm.cloud;
                cs.open = true;
                cs.error = None;
                if cs.build.is_some() {
                    cs.page = Page::Build;
                } else if !cs.resumed && self.settings.pdm.cloud_resume.is_some() {
                    self.cloud_resume_fill();
                }
            }
            // a build that failed before it made anything: back to its pages,
            // as they were typed
            "again" => {
                if cs.building() || made_any {
                    return Err(words::IT_IS_BEING_BUILT_WAIT_FOR.into());
                }
                cs.build = None;
                cs.choices = None;
                cs.secret = None;
                cs.page = Page::Token;
                self.settings.pdm.cloud_resume = None;
                self.save_settings();
                self.cloud_keychain(Vec::new(), vec![SECRET_ACCOUNT]);
            }
            "close" => self.cloud_close(),
            "next" => {
                if let Some(why) = self.cloud_refused(self.pdm.cloud.page) {
                    self.pdm.cloud.error = Some(why);
                    return Ok(());
                }
                let cs = &mut self.pdm.cloud;
                cs.error = None;
                cs.page = match cs.page {
                    Page::Server => Page::Where,
                    Page::Where => Page::You,
                    Page::You => Page::Token,
                    p => p,
                };
                if cs.page == Page::Where {
                    self.cloud_measure();
                }
            }
            "back" => {
                cs.error = None;
                cs.page = match cs.page {
                    Page::Where => Page::Server,
                    Page::You => Page::Where,
                    Page::Token => Page::You,
                    p => p,
                };
            }
            "region" | "files" | "database" if made_any => {
                return Err(words::THESE_CHOICES_CANNOT_BE_CHANGED_PART.into());
            }
            "region" => {
                cs.region = value
                    .and_then(Value::as_u64)
                    .map_or(0, |v| v as usize)
                    .min(REGIONS.len() - 1);
                cs.region_picked = true;
            }
            "dns" => cs.own_dns = word == "own",
            "files" => {
                cs.files = if word == "spaces" {
                    Files::Spaces
                } else {
                    Files::Server
                }
            }
            "database" => {
                cs.database = if word == "managed" {
                    Database::Managed
                } else {
                    Database::Server
                }
            }
            // the next tick asks again
            "ask" => cs.asked.clear(),
            "delete_later" => {
                cs.delete_later = value.and_then(Value::as_bool).unwrap_or(!cs.delete_later);
            }
            "open_digitalocean" => {
                cs.opened = true;
                self.cloud_open_tokens_page();
            }
            "delete" => return self.pdm_cloud_delete_command(&json!({})),
            // Imbrex is running's two buttons: the tab, and Invite there
            "open_imbrex" => {
                self.cloud_close();
                self.pdm_show_tab(None);
            }
            "invite" => {
                self.cloud_close();
                self.pdm_show_tab(None);
                return self.run_result("pdm.invite", json!({}));
            }
            "build" | "retry" => return self.cloud_build(what == "retry"),
            other => return Err(words::pdm_cloud_nothing_to_other(&other)),
        }
        Ok(())
    }

    /// The pages filled from a build the app was quit during, and its token
    /// (when kept) and setup code read from the keychain, off the UI thread.
    fn cloud_resume_fill(&mut self) {
        let Some(r) = self.settings.pdm.cloud_resume.clone() else {
            return;
        };
        let cs = &mut self.pdm.cloud;
        cs.resumed = true;
        cs.region = REGIONS.iter().position(|g| g.slug == r.region).unwrap_or(0);
        cs.own_dns = r.own_dns;
        cs.files = if r.spaces {
            Files::Spaces
        } else {
            Files::Server
        };
        cs.database = if r.managed_database {
            Database::Managed
        } else {
            Database::Server
        };
        cs.delete_later = r.delete_later;
        for (k, v) in [
            (DOMAIN, &r.domain),
            (ORG, &r.org),
            (NAME, &r.name),
            (EMAIL, &r.email),
            (PROJECT, &r.project),
        ] {
            self.pdm.view.texts.insert(k.into(), v.clone());
        }
        if self.here_worker().is_err() {
            return;
        }
        let keychain = self.pdm.keychain.clone();
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm.cloud.reading_keychain = true;
        w.spawn_any(move |_| {
            async move {
                let read = tokio::task::spawn_blocking(move || {
                    (keychain.load(TOKEN_ACCOUNT), keychain.load(SECRET_ACCOUNT))
                })
                .await
                .unwrap_or_default();
                Box::new(move |s: &mut AppState| {
                    s.pdm.cloud.reading_keychain = false;
                    let (token, secret) = read;
                    if let Some(t) = token
                        && s.pdm.view.text(TOKEN).trim().is_empty()
                    {
                        s.pdm.view.texts.insert(TOKEN.into(), t);
                    }
                    if s.pdm.cloud.secret.is_none() {
                        s.pdm.cloud.secret = secret;
                    }
                }) as Apply
            }
            .boxed()
        });
    }

    /// What a build made so far in the account: this window's build's, or
    /// the one the app was quit during. A new build carries it on, so
    /// nothing is made twice.
    pub(crate) fn cloud_made(&self) -> pdm_cloud::cloud::Made {
        let here = self
            .pdm
            .cloud
            .build
            .as_ref()
            .map(|b| b.lock().unwrap_or_else(|e| e.into_inner()).made.clone())
            .filter(|m| *m != pdm_cloud::cloud::Made::default());
        here.or_else(|| {
            self.pdm
                .cloud
                .resumed
                .then(|| {
                    self.settings
                        .pdm
                        .cloud_resume
                        .as_ref()
                        .map(|r| r.made.clone())
                })
                .flatten()
        })
        .unwrap_or_default()
    }

    /// Whether a build made anything yet: then where and how it is built
    /// stay as they were (a droplet in one region cannot take an IP of
    /// another, and what was made for one choice would be left unused).
    fn cloud_made_any(&self) -> bool {
        self.cloud_made().anything()
    }

    /// Whether a build failed with something made, which is billed: then the
    /// dialog stays until it is gone on with or deleted.
    pub(crate) fn cloud_undecided(&self) -> bool {
        let cs = &self.pdm.cloud;
        !cs.building() && cs.build().is_some_and(|b| b.failed().is_some()) && self.cloud_made_any()
    }

    /// A build that failed while its dialog was closed: said until it is
    /// opened again.
    fn cloud_failed(&mut self) {
        if self.pdm.cloud.open {
            return;
        }
        let why = self.pdm.cloud.build();
        let why = why.and_then(|b| b.failed().map(|(_, why)| why.clone()));
        self.pdm_alert(
            words::THE_SERVER_COULD_NOT_BE_SET_UP,
            why,
            vec![(
                cad_words::ui::pdm_server_job::SHOW_PROGRESS.into(),
                "pdm.set_up_cloud",
                json!({}),
            )],
        );
        if let Some(t) = self.toasts.last_mut() {
            t.stays = true;
        }
    }

    /// Whether a script runs the app with no recorded cloud: it never calls
    /// DigitalOcean unless it was told to (`debug.pdm_cloud`'s `real`).
    pub(crate) fn scripted_cloud(&self) -> bool {
        let cs = &self.pdm.cloud;
        !cs.record && !cs.real && (self.fixed_clock || cfg!(test))
    }

    /// How near each region is, measured once as Where opens, off the UI
    /// thread; the nearest picked unless the user picked one. The recorded
    /// cloud's times under the harness.
    fn cloud_measure(&mut self) {
        let cs = &mut self.pdm.cloud;
        if !cs.timings.is_empty() || cs.measuring {
            return;
        }
        let pick = |cs: &mut CloudSetup| {
            if !cs.region_picked
                && !cs.resumed
                && let Some(n) = cs.nearest()
            {
                cs.region = n;
            }
        };
        if cs.record {
            cs.timings = RECORDED_TIMES.iter().map(|t| Some(*t)).collect();
            pick(cs);
            return;
        }
        if self.scripted_cloud() || self.here_worker().is_err() {
            return;
        }
        self.pdm.cloud.measuring = true;
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.spawn_any(move |_| {
            async move {
                let all = futures::future::join_all(
                    REGIONS
                        .iter()
                        .map(|r| pdm_cloud::digitalocean::latency(r.slug)),
                )
                .await;
                Box::new(move |s: &mut AppState| {
                    let cs = &mut s.pdm.cloud;
                    cs.measuring = false;
                    cs.timings = all
                        .into_iter()
                        .map(|d| d.map(|d| d.as_millis().min(u32::MAX as u128) as u32))
                        .collect();
                    pick(cs);
                }) as Apply
            }
            .boxed()
        });
    }

    /// Keeps `save` (name, value) in the keychain and forgets `forget`, off
    /// the UI thread (a locked keychain asks, which must never hold the
    /// window).
    pub(crate) fn cloud_keychain(
        &mut self,
        save: Vec<(&'static str, String)>,
        forget: Vec<&'static str>,
    ) {
        let keychain = self.pdm.keychain.clone();
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.spawn_any(move |_| {
            async move {
                let r = tokio::task::spawn_blocking(move || {
                    for k in forget {
                        keychain.forget(k);
                    }
                    save.iter().try_for_each(|(k, v)| keychain.save(k, v))
                })
                .await
                .unwrap_or(Ok(()));
                Box::new(move |s: &mut AppState| {
                    if let Err(e) = r {
                        log::warn!("the keychain: {e}");
                        s.pdm_say_failed(words::THE_KEYCHAIN_DID_NOT_KEEP_THE);
                    }
                }) as Apply
            }
            .boxed()
        });
    }

    /// What the build made so far, in Settings as it changes, so a build
    /// the app was quit during carries on. On every tick; nothing while no
    /// build runs.
    pub(crate) fn cloud_keep_made(&mut self) {
        let Some(b) = &self.pdm.cloud.build else {
            return;
        };
        let made = b.lock().unwrap_or_else(|e| e.into_inner()).made.clone();
        let Some(r) = self.settings.pdm.cloud_resume.as_mut() else {
            return;
        };
        if r.made != made {
            log::debug!("cloud build: made {made:?}");
            r.made = made;
            self.save_settings();
        }
    }

    /// Closes the dialog. A build carries on; its fields go once nothing
    /// is being made.
    fn cloud_close(&mut self) {
        let cs = &mut self.pdm.cloud;
        cs.open = false;
        // a build not done keeps its fields: Retry makes the account with them
        let building = cs.build.is_some() && cs.ready.is_none();
        if cs.ready.is_some() || cs.build.is_none() {
            // done, or never begun: the dialog starts afresh
            let (record, real) = (cs.record, cs.real);
            *cs = CloudSetup {
                record,
                real,
                ..CloudSetup::default()
            };
        }
        if !building {
            for k in FIELDS {
                self.pdm.view.texts.remove(*k);
            }
        }
        if self
            .pdm
            .view
            .field
            .as_ref()
            .is_some_and(|f| f.key.starts_with("cloud."))
        {
            self.pdm.view.field = None;
        }
    }

    /// Enter in one of the dialog's fields: the page's main button.
    pub(crate) fn pdm_cloud_enter(&mut self) {
        let page = self.pdm.cloud.page;
        let what = if page == Page::Token { "build" } else { "next" };
        if let Err(e) = self.run_result("pdm.cloud", json!({ "what": what })) {
            self.pdm.cloud.error = Some(e);
        }
    }

    /// Build It, or Retry: the run from where the build stands.
    fn cloud_build(&mut self, retry: bool) -> Result<(), cad_words::Text> {
        // one run at a time, and a build begun is gone on with, never begun
        // again: a second would make a second server
        if self.pdm.cloud.building() {
            return Err(words::IT_IS_BEING_BUILT_WAIT_FOR.into());
        }
        let retry = retry || self.pdm.cloud.build.is_some();
        if self.pdm.cloud.ready.is_some() {
            return Ok(());
        }
        // a retry goes on with what the build was given
        // every page's, not the last one's alone: Build It by command can
        // come from any page
        if !retry
            && let Some(why) = [Page::Where, Page::You, Page::Token]
                .into_iter()
                .find_map(|p| self.cloud_refused(p))
        {
            // what is wrong with a token is said under its field already
            let said = self.pdm.cloud.page == Page::Token && !self.cloud_text(TOKEN).is_empty();
            self.pdm.cloud.error = (!said).then_some(why);
            return Ok(());
        }
        if self.scripted_cloud() {
            return Err(crate::pdm_state::COULD_NOT_START.into());
        }
        // the setup code of a server made before is read first: without it
        // the build would say it is lost
        if self.pdm.cloud.reading_keychain {
            return Err(words::WAIT_FOR_THE_KEYCHAIN_THE_SETUP.into());
        }
        // the build runs on Imbrex's worker, started alone: turning Imbrex
        // on would point it at the local Imbrex server's address and ask
        // that server who it is, a server this build has nothing to do with
        if self.pdm.worker.is_none() {
            if self.pdm.debug_no_start {
                return Err(crate::pdm_state::COULD_NOT_START.into());
            }
            match crate::pdm_worker::PdmWorker::new() {
                Ok(w) => self.pdm.worker = Some(w),
                Err(e) => {
                    log::warn!("{}'s worker did not start: {e}", cad_brand::PDM);
                    return Err(crate::pdm_state::COULD_NOT_START.into());
                }
            }
        }
        let choices = match (&self.pdm.cloud.choices, retry) {
            (Some(c), true) => c.clone(),
            _ => self.cloud_choices(),
        };
        // the domain the server was made for, once anything is made: its
        // certificate and its first start name it
        if !retry && self.cloud_made_any() {
            let made_for = match &self.pdm.cloud.choices {
                Some(c) => Some(c.address.clone()),
                None => self.settings.pdm.cloud_resume.as_ref().map(|r| {
                    if r.domain.is_empty() {
                        Address::IpOnly
                    } else {
                        Address::Domain(r.domain.clone())
                    }
                }),
            };
            if let Some(was) = made_for
                && was != choices.address
            {
                return Err(match was {
                    Address::Domain(d) => words::the_domain_must_stay_d_the(&d),
                    Address::IpOnly => words::THE_SERVER_ALREADY_MADE_IN_YOUR.into(),
                });
            }
        }
        let build = match (&self.pdm.cloud.build, retry) {
            (Some(b), true) => {
                let mut g = b.lock().unwrap_or_else(|e| e.into_inner());
                for (_, st) in g.steps.iter_mut() {
                    if matches!(st, StepState::Failed(_)) {
                        *st = StepState::Waiting;
                    }
                }
                drop(g);
                b.clone()
            }
            _ => {
                let mut b = Build::new(&choices);
                b.made = self.cloud_made();
                Arc::new(Mutex::new(b))
            }
        };
        // the setup code: the one the server was made with, for every Retry
        let made_server = build
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .made
            .droplet
            .is_some();
        if made_server && self.pdm.cloud.secret.is_none() {
            return Err(words::THE_SETUP_CODE_OF_THE_SERVER.into());
        }
        let secret = self
            .pdm
            .cloud
            .secret
            .get_or_insert_with(|| uuid::Uuid::new_v4().simple().to_string())
            .clone();
        // what it is and makes, in Settings; the code (and the token, when
        // kept) in the keychain. A recorded build makes nothing, so it keeps
        // nothing in the user's Settings or keychain (the harness's are its
        // own, and kept, to try carrying on)
        let real = !self.pdm.cloud.record;
        let keep = real || !self.settings_persist;
        let made = build.lock().unwrap_or_else(|e| e.into_inner()).made.clone();
        if keep {
            self.settings.pdm.cloud_resume = Some(crate::settings::CloudResume {
                region: choices.region.slug.to_owned(),
                domain: match &choices.address {
                    Address::Domain(d) => d.clone(),
                    Address::IpOnly => String::new(),
                },
                own_dns: choices.own_dns,
                spaces: choices.files == Files::Spaces,
                managed_database: choices.database == Database::Managed,
                delete_later: choices.delete_later,
                org: choices.org.clone(),
                name: choices.name.clone(),
                email: choices.email.clone(),
                project: choices.first_project.clone(),
                made,
            });
            self.save_settings();
            let mut kept = vec![(SECRET_ACCOUNT, secret.clone())];
            if choices.delete_later {
                kept.push((TOKEN_ACCOUNT, self.cloud_text(TOKEN)));
            }
            self.cloud_keychain(kept, Vec::new());
        }
        let recorded = self
            .pdm
            .cloud
            .recorded
            .get_or_insert_with(|| Arc::new(Recorded::new(1.2)))
            .clone();
        let cs = &mut self.pdm.cloud;
        cs.page = Page::Build;
        cs.error = None;
        cs.build = Some(build.clone());
        cs.choices = Some(choices.clone());
        let given = Given {
            // published for anyone to fetch: no credential
            image: cad_brand::server_image(),
            pull: None,
            setup_secret: secret,
        };
        let password = self.pdm.view.text(PASSWORD).to_owned();
        let token = self.cloud_text(TOKEN);
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        let device = if self.fixed_clock {
            words::VOLASTRA_SCRIPTED.english().to_owned()
        } else {
            device_name()
        };
        let made_from = choices.clone();
        w.spawn_any(move |_| {
            async move {
                let r = if real {
                    let cloud = pdm_cloud::digitalocean::DigitalOcean::new(token);
                    pdm_cloud::run::run(&cloud, &choices, &given, build.clone()).await
                } else {
                    pdm_cloud::run::run(recorded.as_ref(), &choices, &given, build.clone()).await
                };
                let address = match r {
                    Ok(a) => a,
                    Err(_) => return Box::new(|s: &mut AppState| s.cloud_failed()) as Apply,
                };
                // the account: the recorded cloud has no server to make it on
                let set = |k: StepKind, st: StepState| {
                    build.lock().unwrap_or_else(|e| e.into_inner()).set(k, st)
                };
                let since = Instant::now();
                set(StepKind::Account, StepState::Running { since });
                tokio::time::sleep(std::time::Duration::from_millis(600)).await;
                let session: Result<Option<pdm_protocol::Session>, cad_words::Text> = if !real {
                    // recorded: no server to make it on, nothing to sign in to
                    Ok(None)
                } else {
                    let server = Server::parse(&address).map_err(|e| say(&e));
                    match server {
                        Ok(server) => {
                            let setup = Setup {
                                org_name: choices.org.clone(),
                                email: choices.email.clone(),
                                name: choices.name.clone(),
                                password,
                                device_name: device,
                                store_location: String::new(),
                                secret: Some(given.setup_secret.clone()),
                            };
                            match http::setup(&server, &setup).await {
                                Ok(s) => {
                                    if !choices.first_project.is_empty() {
                                        let p = NewProject {
                                            name: choices.first_project.clone(),
                                        };
                                        let _ =
                                            http::call::<AddProject>(&server, &s.token, &p).await;
                                    }
                                    Ok(Some(s))
                                }
                                Err(e) => Err(say(&e)),
                            }
                        }
                        Err(e) => Err(e),
                    }
                };
                match &session {
                    Ok(_) => set(
                        StepKind::Account,
                        StepState::Done {
                            took: since.elapsed(),
                        },
                    ),
                    Err(e) => set(StepKind::Account, StepState::Failed(e.clone())),
                }
                Box::new(move |s: &mut AppState| {
                    let Ok(session) = session else {
                        return s.cloud_failed();
                    };
                    let since = Instant::now();
                    if let Some(session) = session {
                        let email = session.me.user.email.clone();
                        let _ = s.pdm_setting("pdm.server", &json!(address));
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
                    if let Some(b) = &s.pdm.cloud.build {
                        b.lock().unwrap_or_else(|e| e.into_inner()).set(
                            StepKind::SignIn,
                            StepState::Done {
                                took: since.elapsed(),
                            },
                        );
                    }
                    s.pdm.cloud.ready = Some(address.clone());
                    // the token kept in the keychain only when asked; the
                    // password and the setup code gone, and nothing left to
                    // carry on
                    s.pdm.view.texts.remove(PASSWORD);
                    s.pdm.view.texts.remove(CONFIRM);
                    let mut forget = vec![SECRET_ACCOUNT];
                    s.pdm.view.texts.remove(TOKEN);
                    // what was made, for Delete Server…
                    if keep {
                        let c = &made_from;
                        let made = s.cloud_made();
                        let servers = &mut s.settings.pdm.cloud_servers;
                        servers.retain(|o| o.address != address);
                        servers.push(crate::settings::CloudServer {
                            address,
                            org: c.org.clone(),
                            region: c.region.slug.to_owned(),
                            domain: c.domain().unwrap_or_default().to_owned(),
                            delete_later: c.delete_later,
                            made,
                        });
                    }
                    // kept while any server set up here is to be deleted with it
                    if !s.settings.pdm.cloud_servers.iter().any(|o| o.delete_later) {
                        forget.push(TOKEN_ACCOUNT);
                    }
                    // a recorded build kept nothing in the user's keychain
                    if real || !s.settings_persist {
                        s.cloud_keychain(Vec::new(), forget);
                    }
                    s.pdm.cloud.secret = None;
                    s.settings.pdm.cloud_resume = None;
                    s.save_settings();
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    /// `debug.pdm_cloud` (scripts): `{"record": true}` lets Build It
    /// run the recorded cloud; `{"dns": true}` puts the DNS record in place.
    /// From the palette, with nothing given: the DNS record put in place
    /// when a recorded build waits for it, else Build It let run the
    /// recorded cloud. `{"fail": true}`: its next wait for the server fails.
    /// `{"real": true}` lets this window make a real server, for trying the
    /// setup with settings and a keychain that are not the user's own.
    pub(crate) fn harness_cloud(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if args.as_object().is_none_or(|o| o.is_empty()) {
            let waits = self.pdm.cloud.build().is_some_and(|b| {
                matches!(b.state(StepKind::Dns), Some(StepState::NeedsYou { .. }))
            });
            if waits && let Some(r) = &self.pdm.cloud.recorded {
                r.point();
                self.say_status(words::THE_RECORDED_DNS_RECORD_IS_IN, false);
            } else {
                self.pdm.cloud.record = true;
                self.say_status(words::BUILD_IT_RUNS_THE_RECORDED_CLOUD, false);
            }
            return Ok(());
        }
        if let Some(r) = args.get("real").and_then(Value::as_bool) {
            self.pdm.cloud.real = r;
            // the token is pasted from DigitalOcean's page, which the window
            // opens: both are kept from a script's window otherwise
            self.clipboard_writes = r;
            return Ok(());
        }
        // `{"lacks": ["firewall:create"]}`: what the recorded token may not do
        if let Some(l) = args.get("lacks").and_then(Value::as_array) {
            let cs = &mut self.pdm.cloud;
            cs.lacks = l
                .iter()
                .filter_map(|s| s.as_str().map(str::to_owned))
                .collect();
            cs.asked.clear();
        }
        if let Some(r) = args.get("record").and_then(Value::as_bool) {
            self.pdm.cloud.record = r;
        }
        // `{"server": "kept" | "asked"}`: the server in use as one set up here,
        // the keychain with a token that may delete it or not
        if let Some(how) = args.get("server").and_then(Value::as_str) {
            let kept = how == "kept";
            let server = crate::settings::CloudServer {
                address: self.settings.pdm.server.clone(),
                org: self.pdm.org_name().unwrap_or_default().to_owned(),
                region: REGIONS[0].slug.to_owned(),
                domain: "imbrex.example.org".to_owned(),
                delete_later: kept,
                made: pdm_cloud::Made {
                    ip: Some("203.0.113.48".to_owned()),
                    droplet: Some(3_164_444),
                    assigned: true,
                    firewall: Some("bb4b2611-3d72-467b-8602-280330ecd65c".to_owned()),
                    record: Some(pdm_cloud::Record {
                        zone: "example.org".to_owned(),
                        name: "imbrex".to_owned(),
                        id: 28_448_429,
                    }),
                    ..Default::default()
                },
            };
            self.settings.pdm.cloud_servers = vec![server];
            if kept && !self.settings_persist {
                let token = format!("dop_v1_{}", "0".repeat(64));
                self.cloud_keychain(vec![(TOKEN_ACCOUNT, token)], Vec::new());
            }
        }
        // `{"quit": true}`: as if the app were quit and opened again, the
        // build gone from memory, Settings and the keychain kept
        if args.get("quit").and_then(Value::as_bool) == Some(true) {
            if self.pdm.cloud.building() {
                return Err(words::A_BUILD_IS_RUNNING_LET_IT.into());
            }
            let record = self.pdm.cloud.record;
            self.pdm.cloud = CloudSetup {
                record,
                ..CloudSetup::default()
            };
            for k in FIELDS {
                self.pdm.view.texts.remove(*k);
            }
        }
        if args.get("fail").and_then(Value::as_bool) == Some(true) {
            self.pdm
                .cloud
                .recorded
                .get_or_insert_with(|| Arc::new(Recorded::new(1.2)))
                .fail_once();
        }
        if args.get("dns").and_then(Value::as_bool) == Some(true) {
            match &self.pdm.cloud.recorded {
                Some(r) => r.point(),
                None => return Err(words::NO_RECORDED_BUILD_TO_POINT.into()),
            }
        }
        Ok(())
    }
}
