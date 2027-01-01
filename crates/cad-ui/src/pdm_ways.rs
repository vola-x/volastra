//! Imbrex's ways in and out: where a
//! server runs, Connect to Imbrex… (the Imbrex tab at its three ways in:
//! join a team, set one up on this computer, set one up in the cloud), and
//! Disconnect…, which takes this computer back to them. No GPUI; the views
//! are `pdm_ways_views`.
//!
//! Not connected is Imbrex off (`settings.pdm.enabled`): the switch
//! that turned it on is gone, and a way in turns it on as it begins
//! ([`AppState::pdm_turn_on`]).

use crate::app_state::{AppState, PageTab};
use crate::pdm_worker::Apply;
use cad_brand::PDM;
use cad_words::ui::pdm_ways as words;
use futures::FutureExt as _;
use serde_json::Value;

/// Where a server runs, as each page says it first (its figure, and "On
/// this computer", "On your network" or "In the cloud" in the figure's
/// colour).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    /// The local Imbrex server: one Set Up on This Computer made, at this
    /// computer's own address or at its address on the network, or any at
    /// this computer's own address.
    Local,
    /// Another computer's on this network: a private address or a name on
    /// it.
    Network,
    /// Anywhere else.
    Cloud,
}

/// The three ways in, each with its figure (`pdm.invite`,
/// `pdm.host_local`, `pdm.host_cloud`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Join,
    Local,
    Cloud,
}

impl From<Host> for Way {
    fn from(h: Host) -> Way {
        match h {
            Host::Local | Host::Network => Way::Local,
            Host::Cloud => Way::Cloud,
        }
    }
}

/// Disconnect…'s dialog: its switches, all off as it opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disconnect {
    /// Stop the local Imbrex server too (only shown for one).
    pub stop_local: bool,
    /// Delete what was downloaded into the cache, working copies kept.
    pub delete_files: bool,
    /// Unlock the branches locked here whose working copy has no changes.
    pub unlock_unchanged: bool,
    /// Under way: the unlocks are asked for, then it disconnects.
    pub going: bool,
}

/// The local Imbrex server's Stop Server… or Delete Server…, asking
/// (the Server page's Warning Zone).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalAsk {
    Stop,
    /// Under way once `going`: stopped, its folder deleted, disconnected.
    Delete {
        going: bool,
    },
}

/// Said of a local server an older build ran without a container engine: the
/// app never stops, starts or deletes it (no such server is met again).
pub const OLDER_LOCAL: cad_words::Msg = words::THIS_LOCAL_IMBREX_SERVER_WAS_SET;

/// Delete Server…'s field: the organisation's name, typed to confirm.
pub const DELETE_ORG: &str = "delete.org";

/// Whether an address is this computer's own.
pub fn is_loopback(address: &str) -> bool {
    let host = host_of(address);
    host == "localhost" || host == "127.0.0.1" || host == "::1" || host.starts_with("127.")
}

/// Whether an address is on this computer's network: a private address,
/// or a name only a network knows (`nas`, `nas.local`), as plain http is
/// allowed to (`pdm_state::server_url`).
pub fn on_network(address: &str) -> bool {
    let host = host_of(address);
    if host.is_empty() {
        return false;
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(ip) => crate::pdm_link::private_address(ip),
        Err(_) => host.ends_with(".local") || !host.contains('.'),
    }
}

/// An address's host, lower case, without its brackets or port.
fn host_of(address: &str) -> String {
    let url = crate::pdm_state::server_url(address);
    let host = url
        .split("://")
        .nth(1)
        .unwrap_or(&url)
        .split('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    // [::1]:7341 is an address in brackets, then the port
    match host.strip_prefix('[') {
        Some(rest) => rest.split(']').next().unwrap_or_default().to_owned(),
        None => host.split(':').next().unwrap_or_default().to_owned(),
    }
}

impl AppState {
    /// Where the server this computer uses runs.
    /// By the address in use: a local server's folder stays known after
    /// Disconnect…, and the next server may be anywhere. This computer's
    /// own address, or the address its own server was set up at (on the
    /// network, Computers on This Network's), is this computer's.
    pub(crate) fn pdm_host(&self) -> Host {
        let st = &self.settings.pdm;
        let set_up_here = {
            use crate::pdm_state::server_url;
            !st.local.trim().is_empty()
                && !st.local_address.trim().is_empty()
                && server_url(&st.local_address) == server_url(&st.server)
        };
        if is_loopback(&st.server) || set_up_here {
            Host::Local
        } else if on_network(&st.server) {
            Host::Network
        } else {
            Host::Cloud
        }
    }

    /// The local Imbrex server Set Up on This Computer made is the server
    /// in use: its folder known, and the address in use this computer's own
    /// (a local server listens on 127.0.0.1). Stop, Delete and Start Server
    /// act on it only then.
    pub(crate) fn pdm_local_in_use(&self) -> bool {
        let st = &self.settings.pdm;
        if st.local.trim().is_empty() {
            return false;
        }
        // its own address when known: another server on this computer, at
        // another port, is not it
        if !st.local_address.trim().is_empty() {
            use crate::pdm_state::server_url;
            return server_url(&st.local_address) == server_url(&st.server);
        }
        self.pdm_host() == Host::Local
    }

    /// Not connected: Imbrex off, or on with no server to connect to yet
    /// (a way in begun, nothing set). The tab shows its three ways in.
    pub(crate) fn pdm_not_connected(&self) -> bool {
        !self.pdm.on() || (self.settings.pdm.server.trim().is_empty() && self.pdm.me.is_none())
    }

    /// Turns Imbrex on for a way in that is beginning (Join, Set Up): the
    /// worker started, nothing asked of a server. No address is assumed:
    /// a computer never connected forgets the old default, this
    /// computer's own address, which could be another install's server
    /// (the way in gives the address it uses).
    pub(crate) fn pdm_turn_on(&mut self) -> Result<(), cad_words::Text> {
        if self.pdm.on() {
            return Ok(());
        }
        let st = &mut self.settings.pdm;
        if st.me.is_none() && self.pdm.token.is_none() {
            st.server = String::new();
        }
        st.enabled = true;
        if let Err(e) = self.pdm_start() {
            self.settings.pdm.enabled = false;
            return Err(e);
        }
        self.save_settings();
        Ok(())
    }

    /// The Imbrex tab, shown: its three ways in while not connected.
    pub(crate) fn pdm_front_door(&mut self) {
        self.settings_commit();
        self.settings_view = None;
        self.get_started = false;
        self.pdm.view.tab_open = true;
        self.start_page = true;
        self.page_tab = PageTab::Pdm;
    }

    /// `pdm.connect` and `pdm.disconnect`; `None` when `id` is
    /// neither.
    pub(crate) fn pdm_ways_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        Some(match id {
            // the three ways in, wherever asked from
            "pdm.connect" => {
                self.pdm_front_door();
                Ok(())
            }
            "pdm.disconnect" => self.pdm_disconnect(args),
            "pdm.copy_mismatch" => self.pdm_copy_mismatch(),
            "pdm.stop_local" => self.pdm_stop_local(args),
            "pdm.delete_local" => self.pdm_delete_local(args),
            _ => return None,
        })
    }

    /// Copy Message for Admin: what a member sends an admin when the server
    /// is out of date, on the clipboard.
    fn pdm_copy_mismatch(&mut self) -> Result<(), cad_words::Text> {
        let older = matches!(
            self.pdm.link,
            crate::pdm_state::Link::Mismatch { server: Some(n) }
                if n < pdm_protocol::PROTOCOL
        );
        if !older {
            return Err(words::THE_IMBREX_SERVER_IS_NOT_OUT.into());
        }
        let url = crate::pdm_state::server_url(&self.settings.pdm.server);
        let address = url
            .split("://")
            .nth(1)
            .unwrap_or(&url)
            .trim_end_matches('/')
            .to_owned();
        let versions = self
            .pdm
            .server_said
            .as_ref()
            .map(|(v, n)| format!(" {}", crate::pdm_version::both(v, Some(*n))))
            .unwrap_or_default();
        let text = words::the_imbrex_server_at_address_must(&address, &versions).to_string();
        self.run_result(
            "edit.copy_value",
            serde_json::json!({ "text": text, "key": "copy-mismatch" }),
        )
    }

    /// The local Imbrex server, the one Set Up on This Computer made.
    /// Refused unless it is the server in use: Delete asks for the
    /// organisation in use's name, and acts on this folder.
    fn pdm_local_folder(&self) -> Result<std::path::PathBuf, cad_words::Text> {
        let local = self.settings.pdm.local.trim();
        if local.is_empty() {
            return Err(words::NO_LOCAL_IMBREX_SERVER_IS_SET.into());
        }
        if !self.pdm_local_in_use() {
            return Err(words::THIS_COMPUTER_IS_NOT_USING_THE.into());
        }
        Ok(std::path::PathBuf::from(local))
    }

    /// Stop Server…: `{}` or `{"what": "open"}` asks; `{"what": "go"}`
    /// stops it (its folder kept); `{"what": "cancel"}` closes.
    fn pdm_stop_local(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        match args.get("what").and_then(Value::as_str).unwrap_or("open") {
            "open" => {
                self.pdm_local_folder()?;
                self.pdm.local_ask = Some(LocalAsk::Stop);
                self.pdm.view.dialog_error = None;
                Ok(())
            }
            "cancel" => {
                self.pdm.local_ask = None;
                self.pdm.view.dialog_error = None;
                Ok(())
            }
            // closed once it stopped: a refusal is said in the dialog
            "go" => {
                let r = self.pdm_local_server(&serde_json::json!({ "run": false }));
                if r.is_ok() {
                    self.pdm.local_ask = None;
                }
                r
            }
            other => Err(words::stop_server_has_no_other(&other)),
        }
    }

    /// Delete Server…: `{}` or `{"what": "open"}` asks; `{"what": "go"}`
    /// deletes it once the organisation's name is typed
    /// ([`DELETE_ORG`]): stopped, its folder deleted (only one that is an
    /// Imbrex server's folder), then disconnected; `{"what": "cancel"}`
    /// closes.
    fn pdm_delete_local(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        match args.get("what").and_then(Value::as_str).unwrap_or("open") {
            "open" => {
                self.pdm_local_folder()?;
                self.pdm.view.texts.remove(DELETE_ORG);
                self.pdm.view.dialog_error = None;
                self.pdm.local_ask = Some(LocalAsk::Delete { going: false });
                self.run("pdm.edit", serde_json::json!({ "key": DELETE_ORG }));
                Ok(())
            }
            "cancel" => {
                if self.pdm.local_ask != Some(LocalAsk::Delete { going: true }) {
                    self.pdm.local_ask = None;
                    self.pdm.view.texts.remove(DELETE_ORG);
                }
                Ok(())
            }
            "go" => self.pdm_delete_local_go(),
            other => Err(words::delete_server_has_no_other(&other)),
        }
    }

    /// Whether what is typed in Delete Server… is the organisation's name.
    pub(crate) fn pdm_delete_confirmed(&self) -> bool {
        let org = self.pdm.org_name().unwrap_or_default().trim();
        !org.is_empty() && self.pdm.view.text(DELETE_ORG).trim() == org
    }

    fn pdm_delete_local_go(&mut self) -> Result<(), cad_words::Text> {
        if self.pdm.local_ask != Some(LocalAsk::Delete { going: false }) {
            return Ok(());
        }
        self.pdm_commit_field();
        if !self.pdm_delete_confirmed() {
            let org = self.pdm.org_name().unwrap_or_default().to_owned();
            return Err(words::type_org_to_confirm(&org));
        }
        let folder = self.pdm_local_folder()?;
        if self.pdm.worker.is_none() {
            return Err(crate::pdm_state::TURN_ON.into());
        }
        // Set Up on This Computer's install: the compose and its volumes
        // deleted through its container engine, then its files
        if self.pdm_local_is_container() {
            // going once it has begun: one refused (another runs) is said
            self.pdm_here_delete(move |s, r| s.pdm_deleted(&folder, r))?;
            self.pdm.local_ask = Some(LocalAsk::Delete { going: true });
            return Ok(());
        }
        // one an older build ran without a container engine: never deleted
        // from the app
        Err(OLDER_LOCAL.into())
    }

    /// What came of Delete Server…: the folder forgotten if it is still
    /// the one named, then disconnected if Delete is still asked for (a
    /// sign-out or Disconnect meanwhile stands as it is).
    fn pdm_deleted(&mut self, deleted: &std::path::Path, gone: Result<(), cad_words::Text>) {
        match gone {
            Ok(()) => {
                log::info!("{PDM}: the local server and its folder are deleted");
                self.pdm.view.texts.remove(DELETE_ORG);
                if crate::files::same_path(
                    std::path::Path::new(self.settings.pdm.local.trim()),
                    deleted,
                ) {
                    let st = &mut self.settings.pdm;
                    st.local = String::new();
                    st.local_address = String::new();
                    st.local_engine = String::new();
                    self.save_settings();
                }
                if self.pdm.local_ask == Some(LocalAsk::Delete { going: true }) {
                    self.pdm.local_ask = None;
                    self.pdm_disconnect_finish(Vec::new());
                }
                // the database's copies from before each update stay, and the
                // reader could not know it
                let kept = deleted.join("backups");
                if kept.is_dir() {
                    self.say_status(
                        words::the_local_imbrex_server_is_deleted(&kept.display()),
                        false,
                    );
                } else {
                    self.say_status(words::THE_LOCAL_IMBREX_SERVER_IS_DELETED_2, false);
                }
            }
            Err(e) => {
                if self.pdm.local_ask == Some(LocalAsk::Delete { going: true }) {
                    self.pdm.local_ask = Some(LocalAsk::Delete { going: false });
                    self.pdm.view.dialog_error = Some(e);
                } else {
                    self.pdm_say_failed(e);
                }
            }
        }
    }

    /// Disconnect…: `{}` or `{"what": "open"}` asks; `{"what": "stop_local"
    /// | "delete_files" | "unlock_unchanged"}` flips a switch;
    /// `{"what": "go"}` disconnects; `{"what": "cancel"}` closes.
    fn pdm_disconnect(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let what = args.get("what").and_then(Value::as_str).unwrap_or("open");
        match what {
            "open" => {
                if !self.pdm.on() {
                    return Err(words::NOT_CONNECTED_TO_IMBREX.into());
                }
                self.pdm.disconnect = Some(Disconnect::default());
                self.pdm.view.dialog_error = None;
                // the cache's size, for "6 GB on this computer"
                self.pdm_check_store();
                Ok(())
            }
            // nothing to cancel once it runs: it finishes and disconnects
            "cancel" => {
                if !self.pdm.disconnect.as_ref().is_some_and(|d| d.going) {
                    self.pdm.disconnect = None;
                    self.pdm.view.dialog_error = None;
                }
                Ok(())
            }
            "stop_local" | "delete_files" | "unlock_unchanged" => {
                let Some(d) = self.pdm.disconnect.as_mut() else {
                    return Ok(());
                };
                let flag = match what {
                    "stop_local" => &mut d.stop_local,
                    "delete_files" => &mut d.delete_files,
                    _ => &mut d.unlock_unchanged,
                };
                *flag = args.get("value").and_then(Value::as_bool).unwrap_or(!*flag);
                Ok(())
            }
            "go" => self.pdm_disconnect_go(),
            other => Err(words::disconnect_has_no_other(&other)),
        }
    }

    /// Disconnects: the unchanged branches unlocked first when asked (on
    /// the server, so it needs it), then what was downloaded deleted when
    /// asked, then signed out, the server forgotten, Imbrex off, and the
    /// three ways in shown. The account stays on the server.
    ///
    /// A way out is never refused: what cannot be done now (no connection
    /// to unlock with, no store known to delete from, a server this app
    /// cannot stop) is passed over, and said once it is disconnected.
    fn pdm_disconnect_go(&mut self) -> Result<(), cad_words::Text> {
        let Some(d) = self.pdm.disconnect.clone() else {
            return Ok(());
        };
        if d.going {
            return Ok(());
        }
        let client = self.pdm.worker.as_ref().and_then(|w| w.client());
        let mut notes: Vec<cad_words::Text> = Vec::new();
        let online = self.pdm.link == crate::pdm_state::Link::Online;
        let unlock = d.unlock_unchanged && client.is_some() && online;
        if d.unlock_unchanged && !unlock {
            notes.push(words::YOUR_LOCKED_FILES_STAY_LOCKED_SIGN.into());
        }
        // this server's store: who is signed in says it, else Settings kept
        // it from the last connection
        let store = self
            .pdm
            .me
            .as_ref()
            .map(|m| m.org.store)
            .or(self.settings.pdm.store_id);
        let cache = std::path::PathBuf::from(&self.settings.pdm.cache);
        // on this computer: deleted signed in or not, this server's when
        // it is known, else every server's in the cache (working copies kept)
        let delete = d.delete_files;
        if !(unlock || delete) {
            self.pdm_disconnect_finish(notes);
            return Ok(());
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            if delete {
                notes.push(words::the_downloaded_files_were_not_deleted(
                    &(crate::file_views::home_relative(&cache)),
                ));
            }
            self.pdm_disconnect_finish(notes);
            return Ok(());
        };
        if let Some(x) = self.pdm.disconnect.as_mut() {
            x.going = true;
        }
        w.spawn_any(move |_| {
            async move {
                let mut unlocked = 0usize;
                let mut refused = 0usize;
                // the working copies not read: none unlocked, and said so,
                // never counted as one file refused
                if unlock && let Some(c) = &client {
                    match c.heads().await {
                        Ok(heads) => {
                            for h in heads.into_iter().filter(|h| h.editing) {
                                let pdm_protocol::Follow::Branch(b) = h.line else {
                                    continue;
                                };
                                match c.has_work(h.item, b).await {
                                    Ok(false) => match c.unlock(h.item, b, false).await {
                                        Ok(()) => unlocked += 1,
                                        Err(_) => refused += 1,
                                    },
                                    Ok(true) => {}
                                    Err(_) => refused += 1,
                                }
                            }
                            if refused > 0 {
                                notes.push(words::refused_files_could_not_be_unlocked(refused));
                            }
                        }
                        Err(e) => notes.push(words::your_locked_files_stay_locked_trim(&(crate::pdm_state::say(&e).render().trim_end_matches('.')))),
                    }
                }
                // with the connection, else from the cache's folder alone
                let freed = if !delete {
                    Ok(0)
                } else if let Some(c) = &client {
                    c.forget_downloads().await
                } else if let Some(store) = store {
                    crate::pdm_link::Link::forget_downloads_at(cache, store).await
                } else {
                    // which server's is not known: each server's folder in
                    // the cache (named by its store), working copies kept
                    let mut n = 0usize;
                    let mut failed = None;
                    for store in store_folders(&cache) {
                        match crate::pdm_link::Link::forget_downloads_at(cache.clone(), store)
                            .await
                        {
                            Ok(k) => n += k,
                            Err(e) => failed = Some(e),
                        }
                    }
                    match failed {
                        Some(e) if n == 0 => Err(e),
                        _ => Ok(n),
                    }
                };
                if let Err(e) = &freed {
                    notes.push(words::the_downloaded_files_were_not_deleted_2(&(crate::pdm_state::say(e).render().trim_end_matches('.'))));
                }
                Box::new(move |s: &mut AppState| {
                    log::info!(
                        "{PDM}: disconnecting, {unlocked} unlocked, {refused} not, {:?} versions deleted here",
                        freed.ok()
                    );
                    s.pdm_disconnect_finish(notes);
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    /// The local Imbrex server in use is one this app can stop: one Set Up
    /// on This Computer made. One an older build ran is never stopped from
    /// here.
    pub(crate) fn pdm_local_stoppable(&self) -> bool {
        self.pdm_local_in_use() && self.pdm_local_is_container()
    }

    /// The rest of Disconnect, once the server was asked what it had to
    /// be: signed out, the local Imbrex server stopped when asked, the
    /// server forgotten, Imbrex off, the three ways in shown. What could
    /// not be done (`notes`) is said in a warning's toast.
    pub(crate) fn pdm_disconnect_finish(&mut self, mut notes: Vec<cad_words::Text>) {
        let d = self.pdm.disconnect.take().unwrap_or_default();
        self.pdm.view.dialog_error = None;
        let stoppable = self.pdm_local_stoppable();
        if self.pdm.token.is_some() || self.pdm.me.is_some() {
            let _ = self.pdm_sign_out(&serde_json::json!({ "now": true }));
        }
        if d.stop_local {
            let stopped = if stoppable {
                self.pdm_local_server(&serde_json::json!({ "run": false }))
            } else {
                Err(OLDER_LOCAL.into())
            };
            if let Err(e) = stopped {
                notes.push(cad_words::app::sentence(
                    words::the_local_imbrex_server_was_not(&e.render().trim_end_matches('.')),
                ));
            }
        }
        // forgotten here: the next way in starts from nothing. The local
        // server's folder stays known (`local`): it is still on this
        // computer, running or stopped
        self.settings.pdm.server = String::new();
        self.settings.pdm.me = None;
        self.settings.pdm.store_id = None;
        self.pdm.hello = None;
        self.pdm.server_said = None;
        self.pdm.server_link = None;
        self.pdm.check = crate::pdm_state::Check::None;
        self.run(
            "settings.set",
            serde_json::json!({ "key": "pdm.enabled", "value": false }),
        );
        self.pdm_front_door();
        if notes.is_empty() {
            self.say_status(words::DISCONNECTED_FROM_IMBREX_YOUR_ACCOUNT_WAS, false);
            // said where it is seen, and gone by itself
            self.toast(true, words::DISCONNECTED_FROM_IMBREX, None, None);
        } else {
            self.pdm_alert(
                words::DISCONNECTED_FROM_IMBREX,
                // one sentence after another, each in the language showing
                notes.into_iter().reduce(cad_words::app::sentences),
                Vec::new(),
            );
        }
    }
}

/// The servers' folders in the cache at `root`: each named by its store's
/// id (`pdm_client::cache::Cache::open`).
fn store_folders(root: &std::path::Path) -> Vec<pdm_protocol::StoreId> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| uuid::Uuid::parse_str(&e.file_name().to_string_lossy()).ok())
        .map(pdm_protocol::StoreId)
        .collect()
}
