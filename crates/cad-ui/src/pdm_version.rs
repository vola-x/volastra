//! A PDM server that speaks another version of the API than this app
//! (`pdm_protocol::PROTOCOL`: "a much larger, persistent warning which
//! disables pdm functionality while there is a mismatch"). Heard when
//! the WebSocket welcomes this computer, or when the server answers a
//! call with "no such method" (a server that never said its number, or
//! a version raised without its number). Then nothing is asked of the
//! server, the PDM tab says so in place of its pages, the status bar
//! shows it, and every PDM command refuses with the same words; an
//! older server Set Up on This Computer made is offered an update to
//! this app's image, its database copied first. No GPUI.

use crate::app_state::AppState;
use crate::pdm_state::Link;
use cad_brand::{APP, PDM};
use cad_words::ui::pdm_version as words;
use pdm_protocol::PROTOCOL;
use std::path::PathBuf;

/// What a mismatch says: which side is older, and what to do about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Mismatch {
    pub title: cad_words::Text,
    pub body: cad_words::Text,
    /// Whether Update Server is offered: to an Admin alone, when the server is
    /// older, and the container install Set Up on This Computer made
    /// (`pdm_here`) or one that has the updater (`pdm_updating`). Only
    /// when it is known to be older: a newer server's database is refused
    /// by an older image.
    pub update_here: bool,
}

/// The PDM commands that still work while the versions differ: those
/// that look at the server again, update it, or sign out,
/// and those that only show (the tab, where the card says what is wrong;
/// the panes' switches), which ask the server nothing the refusing worker
/// would send.
const STILL: &[&str] = &[
    "pdm.check_server",
    // what a member sends an admin, and the cache's folder
    "pdm.copy_mismatch",
    "pdm.show_cache",
    "pdm.clear_cache",
    "pdm.connect",
    "pdm.disconnect",
    "pdm.set_up_cloud",
    "pdm.cloud",
    "pdm.cloud_delete",
    "pdm.local_server",
    // Update Server's dialog: Show Progress, Close and Retry
    "pdm.server_job",
    "pdm.update_server",
    "pdm.servers",
    "pdm.sign_out",
    "pdm.join",
    "pdm.join_go",
    "pdm.join_cancel",
    "pdm.show",
    "pdm.find",
    "pdm.ui",
];

/// Whether an answer is a server's "no such method": `no_method` from a
/// server that knows the code, or the words of one older than it.
pub fn is_no_method(e: &crate::pdm_link::Error) -> bool {
    match e {
        crate::pdm_link::Error::Api(a) => {
            a.code == pdm_protocol::ErrorCode::NoMethod
                || (a.code == pdm_protocol::ErrorCode::NotFound
                    && a.message.starts_with("The server has no method"))
        }
        _ => false,
    }
}

/// A version as a person reads it: x.y.z after a v ("0.3.1" is "v0.3.1").
/// Volastra's, Imbrex Link's and Imbrex's are each their own. A version that does not start with a number is as said.
pub fn shown(version: &str) -> String {
    let v = version.trim().trim_start_matches('v');
    if v.starts_with(|c: char| c.is_ascii_digit()) {
        format!("v{v}")
    } else {
        version.trim().to_owned()
    }
}

/// The one sentence that gives both versions: the server's, as its hello
/// said it, and this computer's Imbrex Link. Where the two read the same
/// but the API numbers differ (`server_api`, the hello's; builds between
/// releases all say one version), each gives its API number too, so the
/// sentence under an out-of-date banner never shows two equal versions.
pub fn both(server_version: &str, server_api: Option<u32>) -> cad_words::Text {
    let (server, link) = (shown(server_version), shown(crate::pdm_link::LINK_VERSION));
    match server_api {
        Some(n) if server == link && n != PROTOCOL => {
            words::imbrex_is_server_api_n_volastra(&link, &n, &PROTOCOL, &server)
        }
        _ => words::imbrex_is_server_volastra_uses_imbrex(&link, &server),
    }
}

impl AppState {
    /// The server speaks API `server` (none: it answered "no such method"
    /// without saying which it speaks): the PDM stops asking it anything
    /// until it is one this app speaks.
    pub(crate) fn pdm_mismatch(&mut self, server: Option<u32>) {
        let known = match self.pdm.link {
            Link::Mismatch { server } => server,
            _ => None,
        };
        let first = !matches!(self.pdm.link, Link::Mismatch { .. });
        self.pdm.link = Link::Mismatch {
            server: server.or(known),
        };
        if let Some(w) = self.pdm.worker.as_mut() {
            w.refused = true;
        }
        if first {
            // one of this app's version may run here: used when it is
            // the same organisation, else offered (`pdm_servers`)
            self.pdm_servers_look(false);
            log::warn!(
                "the {PDM} server speaks API {}, this {APP} {PROTOCOL}: {PDM} is off until they match",
                server.map_or("another".to_owned(), |n| n.to_string())
            );
            if let Some(m) = self.pdm_mismatch_words() {
                self.say_status(m.title, true);
            }
        }
    }

    /// [`Self::pdm_mismatch`] as heard from the server, then its hello
    /// asked for its version and number (Settings and the card show them).
    pub(crate) fn pdm_mismatch_heard(&mut self, server: Option<u32>) {
        let first = !matches!(self.pdm.link, Link::Mismatch { .. });
        self.pdm_mismatch(server);
        if first {
            let _ = self.pdm_check_server();
        }
    }

    /// The versions match again: the PDM asks the server again.
    pub(crate) fn pdm_versions_match(&mut self) {
        if let Some(w) = self.pdm.worker.as_mut() {
            w.refused = false;
        }
    }

    /// The words a command that needs the server refuses with while the
    /// versions differ; none when it may run.
    pub(crate) fn pdm_refused(&self, id: &str) -> Option<cad_words::Text> {
        if !matches!(self.pdm.link, Link::Mismatch { .. }) || STILL.contains(&id) {
            return None;
        }
        let m = self.pdm_mismatch_words()?;
        Some(cad_words::app::what_and_why(m.title, m.body))
    }

    /// What the PDM tab, the status bar and Settings say of the
    /// versions, while they differ.
    pub fn pdm_mismatch_words(&self) -> Option<Mismatch> {
        let Link::Mismatch { server } = self.pdm.link else {
            return None;
        };
        if self.pdm.server_updating().is_some() {
            return Some(Mismatch {
                title: words::IMBREX_IS_BEING_UPDATED.into(),
                body: words::SYNC_RESUMES_ON_ITS_OWN_WHEN.into(),
                update_here: false,
            });
        }
        let address = self.settings.pdm.server.trim().to_owned();
        let title = match server {
            Some(n) if n < PROTOCOL => words::THIS_IMBREX_SERVER_IS_OLDER_THAN.into(),
            Some(_) => words::THIS_VOLASTRA_IS_OLDER_THAN_ITS.into(),
            None => words::THE_IMBREX_SERVER_USES_A_DIFFERENT.into(),
        };
        let speaks = match server {
            Some(n) => words::the_server_at_address_uses_imbrex(&address, &n, &PROTOCOL),
            None => words::the_server_at_address_uses_a(&address, &PROTOCOL),
        };
        let older = server.is_some_and(|n| n < PROTOCOL);
        // Set Up on This Computer's container install, the server in use
        let container = self.pdm_local_is_container() && self.pdm_local_in_use();
        // only an Admin updates a server
        let admin = self.pdm.org_admin();
        let update_here = older && self.pdm_can_update();
        let todo = match server {
            _ if older && !admin => words::ASK_AN_ADMIN_TO_UPDATE_IT,
            _ if older && container => words::IT_RUNS_ON_THIS_COMPUTER_UPDATE,
            _ if update_here => words::UPDATE_IT_WITH_UPDATE_SERVER,
            Some(n) if n > PROTOCOL => words::UPDATE_THIS_VOLASTRA_OR_USE_THE,
            _ => words::UPDATE_THE_SERVER_TO_THIS_VOLASTRAS,
        };
        Some(Mismatch {
            title,
            body: words::speaks_sync_is_disabled_until_they(speaks, todo),
            update_here,
        })
    }
}

impl AppState {
    /// `debug.pdm_mismatch {server?, link?, local?}` (scripts): the
    /// server heard as speaking API `server` (none: "no such method") and
    /// naming Imbrex Link `link`; with `local`, the server is
    /// the container install Set Up on This Computer made in that folder
    /// (`pdm_here`), which Update Server updates.
    pub(crate) fn harness_mismatch(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        let s = |k: &str| {
            args.get(k)
                .and_then(serde_json::Value::as_str)
                .map(PathBuf::from)
        };
        if let Some(local) = s("local") {
            self.settings.pdm.local = local.display().to_string();
        }
        let server = args
            .get("server")
            .and_then(serde_json::Value::as_u64)
            .map(|n| n as u32);
        self.pdm.server_said = server.map(|n| (cad_brand::VERSION.to_owned(), n));
        // `link`: the Imbrex Link the server's hello names
        self.pdm.server_link = args
            .get("link")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        self.pdm_mismatch(server);
        Ok(())
    }
}

impl AppState {
    /// `debug.pdm_drop_projects` (scripts): the projects gone while the
    /// link stays green, as a reconnect whose reads were dropped left them, to see the app ask for them again by itself and
    /// an Add wait for them rather than refuse.
    pub(crate) fn harness_drop_projects(&mut self) -> Result<(), cad_words::Text> {
        self.pdm.projects.clear();
        self.pdm.projects_loaded = false;
        self.pdm.projects_asked = Some(std::time::Instant::now());
        self.pdm.view.pane_project = None;
        Ok(())
    }

    /// `debug.pdm_release_newest {item}` (scripts): the release dialog
    /// for the item's newest version, as an item and a version, so the
    /// server's plan is what refuses it, not the app before it asks
    /// (the server's own part-number problems).
    pub(crate) fn harness_release_newest(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        let item = self
            .pdm_item_arg(args)
            .ok_or(cad_words::Text::from(words::WHICH_ITEM))?;
        let version = self
            .pdm
            .details
            .get(&item)
            .and_then(|d| d.versions.iter().max_by_key(|v| v.number))
            .map(|v| v.id)
            .ok_or(cad_words::Text::from(
                words::THAT_ITEMS_VERSIONS_ARE_NOT_READ,
            ))?;
        self.run_result(
            "pdm.release",
            serde_json::json!({ "item": item, "version": version }),
        )
    }

    /// `debug.pdm_elsewhere {org?}` (scripts): the server's address
    /// heard answering as another organisation's server (`org`, none: one
    /// not set up), which refused this computer's sign-in and is not
    /// believed.
    pub(crate) fn harness_elsewhere(
        &mut self,
        args: &serde_json::Value,
    ) -> Result<(), cad_words::Text> {
        if let Some(w) = self.pdm.worker.as_mut() {
            w.reset();
        }
        self.pdm.link = Link::Elsewhere {
            org: args
                .get("org")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
        };
        Ok(())
    }

    /// `debug.pdm_busy {pid?, exe?, unsaved?}` (scripts): this
    /// computer's PDM files heard as open in another copy of the app, as a
    /// connect refused by the cache's lock says; Quit Other Cads finds
    /// that one (with `unsaved`, its documents' names) and never signals it.
    pub(crate) fn harness_busy(&mut self, args: &serde_json::Value) -> Result<(), cad_words::Text> {
        let pid = args.get("pid").and_then(serde_json::Value::as_u64);
        let exe = args.get("exe").and_then(serde_json::Value::as_str);
        self.pdm.debug_others = Some(
            pid.map(|pid| crate::pdm_others::Other {
                pid: pid as u32,
                exe: exe.map(PathBuf::from),
                cad: true,
                unsaved: args
                    .get("unsaved")
                    .and_then(serde_json::Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(serde_json::Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .into_iter()
            .collect(),
        );
        if let Some(w) = self.pdm.worker.as_mut() {
            w.reset();
        }
        self.pdm.link = Link::Busy {
            by: pid.map(|pid| crate::pdm_link::cache::Holder {
                pid: pid as u32,
                exe: exe.unwrap_or_default().to_owned(),
            }),
            dir: PathBuf::from(&self.settings.pdm.cache),
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_brand::{PDM, app, apps, pdm};
    use pdm_protocol::{ApiError, ErrorCode};

    fn api(code: ErrorCode, message: &str) -> pdm_client::Error {
        pdm_client::Error::Api(Box::new(ApiError {
            code,
            message: message.into(),
            lock: None,
        }))
    }

    #[test]
    fn a_cache_open_elsewhere_says_which_cad_has_it_and_tries_again() {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings.pdm.server = "127.0.0.1:7341".into();
        let dir = std::env::temp_dir().join(format!("cad-busy-{}", std::process::id()));
        let store = pdm_protocol::StoreId::new();
        let held = pdm_client::cache::Cache::open(&dir, store).unwrap();
        let Err(e) = pdm_client::cache::Cache::open(&dir, store) else {
            panic!("opened twice");
        };
        s.pdm_connect_failed(e);
        let Link::Busy { by: Some(by), .. } = &s.pdm.link else {
            panic!("not busy: {:?}", s.pdm.link);
        };
        assert_eq!(by.pid, std::process::id());
        assert!(s.pdm.connect_again.is_some(), "tried again by itself");
        let tr = s.pdm.trouble("127.0.0.1:7341").unwrap();
        assert_eq!(
            tr.title,
            concat!("Another ", app!(), " on this computer is using ", pdm!())
        );
        assert!(
            tr.detail
                .contains(&format!("(process {})", std::process::id()))
        );
        assert!(
            tr.detail
                .contains(concat!("Use Quit Other ", apps!(), " to close it"))
        );
        // what waits is said as the other copy of the app's doing, not the server's
        assert!(
            s.pdm
                .away()
                .text()
                .starts_with(concat!("Another ", app!(), " on this computer"))
        );
        // a server that does not answer says so, and since when
        s.pdm_connect_failed(pdm_client::Error::Offline("refused".into()));
        let tr = s.pdm.trouble("127.0.0.1:7341").unwrap();
        assert_eq!(
            tr.title,
            concat!(
                "The ",
                pdm!(),
                " server at 127.0.0.1:7341 could not be reached"
            )
        );
        assert!(tr.detail.ends_with("Volastra keeps checking."));
        drop(held);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_such_method_is_heard_from_old_servers_and_new() {
        assert!(is_no_method(&api(
            ErrorCode::NoMethod,
            "No method items.bom"
        )));
        // a server from before the code: its words
        assert!(is_no_method(&api(
            ErrorCode::NotFound,
            "The server has no method items.search"
        )));
        assert!(!is_no_method(&api(
            ErrorCode::NotFound,
            "That item does not exist"
        )));
    }

    #[test]
    fn a_server_of_another_version_turns_pdm_off_and_says_which_is_older() {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings.pdm.server = "pdm.example:7341".into();
        s.pdm.link = Link::Online;
        assert_eq!(s.pdm_refused("pdm.search"), None);
        s.pdm_mismatch(Some(PROTOCOL - 1));
        let m = s.pdm_mismatch_words().unwrap();
        assert_eq!(
            m.title,
            concat!("This ", pdm!(), " server is older than this ", app!())
        );
        assert!(
            m.body
                .contains(&format!("uses {PDM} API v{}", PROTOCOL - 1))
        );
        // every command but those that mend it refuses, with the same words
        let why = s.pdm_refused("pdm.search").unwrap();
        assert!(why.starts_with(concat!("This ", pdm!(), " server is older")));
        assert_eq!(s.pdm_refused("pdm.check_server"), None);
        assert_eq!(s.pdm_refused("pdm.local_server"), None);
        // the tab, where the card is, still opens (⌘⇧O, the start page)
        assert_eq!(s.pdm_refused("pdm.show"), None);
        assert_eq!(s.pdm_refused("pdm.find"), None);
        // a "no such method" later keeps the number heard
        s.pdm_mismatch(None);
        assert_eq!(
            s.pdm.link,
            Link::Mismatch {
                server: Some(PROTOCOL - 1)
            }
        );
        s.pdm.link = Link::Mismatch {
            server: Some(PROTOCOL + 1),
        };
        assert_eq!(
            s.pdm_mismatch_words().unwrap().title,
            concat!("This ", app!(), " is older than its ", pdm!(), " server")
        );
    }

    /// An update is never offered, or run, over a server that is newer or
    /// not known to be older: its database would be refused after.
    #[test]
    fn a_server_not_known_to_be_older_is_never_updated() {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings.pdm.server = "127.0.0.1:7341".into();
        for (server, says) in [(Some(PROTOCOL + 1), "older than"), (None, "not checked")] {
            s.pdm.link = Link::Mismatch { server };
            assert!(!s.pdm_mismatch_words().unwrap().update_here);
            let why = s
                .pdm_local_server(&serde_json::json!({ "run": true }))
                .unwrap_err();
            assert!(why.contains(says), "{why}");
        }
    }
}
