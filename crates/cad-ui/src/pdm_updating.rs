//! An Imbrex server being updated, as everyone connected to it sees it, and
//! how an Admin updates one that has the updater (`pdm_protocol::updates`).
//!
//! The server tells each connection as an update goes on. While it is away
//! its proxy still answers for it, which is asked when the connection is
//! lost: so "being updated" is said in place of "offline", to someone who
//! opens the app in the middle of one too. Everyone gets a toast as it begins
//! and as it ends; the Admin who pressed Update Server has its dialog
//! (`pdm_server_job`, `Kind::Remote`).
//!
//! An update run from a computer ([`ServerUpdate::by_hand`], the local
//! server's) has no one to say how it goes: it is over once this computer is
//! connected again. No GPUI.

use crate::app_state::AppState;
use crate::pdm_link::{Server, http};
use crate::pdm_state::{Link, Pdm, server_url};
use crate::pdm_worker::Apply;
use cad_words::ui::pdm_updating as words;
use futures::FutureExt;
use pdm_protocol::methods::{AnnounceUpdate, StartUpdate};
use pdm_protocol::{PROTOCOL, ServerUpdate, UpdateState, UpdateTo};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// How often the proxy is asked while an update runs, and while the server is
/// away for a reason not known.
const ASK_RUNNING: Duration = Duration::from_secs(2);
const ASK_AWAY: Duration = Duration::from_secs(5);
/// Nothing new heard for this long, an update is not said to be under way any
/// more: its parts take a long time only on a large database.
const QUIET: Duration = Duration::from_secs(45 * 60);
/// One run from a computer, which tells no more: it stops the server within
/// the first, or failed before it did, and the server is back within the second.
const STOPS_WITHIN: Duration = Duration::from_secs(3 * 60);
const BACK_WITHIN: Duration = Duration::from_secs(15 * 60);

/// What is known of the server's updates.
#[derive(Default)]
pub struct Updating {
    /// The one under way, or the last one heard of.
    now: Option<ServerUpdate>,
    heard: Option<Instant>,
    asked: Option<Instant>,
    asking: bool,
    /// The toast that says one is under way.
    toast: Option<u64>,
    /// The server has the updater, as its hello said.
    pub(crate) updater: bool,
}

/// The server's version beside the one this app comes with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    UpToDate,
    /// Older, and the two still work together.
    Available,
    /// Older, and they do not.
    Required,
}

impl Standing {
    pub fn said(self) -> cad_words::Msg {
        match self {
            Standing::UpToDate => words::UP_TO_DATE,
            Standing::Available => words::UPDATE_AVAILABLE,
            Standing::Required => words::UPDATE_REQUIRED,
        }
    }
}

/// How a server of `version` and API `protocol` stands; none when it is the
/// app that is older.
pub fn standing(version: &str, protocol: u32) -> Option<Standing> {
    match protocol.cmp(&PROTOCOL) {
        std::cmp::Ordering::Less => Some(Standing::Required),
        std::cmp::Ordering::Greater => None,
        std::cmp::Ordering::Equal if pdm_protocol::newer(cad_brand::SERVER_VERSION, version) => {
            Some(Standing::Available)
        }
        std::cmp::Ordering::Equal => Some(Standing::UpToDate),
    }
}

impl Pdm {
    /// The update of the server under way, if one is.
    pub fn server_updating(&self) -> Option<&ServerUpdate> {
        let u = self.updating.now.as_ref().filter(|u| u.running())?;
        let quiet = match u.by_hand {
            true if self.link == Link::Online => STOPS_WITHIN,
            true => BACK_WITHIN,
            false => QUIET,
        };
        self.updating
            .heard
            .is_some_and(|h| h.elapsed() < quiet)
            .then_some(u)
    }

    /// How the server's version stands, once it said it.
    pub fn server_standing(&self) -> Option<Standing> {
        let (version, protocol) = self.server_said.as_ref()?;
        standing(version, *protocol)
    }
}

impl AppState {
    /// Whether Update Server can update the server in use: by an Admin, on
    /// the one this computer runs, or one that has the updater.
    pub fn pdm_can_update(&self) -> bool {
        self.pdm.org_admin()
            && ((self.pdm_local_is_container() && self.pdm_local_in_use())
                || self.pdm.updating.updater)
    }

    /// `pdm.update_server`: the local server's update, or the dialog that
    /// asks before one with the updater is updated.
    pub(crate) fn pdm_update_command(&mut self) -> Result<(), cad_words::Text> {
        if self.server_job_running() {
            self.pdm.server_job.open = true;
            return Ok(());
        }
        if self.pdm.server_updating().is_some() {
            return Err(words::IMBREX_IS_BEING_UPDATED_ALREADY.into());
        }
        if !self.pdm.org_admin() {
            return Err(words::ONLY_AN_ADMIN_CAN_UPDATE_IMBREX.into());
        }
        match self.pdm.server_standing() {
            None if self.pdm.server_said.is_some() => {
                return Err(words::IMBREX_IS_NEWER_THAN_THIS_VOLASTRA.into());
            }
            Some(Standing::UpToDate) => return Err(words::IMBREX_IS_UP_TO_DATE.into()),
            _ => {}
        }
        if self.pdm_local_is_container() && self.pdm_local_in_use() {
            return self.pdm_update_server();
        }
        if !self.pdm.updating.updater {
            return Err(words::THIS_SERVER_IS_UPDATED_BY_HAND.into());
        }
        self.pdm_ask_remote_update();
        Ok(())
    }

    /// The server in use and this computer's token, to call it while the
    /// versions differ and the connection asks nothing.
    fn pdm_server_and_token(&self) -> Option<(Server, String)> {
        let server = Server::parse(&server_url(&self.settings.pdm.server)).ok()?;
        Some((server, self.pdm.token.clone()?))
    }

    /// Asks the server to update itself to this app's version.
    pub(crate) fn pdm_ask_update(&mut self) -> Result<(), cad_words::Text> {
        let (server, token) = self
            .pdm_server_and_token()
            .ok_or(words::SIGN_IN_TO_IMBREX_FIRST)?;
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        let to = UpdateTo {
            to: cad_brand::SERVER_VERSION.to_owned(),
        };
        w.spawn_any(move |_| {
            async move {
                let r = http::call::<StartUpdate>(&server, &token, &to).await;
                Box::new(move |s: &mut AppState| match r {
                    Ok(u) => s.pdm_updating_heard(u),
                    Err(e) => s.pdm_job_ran(Err(crate::pdm_state::say(&e))),
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    /// Tells everyone else connected that this computer is about to stop the
    /// server and update it. A server from before it knew the call says so,
    /// and the update goes on.
    pub(crate) fn pdm_announce_update(&mut self) {
        let Some((server, token)) = self.pdm_server_and_token() else {
            return;
        };
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        let to = UpdateTo {
            to: cad_brand::SERVER_VERSION.to_owned(),
        };
        w.spawn_any(move |_| {
            async move {
                if let Err(e) = http::call::<AnnounceUpdate>(&server, &token, &to).await {
                    log::info!("the update was not announced: {e}");
                }
                Box::new(|_: &mut AppState| {}) as Apply
            }
            .boxed()
        });
    }

    /// What the server, or its proxy while it is away, says of its update.
    pub(crate) fn pdm_updating_heard(&mut self, u: ServerUpdate) {
        let was = self.pdm.updating.now.as_ref();
        if was == Some(&u) || was.is_some_and(|w| w.began > u.began) {
            return;
        }
        let first = was.is_none_or(|w| w.began != u.began);
        let ours = self.pdm.server_job.follows();
        self.pdm.updating.now = Some(u.clone());
        self.pdm.updating.heard = Some(Instant::now());
        // over before this app heard of it
        if first && !u.running() && !ours {
            return;
        }
        if first && !ours {
            self.toast(
                true,
                words::imbrex_is_being_updated_to(&crate::pdm_version::shown(&u.to)),
                Some(words::YOU_CAN_KEEP_WORKING_SYNC_RESUMES.into()),
                None,
            );
            if let Some(t) = self.toasts.last_mut() {
                t.stays = true;
                self.pdm.updating.toast = Some(t.id);
            }
        }
        if ours {
            self.pdm_job_follow(&u);
        }
        if u.running() {
            return;
        }
        self.pdm_updating_toast_gone();
        if !ours {
            match u.state {
                UpdateState::Done => self.toast(
                    true,
                    words::imbrex_was_updated_to(&crate::pdm_version::shown(&u.to)),
                    None,
                    None,
                ),
                _ if u.put_back => {
                    self.pdm_alert(
                        words::IMBREX_WAS_NOT_UPDATED,
                        Some(words::THE_EARLIER_VERSION_IS_RUNNING.into()),
                        Vec::new(),
                    );
                }
                _ => {
                    self.pdm_alert(
                        words::THE_IMBREX_UPDATE_FAILED,
                        Some(words::THE_SERVER_IS_NOT_RUNNING_ASK.into()),
                        Vec::new(),
                    );
                }
            }
        }
        // its version now, and connected again at once
        let _ = self.pdm_check_server();
    }

    fn pdm_updating_toast_gone(&mut self) {
        if let Some(id) = self.pdm.updating.toast.take() {
            self.toasts.retain(|t| t.id != id);
        }
    }

    /// This computer's own update of the local server failed: what it announced
    /// is not under way any more.
    pub(crate) fn pdm_updating_stopped(&mut self) {
        if let Some(u) = self.pdm.updating.now.as_mut().filter(|u| u.by_hand) {
            u.state = UpdateState::Failed;
        }
    }

    /// This computer connected again: an update run from a computer is over.
    pub(crate) fn pdm_updating_connected(&mut self) {
        let Some(u) = self.pdm.updating.now.as_mut() else {
            return;
        };
        if !(u.by_hand && u.running()) {
            return;
        }
        u.state = UpdateState::Done;
        self.pdm_updating_toast_gone();
        if !self.pdm.server_job.running() {
            self.toast(true, words::IMBREX_IS_RUNNING_AGAIN, None, None);
        }
        let _ = self.pdm_check_server();
    }

    /// Every tick: the proxy asked how the update goes, while one runs and
    /// while the server is away. True when what shows changed.
    pub(crate) fn pdm_updating_tick(&mut self) -> bool {
        let p = &self.pdm;
        let running = p.server_updating().map(|u| u.by_hand);
        // quiet for too long: not said any more
        let stale = running.is_none() && p.updating.toast.is_some();
        if stale {
            self.pdm_updating_toast_gone();
        }
        let p = &self.pdm;
        let away =
            matches!(&p.link, Link::Offline { why, .. } if !why.starts_with(cad_brand::LINK));
        let every = match running {
            Some(false) => ASK_RUNNING,
            _ if away => ASK_AWAY,
            _ => return stale,
        };
        // a local server has no proxy that outlives it
        if p.updating.asking
            || p.updating.asked.is_some_and(|a| a.elapsed() < every)
            || self.pdm_local_in_use()
            || !self.settings.pdm.enabled
        {
            return stale;
        }
        let url = server_url(&self.settings.pdm.server);
        let (Ok(server), Some(w)) = (Server::parse(&url), self.pdm.worker.as_mut()) else {
            return stale;
        };
        self.pdm.updating.asked = Some(Instant::now());
        self.pdm.updating.asking = true;
        w.spawn_any(move |_| {
            async move {
                let r = http::updating(&server).await;
                Box::new(move |s: &mut AppState| {
                    s.pdm.updating.asking = false;
                    // another server's address typed since
                    if server_url(&s.settings.pdm.server) != url {
                        return;
                    }
                    if let Ok(u) = r {
                        s.pdm_updating_heard(u);
                    }
                }) as Apply
            }
            .boxed()
        });
        stale
    }

    /// `debug.pdm_here {"updater": <version>}` and `{"updating": {…}}`
    /// (scripts): the server heard as `version` and having the updater; an
    /// update of it heard as a `ServerUpdate`.
    pub(crate) fn harness_updating(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if let Some(v) = args.get("updater").and_then(Value::as_str) {
            let api = args.get("api").and_then(Value::as_u64);
            self.pdm.updating.updater = true;
            self.pdm.server_said = Some((v.to_owned(), api.map_or(PROTOCOL, |n| n as u32)));
        }
        if let Some(u) = args.get("updating") {
            let mut heard = json!({
                "from": "0.1.1-beta", "to": cad_brand::SERVER_VERSION,
                "part": "download", "state": "running", "began": 1,
            });
            if let (Some(all), Some(given)) = (heard.as_object_mut(), u.as_object()) {
                all.extend(given.clone());
            }
            // a script's own mistake, in the parser's words
            let u = serde_json::from_value(heard)
                .map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
            self.pdm_updating_heard(u);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_stands_by_its_api_then_its_version() {
        let ours = cad_brand::SERVER_VERSION;
        assert_eq!(standing(ours, PROTOCOL), Some(Standing::UpToDate));
        assert_eq!(standing("0.0.1", PROTOCOL), Some(Standing::Available));
        // newer, and still this app's API
        assert_eq!(standing("99.0.0", PROTOCOL), Some(Standing::UpToDate));
        assert_eq!(standing(ours, PROTOCOL - 1), Some(Standing::Required));
        assert_eq!(standing("99.0.0", PROTOCOL + 1), None);
    }
}
