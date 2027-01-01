//! Imbrex's trouble said where it cannot be missed (whatever has gone
//! wrong, the user is told correctly, concisely and promptly, in a place
//! they see, not only in the status bar). The banners in Settings and the
//! Imbrex tab say each state where the user looks for it; this puts the
//! same words in a toast as the state begins, with the banner's action,
//! wherever the user is working:
//!
//! - the server cannot be reached (Try Again), the local Imbrex server is
//!   stopped (Start Imbrex), Imbrex Link stopped (started again by itself);
//! - another Volastra holds Imbrex's files (Quit Other Volastras…);
//! - another server answers at the address; the server speaks another
//!   version (Open Settings, where the banner says what to do);
//! - this computer was signed out by the server, or its sign-in was not in
//!   the keychain (Sign In);
//! - the store's folder cannot be reached;
//! - the server has not answered a connection for a while.
//!
//! A state is said once it has held a moment (`hold`), so a restart of a
//! second or two shows nothing; its toast goes by itself once the state
//! ends, and "Connected to Imbrex again." says it came back. A toast the
//! user closed is not put up again until the trouble changes.

use crate::app_state::AppState;
use crate::pdm_state::{Link, StoreState};
use cad_words::ui::pdm_trouble as words;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// What the toasts know: the trouble seen and since when, and the one
/// shown (its kind and toast id).
#[derive(Default)]
pub struct TroubleToasts {
    seen: Option<(&'static str, Instant)>,
    shown: Option<(&'static str, u64)>,
    /// A trouble was said since it was last connected: its end is said.
    said: bool,
    /// Try Again was pressed: the toast goes, and comes back after the
    /// hold if it still cannot connect.
    pub(crate) retry: bool,
}

/// A trouble as its toast says it.
struct Now {
    /// Which trouble: a toast is put up again only for another.
    key: &'static str,
    title: cad_words::Text,
    detail: cad_words::Text,
    actions: Vec<(cad_words::Text, &'static str, Value)>,
    /// How long it holds before it is said.
    hold: Duration,
    /// What the connection said, behind the toast's Details.
    raw: Option<String>,
}

impl AppState {
    /// The trouble Imbrex is in now, as its toast says it; none when there
    /// is none, Imbrex is off, or the user is doing what ends it.
    fn pdm_trouble_now(&self) -> Option<Now> {
        let p = &self.pdm;
        if !self.settings.pdm.enabled || p.helper {
            return None;
        }
        // an update of the local server under way, its dialog open, or
        // its failure's toast showing: that says what is wrong, never a
        // toast offering Start or Update again beside it
        let u = &p.server_job;
        if u.open
            || u.running()
            || u.told
                .is_some_and(|id| self.toasts.iter().any(|t| t.id == id))
        {
            return None;
        }
        // an update's toast says why it is away (`pdm_updating`)
        if p.link != Link::Online && p.server_updating().is_some() {
            return None;
        }
        let server = self.settings.pdm.server.trim().to_owned();
        let words = || p.trouble(&server);
        let short = Duration::from_secs(3);
        Some(match &p.link {
            // started again by itself: said only when it is not back soon
            Link::Offline { why, .. } if why.starts_with(cad_brand::LINK) => Now {
                key: "link",
                title: words::IMBREX_LINK_STOPPED.into(),
                detail: cad_words::Text::from(words::VOLASTRA_IS_STARTING_IT_AGAIN_SYNC),
                actions: Vec::new(),
                hold: Duration::from_secs(6),
                raw: None,
            },
            // the user pressed Start Imbrex: the banner says it starts
            Link::Offline { .. } if self.pdm_local_in_use() && p.here.starting.is_some() => {
                return None;
            }
            Link::Offline { .. } if self.pdm_local_in_use() => Now {
                key: "local",
                title: words::THE_LOCAL_IMBREX_SERVER_IS_STOPPED.into(),
                detail: words::SYNC_IS_DISABLED_FOR_EVERYONE_UNTIL.into(),
                actions: vec![(
                    words::START_IMBREX.into(),
                    "pdm.local_server",
                    json!({ "run": true }),
                )],
                hold: short,
                raw: None,
            },
            Link::Offline { why, .. } => {
                let w = words()?;
                Now {
                    key: "offline",
                    title: cad_words::app::sentence(w.title.clone()),
                    detail: w.detail.clone(),
                    actions: vec![(
                        words::TRY_AGAIN.into(),
                        "pdm.check_server",
                        json!({ "connect": true }),
                    )],
                    hold: short,
                    raw: Some(why.english()),
                }
            }
            // shorter than Settings' banner, which says how and why: a
            // toast says what to do
            Link::Busy { by, .. } => {
                let w = words()?;
                Now {
                    key: "busy",
                    title: cad_words::app::sentence(w.title.clone()),
                    detail: match by {
                        Some(h) => words::one_volastra_at_a_time_can(&h.pid),
                        None => words::ONE_VOLASTRA_AT_A_TIME_CAN_2.into(),
                    },
                    actions: vec![(
                        words::QUIT_OTHER_VOLASTRAS.into(),
                        "pdm.quit_others",
                        json!({}),
                    )],
                    hold: short,
                    raw: None,
                }
            }
            Link::Elsewhere { org } => {
                let w = words()?;
                let ours = self.settings.pdm.me.as_ref().map(|m| m.org.name.clone());
                Now {
                    key: "elsewhere",
                    title: cad_words::app::sentence(w.title.clone()),
                    detail: match (org, ours) {
                        (Some(other), Some(ours)) => {
                            words::it_is_other_s_server_this(&other, &ours)
                        }
                        (None, Some(ours)) => words::it_is_a_server_not_set(&ours),
                        _ => w.detail.into(),
                    },
                    actions: Vec::new(),
                    hold: short,
                    raw: None,
                }
            }
            Link::Mismatch { server } => {
                let (title, detail, actions) = self.pdm_mismatch_toast(*server)?;
                Now {
                    key: "mismatch",
                    title,
                    detail,
                    actions,
                    hold: Duration::ZERO,
                    raw: None,
                }
            }
            // signed out by the server (or the keychain lost the sign-in):
            // never a sign-out the user asked for
            Link::SignedOut => {
                let why = p.signed_out_why.clone()?;
                Now {
                    key: "signed-out",
                    title: words::SIGNED_OUT_OF_IMBREX.into(),
                    detail: why,
                    actions: vec![(
                        words::SIGN_IN.into(),
                        "pdm.sign_in",
                        json!({ "what": "open" }),
                    )],
                    hold: Duration::ZERO,
                    raw: None,
                }
            }
            // a connection that has not answered for a while
            Link::Connecting => Now {
                key: "connecting",
                title: words::the_imbrex_server_at_server_has(&server),
                detail: words::SERVER_STATUS_WILL_BE_RECHECKED_AUTOMATICALLY.into(),
                actions: Vec::new(),
                hold: Duration::from_secs(20),
                raw: None,
            },
            // connected, but the store's folder (a NAS share) is away
            Link::Online if !p.served() => match &p.store {
                StoreState::Away(why) | StoreState::Wrong(why) => Now {
                    key: "store",
                    title: words::the_store_at_trim_cannot_be(
                        &(crate::file_views::home_relative(std::path::Path::new(
                            self.settings.pdm.store.trim(),
                        ))),
                    ),
                    detail: words::trim_end_matches_only_versions_already(
                        &why.render().trim_end_matches('.'),
                    ),
                    actions: vec![(
                        words::OPEN_SETTINGS.into(),
                        "settings.page",
                        json!({ "page": "pdm" }),
                    )],
                    hold: short,
                    raw: None,
                },
                _ => return None,
            },
            _ => return None,
        })
    }

    /// The version toast's words, Settings' banner's for each case
    /// (`pdm_settings_view::problem_banner`): which side must be
    /// updated, and that sync waits for it.
    fn pdm_mismatch_toast(
        &self,
        server: Option<u32>,
    ) -> Option<(
        cad_words::Text,
        cad_words::Text,
        Vec<(cad_words::Text, &'static str, Value)>,
    )> {
        let settings = || {
            vec![(
                words::OPEN_SETTINGS.into(),
                "settings.page",
                json!({ "page": "pdm" }),
            )]
        };
        let sync_off = words::SYNC_IS_DISABLED_UNTIL_IMBREX_IS;
        let link_off = words::SYNC_IS_DISABLED_UNTIL_IMBREX_LINK;
        Some(match server {
            Some(n) if n < pdm_protocol::PROTOCOL => {
                let here = self.pdm_mismatch_words().is_some_and(|m| m.update_here);
                // Update Server is an Admin's alone
                let admin = self.pdm.org_admin();
                if self.pdm_local_in_use() || here {
                    (
                        if self.pdm_local_in_use() {
                            words::THE_LOCAL_IMBREX_SERVER_IS_OUT
                        } else {
                            words::THE_IMBREX_SERVER_IS_OUT_OF
                        }
                        .into(),
                        if admin {
                            sync_off.into()
                        } else {
                            words::sync_off_ask_an_admin_to(sync_off)
                        },
                        if here {
                            vec![(words::UPDATE_SERVER.into(), "pdm.update_server", json!({}))]
                        } else {
                            settings()
                        },
                    )
                } else if admin {
                    (
                        words::THE_IMBREX_SERVER_IS_OUT_OF.into(),
                        sync_off.into(),
                        Vec::new(),
                    )
                } else {
                    (
                        words::THE_IMBREX_SERVER_IS_OUT_OF.into(),
                        words::sync_off_ask_an_admin_to(sync_off),
                        settings(),
                    )
                }
            }
            Some(_)
                if matches!(
                    crate::pdm_link::builds::needed(
                        crate::pdm_link::LINK_VERSION,
                        self.pdm.server_link.as_deref()
                    ),
                    crate::pdm_link::builds::Needed::Newer(_)
                ) =>
            {
                (
                    words::IMBREX_LINK_MUST_BE_UPDATED.into(),
                    link_off.into(),
                    settings(),
                )
            }
            Some(_) => (
                words::VOLASTRA_MUST_BE_UPDATED.into(),
                link_off.into(),
                match self.update_refused() {
                    None => vec![(
                        words::UPDATE_VOLASTRA.into(),
                        "app.check_updates",
                        json!({}),
                    )],
                    Some(_) => Vec::new(),
                },
            ),
            None => (
                cad_words::app::sentence(self.pdm_mismatch_words()?.title),
                words::SYNC_IS_DISABLED.into(),
                vec![(words::CHECK_AGAIN.into(), "pdm.check_server", json!({}))],
            ),
        })
    }

    /// Puts up, keeps or takes down the trouble's toast (every tick). True
    /// when what shows changed.
    pub(crate) fn pdm_trouble_tick(&mut self) -> bool {
        let now = Instant::now();
        let retry = std::mem::take(&mut self.pdm.trouble.retry);
        let Some(t) = self.pdm_trouble_now() else {
            self.pdm.trouble.seen = None;
            let shown = self.pdm.trouble.shown.take();
            if let Some((_, id)) = shown {
                self.toasts.retain(|t| t.id != id);
            }
            if !std::mem::take(&mut self.pdm.trouble.said) {
                return shown.is_some();
            }
            let key = shown.map_or("", |(k, _)| k);
            // it came back: said, and gone by itself
            if self.pdm.link == Link::Online {
                let title = if matches!(key, "connecting" | "signed-out") {
                    words::CONNECTED_TO_IMBREX
                } else {
                    words::CONNECTED_TO_IMBREX_AGAIN
                };
                self.toast(true, title, None, None);
            }
            return true;
        };
        if retry && let Some((_, id)) = self.pdm.trouble.shown.take() {
            // tried again: the toast goes, and the hold starts again
            self.toasts.retain(|x| x.id != id);
            self.pdm.trouble.seen = None;
        }
        let since = match self.pdm.trouble.seen {
            Some((k, at)) if k == t.key => at,
            _ => {
                self.pdm.trouble.seen = Some((t.key, now));
                now
            }
        };
        if now.duration_since(since) < t.hold {
            return false;
        }
        if self.pdm.trouble.shown.is_some_and(|(k, _)| k == t.key) {
            return false;
        }
        // its banner is on screen already (Settings › Imbrex, or the Imbrex
        // tab's): said once; the toast comes if the user leaves it
        let in_settings = self
            .settings_view
            .as_ref()
            .is_some_and(|v| v.page == crate::settings::Page::Pdm);
        let in_tab = self.start_page
            && self.page_tab == crate::app_state::PageTab::Pdm
            && matches!(t.key, "offline" | "local" | "link" | "busy" | "elsewhere");
        if self.pdm.trouble.shown.is_none() && (in_settings || in_tab) {
            return false;
        }
        if let Some((_, id)) = self.pdm.trouble.shown.take() {
            self.toasts.retain(|x| x.id != id);
        }
        if let Some(id) = self.pdm_alert(t.title, Some(t.detail), t.actions) {
            self.pdm.trouble.shown = Some((t.key, id));
            self.pdm.trouble.said = true;
            if let Some(x) = self.toasts.iter_mut().find(|x| x.id == id) {
                x.raw = t.raw;
            }
        }
        true
    }
}
