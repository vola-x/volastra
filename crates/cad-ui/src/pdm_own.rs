//! Set Up on Your Own Server: a server the user installs on a machine of
//! their own with the image's compose, then names here by its address and
//! the setup code `init` printed. The first admin is made as Set Up on
//! This Computer makes it (`/v1/setup`), and this computer is signed in.
//!
//! Two pages: Install (the commands to run, then its address and setup
//! code), Next asking the server who it is; then You (the organisation and
//! the account), Set Up making them. The views are `pdm_own_views`.

use crate::app_state::AppState;
use crate::pdm_link::{Server, http};
use crate::pdm_state::{Check, say, server_url};
use crate::pdm_worker::Apply;
use cad_words::ui::pdm_own as words;
use futures::FutureExt;
use pdm_protocol::{HelloOrg, Setup};
use serde_json::{Value, json};

pub const ADDRESS: &str = "own.address";
pub const CODE: &str = "own.code";
pub const ORG: &str = "own.org";
pub const NAME: &str = "own.name";
pub const EMAIL: &str = "own.email";
pub const PASSWORD: &str = "own.password";

/// Each page's fields, in Tab's order.
pub const INSTALL_FIELDS: &[&str] = &[ADDRESS, CODE];
pub const YOU_FIELDS: &[&str] = &[ORG, NAME, EMAIL, PASSWORD];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum OwnPage {
    /// The commands, then its address and setup code.
    #[default]
    Install,
    /// The organisation and the first admin.
    You,
}

/// The dialog's state.
#[derive(Debug, Default)]
pub struct OwnSetup {
    pub open: bool,
    pub page: OwnPage,
    /// Next or Set Up waiting for the server: the buttons wait.
    pub asking: bool,
    pub error: Option<cad_words::Text>,
    /// The server Next found, as the client takes its address, and
    /// whether it asks for a setup code.
    pub server: Option<String>,
    /// Signed in: the organisation, and the address as typed.
    pub ready: Option<(String, String)>,
}

impl OwnSetup {
    /// The page's fields, in Tab's order.
    pub fn fields(&self) -> &'static [&'static str] {
        match self.page {
            OwnPage::Install => INSTALL_FIELDS,
            OwnPage::You => YOU_FIELDS,
        }
    }
}

/// The server's image as the commands name it: the one given, else a
/// placeholder until the image is published.
pub fn image_shown() -> String {
    std::env::var("PDM_SERVER_IMAGE")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "[image]".into())
}

/// The three commands to run on the server, `address` in them once typed.
pub fn commands(address: &str) -> String {
    let image = image_shown();
    let address = match address.trim() {
        "" => "[address]".to_owned(),
        a => server_url(a),
    };
    format!(
        "docker run --rm {image} compose --local-store > compose.yaml\n\
         docker run --rm {image} init --local-store --address {address} > .env\n\
         docker compose up -d"
    )
}

impl AppState {
    /// `pdm.own {"what": …}`: the dialog's every action.
    pub(crate) fn pdm_own(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let what = args.get("what").and_then(Value::as_str).unwrap_or("open");
        match what {
            "open" => {
                // signed in, setting up another server would move this
                // computer off its own (Join's rule)
                if self.pdm.token.is_some() && self.pdm.me.is_some() {
                    let org = self
                        .pdm
                        .org_name()
                        .unwrap_or(words::AN_ORGANISATION.text())
                        .to_owned();
                    return Err(words::signed_in_to_org_sign_out(&org));
                }
                // from Set Up in the Cloud's first page
                if self.pdm.cloud.open {
                    self.run("pdm.cloud", json!({ "what": "close" }));
                }
                if self.pdm.own.ready.is_some() {
                    self.own_close();
                }
                let o = &mut self.pdm.own;
                o.open = true;
                o.page = OwnPage::Install;
                o.error = None;
                self.run("pdm.edit", json!({ "key": ADDRESS }));
            }
            "close" => {
                if self.pdm.own.asking {
                    return Err(words::IT_IS_BEING_SET_UP_WAIT.into());
                }
                self.own_close();
            }
            // Use DigitalOcean instead
            "digitalocean" => {
                if self.pdm.own.asking {
                    return Err(words::IT_IS_BEING_SET_UP_WAIT.into());
                }
                self.own_close();
                return self.run_result("pdm.cloud", json!({ "what": "open" }));
            }
            "next" => return self.own_next(),
            "back" => {
                let o = &mut self.pdm.own;
                if o.asking {
                    return Err(words::IT_IS_BEING_SET_UP_WAIT.into());
                }
                o.page = OwnPage::Install;
                o.error = None;
            }
            "go" => return self.own_go(),
            // Imbrex is running's two buttons: the tab, and Invite there
            "open_imbrex" => {
                self.own_close();
                self.pdm_show_tab(None);
            }
            "invite" => {
                self.own_close();
                self.pdm_show_tab(None);
                return self.run_result("pdm.invite", json!({}));
            }
            other => return Err(words::pdm_own_nothing_to_other(&other)),
        }
        Ok(())
    }

    fn own_close(&mut self) {
        self.pdm.own = OwnSetup::default();
        for k in INSTALL_FIELDS.iter().chain(YOU_FIELDS) {
            self.pdm.view.texts.remove(*k);
        }
        if self
            .pdm
            .view
            .field
            .as_ref()
            .is_some_and(|f| f.key.starts_with("own."))
        {
            self.pdm.view.field = None;
        }
    }

    /// Why Next waits, while it does.
    pub fn own_next_waits(&self) -> Option<cad_words::Text> {
        if self.pdm.own.asking {
            return Some(words::ASKING_THE_SERVER.into());
        }
        if self.pdm.view.text(ADDRESS).trim().is_empty() {
            return Some(words::TYPE_THE_SERVERS_ADDRESS.into());
        }
        None
    }

    /// Next: the server asked who it is. One already set up, or one that
    /// asks for a setup code not given, stays on this page with why.
    fn own_next(&mut self) -> Result<(), cad_words::Text> {
        if let Some(why) = self.own_next_waits() {
            if self.pdm.own.asking {
                return Ok(());
            }
            self.pdm.own.error = Some(cad_words::app::sentence(why));
            return Ok(());
        }
        let typed = self.pdm.view.text(ADDRESS).trim().to_owned();
        let address = server_url(&typed);
        let shown = typed.clone();
        let server = Server::parse(&address).map_err(|e| e.text())?;
        let code = !self.pdm.view.text(CODE).trim().is_empty();
        self.here_worker()?;
        let o = &mut self.pdm.own;
        o.asking = true;
        o.error = None;
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.spawn_any(move |_| {
            async move {
                let r = http::hello(&server).await;
                Box::new(move |s: &mut AppState| {
                    let o = &mut s.pdm.own;
                    o.asking = false;
                    if !o.open {
                        return;
                    }
                    o.error = match r {
                        // the address just typed: which one, and what to check
                        Err(crate::pdm_link::Error::Offline(_)) => {
                            Some(words::nothing_answers_at_shown_check_the(&shown))
                        }
                        Err(e) => Some(say(&e)),
                        Ok(h) if h.set_up => Some(words::THIS_SERVER_IS_ALREADY_SET_UP.into()),
                        Ok(h) if h.needs_secret && !code => {
                            Some(words::PASTE_THE_SETUP_CODE_THE_SERVER.into())
                        }
                        Ok(_) => None,
                    };
                    if o.error.is_none() {
                        o.server = Some(address);
                        o.page = OwnPage::You;
                        s.run("pdm.edit", json!({ "key": ORG }));
                    }
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    /// Why Set Up waits, while it does: the form's first gap.
    pub fn own_go_waits(&self) -> Option<cad_words::Text> {
        let t = |k: &str| self.pdm.view.text(k).trim().to_owned();
        if self.pdm.own.asking {
            return Some(words::SETTING_IT_UP.into());
        }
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
        None
    }

    /// Set Up: the organisation and the first admin made with the setup
    /// code, this computer signed in, and Imbrex on at that server.
    fn own_go(&mut self) -> Result<(), cad_words::Text> {
        if let Some(why) = self.own_go_waits() {
            if !self.pdm.own.asking {
                self.pdm.own.error = Some(cad_words::app::sentence(why));
            }
            return Ok(());
        }
        let Some(address) = self.pdm.own.server.clone() else {
            self.pdm.own.page = OwnPage::Install;
            return Ok(());
        };
        let server = Server::parse(&address).map_err(|e| e.text())?;
        let t = |k: &str| self.pdm.view.text(k).trim().to_owned();
        let setup = Setup {
            org_name: t(ORG),
            email: t(EMAIL),
            name: t(NAME),
            password: self.pdm.view.text(PASSWORD).to_owned(),
            device_name: if self.fixed_clock {
                words::VOLASTRA_SCRIPTED.english().to_owned()
            } else {
                crate::pdm_state::device_name()
            },
            store_location: String::new(),
            secret: Some(t(CODE)).filter(|c| !c.is_empty()),
        };
        let email = setup.email.clone();
        self.here_worker()?;
        let o = &mut self.pdm.own;
        o.asking = true;
        o.error = None;
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        w.spawn_any(move |_| {
            async move {
                let hello = http::hello(&server).await.ok();
                let r = http::setup(&server, &setup).await;
                Box::new(move |s: &mut AppState| {
                    s.pdm.own.asking = false;
                    let session = match r {
                        Ok(session) => session,
                        // refused before anything was made: the setup code,
                        // which is on the first page
                        Err(crate::pdm_link::Error::Api(a))
                            if a.code == pdm_protocol::ErrorCode::Unauthorised =>
                        {
                            s.pdm.own.page = OwnPage::Install;
                            s.pdm.own.error = Some(crate::pdm_state::imbrex_said(a.message));
                            s.run("pdm.edit", json!({ "key": CODE }));
                            return;
                        }
                        Err(e) => {
                            s.pdm.own.error = Some(say(&e));
                            return;
                        }
                    };
                    let org = session.me.org.clone();
                    let st = &mut s.settings.pdm;
                    st.server = address.clone();
                    st.store = String::new();
                    s.pdm.check = Check::Found {
                        org: Some(org.name.clone()),
                        ms: 0,
                    };
                    s.pdm.hello = Some(HelloOrg {
                        name: org.name.clone(),
                        store_location: org.store_location,
                        id: Some(org.id),
                    });
                    s.pdm.server_said = hello.map(|h| (h.server_version, h.protocol));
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
                    s.pdm.view.texts.remove(PASSWORD);
                    s.pdm.own.ready = Some((org.name, address));
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    /// Enter in one of the dialog's fields: the next field, the page's
    /// last its button.
    pub(crate) fn pdm_own_enter(&mut self, key: &str) {
        let order = self.pdm.own.fields();
        match order
            .iter()
            .position(|o| *o == key)
            .and_then(|i| order.get(i + 1))
        {
            Some(n) => self.run("pdm.edit", json!({ "key": n })),
            None => self.pdm_own_main(),
        }
    }

    /// The page's main button: Next, Set Up, or Open Imbrex.
    pub(crate) fn pdm_own_main(&mut self) {
        let what = match (&self.pdm.own.ready, self.pdm.own.page) {
            (Some(_), _) => "open_imbrex",
            (None, OwnPage::Install) => "next",
            (None, OwnPage::You) => "go",
        };
        self.run("pdm.own", json!({ "what": what }));
    }
}
