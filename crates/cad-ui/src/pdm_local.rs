//! This computer's own Imbrex server, the one Set Up on This Computer made
//! (`pdm_here`, its container engine's): started, updated and stopped
//! (`pdm.local_server`), and Settings' the PDM page as it shows. The
//! server is a program of its own (`imbrex-server`, in `imbrex/`), never
//! part of this app. No GPUI.

use crate::app_state::AppState;
use crate::pdm_state::{Check, Link};
use cad_words::ui::pdm_local as words;
use serde_json::Value;

/// The user's full name as this computer has it, for their account.
pub(crate) fn full_name() -> String {
    if !cfg!(target_os = "macos") {
        return String::new();
    }
    std::process::Command::new("/usr/bin/id")
        .arg("-F")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default()
}

impl AppState {
    /// The PDM page's typed fields, in Tab's order.
    pub(crate) fn pdm_tab_order(&self) -> Vec<&'static str> {
        if !self.pdm.on() {
            return Vec::new();
        }
        if matches!(self.pdm.link, Link::SignedOut) || self.pdm.me.is_none() {
            vec!["pdm.server", "pdm.email", "pdm.password"]
        } else {
            vec!["pdm.server"]
        }
    }

    /// Settings shows the PDM page: not signed in, the server typed is
    /// checked by itself, so the page says at once what is there.
    pub(crate) fn pdm_page_shown(&mut self) {
        let shown = self
            .settings_view
            .as_ref()
            .is_some_and(|v| v.page == crate::settings::Page::Pdm);
        if shown
            && self.pdm.on()
            && self.pdm.token.is_none()
            && matches!(self.pdm.check, Check::None)
        {
            let _ = self.pdm_check_server();
        } else if shown && self.pdm.on() {
            // what runs here, as the page shows it
            self.pdm_servers_look(false);
        }
    }

    /// `pdm.local_server {"run": true | false}`: starts the server
    /// Set Up on This Computer made, updating it when it is older than this
    /// app, or stops it (its folder and volumes kept).
    pub(crate) fn pdm_local_server(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let run = args.get("run").and_then(Value::as_bool).unwrap_or(true);
        // run over a server of another version: only an older one, whose
        // database this app's image moves on; a newer one's database
        // is refused by the older image
        let mismatch = match self.pdm.link {
            Link::Mismatch { server } => Some(server),
            _ => None,
        };
        if run
            && let Some(server) = mismatch
            && !server.is_some_and(|n| n < pdm_protocol::PROTOCOL)
        {
            return Err(match server {
                Some(_) => words::THIS_VOLASTRA_IS_OLDER_THAN_THE.into(),
                None => words::WHICH_IS_OLDER_THE_SERVER_OR.into(),
            });
        }
        // run over a server of another version, it is updated: an Admin's
        // alone, whichever button or script asks
        if run && mismatch.is_some() && !self.pdm.org_admin() {
            return Err(words::ONLY_AN_ADMIN_CAN_UPDATE_THE.into());
        }
        // started, it becomes the server in use: never under someone signed
        // in to a server elsewhere, who would be moved off it (this
        // computer's own at its address on the network is not elsewhere)
        let server = &self.settings.pdm.server;
        if run
            && self.pdm.token.is_some()
            && !server.trim().is_empty()
            && self.pdm_host() != crate::pdm_ways::Host::Local
        {
            let org = self.pdm.org_name().unwrap_or(words::AN_ORGANISATION.text());
            return Err(words::signed_in_to_org_disconnect_first(&org));
        }
        // Set Up on This Computer's install: its container engine's
        if self.pdm_local_is_container() {
            use crate::pdm_here::Op;
            return match (run, mismatch.is_some()) {
                (false, _) => self.pdm_here_server(Op::Stop, None),
                // Update Server: its dialog shows each step as it runs
                (true, true) => self.pdm_update_server(),
                // Start Imbrex: the same dialog
                (true, false) => self.pdm_start_server(),
            };
        }
        // a folder an older build made, its server on an installed Postgres:
        // nothing here runs it any more
        Err(if self.settings.pdm.local.trim().is_empty() {
            words::NO_IMBREX_SERVER_WAS_SET_UP.into()
        } else {
            crate::pdm_ways::OLDER_LOCAL.into()
        })
    }
}
