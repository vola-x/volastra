//! Delete Everything and Delete Server…: what Set Up in the Cloud made in the
//! user's DigitalOcean account deleted again, run by `pdm_cloud::delete`.
//!
//! The set-up keeps a list of what it made in Settings (`cloud_resume` until it
//! is done, `cloud_servers` after), and that list alone is deleted. A token that
//! may delete it, in the set-up's field or in the keychain, is used as it is;
//! otherwise one is asked for, used once and forgotten.

use crate::app_state::AppState;
use crate::pdm_cloud::{CloudSetup, SECRET_ACCOUNT, TOKEN, TOKEN_ACCOUNT, TokenSays, token_wrong};
use crate::pdm_worker::Apply;
use cad_words::ui::pdm_cloud_delete as words;
use futures::FutureExt as _;
use pdm_cloud::choices::{allows_all, delete_scopes};
use pdm_cloud::{CloudError, Deletion, Made, Recorded, StepState};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

/// The dialog's fields, in `pdm.view.texts`.
pub const DELETE_TOKEN: &str = "cloud.delete_token";
pub const DELETE_ORG: &str = "cloud.delete_org";

/// A token there is already: the set-up's, or the keychain's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Kept {
    /// None that may delete: one is asked for.
    #[default]
    None,
    /// Read from the keychain, then DigitalOcean asked what it may do.
    Looking,
    Good(String),
}

pub struct CloudDelete {
    pub open: bool,
    /// Opened from Set Up in the Cloud: Cancel goes back to it.
    from_setup: bool,
    /// The server's address (`cloud_servers`); none for a set-up not finished.
    pub server: Option<String>,
    pub org: String,
    /// The region's slug.
    pub region: String,
    pub domain: String,
    /// What is deleted, as the dialog lists it.
    pub made: Made,
    pub kept: Kept,
    pub says: TokenSays,
    /// The token that was asked about.
    asked: String,
    /// Open DigitalOcean was pressed: its step ticked.
    pub opened: bool,
    pub run: Option<Arc<Mutex<Deletion>>>,
    /// Everything is gone, and nothing of it kept here.
    pub over: bool,
    pub error: Option<cad_words::Text>,
    /// When its times were last drawn again.
    redrawn: std::time::Instant,
}

impl CloudDelete {
    /// A copy of the deletion to draw.
    pub fn deletion(&self) -> Option<Deletion> {
        self.run
            .as_ref()
            .map(|d| d.lock().unwrap_or_else(|e| e.into_inner()).clone())
    }

    pub fn running(&self) -> bool {
        self.deletion().is_some_and(|d| d.running)
    }

    /// Whether files and versions go with it: the organisation's name is
    /// typed first.
    pub fn holds_data(&self) -> bool {
        self.server.is_some() && self.made.droplet.is_some()
    }

    /// Its fields, in Tab's order.
    pub fn fields(&self) -> Vec<&'static str> {
        let mut f = Vec::new();
        if self.run.is_none() {
            if self.kept == Kept::None {
                f.push(DELETE_TOKEN);
            }
            if self.holds_data() {
                f.push(DELETE_ORG);
            }
        }
        f
    }
}

impl AppState {
    /// The server in use, where this computer set it up in the cloud.
    pub(crate) fn cloud_server_in_use(&self) -> Option<&crate::settings::CloudServer> {
        let st = &self.settings.pdm;
        st.cloud_servers
            .iter()
            .find(|s| self.cloud_in_use(&s.address))
    }

    fn cloud_in_use(&self, address: &str) -> bool {
        use crate::pdm_state::server_url;
        let server = self.settings.pdm.server.trim();
        !server.is_empty() && server_url(address) == server_url(server)
    }

    /// One set up from here that is no longer in use, and still billed: left
    /// by Disconnect…, or by a deletion that did not finish.
    pub(crate) fn cloud_server_left(&self) -> Option<&crate::settings::CloudServer> {
        let st = &self.settings.pdm;
        st.cloud_servers
            .iter()
            .find(|s| !self.cloud_in_use(&s.address))
    }

    /// Whether the set-up's own token may delete all that it made: then
    /// Delete Everything does, and asks for nothing.
    pub(crate) fn cloud_token_deletes(&self) -> bool {
        let needs = delete_scopes(&self.cloud_made());
        matches!(&self.pdm.cloud.token, TokenSays::Allows(has) if allows_all(has, &needs))
            && !self.pdm.view.text(TOKEN).trim().is_empty()
    }

    /// The token to delete with, if there is one that may.
    fn cloud_delete_token(&self) -> Option<String> {
        let d = self.pdm.cloud_delete.as_ref()?;
        if let Kept::Good(t) = &d.kept {
            return Some(t.clone());
        }
        self.cloud_delete_token_wrong()
            .is_none()
            .then(|| self.pdm.view.text(DELETE_TOKEN).trim().to_owned())
    }

    /// Why the token typed in the dialog cannot delete it all, if it cannot.
    pub(crate) fn cloud_delete_token_wrong(&self) -> Option<cad_words::Text> {
        let d = self.pdm.cloud_delete.as_ref()?;
        let token = self.pdm.view.text(DELETE_TOKEN).trim();
        token_wrong(token, &d.asked, &d.says, &delete_scopes(&d.made))
    }

    /// Why Delete Everything waits, if it does.
    pub(crate) fn cloud_delete_refused(&self) -> Option<cad_words::Text> {
        let d = self.pdm.cloud_delete.as_ref()?;
        match d.kept {
            Kept::Looking => {
                return Some(cad_words::ui::pdm_cloud::CHECKING_THE_TOKEN.into());
            }
            Kept::None if self.pdm.view.text(DELETE_TOKEN).trim().is_empty() => {
                return Some(cad_words::ui::pdm_cloud::PASTE_YOUR_DIGITALOCEAN_API_TOKEN.into());
            }
            Kept::None => {
                if let Some(why) = self.cloud_delete_token_wrong() {
                    return Some(why);
                }
            }
            Kept::Good(_) => {}
        }
        (d.holds_data() && self.pdm.view.text(DELETE_ORG).trim() != d.org.trim())
            .then(|| words::type_org_to_confirm(&d.org))
    }

    /// `pdm.cloud_delete {"what": …}`: open (`server`, its address; else the
    /// set-up that did not finish), go, retry, another_token, ask (about the
    /// token again), open_digitalocean, forget, close.
    pub(crate) fn pdm_cloud_delete_command(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let what = args.get("what").and_then(Value::as_str).unwrap_or("open");
        self.pdm_commit_field();
        match what {
            "open" => {
                return self.cloud_delete_open(args.get("server").and_then(Value::as_str));
            }
            "go" => return self.cloud_delete_go(),
            "close" => {
                self.pdm.view.texts.remove(DELETE_TOKEN);
                self.pdm.view.texts.remove(DELETE_ORG);
                if self
                    .pdm
                    .view
                    .field
                    .as_ref()
                    .is_some_and(|f| f.key == DELETE_TOKEN || f.key == DELETE_ORG)
                {
                    self.pdm.view.field = None;
                }
                if let Some(d) = self.pdm.cloud_delete.as_mut() {
                    // one under way carries on
                    if d.running() {
                        d.open = false;
                    } else {
                        self.pdm.cloud.open = d.from_setup && d.run.is_none();
                        self.pdm.cloud_delete = None;
                    }
                }
            }
            // deleted by hand in DigitalOcean: nothing of it kept here
            "forget" => {
                let Some(d) = self.pdm.cloud_delete.take() else {
                    return Ok(());
                };
                if d.running() {
                    self.pdm.cloud_delete = Some(d);
                    return Ok(());
                }
                self.cloud_delete_forget(d.server.as_deref());
                self.pdm.view.texts.remove(DELETE_TOKEN);
                self.say_status(words::WHAT_IT_MADE_STAYS, false);
            }
            other => {
                let Some(d) = self.pdm.cloud_delete.as_mut() else {
                    return Ok(());
                };
                d.error = None;
                match other {
                    "retry" => {
                        if let Some(run) = &d.run {
                            run.lock().unwrap_or_else(|e| e.into_inner()).again();
                        }
                        return self.cloud_delete_run();
                    }
                    "another_token" => {
                        if let Some(left) = d.deletion().filter(|r| !r.running) {
                            d.made = left.made;
                            d.run = None;
                            d.kept = Kept::None;
                            self.pdm.view.texts.remove(DELETE_TOKEN);
                            self.run("pdm.edit", json!({ "key": DELETE_TOKEN }));
                        }
                    }
                    // the next tick asks again
                    "ask" => d.asked.clear(),
                    "open_digitalocean" => {
                        d.opened = true;
                        self.cloud_open_tokens_page();
                    }
                    other => return Err(words::nothing_to_other(&other)),
                }
            }
        }
        Ok(())
    }

    fn cloud_delete_open(&mut self, server: Option<&str>) -> Result<(), cad_words::Text> {
        if let Some(d) = self.pdm.cloud_delete.as_mut()
            && d.running()
        {
            d.open = true;
            return Ok(());
        }
        let (org, region, domain, made, in_keychain) = match server {
            Some(address) => {
                let s = self
                    .settings
                    .pdm
                    .cloud_servers
                    .iter()
                    .find(|s| s.address == address)
                    .ok_or(words::THIS_COMPUTER_DID_NOT_SET_IT_UP)?;
                (
                    s.org.clone(),
                    s.region.clone(),
                    s.domain.clone(),
                    s.made.clone(),
                    s.delete_later,
                )
            }
            None => {
                if self.pdm.cloud.building() {
                    return Err(cad_words::ui::pdm_cloud::IT_IS_BEING_BUILT_WAIT_FOR.into());
                }
                let c = match (&self.pdm.cloud.choices, &self.settings.pdm.cloud_resume) {
                    (Some(c), _) => (
                        c.org.clone(),
                        c.region.slug.to_owned(),
                        c.domain().unwrap_or_default().to_owned(),
                        c.delete_later,
                    ),
                    (None, Some(r)) => (
                        r.org.clone(),
                        r.region.clone(),
                        r.domain.clone(),
                        r.delete_later,
                    ),
                    (None, None) => return Err(words::NOTHING_WAS_CREATED.into()),
                };
                (c.0, c.1, c.2, self.cloud_made(), c.3)
            }
        };
        // the set-up's own token, still in its field
        let ready = server.is_none() && self.cloud_token_deletes();
        let kept = if ready {
            Kept::Good(self.pdm.view.text(TOKEN).trim().to_owned())
        } else if in_keychain {
            Kept::Looking
        } else {
            Kept::None
        };
        self.settings_view = self.settings_view.take().filter(|_| server.is_some());
        let from_setup = std::mem::take(&mut self.pdm.cloud.open);
        self.pdm.view.texts.remove(DELETE_TOKEN);
        self.pdm.view.texts.remove(DELETE_ORG);
        let looking = kept == Kept::Looking;
        self.pdm.cloud_delete = Some(CloudDelete {
            open: true,
            from_setup,
            server: server.map(str::to_owned),
            org,
            region,
            domain,
            made,
            kept,
            says: TokenSays::Nothing,
            asked: String::new(),
            opened: false,
            run: None,
            over: false,
            error: None,
            redrawn: std::time::Instant::now(),
        });
        if ready {
            return self.cloud_delete_go();
        }
        if looking {
            self.cloud_delete_look();
        } else {
            self.cloud_delete_type();
        }
        Ok(())
    }

    /// Into the dialog's first field.
    fn cloud_delete_type(&mut self) {
        let first = self
            .pdm
            .cloud_delete
            .as_ref()
            .and_then(|d| d.fields().first().copied());
        if let Some(key) = first {
            self.run("pdm.edit", json!({ "key": key }));
        }
    }

    /// The keychain's token, and what DigitalOcean says it may do, off the UI
    /// thread: one that is not there, or may not delete all of it, is not said:
    /// another is asked for.
    fn cloud_delete_look(&mut self) {
        let needs = match &self.pdm.cloud_delete {
            Some(d) => delete_scopes(&d.made),
            None => return,
        };
        let found = |s: &mut AppState, token: Option<String>| {
            if let Some(d) = s.pdm.cloud_delete.as_mut()
                && d.kept == Kept::Looking
            {
                d.kept = token.map_or(Kept::None, Kept::Good);
                s.cloud_delete_type();
            }
        };
        let recorded = self.pdm.cloud.record.then(|| self.cloud_recorded_scopes());
        if (recorded.is_none() && self.scripted_cloud()) || self.here_worker().is_err() {
            found(self, None);
            return;
        }
        let keychain = self.pdm.keychain.clone();
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.spawn_any(move |_| {
            async move {
                let token = tokio::task::spawn_blocking(move || keychain.load(TOKEN_ACCOUNT))
                    .await
                    .unwrap_or_default();
                let has = match (&token, recorded) {
                    (Some(_), Some(has)) => has,
                    (Some(t), None) => pdm_cloud::digitalocean::DigitalOcean::new(t.clone())
                        .scopes()
                        .await
                        .unwrap_or_default(),
                    (None, _) => Vec::new(),
                };
                let token = token.filter(|_| allows_all(&has, &needs));
                Box::new(move |s: &mut AppState| found(s, token)) as Apply
            }
            .boxed()
        });
    }

    fn cloud_delete_go(&mut self) -> Result<(), cad_words::Text> {
        if let Some(why) = self.cloud_delete_refused() {
            if let Some(d) = self.pdm.cloud_delete.as_mut() {
                d.error = Some(why);
            }
            return Ok(());
        }
        let Some(token) = self.cloud_delete_token() else {
            return Ok(());
        };
        let Some(d) = self.pdm.cloud_delete.as_mut() else {
            return Ok(());
        };
        if d.run.is_some() {
            return Ok(());
        }
        d.error = None;
        d.kept = Kept::Good(token);
        d.run = Some(Arc::new(Mutex::new(Deletion::new(d.made.clone()))));
        self.pdm.view.texts.remove(DELETE_TOKEN);
        self.pdm.view.texts.remove(DELETE_ORG);
        self.pdm.view.field = None;
        // the set-up's pages start afresh: from here on Settings alone says
        // what is left of it
        if self
            .pdm
            .cloud_delete
            .as_ref()
            .is_some_and(|d| d.server.is_none())
        {
            self.cloud_afresh(false);
        }
        self.cloud_delete_run()
    }

    /// Deletes what is left, on a thread of its own: Imbrex is disconnected
    /// from, and its worker ended, as soon as the server is gone.
    fn cloud_delete_run(&mut self) -> Result<(), cad_words::Text> {
        if self.scripted_cloud() {
            return Err(crate::pdm_state::COULD_NOT_START.into());
        }
        let recorded = self.pdm.cloud.record.then(|| {
            self.pdm
                .cloud
                .recorded
                .get_or_insert_with(|| Arc::new(Recorded::new(1.2)))
                .clone()
        });
        let Some(d) = self.pdm.cloud_delete.as_ref() else {
            return Ok(());
        };
        let (Some(run), Kept::Good(token)) = (d.run.clone(), d.kept.clone()) else {
            return Ok(());
        };
        if d.running() {
            return Ok(());
        }
        // running from now: the next tick would take it for one that stopped
        run.lock().unwrap_or_else(|e| e.into_inner()).running = true;
        let region = d.region.clone();
        let it = run.clone();
        let spawned = std::thread::Builder::new()
            .name("cloud-delete".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build();
                match rt {
                    Ok(rt) => rt.block_on(async {
                        match recorded {
                            Some(r) => pdm_cloud::delete::run(r.as_ref(), &region, it).await,
                            None => {
                                let cloud = pdm_cloud::digitalocean::DigitalOcean::new(token);
                                pdm_cloud::delete::run(&cloud, &region, it).await;
                            }
                        }
                    }),
                    Err(e) => stopped(&it, &e),
                }
            });
        if let Err(e) = spawned {
            stopped(&run, &e);
        }
        Ok(())
    }

    /// On every tick: the token in the dialog asked about, and what the
    /// deletion did kept. Whether anything to draw changed.
    pub(crate) fn cloud_delete_tick(&mut self) -> bool {
        let Some(d) = self.pdm.cloud_delete.as_ref() else {
            return false;
        };
        if d.run.is_none() {
            return d.open && d.kept == Kept::None && self.cloud_delete_ask();
        }
        if d.over {
            return false;
        }
        let Some(run) = d.deletion() else {
            return false;
        };
        let (server, open) = (d.server.clone(), d.open);
        // what is left, in Settings as it changes: the app may be quit
        let pdm = &mut self.settings.pdm;
        let kept = match &server {
            Some(a) => pdm
                .cloud_servers
                .iter_mut()
                .find(|s| s.address == *a)
                .map(|s| &mut s.made),
            None => pdm.cloud_resume.as_mut().map(|r| &mut r.made),
        };
        if let Some(made) = kept
            && *made != run.made
        {
            *made = run.made.clone();
            self.save_settings();
        }
        if let Some(a) = &server
            && run.made.droplet.is_none()
            && self.cloud_in_use(a)
        {
            self.pdm_disconnect_finish(Vec::new());
        }
        if run.running {
            // its steps and their times, twice a second
            let due = |d: &&mut CloudDelete| {
                d.open && d.redrawn.elapsed() >= std::time::Duration::from_millis(500)
            };
            let Some(d) = self.pdm.cloud_delete.as_mut().filter(due) else {
                return false;
            };
            d.redrawn = std::time::Instant::now();
            return true;
        }
        if run.finished() {
            self.cloud_delete_forget(server.as_deref());
            if open {
                if let Some(d) = self.pdm.cloud_delete.as_mut() {
                    d.over = true;
                    d.kept = Kept::None;
                }
            } else {
                self.pdm.cloud_delete = None;
                self.say_status(words::THE_CLOUD_SERVER_IS_DELETED, false);
            }
            return true;
        }
        if !open {
            // what stopped it is said where it can be gone on with
            self.pdm.cloud_delete = None;
            self.pdm_alert(words::THE_CLOUD_SERVER_WAS_NOT_DELETED, None, Vec::new());
            if let Some(t) = self.toasts.last_mut() {
                t.stays = true;
            }
            return true;
        }
        false
    }

    /// Asks what the token in the dialog's field may do, once for each.
    fn cloud_delete_ask(&mut self) -> bool {
        let token = self.pdm.view.text(DELETE_TOKEN).trim().to_owned();
        let Some(d) = self.pdm.cloud_delete.as_mut() else {
            return false;
        };
        if token == d.asked {
            return false;
        }
        d.asked = token.clone();
        d.error = None;
        let says = self.cloud_ask(token, |s, token, says| {
            if let Some(d) = s.pdm.cloud_delete.as_mut()
                && d.asked == token
            {
                d.says = says;
            }
        });
        if let Some(d) = self.pdm.cloud_delete.as_mut() {
            d.says = says;
        }
        true
    }

    /// What was set up forgotten, with its token and setup code unless
    /// another server needs them: the set-up not finished, or `server`.
    fn cloud_delete_forget(&mut self, server: Option<&str>) {
        let mut forget = Vec::new();
        match server {
            Some(a) => self.settings.pdm.cloud_servers.retain(|s| s.address != a),
            None => {
                self.settings.pdm.cloud_resume = None;
                forget.push(SECRET_ACCOUNT);
                self.cloud_afresh(false);
            }
        }
        self.save_settings();
        let st = &self.settings.pdm;
        let needed = st.cloud_servers.iter().any(|s| s.delete_later)
            || st.cloud_resume.as_ref().is_some_and(|r| r.delete_later);
        if !needed {
            forget.push(TOKEN_ACCOUNT);
        }
        // a recorded one kept nothing in the user's keychain
        if (!self.pdm.cloud.record || !self.settings_persist) && self.here_worker().is_ok() {
            self.cloud_keychain(Vec::new(), forget);
        }
    }

    /// The set-up's pages empty, as they first open.
    pub(crate) fn cloud_afresh(&mut self, open: bool) {
        let cs = &mut self.pdm.cloud;
        *cs = CloudSetup {
            record: cs.record,
            real: cs.real,
            recorded: cs.recorded.take(),
            lacks: std::mem::take(&mut cs.lacks),
            open,
            ..CloudSetup::default()
        };
        for k in crate::pdm_cloud::FIELDS {
            self.pdm.view.texts.remove(*k);
        }
    }
}

/// The deletion's thread did not start.
fn stopped(run: &Arc<Mutex<Deletion>>, e: &std::io::Error) {
    let mut g = run.lock().unwrap_or_else(|e| e.into_inner());
    g.running = false;
    let why = CloudError::Other(cad_words::Text::verbatim(e.to_string())).text();
    if let Some((_, st)) = g
        .steps
        .iter_mut()
        .find(|(_, st)| !matches!(st, StepState::Done { .. }))
    {
        *st = StepState::Failed(why);
    }
}
