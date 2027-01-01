//! The PDM in the app (the approved canvas): its
//! state beside the documents and its commands. No GPUI.
//!
//! On (Settings › the PDM) and signed in, a [`PdmWorker`] runs
//! `pdm-client` on a runtime of its own: the connection, this
//! computer's cache and the store. What the server says is kept here as
//! the views need it (projects, their items, an item's versions,
//! releases), refreshed by its events; what the documents are in the PDM
//! (which item, which version, locked here or not) is `pdm_docs`.
//! Off, nothing of it shows and nothing of it runs.

use crate::app_state::AppState;
use crate::pdm_link::{Config, Error as ClientError, Notice, Server, http};
use crate::pdm_worker::{Apply, PdmWorker};
use cad_brand::{PDM, pdm};
use cad_words::ui::pdm_state as words;
use futures::FutureExt as _;
use pdm_protocol::methods::{
    GetItem, ItemIds, ItemQuery, ItemSummaries, ListItems, ListProjects, ListReleases,
    ListRevisions, ListVersions, NoParams, OnItem, SignOut, WhereUsed,
};
use pdm_protocol::{
    ErrorCode, Event, Happened, Item, ItemId, ItemSummary, Me, Project, ProjectId, Release,
    ReleaseQuery, ReleaseState, Revision, SignIn, Use, Version,
};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

/// Where the connection is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Link {
    /// The PDM is off.
    #[default]
    Off,
    /// On, and nobody is signed in on this computer.
    SignedOut,
    /// Signed in; connecting.
    Connecting,
    Online,
    /// The server has not answered since `since` (ms since the epoch); the
    /// connection keeps trying.
    Offline {
        since: i64,
        why: cad_words::Text,
    },
    /// The server speaks another version of the API (`server`, when it
    /// said): the PDM is off until they match (`pdm_version`).
    Mismatch {
        server: Option<u32>,
    },
    /// This computer's PDM files (its cache) are open in another
    /// copy of the app (`by`, when its lock says): one app at a time uses
    /// them, so this one waits, trying again by itself until that one
    /// closes.
    Busy {
        by: Option<crate::pdm_link::cache::Holder>,
        /// The cache's folder, whose lock the other holds.
        dir: PathBuf,
    },
    /// Another PDM server answers at the address, not the one this
    /// computer signed in to (`org`, the one answering, when it says): it
    /// refused the token, which is kept for its own server, and the app
    /// tries again by itself.
    Elsewhere {
        org: Option<String>,
    },
}

/// What is wrong while the PDM is not connected, as the PDM tab, Settings
/// and the status bar say it: what, then why and what to do; and what still
/// works meanwhile. One place for the words (a bare "offline" over a
/// working server said nothing of why).
#[derive(Clone, Debug, PartialEq)]
pub struct Trouble {
    pub title: cad_words::Text,
    pub detail: cad_words::Text,
    /// Short, for the status bar.
    pub short: cad_words::Msg,
}

/// What a PDM command says while the PDM is off: one phrase
/// everywhere ("The PDM is off" and "Turn the PDM
/// on first" said the same thing two ways).
pub const TURN_ON: cad_words::Msg = words::TURN_IMBREX_ON_FIRST_SETTINGS_IMBREX;

/// What is said when the PDM could not start (its runtime refused): its
/// switch falls back to off and its page says this.
pub const COULD_NOT_START: cad_words::Msg = words::IMBREX_COULD_NOT_START_ON_THIS;

/// What still works while not connected.
pub const MEANWHILE: cad_words::Msg = words::LOCAL_FILES_WILL_CONTINUE_TO_WORK;

/// What still works while another copy of the app has this computer's PDM
/// files: not what is cached, which is in them.
pub const MEANWHILE_BUSY: cad_words::Msg = words::FILES_OUTSIDE_IMBREX_WILL_CONTINUE_TO;

/// The PDM tab while signed out: the ways in its card offers, as
/// Settings › the PDM offers them (it offered only "Sign
/// in to the server at …" where no server answered).
#[derive(Clone, Debug, PartialEq)]
pub struct WaysIn {
    pub body: String,
    /// What Check says of the address meanwhile.
    pub note: Option<WaysNote>,
    /// Set Up on This Computer… beside Sign In…: no server is found at
    /// the address and this computer has none of its own.
    pub set_up: bool,
    /// Set Up is the way on, its button first: nothing answers there.
    pub set_up_first: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum WaysNote {
    Checking(String),
    Refused(String),
}

/// What signed-out cards say the tab is for.
const FOR: cad_words::Msg = words::TO_SEE_YOUR_PROJECTS_YOUR_LOCKS;
/// And what stays.
const STAYS: cad_words::Msg = words::WHAT_IS_ON_THIS_COMPUTER_STAYS;

/// What Check said of the server's address (Settings › the PDM).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Check {
    #[default]
    None,
    Checking,
    /// A PDM server: its organisation, once set up.
    Found {
        org: Option<String>,
        ms: u32,
    },
    Failed(cad_words::Text),
}

/// Whether the store's folder can be reached.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum StoreState {
    #[default]
    Unknown,
    /// Not chosen yet.
    NotSet,
    Reachable,
    /// Not there now (a share not mounted): only cached versions open.
    Away(cad_words::Text),
    /// A folder, but not this organisation's store.
    Wrong(cad_words::Text),
}

/// How much of the cache is used.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CacheUse {
    pub bytes: u64,
    pub versions: usize,
}

/// Clear Cache…'s question (Settings › Imbrex › This computer), and the
/// clearing once it is answered.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CacheClear {
    /// Under way: the question stays up, saying so, until it is done.
    pub going: bool,
}

/// What the views know of an item beyond its summary: its branches, every
/// version, its revisions and where it is used.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Detail {
    pub item: Option<Item>,
    pub versions: Vec<Version>,
    pub revisions: Vec<Revision>,
    pub uses: Vec<Use>,
    /// Asked and not answered yet.
    pub loading: bool,
}

impl Detail {
    pub fn version(&self, id: pdm_protocol::VersionId) -> Option<&Version> {
        self.versions.iter().find(|v| v.id == id)
    }
}

/// The reviewer's lists. Each project's items as its list last said,
/// those read one by one (a bookmark's from other projects, an item's
/// page), and where each is: a summary by id without a walk over every
/// list, which every row of a bookmark or the Search page asks for on
/// every render (the performance review). A project is in it only once
/// its whole list is read, so a summary heard on its own never passes for
/// a project's list.
#[derive(Clone, Debug, Default)]
pub struct Lists {
    by_project: HashMap<ProjectId, Vec<ItemSummary>>,
    loose: HashMap<ItemId, ItemSummary>,
    at: HashMap<ItemId, (ProjectId, usize)>,
}

impl std::ops::Deref for Lists {
    type Target = HashMap<ProjectId, Vec<ItemSummary>>;
    fn deref(&self) -> &Self::Target {
        &self.by_project
    }
}

impl Lists {
    /// A project's whole list, in place of the one it had.
    pub fn insert(&mut self, project: ProjectId, items: Vec<ItemSummary>) {
        self.at.retain(|_, (p, _)| *p != project);
        for (i, s) in items.iter().enumerate() {
            self.loose.remove(&s.id);
            self.at.insert(s.id, (project, i));
        }
        self.by_project.insert(project, items);
    }

    pub fn clear(&mut self) {
        self.by_project.clear();
        self.loose.clear();
        self.at.clear();
    }

    /// One item's summary as the server now says: in its project's list
    /// when that is read, else kept on its own.
    pub fn put(&mut self, s: ItemSummary) {
        if let Some(&(p, i)) = self.at.get(&s.id)
            && p == s.project
            && let Some(list) = self.by_project.get_mut(&p)
        {
            list[i] = s;
            return;
        }
        match self.by_project.get_mut(&s.project) {
            Some(list) => {
                self.at.insert(s.id, (s.project, list.len()));
                list.push(s);
            }
            None => {
                self.loose.insert(s.id, s);
            }
        }
    }

    /// Every item known: the lists' and those read on their own.
    pub fn known(&self) -> impl Iterator<Item = &ItemSummary> {
        self.by_project
            .values()
            .flatten()
            .chain(self.loose.values())
    }

    pub fn summary(&self, item: ItemId) -> Option<&ItemSummary> {
        match self.at.get(&item) {
            Some(&(p, i)) => self.by_project.get(&p).and_then(|l| l.get(i)),
            None => self.loose.get(&item),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reviews {
    pub waiting: Vec<Release>,
    pub submitted: Vec<Release>,
    /// Decided releases the user approved or rejected.
    pub done: Vec<Release>,
    pub loaded: bool,
}

/// How long the link may be green without its projects before they are
/// asked for again (`pdm_keep_green`): long enough for a slow answer,
/// short enough that an Add asked for meanwhile is not left waiting.
pub(crate) const PROJECTS_AGAIN: std::time::Duration = std::time::Duration::from_secs(10);

/// The PDM's side of the app's state.
#[derive(Default)]
pub struct Pdm {
    pub(crate) worker: Option<PdmWorker>,
    /// This process is the release outputs helper (`cad --outputs`),
    /// started by the app while the app holds the cache: it opens the
    /// cache shared and leaves the store's checks to the app.
    pub helper: bool,
    pub link: Link,
    /// Who this computer is signed in as, as the server last said.
    pub me: Option<Me>,
    pub check: Check,
    pub signing_in: bool,
    /// Cancel for the sign-in running: dropped, its job ends at once and
    /// nothing of it applies.
    pub(crate) sign_in_cancel: Option<tokio::sync::oneshot::Sender<()>>,
    /// Which sign-in runs: the answer of one cancelled, or of one before,
    /// is not its.
    pub(crate) sign_in_seq: u64,
    pub sign_in_error: Option<cad_words::Text>,
    /// Why this computer is signed out when it did not ask to be (the
    /// server refused its sign-in; the keychain did not have it): said in
    /// a toast (`pdm_trouble`) until it signs in again.
    pub signed_out_why: Option<cad_words::Text>,
    /// The trouble's toast (`pdm_trouble`).
    pub trouble: crate::pdm_trouble::TroubleToasts,
    /// The server's update under way, as everyone sees it (`pdm_updating`).
    pub updating: crate::pdm_updating::Updating,
    /// Turned on, the PDM could not start on this computer (its runtime
    /// refused): the switch shows off and the page says so, never on over
    /// nothing running.
    pub start_failed: bool,
    /// A script's: the next start fails as a runtime refusing would
    /// (`debug.pdm_no_start`).
    pub(crate) debug_no_start: bool,
    /// A script's address where something listens and never answers
    /// (`debug.pdm_silent`), as a server that hangs: kept for the app's
    /// life.
    pub(crate) debug_silent: Vec<std::net::TcpListener>,
    /// The email being typed to sign in.
    pub email: String,
    /// The password typed, until signed in; never saved.
    pub(crate) password: String,
    /// This computer's token (the keychain keeps it), once read.
    pub(crate) token: Option<String>,
    /// Where tokens are kept: the system's keychain, or (the harness, tests)
    /// one in memory, read and written the same way.
    pub(crate) keychain: crate::pdm_keychain::Keychain,
    /// Outputs helpers (`cad --outputs`) may be started: not under the
    /// harness or in tests, whose keychain they could not read.
    pub(crate) helpers: bool,
    /// The organisation the last Check found, before signing in: its name
    /// and where its store is.
    pub hello: Option<pdm_protocol::HelloOrg>,
    /// The last Check found a server that serves its store: no
    /// folder to choose.
    pub served_said: bool,
    /// Versions whose pictures a list drew without them, a served store's:
    /// fetched on the next tick. Behind a lock, as a
    /// view asks while it draws.
    pub(crate) pictures_wanted: std::sync::Mutex<
        std::collections::HashSet<(pdm_protocol::ItemId, pdm_protocol::VersionId)>,
    >,
    /// Those asked for already this run, each once.
    pub(crate) pictures_asked:
        std::collections::HashSet<(pdm_protocol::ItemId, pdm_protocol::VersionId)>,
    /// How many fetches of pictures have landed: a change, so the lists
    /// draw again and find the pictures that came.
    pub pictures_fetched: u64,
    /// The server's own version and the API it speaks, as its hello last
    /// said: what Settings shows beside it.
    pub server_said: Option<(String, u32)>,
    /// The Imbrex Link the server's devices use, as its hello said; none from a server before it said.
    pub server_link: Option<String>,
    /// Join: an invitation's link taken, a password chosen (draft).
    pub join: crate::pdm_join::JoinForm,
    /// What moves between the store and this computer, as the client last
    /// told (`pdm_transfers`).
    pub transfers: crate::pdm_link::Transfers,
    /// The files of the transfers going and of those done since they began,
    /// for the popover's last line.
    pub transfers_files: crate::pdm_transfers::Files,
    /// The status bar's Transfers popover is open.
    pub transfers_open: bool,
    /// It opened on its own, as a transfer went on past a moment: it shows
    /// only on the tab of what moves. However it opened, it closes once the
    /// last transfer is done (`pdm_transfers_told`).
    pub transfers_by_itself: bool,
    /// The transfers that opened it, or would have, and when: closed by the
    /// user, it opens again only for another. One begun since is another,
    /// whatever its number: a new client (Clear Cache, Sign In) numbers its
    /// transfers from 1 again.
    pub transfers_shown: std::collections::BTreeMap<u64, std::time::Instant>,
    /// Set Up on DigitalOcean…'s dialog and its build.
    pub cloud: crate::pdm_cloud::CloudSetup,
    /// Delete Server…'s dialog, for one set up there, and the deletion it shows.
    pub cloud_delete: Option<crate::pdm_cloud_delete::CloudDelete>,
    /// Set Up on This Computer's dialog.
    pub here: crate::pdm_here::HereSetup,
    /// Update Server's dialog and the update it shows.
    pub server_job: crate::pdm_server_job::ServerJob,
    /// Set Up on Your Own Server's dialog.
    pub own: crate::pdm_own::OwnSetup,
    /// Disconnect…'s dialog, while it asks (`pdm_ways`).
    pub disconnect: Option<crate::pdm_ways::Disconnect>,
    /// Sign Out… asks first.
    pub sign_out_asking: bool,
    /// Stop Server… or Delete Server… asking, for the local Imbrex server.
    pub local_ask: Option<crate::pdm_ways::LocalAsk>,
    /// When a time shown (a transfer's, a build's) last redrew.
    pub redrawn: Option<std::time::Instant>,
    /// The keychain was asked for this server's token (off the UI thread:
    /// a locked keychain prompts, which must never hold the window).
    pub(crate) keychain_read: bool,
    /// When a connect that failed here (not the server: the cache busy, a
    /// file) is tried again: by itself, so the app connects once it can.
    pub(crate) connect_again: Option<std::time::Instant>,
    /// Quit Other Cads' dialog, asked first (`pdm_others`).
    pub quit_others: Option<crate::pdm_others::QuitOthers>,
    /// The PDM servers running on this computer, and the question
    /// that stops all but one (`pdm_servers`).
    pub servers: crate::pdm_servers::Servers,
    /// A script's stand-ins for the other Cads (`debug.pdm_busy`),
    /// looked up in place of the lock's holders and never signalled.
    pub(crate) debug_others: Option<Vec<crate::pdm_others::Other>>,
    pub store: StoreState,
    pub cache_use: Option<CacheUse>,
    /// Clear Cache… asking, or clearing (`pdm_clear_cache`).
    pub cache_clear: Option<CacheClear>,
    pub projects: Vec<Project>,
    pub projects_loaded: bool,
    /// When the projects were last asked for: green without them, they are
    /// asked for again after a while (`pdm_keep_green`), never left so.
    pub(crate) projects_asked: Option<std::time::Instant>,
    /// An Add asked for while the projects were still to come: its dialog
    /// opens once they are here, or it says why it cannot.
    pub(crate) add_waiting: Option<cad_core::ids::DocId>,
    /// The Add's tree: an assembly and what it uses that
    /// is not in Imbrex, going together; kept while it goes, its dialog
    /// closed or not.
    pub(crate) tree: Option<crate::pdm_tree::Tree>,
    /// Parts whose files went, asked of Imbrex by uid.
    pub(crate) found: crate::pdm_found::Found,
    /// Whether each working copy a Commit's tree uses, not open here, has
    /// work not committed, as the store said (none: asked, not yet
    /// answered; an error: not read, which holds the Commit back); asked again for each tree and,
    /// where it was not read, once Imbrex is online again.
    pub(crate) tree_work:
        std::collections::HashMap<std::path::PathBuf, Option<Result<bool, cad_words::Text>>>,
    /// What the checks of its bodies' numbers found in each part an Add
    /// opened out of sight, with its file's time then:
    /// the next Add this session reads them while the file is unchanged, as
    /// an assembly open already read the file before they were kept beside
    /// it (`results_cache::keep_checks`).
    pub(crate) checks_seen: std::collections::HashMap<
        std::path::PathBuf,
        (
            Option<std::time::SystemTime>,
            cad_core::properties::BodyChecks,
        ),
    >,
    /// What was typed on each row of an Add closed with nothing gone, by
    /// the row's file: Go to Configurations closes the
    /// dialog, and the next Add gives each row back what was typed on it
    /// while what it was typed over is unchanged.
    pub(crate) tree_typed: std::collections::HashMap<std::path::PathBuf, crate::pdm_tree::Typed>,
    /// The message typed in a Commit closed before it went, by its document
    /// (none: Commit All's), for its next Commit this session: Go to Configurations closes the dialog, and so does a
    /// look at what changed.
    pub(crate) message_typed: std::collections::HashMap<Option<cad_core::ids::DocId>, String>,
    /// Each project's items, as `items.list` said, and those read one by
    /// one.
    pub lists: Lists,
    /// Projects whose lists are being asked for.
    pub(crate) listing: BTreeSet<ProjectId>,
    /// What the server found for Browse's words and Insert from the PDM's,
    /// by their field's key (`pdm_pane_search`).
    pub(crate) pane_found: std::collections::HashMap<&'static str, crate::pdm_browse::PaneFound>,
    /// Items whose summaries are being asked for one by one, and those the
    /// server would not give (gone, or of a project the user is not in):
    /// not asked again until something changes.
    pub(crate) summarising: BTreeSet<ItemId>,
    pub(crate) unseen: BTreeSet<ItemId>,
    pub details: HashMap<ItemId, Detail>,
    /// The releases drawings' revision tables read.
    pub revisions_heard: crate::drawing_revisions::Heard,
    pub reviews: Reviews,
    /// Server time of the last event heard, for "as the server last said".
    pub last_heard: Option<i64>,
    /// The documents' side (`pdm_docs`).
    pub docs: crate::pdm_docs::Docs,
    /// The working copies' pictures drawn at each save (`pdm_work`).
    pub work: crate::pdm_work::WorkPictures,
    /// The views' state: the PDM tab, the right pane, dialogs.
    pub view: crate::pdm_view::View,
    /// The organisation's tab (`pdm_admin`).
    pub admin: crate::pdm_admin::Admin,
    /// The organisation's bend tables, as the server last said (`sheet_tables`).
    pub bend_tables: Vec<pdm_protocol::SharedBendTable>,
    /// The organisation's materials and finishes, as the server last said
    /// (`look_library`).
    pub materials: Vec<pdm_protocol::SharedMaterial>,
    /// The organisation's property templates, as the server last said
    /// (`app_templates`).
    pub property_templates: Vec<pdm_protocol::SharedPropertyTemplate>,
    /// The organisation's sketch entity templates, as the server last said
    /// (`app_entity_library`), and each one's versions as
    /// read for the Library.
    pub entity_templates: Vec<pdm_protocol::SharedEntityTemplate>,
    pub entity_versions:
        HashMap<pdm_protocol::EntityTemplateId, Vec<pdm_protocol::EntityTemplateVersion>>,
    /// Where each template is used, as the server last said for the
    /// Library's page.
    pub entity_used: HashMap<pdm_protocol::EntityTemplateId, Vec<pdm_protocol::EntityTemplateUser>>,
    /// The release queue (`pdm_queue`).
    pub queue: crate::pdm_queue::Queue,
    /// Versions read for comparing (`pdm_compare`).
    pub compared: crate::pdm_compare::Compared,
    /// Bookmarks, the Search page and the bill of materials
    /// (`pdm_browse`).
    pub browse: crate::pdm_browse::Browse,
    /// What the server last refused or failed, for the status bar.
    pub(crate) last_error: Option<cad_words::Text>,
    /// What a load in the background last failed with and said in a toast
    /// (`pdm_load_failed`): the same failure on the next load is not
    /// put up again until it connects again.
    pub(crate) load_failed: Option<cad_words::Text>,
}

impl Pdm {
    /// The PDM is on.
    pub fn on(&self) -> bool {
        !matches!(self.link, Link::Off)
    }

    pub fn online(&self) -> bool {
        matches!(self.link, Link::Online)
    }

    /// Calls under way: the harness and tests wait for them.
    pub fn in_flight(&self) -> usize {
        self.worker.as_ref().map_or(0, |w| w.in_flight)
    }

    /// An item's summary, from whichever project's list has it.
    pub fn summary(&self, item: ItemId) -> Option<&ItemSummary> {
        self.lists.summary(item).or_else(|| {
            self.details
                .get(&item)
                .and_then(|d| d.item.as_ref())
                .map(|i| &i.summary)
        })
    }

    /// Why what needs the server waits, as a refusal says it: the server
    /// away, or another copy of the app holding this computer's PDM files,
    /// which no server's absence explains (in Busy there
    /// is no client, so every call took the offline branch and blamed the
    /// server).
    pub fn away(&self) -> cad_words::Msg {
        match &self.link {
            Link::Offline { .. } if self.server_updating().is_some() => {
                words::IMBREX_IS_BEING_UPDATED
            }
            Link::Busy { .. } => words::ANOTHER_VOLASTRA_ON_THIS_COMPUTER_HAS,
            Link::Mismatch { .. } => words::SYNC_IS_DISABLED_UNTIL_THE_SERVER,
            Link::SignedOut => words::SIGN_IN_TO_IMBREX_FIRST,
            Link::Elsewhere { .. } => words::ANOTHER_IMBREX_SERVER_ANSWERS_AT_THE,
            _ => words::THE_IMBREX_SERVER_CANNOT_BE_REACHED,
        }
    }

    /// [`Self::away`] for a list or page that did not load.
    pub fn not_loaded(&self) -> cad_words::Msg {
        match &self.link {
            Link::Offline { .. } if self.server_updating().is_some() => {
                words::NOT_LOADED_IMBREX_IS_BEING_UPDATED
            }
            Link::Busy { .. } => words::NOT_LOADED_ANOTHER_VOLASTRA_HAS_IMBREXS,
            Link::Mismatch { .. } => words::NOT_LOADED_THE_SERVER_USES_A,
            Link::SignedOut => words::NOT_LOADED_NOT_SIGNED_IN,
            Link::Elsewhere { .. } => words::NOT_LOADED_ANOTHER_IMBREX_SERVER_ANSWERS,
            _ => words::NOT_LOADED_THE_SERVER_CANNOT_BE,
        }
    }

    /// What is wrong while not connected, said for the server at `server`.
    pub fn trouble(&self, server: &str) -> Option<Trouble> {
        match &self.link {
            // Imbrex Link's program stopped: not the server, and started
            // again by itself
            Link::Offline { why, .. } if why.starts_with(cad_brand::LINK) => Some(Trouble {
                title: words::IMBREX_LINK_STOPPED.into(),
                detail: words::VOLASTRA_IS_STARTING_IT_AGAIN_SYNC.into(),
                short: words::IMBREX_LINK_STOPPED,
            }),
            Link::Offline { .. } if self.server_updating().is_some() => Some(Trouble {
                title: words::IMBREX_IS_BEING_UPDATED.into(),
                detail: words::SYNC_RESUMES_ON_ITS_OWN_WHEN.into(),
                short: words::UPDATING_IMBREX,
            }),
            // what the connection said is the log's and the toast's Details:
            // its words ("WebSocket protocol error") tell the reader nothing
            Link::Offline { since, .. } => Some(Trouble {
                title: words::cant_reach_the_imbrex_server_at(&server.trim()),
                detail: words::no_answer_since_since_server_status(
                    &(crate::pdm_time::clock(*since)),
                ),
                short: words::IMBREX_OFFLINE,
            }),
            Link::Busy { by, .. } => Some(Trouble {
                title: words::ANOTHER_VOLASTRA_ON_THIS_COMPUTER_IS.into(),
                detail: words::imbrexs_files_on_this_computer_are(match by {
                    Some(h) if !h.exe.is_empty() => words::the_volastra_at_exe_process_pid(
                        &(crate::file_views::home_relative(std::path::Path::new(&h.exe))),
                        &h.pid,
                    ),
                    Some(h) => words::another_volastra_process_pid(&h.pid),
                    None => words::ANOTHER_VOLASTRA.into(),
                }),
                short: words::IMBREX_IN_USE_ELSEWHERE,
            }),
            Link::Elsewhere { org } => {
                let ours = self
                    .me
                    .as_ref()
                    .map_or(words::THE_ORGANISATION.into(), |m| {
                        cad_words::Text::verbatim(m.org.name.clone())
                    });
                Some(Trouble {
                    title: words::another_imbrex_server_answers_at_server(&server.trim()),
                    detail: words::it_is_into_not_ours_s(
                        match org {
                            Some(o) => words::org_s(o),
                            None => words::A_SERVER_NOT_SET_UP_YET.into(),
                        },
                        ours,
                    ),
                    short: words::ANOTHER_SERVER_ANSWERS,
                })
            }
            _ => None,
        }
    }

    /// The signed-out card's ways in, for the server typed at `server` and
    /// this computer's own server's folder `local` (empty: none made).
    pub fn ways_in(&self, server: &str, local: &str) -> WaysIn {
        let server = server.trim();
        let note = match &self.check {
            Check::Checking if !server.is_empty() => Some(WaysNote::Checking(
                words::looking_for_a_imbrex_server_at(&server).to_string(),
            )),
            Check::Failed(why) => Some(WaysNote::Refused(why.render().into_owned())),
            _ => None,
        };
        let sign_in_to = |whose: String| WaysIn {
            body: words::sign_in_to_whose_for_stays(FOR, STAYS, &whose).to_string(),
            note: None,
            set_up: false,
            set_up_first: false,
        };
        match &self.check {
            // a server there: signing in to it is the way
            Check::Found { org: Some(o), .. } if !o.is_empty() => {
                sign_in_to(words::o_s_server_at_server(&o, &server).to_string())
            }
            Check::Found { .. } => sign_in_to(words::the_server_at_server(&server).to_string()),
            // this computer's own, made before: Settings starts it again
            _ if !local.trim().is_empty() => WaysIn {
                note,
                ..sign_in_to(if server.is_empty() {
                    pdm!().into()
                } else {
                    words::the_server_at_server(&server).to_string()
                })
            },
            _ => WaysIn {
                body: words::sign_in_to_your_teams_imbrex(FOR, STAYS).to_string(),
                set_up_first: matches!(self.check, Check::Failed(_)),
                note,
                set_up: true,
            },
        }
    }

    /// The user's role in a project.
    pub fn role(&self, project: ProjectId) -> Option<pdm_protocol::Role> {
        self.projects
            .iter()
            .find(|p| p.id == project)
            .map(|p| p.role)
    }

    pub fn project_name(&self, project: ProjectId) -> String {
        self.projects
            .iter()
            .find(|p| p.id == project)
            .map(|p| p.name.clone())
            .unwrap_or_default()
    }

    /// The organisation's name, as the server last said.
    pub fn org_name(&self) -> Option<&str> {
        self.me.as_ref().map(|m| m.org.name.as_str())
    }

    /// Whether the user is an organisation admin.
    pub fn org_admin(&self) -> bool {
        self.me.as_ref().is_some_and(|m| m.user.admin)
    }

    /// A version's pictures were drawn without being there: fetched soon.
    pub(crate) fn want_picture(
        &self,
        item: pdm_protocol::ItemId,
        version: pdm_protocol::VersionId,
    ) {
        if self.pictures_asked.contains(&(item, version)) {
            return;
        }
        if let Ok(mut w) = self.pictures_wanted.lock() {
            w.insert((item, version));
        }
    }

    /// Whether the org's store is served by its server, as who
    /// this is or the last Check says: no folder to choose or watch.
    pub fn served(&self) -> bool {
        self.me.as_ref().is_some_and(|m| m.org.served) || self.served_said
    }

    /// The user's id.
    pub fn me_id(&self) -> Option<pdm_protocol::UserId> {
        self.me.as_ref().map(|m| m.user.id)
    }
}

/// `pdm.example:7341` as an address the client takes: as typed with
/// its scheme; without one, `http://` for this computer, a private address,
/// a network name (`nas`, `nas.local`) or a port of its own, else `https://`
/// (a server on the internet, behind Caddy).
pub fn server_url(typed: &str) -> String {
    let t = typed.trim().trim_end_matches('/');
    if t.contains("://") {
        return t.to_owned();
    }
    let host = t
        .rsplit_once(':')
        .filter(|(h, p)| {
            !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) && !h.ends_with(':')
        })
        .map(|(h, _)| h);
    let has_port = host.is_some() && !t.starts_with('[') || t.contains("]:");
    let name = host
        .unwrap_or(t)
        .trim_start_matches('[')
        .trim_end_matches(']');
    let local = name.eq_ignore_ascii_case("localhost")
        || name.ends_with(".local")
        || !name.contains('.') && !name.contains(':')
        || name
            .parse::<std::net::IpAddr>()
            .is_ok_and(crate::pdm_link::private_address);
    if has_port || local {
        format!("http://{t}")
    } else {
        format!("https://{t}")
    }
}

impl AppState {
    /// An Imbrex failure the user must see: a toast in the warning's
    /// colours, its time a warning's, and in the log, its title and detail as
    /// given (never split at a colon), with its buttons; the status bar says
    /// the title too. Never the status bar alone, whose few seconds read as
    /// the click doing nothing. One with the same title goes first. Its id.
    pub(crate) fn pdm_alert(
        &mut self,
        title: impl Into<cad_words::Text>,
        detail: Option<cad_words::Text>,
        actions: Vec<(cad_words::Text, &'static str, Value)>,
    ) -> Option<u64> {
        let title = title.into();
        self.say(title.clone(), true);
        self.toasts.retain(|t| t.title != title);
        self.toast(false, title, detail, None);
        let t = self.toasts.last_mut()?;
        t.warning = true;
        t.actions = actions;
        Some(t.id)
    }
}

/// What Imbrex says itself (the checks the server and the app share, the
/// server's answers), shown as it is: English until it sends ids.
pub(crate) fn imbrex_said(said: impl Into<String>) -> cad_words::Text {
    cad_words::Text::verbatim(said.into())
}

/// An error from the client in plain words.
pub fn say(e: &ClientError) -> cad_words::Text {
    match e {
        // the server's own words, English until it sends ids
        ClientError::Api(a) => cad_words::Text::verbatim(a.message.clone()),
        // Imbrex Link's program itself stopped, not the server: the one
        // signed in is started again; one started for a request is not
        ClientError::Offline(why) if why.as_str() == words::IMBREX_LINK_STOPPED.english() => {
            words::IMBREX_LINK_STOPPED_AND_IS_STARTING.into()
        }
        ClientError::Offline(why) if why.starts_with(cad_brand::LINK) => {
            words::trim_end_matches_try_again(&why.trim_end_matches('.'))
        }
        ClientError::Offline(_) => words::THE_IMBREX_SERVER_CANNOT_BE_REACHED.into(),
        ClientError::Timeout(what) => {
            log::warn!("{PDM}: no answer to {what}");
            words::THE_IMBREX_SERVER_DID_NOT_ANSWER.into()
        }
        ClientError::StoreAway(p) => {
            words::the_store_is_not_reachable_at(&(crate::file_views::home_relative(p)))
        }
        // what the system or the parser said goes to the log; the user
        // reads what failed and why in words
        ClientError::Io { what, source } => {
            log::warn!("{PDM}: {what}: {source}");
            use std::io::ErrorKind as K;
            let why = match source.kind() {
                K::NotFound => words::IT_IS_NOT_THERE,
                K::PermissionDenied => words::THIS_COMPUTER_IS_NOT_ALLOWED_TO,
                K::StorageFull => words::THE_DISK_IS_FULL,
                K::AlreadyExists => words::SOMETHING_OF_THAT_NAME_IS_THERE,
                K::TimedOut => words::IT_TOOK_TOO_LONG,
                _ => words::THE_SYSTEM_REFUSED_THE_LOG_SAYS,
            };
            cad_words::app::what_and_why(what, why)
        }
        ClientError::Protocol(raw) => {
            log::warn!("{PDM}: an answer that did not read: {raw}");
            words::THE_IMBREX_SERVER_ANSWERED_SOMETHING_THIS.into()
        }
        e => e.text(),
    }
}

/// How many of this computer's devices Settings keeps (`devices`): a
/// sign-in each, so a lock taken before a few sign-outs is still here.
const DEVICES_KEPT: usize = 32;

/// This computer's name, as the user's device list calls it and a lock
/// says where it is held, on every computer.
pub fn device_name() -> String {
    let named = |n: &str| {
        let n = n.trim().trim_matches('"').trim();
        (!n.is_empty()).then(|| n.to_owned())
    };
    // the Mac's computer name, as Sharing shows it
    if cfg!(target_os = "macos")
        && let Ok(out) = std::process::Command::new("/usr/sbin/scutil")
            .args(["--get", "ComputerName"])
            .output()
        && out.status.success()
        && let Some(n) = named(&String::from_utf8_lossy(&out.stdout))
    {
        return n;
    }
    // Windows' own; Linux shells keep HOSTNAME to themselves, and Windows
    // has none, so it is no way to the name (both were "This computer",
    // which another computer showed as its own: "locked on This computer")
    if let Some(n) = std::env::var("COMPUTERNAME")
        .ok()
        .as_deref()
        .and_then(named)
    {
        return n;
    }
    // Linux: the name given for people (hostnamectl --pretty), else the
    // hostname
    let machine_info = std::fs::read_to_string("/etc/machine-info").unwrap_or_default();
    if let Some(n) = machine_info
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_HOSTNAME="))
        .and_then(named)
    {
        return n;
    }
    for file in ["/proc/sys/kernel/hostname", "/etc/hostname"] {
        if let Some(n) = std::fs::read_to_string(file)
            .ok()
            .as_deref()
            .and_then(named)
        {
            return n;
        }
    }
    if let Some(n) = std::env::var("HOSTNAME").ok().as_deref().and_then(named) {
        return n;
    }
    // never "This computer": the name is read on other computers too
    if cfg!(target_os = "macos") {
        words::A_MAC.text().into()
    } else if cfg!(windows) {
        words::A_WINDOWS_PC.text().into()
    } else {
        words::A_LINUX_COMPUTER.text().into()
    }
}

/// Whether the server that said `hello` is not the organisation `ours`
/// that signed this computer in: by its id, or, from a server that does
/// not say it, by its name; a server not set up yet is no organisation's.
/// A server of several organisations names none: believed, as before.
fn another_server(hello: &pdm_protocol::Hello, ours: &pdm_protocol::Org) -> bool {
    match &hello.org {
        Some(o) => match o.id {
            Some(id) => id != ours.id,
            None => o.name != ours.name,
        },
        None => !hello.set_up,
    }
}

/// Whether a session's manifest under the recovery folder `root` names a
/// file under `dir`.
fn recovery_mentions(root: &std::path::Path, dir: &std::path::Path) -> bool {
    let dir = dir.display().to_string();
    std::fs::read_dir(root).is_ok_and(|rd| {
        rd.flatten().any(|e| {
            std::fs::read_to_string(e.path().join(crate::recovery::MANIFEST))
                .is_ok_and(|m| m.contains(&dir))
        })
    })
}

/// Moves the cache at `from` to `to` in one rename, once nothing holds it
/// (each store's lock, and the outputs helper's, taken here until it is
/// done): whether there was anything to move. Refused while something
/// holds it, or when `to` has files already (nothing is merged).
fn move_cache(from: &std::path::Path, to: &std::path::Path) -> Result<bool, cad_words::Text> {
    if !from.is_dir() {
        return Ok(false);
    }
    if std::fs::read_dir(to).is_ok_and(|mut d| d.next().is_some()) {
        return Err(words::to_has_files_already(&to.display()));
    }
    let entries = std::fs::read_dir(from).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
    let locks = entries.flatten().map(|e| e.path()).filter_map(|p| {
        if p.is_dir() {
            Some(crate::pdm_link::cache::lock_path(&p))
        } else {
            (p.file_name() == Some(std::ffi::OsStr::new(crate::pdm_queue::LOCK_FILE))).then_some(p)
        }
    });
    let mut held = Vec::new();
    for lock in locks.filter(|l| l.is_file()) {
        match try_hold(&lock)? {
            Some(f) => held.push(f),
            None => return Err(words::ANOTHER_VOLASTRA_HAS_THEM_OPEN.into()),
        }
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
    }
    // an empty folder there gives way
    let _ = std::fs::remove_dir(to);
    std::fs::rename(from, to).map_err(|e| cad_words::Text::verbatim(e.to_string()))?;
    drop(held);
    Ok(true)
}

/// A cache's lock taken here, for as long as the file answered is kept:
/// `None` while another process holds it.
fn try_hold(lock: &std::path::Path) -> Result<Option<std::fs::File>, cad_words::Text> {
    use std::fs::{OpenOptions, TryLockError};
    // the system's words, after the lock's path
    let said = |e: std::io::Error| cad_words::Text::verbatim(format!("{}: {e}", lock.display()));
    let f = OpenOptions::new().write(true).open(lock).map_err(said)?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(said(e)),
    }
}

/// Deletes everything in one server's folder of the cache (`root`, under the
/// cache's folder `cache`) but its lock: every version, head, working copy and
/// work kept aside, and the last event heard (Clear Cache…, for a cache gone
/// bad). Done once nothing holds it: Imbrex Link, disconnected first, lets go
/// as it closes, waited for a few seconds; the outputs helper or another
/// Volastra still holding it refuses.
fn clear_store_cache(
    cache: &std::path::Path,
    root: &std::path::Path,
) -> Result<(), cad_words::Text> {
    if !root.is_dir() {
        return Ok(());
    }
    let locks = [
        crate::pdm_link::cache::lock_path(root),
        cache.join(crate::pdm_queue::LOCK_FILE),
    ];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    let held = 'wait: loop {
        let mut held = Vec::new();
        for lock in locks.iter().filter(|l| l.is_file()) {
            match try_hold(lock)? {
                Some(f) => held.push(f),
                None if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                    continue 'wait;
                }
                None => return Err(words::ANOTHER_VOLASTRA_HAS_IT_OPEN.into()),
            }
        }
        break held;
    };
    // the system's words
    let emptied =
        crate::pdm_link::cache::empty(root).map_err(|e| cad_words::Text::verbatim(e.to_string()));
    drop(held);
    emptied
}

/// The size of a folder's files and how many version folders it holds
/// (two deep, named as ids).
fn cache_use(root: &std::path::Path) -> CacheUse {
    fn walk(dir: &std::path::Path, bytes: &mut u64) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => walk(&e.path(), bytes),
                Ok(t) if t.is_file() => *bytes += e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    let mut out = CacheUse::default();
    walk(root, &mut out.bytes);
    out.versions = crate::pdm_link::layout::versions_in(root);
    out
}

impl AppState {
    // -------------------------------------------------------- settings

    /// `settings.set` for a `pdm.*` key.
    pub(crate) fn pdm_setting(&mut self, key: &str, v: &Value) -> Result<(), cad_words::Text> {
        let text = v.as_str().map(str::trim).map(str::to_owned);
        let flag = v.as_bool();
        let st = &mut self.settings.pdm;
        let mut reconnect = false;
        match key {
            "pdm.enabled" => {
                // flipped from what the switch shows: off while the PDM
                // could not start, so a click tries again
                let shown = st.enabled && !self.pdm.start_failed;
                let on = flag.unwrap_or(!shown);
                st.enabled = on;
                // a server on this computer, where Set Up on This Computer
                // puts one, until another is typed
                if on && st.server.trim().is_empty() {
                    st.server = crate::settings::DEFAULT_PDM_SERVER.into();
                }
                if on {
                    if let Err(e) = self.pdm_start() {
                        // off, as nothing of it runs: the switch falls back
                        // and the page says why
                        self.settings.pdm.enabled = false;
                        self.save_settings();
                        return Err(e);
                    }
                    self.save_settings();
                    if self.pdm.token.is_none() {
                        self.pdm_check_server()?;
                    }
                } else {
                    self.save_settings();
                    self.pdm.start_failed = false;
                    self.pdm_stop();
                }
                return Ok(());
            }
            "pdm.server" => {
                let t = text.unwrap_or_default();
                if t != st.server {
                    st.server = t;
                    // another server: its check and sign-in are its own
                    self.pdm_sign_in_cancel();
                    self.pdm.check = Check::None;
                    self.pdm.hello = None;
                    self.pdm.token = None;
                    self.pdm.keychain_read = false;
                    self.pdm.sign_in_error = None;
                    self.pdm.signed_out_why = None;
                    self.save_settings();
                    if self.pdm.on() {
                        self.pdm_connect();
                        // asked by itself: the address typed is checked
                        self.pdm_check_server()?;
                    }
                    return Ok(());
                }
            }
            "pdm.store" => {
                st.store = text.unwrap_or_default();
                reconnect = true;
            }
            "pdm.cache" => {
                let t = text.unwrap_or_default();
                if !t.is_empty() {
                    st.cache = t;
                    reconnect = true;
                }
            }
            "pdm.downloads" => {
                let t = text.unwrap_or_default();
                if !t.trim().is_empty() {
                    st.downloads = t;
                }
            }
            "pdm.cache_limit" => {
                let n = v
                    .as_u64()
                    .or_else(|| {
                        text.as_deref()
                            .and_then(|t| t.trim_end_matches("GB").trim().parse().ok())
                    })
                    .ok_or(cad_words::Text::from(words::THE_CACHES_LIMIT_IS_A_NUMBER))?;
                st.cache_limit_gb = n.clamp(1, 10_000) as u32;
            }
            "pdm.background_outputs" => {
                st.background_outputs = flag.unwrap_or(!st.background_outputs);
            }
            // a refusal stays until the next try says anew: cleared here, the
            // press on Sign In or Set Up that confirms the field would move
            // the button from under the pointer before its release
            "pdm.email" => {
                self.pdm.email = text.unwrap_or_default();
                return Ok(());
            }
            "pdm.password" => {
                // typed, kept only until signed in
                self.pdm.password = v.as_str().unwrap_or_default().to_owned();
                return Ok(());
            }
            other => return Err(words::no_setting_called_other(&other)),
        }
        self.save_settings();
        if reconnect && self.pdm.on() {
            self.pdm_connect();
        }
        Ok(())
    }

    /// The PDM at launch, as Settings left it.
    pub(crate) fn pdm_launch(&mut self) {
        // the outputs helper signs in as the app does, from the keychain
        let system =
            self.settings_persist || (self.pdm.queue.maker && !self.fixed_clock && !cfg!(test));
        self.pdm.keychain = if system {
            crate::pdm_keychain::Keychain::System
        } else {
            crate::pdm_keychain::Keychain::default()
        };
        self.pdm.helpers = system;
        crate::pdm_time::use_utc(self.fixed_clock);
        crate::pdm_time::use_fixed(self.fixed_clock && !cfg!(test));
        self.pdm_move_cache();
        if self.settings.pdm.enabled {
            // could not start: Settings keeps it on for the next launch,
            // its switch shows off meanwhile and its page says why
            if let Err(e) = self.pdm_start() {
                self.pdm_say_failed(e);
                return;
            }
            // more than one server here: said and asked about at once
            self.pdm_servers_look(true);
        }
    }

    /// At launch: the PDM's files on this computer, where Settings still
    /// has them in the cache folder of before (`~/Library/Caches`, which
    /// macOS empties when short of space and Time Machine skips, though
    /// they hold the work on locked items not committed yet), moved beside
    /// the app's data in one step and said. Left where
    /// they are while another copy of the app or an outputs helper holds them, and
    /// moved at a later launch.
    fn pdm_move_cache(&mut self) {
        if !self.settings_persist || self.pdm.queue.maker || self.pdm.helper {
            return;
        }
        let from = crate::settings::former_cache();
        if !crate::files::same_path(std::path::Path::new(&self.settings.pdm.cache), &from) {
            return;
        }
        let to = crate::settings::default_cache();
        // a session that ended badly with a working copy unsaved would
        // recover it to where it was: moved once that is settled
        if let Some(root) = &self.files.recovery.root
            && recovery_mentions(root, &from)
        {
            log::info!(
                "{PDM}'s cache stays at {} while a recovered session names it",
                from.display()
            );
            return;
        }
        match move_cache(&from, &to) {
            Ok(moved) => {
                self.settings.pdm.cache = to.display().to_string();
                self.save_settings();
                if moved {
                    log::info!(
                        "{PDM}'s cache moved from {} to {}",
                        from.display(),
                        to.display()
                    );
                    self.say_status(
                        words::imbrexs_files_on_this_computer_moved(
                            &(crate::file_views::home_relative(&to)),
                        ),
                        false,
                    );
                }
            }
            Err(why) => log::warn!("{PDM}'s cache stays at {}: {why}", from.display()),
        }
    }

    /// Turned on: the worker, and the connection when signed in. Refused
    /// when the worker's runtime cannot start: the PDM stays off and
    /// [`Pdm::start_failed`] says so.
    pub(crate) fn pdm_start(&mut self) -> Result<(), cad_words::Text> {
        if self.pdm.worker.is_none() {
            let made = if self.pdm.debug_no_start {
                Err(std::io::Error::other(words::REFUSED_BY_THE_SCRIPT.text()))
            } else {
                PdmWorker::new()
            };
            match made {
                Ok(w) => self.pdm.worker = Some(w),
                Err(e) => {
                    // the runtime's words for the log
                    log::warn!("{PDM}'s worker did not start: {e}");
                    self.pdm.start_failed = true;
                    return Err(COULD_NOT_START.into());
                }
            }
        }
        self.pdm.start_failed = false;
        self.pdm.email = self.settings.pdm.email.clone();
        self.pdm.me = self.settings.pdm.me.clone();
        self.pdm_now_signed_out();
        // the right pane is the PDM's: what is open, in it
        self.show_properties = true;
        self.pdm_connect();
        Ok(())
    }

    /// Turned off: nothing of it shows or runs. Its documents stay open as
    /// files.
    fn pdm_stop(&mut self) {
        self.pdm_sign_in_cancel();
        if let Some(w) = &mut self.pdm.worker {
            w.reset();
        }
        self.pdm.link = Link::Off;
        self.pdm_materials_off();
        self.pdm.projects.clear();
        self.pdm.lists.clear();
        self.pdm.details.clear();
        self.pdm.reviews = Reviews::default();
        self.drop_fetches();
        self.pdm.docs.opening.clear();
        self.pdm.view = Default::default();
        if self.page_tab.is_pdm() {
            self.page_tab = crate::app_state::PageTab::Start;
            self.start_page = self.documents.is_empty() && self.drawings.is_empty();
        }
        self.pdm.view.tab_open = false;
    }

    /// The token for the server in Settings, from memory; the keychain is
    /// read on the worker first (`pdm_connect`), never here.
    fn pdm_token(&mut self) -> Option<String> {
        self.pdm.token.clone()
    }

    /// Runs a keychain call on the PDM worker (a locked keychain asks
    /// to be unlocked: the window never waits on it); `then` with what it
    /// answered, whatever connection there is by then.
    pub(crate) fn pdm_keychain<T: Send + 'static>(
        &mut self,
        call: impl FnOnce(&crate::pdm_keychain::Keychain) -> T + Send + 'static,
        then: impl FnOnce(&mut AppState, T) + Send + 'static,
    ) {
        let keychain = self.pdm.keychain.clone();
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.spawn_any(move |_| {
            async move {
                let r = tokio::task::spawn_blocking(move || call(&keychain)).await;
                Box::new(move |s: &mut AppState| {
                    if let Ok(r) = r {
                        then(s, r);
                    }
                }) as Apply
            }
            .boxed()
        });
    }

    /// Connects with this computer's token, if it has one; a server not
    /// there still opens the cache, as it last said who this is.
    pub(crate) fn pdm_connect(&mut self) {
        let st = self.settings.pdm.clone();
        if !st.enabled || self.pdm.worker.is_none() {
            return;
        }
        // the keychain first, off the UI thread; then this again
        if self.pdm.token.is_none() && !self.pdm.keychain_read {
            let server = server_url(&st.server);
            self.pdm.link = Link::Connecting;
            let asked = server.clone();
            self.pdm_keychain(
                move |k| k.read(&server),
                move |s, token| {
                    // another server typed meanwhile: its own read is asked
                    if server_url(&s.settings.pdm.server) != asked || s.pdm.keychain_read {
                        return;
                    }
                    s.pdm.keychain_read = true;
                    // signed in before, and the keychain does not give it:
                    // never a silent sign-out, which reads as Imbrex forgetting
                    let known = s.settings.pdm.signed_in_at.as_deref() == Some(&asked);
                    match token {
                        Ok(Some(t)) => s.pdm.token = Some(t),
                        Ok(None) if known => {
                            s.pdm.signed_out_why =
                                Some(words::THIS_COMPUTERS_SIGN_IN_IS_NOT.into());
                        }
                        Err(why) if known => {
                            s.pdm.signed_out_why = Some(words::the_keychain_did_not_give_volastra(
                                &why.render().trim_end_matches('.'),
                            ));
                        }
                        _ => {}
                    }
                    s.pdm_connect();
                },
            );
            return;
        }
        let Some(token) = self.pdm_token() else {
            if let Some(w) = &mut self.pdm.worker {
                w.reset();
            }
            self.pdm_now_signed_out();
            return;
        };
        let server = match Server::parse(&server_url(&st.server)) {
            Ok(s) => s,
            Err(e) => {
                self.pdm.link = Link::Offline {
                    since: crate::pdm_time::now_ms(),
                    why: e.text(),
                };
                return;
            }
        };
        let cfg = Config {
            server,
            shared_cache: self.pdm.helper,
            token,
            store: PathBuf::from(&st.store),
            cache: PathBuf::from(&st.cache),
            me: st.me.clone(),
            app_version: cad_brand::VERSION.to_owned(),
        };
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.reset();
        self.pdm.link = Link::Connecting;
        w.spawn(move || {
            async move {
                // the connection before lets go of the cache as it closes
                // (its listener stopped by the reset): a moment's wait
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                let r = loop {
                    match crate::pdm_link::Link::connect(cfg.clone()).await {
                        Err(ClientError::CacheInUse(_)) if std::time::Instant::now() < deadline => {
                            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                        }
                        r => break r,
                    }
                };
                match r {
                    Ok(c) => {
                        let c = Arc::new(c);
                        // taken only when applied, which a connect made
                        // stale (another server, a sign-out) never is
                        Box::new(move |s: &mut AppState| {
                            if let Some(w) = &s.pdm.worker {
                                *w.client.lock().expect("the client") = Some(c.clone());
                            }
                            s.pdm_connected(c)
                        }) as Apply
                    }
                    Err(e) => Box::new(move |s: &mut AppState| s.pdm_connect_failed(e)),
                }
            }
            .boxed()
        });
    }

    fn pdm_connected(&mut self, c: Arc<crate::pdm_link::Link>) {
        self.pdm.connect_again = None;
        let me = c.me().clone();
        // signed in before the server said where its store is
        if self.pdm_fill_store(&me.org.store_location) {
            self.pdm_connect();
            return;
        }
        // another organisation's server: nothing of the last one's shows,
        // its projects never offered to an Add
        if let Some(was) = self.pdm.me.as_ref()
            && was.org.id != me.org.id
        {
            log::info!(
                "{PDM}: connected to {}'s server, not {}'s: what showed is read anew",
                me.org.name,
                was.org.name
            );
            self.pdm_forget_shown();
        }
        self.pdm.me = Some(me.clone());
        self.pdm.signed_out_why = None;
        self.pdm.load_failed = None;
        if self.settings.pdm.me.as_ref() != Some(&me)
            || self.settings.pdm.store_id != Some(me.org.store)
        {
            self.settings.pdm.store_id = Some(me.org.store);
            self.settings.pdm.me = Some(me);
            self.save_settings();
        }
        // a new connection is judged by what it hears itself (its Online
        // says the version it speaks): requests held back from a server of
        // another version before must not hold back this one's. Else the
        // link went green over a server restarted on this app's build
        // (Run It from This app, a launch's reconcile, another server
        // picked) while every read it asked for was dropped unsaid, and an
        // Add did nothing
        self.pdm_versions_match();
        // what the connection before was asking died with it (its answers
        // are dropped as another connection's): asked again on this one,
        // never left "being asked" for good, as a project's list or the
        // bookmarks that then never came
        self.pdm.listing.clear();
        self.pdm.summarising.clear();
        self.pdm.browse.loading = false;
        self.pdm.browse.mine_asking = false;
        self.pdm.browse.mine_again = false;
        self.pdm.link = if c.is_online() {
            Link::Online
        } else {
            Link::Offline {
                since: crate::pdm_time::now_ms(),
                why: words::THE_SERVER_HAS_NOT_ANSWERED_YET.into(),
            }
        };
        if let Some(w) = &mut self.pdm.worker {
            w.listen(c, |n| Box::new(move |s: &mut AppState| s.pdm_notice(n)));
        }
        self.pdm_check_store();
        self.pdm_refresh();
        self.pdm_docs_connected();
    }

    pub(crate) fn pdm_connect_failed(&mut self, e: ClientError) {
        let again = |s: &mut AppState, secs: u64| {
            s.pdm.connect_again =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(secs));
        };
        match e {
            ClientError::CacheInUse(dir) => {
                self.pdm.link = Link::Busy {
                    by: crate::pdm_others::holder_as_app(crate::pdm_link::cache::holder(&dir)),
                    dir,
                };
                again(self, 2);
            }
            e if e.code() == Some(ErrorCode::Unauthorised) => {
                // the token was revoked, or this is another server's
                self.pdm_token_refused(words::SIGNED_OUT_SIGN_IN_AGAIN);
            }
            e => {
                // kept as it was offline: since then, not since this try
                let since = match self.pdm.link {
                    Link::Offline { since, .. } => since,
                    _ => crate::pdm_time::now_ms(),
                };
                self.pdm.link = Link::Offline {
                    since,
                    why: say(&e),
                };
                again(self, 10);
            }
        }
    }

    /// Imbrex Link's program stopped while signed in (the listener's
    /// notices ended by themselves; an answer of an older connection is
    /// dropped before it gets here): the dead link is let go and the app
    /// connects again in a moment, which starts the program again.
    pub(crate) fn pdm_link_ended(&mut self) {
        log::warn!("{}'s program stopped: starting it again", cad_brand::LINK);
        if let Some(w) = self.pdm.worker.as_mut() {
            w.reset();
        }
        self.pdm.link = Link::Offline {
            since: crate::pdm_time::now_ms(),
            why: words::IMBREX_LINK_STOPPED_AND_IS_STARTING_2.into(),
        };
        self.pdm.connect_again =
            Some(std::time::Instant::now() + std::time::Duration::from_secs(2));
    }

    /// A connect that failed tried again when it is time, the way shown
    /// kept meanwhile (no "Connecting…" flicker every try).
    fn pdm_connect_retry(&mut self) {
        let Some(at) = self.pdm.connect_again else {
            return;
        };
        let no_client = self
            .pdm
            .worker
            .as_ref()
            .is_some_and(|w| w.client().is_none());
        if std::time::Instant::now() < at {
            return;
        }
        self.pdm.connect_again = None;
        if !no_client
            || !matches!(
                self.pdm.link,
                Link::Busy { .. } | Link::Offline { .. } | Link::Elsewhere { .. }
            )
        {
            return;
        }
        let shown = self.pdm.link.clone();
        self.pdm_connect();
        if matches!(self.pdm.link, Link::Connecting) {
            self.pdm.link = shown;
        }
    }

    fn pdm_forget_token(&mut self) {
        self.pdm.token = None;
        // removed by this app: no sign-in lost to tell of
        if self.settings.pdm.signed_in_at.take().is_some() {
            self.save_settings();
        }
        let server = server_url(&self.settings.pdm.server);
        self.pdm_keychain(move |k| k.forget(&server), |_, _| {});
    }

    /// The server at Settings' address refused this computer's token (a
    /// connect, or the connection told it was signed out). Its hello says
    /// whose it is first: the token is forgotten only when the
    /// organisation that gave it refuses it. While this computer's server
    /// was down, another PDM answering at its address (a test's,
    /// another build's) erased the token for good, and signing in again
    /// made a new device, the locks held here no longer "here".
    fn pdm_token_refused(&mut self, words: cad_words::Msg) {
        if let Some(w) = &mut self.pdm.worker {
            w.reset();
        }
        let ours = self.settings.pdm.me.as_ref().map(|m| m.org.clone());
        let url = server_url(&self.settings.pdm.server);
        let server = Server::parse(&url).ok();
        let (Some(ours), Some(server), Some(w)) = (ours, server, self.pdm.worker.as_mut()) else {
            return self.pdm_signed_out(words);
        };
        self.pdm.link = Link::Connecting;
        w.spawn_any(move |_| {
            async move {
                let r = http::hello(&server).await;
                Box::new(move |s: &mut AppState| {
                    // another server typed meanwhile: its own connect says
                    if server_url(&s.settings.pdm.server) != url
                        || !matches!(s.pdm.link, Link::Connecting)
                    {
                        return;
                    }
                    s.pdm_token_refused_by(r, &ours, words);
                }) as Apply
            }
            .boxed()
        });
    }

    /// [`Self::pdm_token_refused`] once the server said who it is.
    fn pdm_token_refused_by(
        &mut self,
        hello: Result<pdm_protocol::Hello, ClientError>,
        ours: &pdm_protocol::Org,
        words: cad_words::Msg,
    ) {
        let again = |s: &mut AppState| {
            s.pdm.connect_again =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(10));
        };
        match hello {
            Ok(h) if another_server(&h, ours) => {
                log::warn!(
                    "{PDM}: a server of another organisation ({}) answers at {} and refused this computer's token: kept for {}'s",
                    h.org.as_ref().map_or("none set up", |o| o.name.as_str()),
                    self.settings.pdm.server.trim(),
                    ours.name
                );
                self.pdm.link = Link::Elsewhere {
                    org: h.org.map(|o| o.name),
                };
                again(self);
            }
            Ok(_) => self.pdm_signed_out(words),
            // gone as it refused (stopped, another starting in its place):
            // nothing to believe yet; tried again, the token kept
            Err(e) => {
                self.pdm.link = Link::Offline {
                    since: crate::pdm_time::now_ms(),
                    why: say(&e),
                };
                again(self);
            }
        }
    }

    /// Signed out by the server that signed this computer in: the token is
    /// no good, and signing in again is the way on. Signed out: the tab's
    /// page asks for the password, the email the last one signed in with.
    fn pdm_now_signed_out(&mut self) {
        self.pdm.link = Link::SignedOut;
        let email = if self.pdm.email.trim().is_empty() {
            self.settings.pdm.email.clone()
        } else {
            self.pdm.email.clone()
        };
        // the account just signed out of, not one typed before it; never
        // over what is being typed in Sign In's dialog (its server field
        // changed reconnects, and comes here)
        if !email.trim().is_empty() && self.pdm.join.dialog.is_none() {
            self.pdm
                .view
                .texts
                .insert(crate::pdm_join::EMAIL.into(), email);
        }
    }

    fn pdm_signed_out(&mut self, words: cad_words::Msg) {
        self.pdm_forget_token();
        self.pdm_templates_off();
        if let Some(w) = &mut self.pdm.worker {
            w.reset();
        }
        self.pdm_now_signed_out();
        self.pdm.sign_in_error = Some(words.into());
        // the server did it, not the user: said where it is seen
        self.pdm.signed_out_why = Some(words::THE_SERVER_NO_LONGER_ACCEPTS_THIS.into());
    }

    // ---------------------------------------------------- the server's check

    /// Check: is a PDM server at the address typed, and whose. Says
    /// so at once (Checking…) and in Settings, never only in the status
    /// bar behind it; asked again by itself when the address changes.
    pub(crate) fn pdm_check_server(&mut self) -> Result<(), cad_words::Text> {
        let typed = self.settings.pdm.server.clone();
        if typed.trim().is_empty() {
            self.pdm.check = Check::Failed(words::TYPE_THE_SERVERS_ADDRESS_FIRST.into());
            return Ok(());
        }
        let url = server_url(&typed);
        let server = match Server::parse(&url) {
            Ok(s) => s,
            Err(e) => {
                self.pdm.check = Check::Failed(e.text());
                return Ok(());
            }
        };
        // signed in and away, the cache busy, or another server answering:
        // try again now, rather than wait
        if matches!(
            self.pdm.link,
            Link::Offline { .. } | Link::Busy { .. } | Link::Elsewhere { .. }
        ) {
            self.pdm.connect_again = None;
            self.pdm_connect();
        }
        // and what else runs here, which Settings shows beside it
        self.pdm_servers_look(false);
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        self.pdm.check = Check::Checking;
        w.spawn_any(move |_| {
            async move {
                let t = std::time::Instant::now();
                let r = http::hello(&server).await;
                let ms = t.elapsed().as_millis().min(u128::from(u32::MAX)) as u32;
                Box::new(move |s: &mut AppState| {
                    // another address typed since: its own check answers
                    if server_url(&s.settings.pdm.server) != url {
                        return;
                    }
                    s.pdm_checked(r, ms);
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    fn pdm_checked(&mut self, r: Result<pdm_protocol::Hello, ClientError>, ms: u32) {
        // scripted runs show no timing, which differs from run to run
        let ms = if self.fixed_clock { 0 } else { ms };
        self.pdm.check = match r {
            Ok(h) => {
                self.pdm.server_said = Some((h.server_version.clone(), h.protocol));
                self.pdm.server_link = h.link_version.clone();
                self.pdm.updating.updater = h.updates;
                // connected to it, or trying: one of another version is off
                if h.protocol != pdm_protocol::PROTOCOL
                    && !matches!(self.pdm.link, Link::Off | Link::SignedOut)
                {
                    self.pdm_mismatch(Some(h.protocol));
                } else if h.protocol == pdm_protocol::PROTOCOL
                    && matches!(self.pdm.link, Link::Mismatch { .. })
                {
                    // it speaks this app's API now (run from this
                    // app, updated, or a method it lacked once): on
                    // again, as Check Again promises; a mismatch from an
                    // unknown method had nothing else to clear it
                    self.pdm_versions_match();
                    self.pdm_connect();
                }
                let org = h.set_up.then(|| {
                    h.org
                        .as_ref()
                        .map(|o| o.name.clone())
                        .or_else(|| self.pdm.me.as_ref().map(|m| m.org.name.clone()))
                        .unwrap_or_default()
                });
                self.pdm.served_said = h.served;
                self.pdm.hello = h.org;
                Check::Found { org, ms }
            }
            Err(ClientError::Offline(_)) => {
                self.pdm.hello = None;
                Check::Failed(words::no_imbrex_server_answers_at_server(
                    &self.settings.pdm.server.trim(),
                ))
            }
            Err(e) => {
                self.pdm.hello = None;
                Check::Failed(say(&e))
            }
        };
    }

    // ---------------------------------------------------- signing in and out

    /// `pdm.sign_in`, with `{"cancel": true}` Cancel while it runs.
    /// The server's hello is asked first: an address nothing answers at
    /// (a NAS that is off, a typo on the network) is refused within
    /// hello's few seconds, not the half minute signing in may wait for a
    /// server that is there.
    fn pdm_sign_in(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if args.get("cancel").and_then(Value::as_bool) == Some(true) {
            self.pdm_sign_in_cancel();
            return Ok(());
        }
        let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
        // Sign In to Imbrex's dialog: what is typed there (the dialog
        // opened by `{"what": "open"}`)
        let bare = args.is_null() || args.as_object().is_some_and(|o| o.is_empty());
        if bare || s("what").as_deref() == Some("open") {
            return self.run_result("pdm.join", json!({ "what": "sign_in" }));
        }
        let mut args = args.clone();
        if s("from").as_deref() == Some("dialog") {
            self.pdm_commit_field();
            self.pdm_turn_on()?;
            let t = |k: &str| self.pdm.view.text(k).to_owned();
            args = json!({
                "server": t(crate::pdm_join::SERVER),
                "email": t(crate::pdm_join::EMAIL),
                "password": t(crate::pdm_join::SIGN_IN_PASSWORD),
            });
        }
        // the Imbrex tab's signed-out page: its email and password, the
        // server this computer knows
        if s("from").as_deref() == Some("tab") {
            self.pdm_commit_field();
            let t = |k: &str| self.pdm.view.text(k).trim().to_owned();
            let email = t(crate::pdm_join::EMAIL);
            args = json!({
                "email": if email.is_empty() { self.pdm.email.clone() } else { email },
                "password": self.pdm.view.text(crate::pdm_join::SIGN_IN_PASSWORD).to_owned(),
            });
        }
        let s = |k: &str| args.get(k).and_then(Value::as_str).map(str::to_owned);
        if let Some(e) = s("email") {
            self.pdm.email = e;
        }
        if let Some(p) = s("password") {
            self.pdm.password = p;
        }
        if let Some(server) = s("server") {
            self.pdm_setting("pdm.server", &json!(server))?;
        }
        // what is wrong is said beside the button, not behind Settings
        let refuse = |s: &mut AppState, why: cad_words::Text| {
            s.pdm.sign_in_error = Some(why);
            Ok(())
        };
        // one at a time: its button is Cancel meanwhile
        if self.pdm.signing_in {
            return Ok(());
        }
        let typed = self.settings.pdm.server.clone();
        if typed.trim().is_empty() {
            return refuse(self, words::TYPE_THE_SERVERS_ADDRESS_FIRST.into());
        }
        let url = server_url(&typed);
        let server = match Server::parse(&url) {
            Ok(s) => s,
            Err(e) => return refuse(self, e.text()),
        };
        let email = self.pdm.email.trim().to_owned();
        if email.is_empty() || self.pdm.password.is_empty() {
            return refuse(self, words::TYPE_YOUR_EMAIL_AND_PASSWORD_TO.into());
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return Err(crate::pdm_state::TURN_ON.into());
        };
        let req = SignIn {
            email: email.clone(),
            // kept until signed in: Cancel, or no server answering, leaves
            // it typed to try again
            password: self.pdm.password.clone(),
            // scripted runs never name the machine they run on
            device_name: if self.fixed_clock {
                words::VOLASTRA_SCRIPTED.english().to_owned()
            } else {
                device_name()
            },
        };
        let (cancel, cancelled) = tokio::sync::oneshot::channel::<()>();
        self.pdm.sign_in_seq += 1;
        let seq = self.pdm.sign_in_seq;
        self.pdm.sign_in_cancel = Some(cancel);
        self.pdm.signing_in = true;
        self.pdm.sign_in_error = None;
        w.spawn_any(move |_| {
            async move {
                let asked = async {
                    let t = std::time::Instant::now();
                    let hello = http::hello(&server).await;
                    let ms = t.elapsed().as_millis().min(u128::from(u32::MAX)) as u32;
                    let session = match hello {
                        Ok(_) => Some(http::sign_in(&server, &req).await),
                        Err(_) => None,
                    };
                    (hello.map(|h| (h, ms)), session)
                };
                // Cancel drops its end: what was asked is let go at once,
                // the job answered (the harness and tests wait on it)
                let r = tokio::select! {
                    r = asked => Some(r),
                    _ = cancelled => None,
                };
                Box::new(move |s: &mut AppState| {
                    let Some((hello, session)) = r else { return };
                    // cancelled, or another started since: not this one's
                    if !s.pdm.signing_in || s.pdm.sign_in_seq != seq {
                        return;
                    }
                    // another server typed meanwhile: this sign-in is not its
                    if server_url(&s.settings.pdm.server) != url {
                        s.pdm_sign_in_cancel();
                        return;
                    }
                    s.pdm_signed_in(hello, session, email)
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    /// Cancel while signing in: its job ends at once, nothing of it
    /// applies, and what was typed stays to try again.
    pub(crate) fn pdm_sign_in_cancel(&mut self) {
        self.pdm.sign_in_cancel = None;
        self.pdm.signing_in = false;
    }

    /// What signing in found: the server's hello (and how long it took),
    /// then, when it answered, its answer to signing in.
    fn pdm_signed_in(
        &mut self,
        hello: Result<(pdm_protocol::Hello, u32), ClientError>,
        session: Option<Result<pdm_protocol::Session, ClientError>>,
        email: String,
    ) {
        self.pdm_sign_in_cancel();
        let (hello, ms) = match hello {
            Ok(h) => h,
            Err(e) => {
                let at = self.settings.pdm.server.trim().to_owned();
                self.pdm.sign_in_error = Some(match e {
                    ClientError::Offline(_) => words::no_imbrex_server_answers_at_at(&at),
                    // something answers there, in words no Imbrex server says
                    ClientError::Protocol(_) => words::something_answers_at_at_but_it(&at),
                    ClientError::Api(a) if a.code == ErrorCode::NotFound => {
                        words::something_answers_at_at_but_it(&at)
                    }
                    e => say(&e),
                });
                return;
            }
        };
        // what is there, as Check says it: the organisation, its store
        self.pdm_checked(Ok(hello), ms);
        match session {
            Some(Ok(session)) => {
                self.pdm.password.clear();
                self.pdm_keep_session(session, email);
                self.pdm_connect();
            }
            Some(Err(e)) => {
                self.pdm.sign_in_error = Some(match e.code() {
                    Some(ErrorCode::Unauthorised) => {
                        // typed again, as a Mac's sign-in asks: the
                        // dialog's and the tab's field emptied too
                        self.pdm.password.clear();
                        self.pdm
                            .view
                            .texts
                            .remove(crate::pdm_join::SIGN_IN_PASSWORD);
                        // the server says the same of an account invited and
                        // not joined, and of one switched off: what to try
                        // is said, never which accounts there are
                        words::THAT_EMAIL_AND_PASSWORD_DO_NOT.into()
                    }
                    _ => say(&e),
                });
            }
            None => {}
        }
    }

    /// A session the server gave (signing in, Set Up on This Computer):
    /// its token kept, who this is remembered, and the store filled from
    /// where the organisation says it is when Settings has none.
    pub(crate) fn pdm_keep_session(&mut self, session: pdm_protocol::Session, email: String) {
        self.pdm.signed_out_why = None;
        let server = server_url(&self.settings.pdm.server);
        let token = session.token.clone();
        let at = server.clone();
        self.pdm_keychain(
            move |k| k.save(&server, &token),
            move |s, r| match r {
                Err(e) => s.pdm.sign_in_error = Some(e),
                Ok(()) => {
                    s.settings.pdm.signed_in_at = Some(at);
                    s.save_settings();
                }
            },
        );
        self.pdm.keychain_read = true;
        self.pdm.token = Some(session.token);
        self.pdm_fill_store(&session.me.org.store_location);
        self.pdm.me = Some(session.me.clone());
        // kept, so what was locked here before stays here
        let devices = &mut self.settings.pdm.devices;
        devices.retain(|d| *d != session.me.device.id);
        devices.push(session.me.device.id);
        let over = devices.len().saturating_sub(DEVICES_KEPT);
        devices.drain(..over);
        self.settings.pdm.store_id = Some(session.me.org.store);
        self.settings.pdm.me = Some(session.me);
        self.settings.pdm.email = email;
        self.save_settings();
        // the password typed, here or in the tab's signed-out page, forgotten
        self.pdm
            .view
            .texts
            .remove(crate::pdm_join::SIGN_IN_PASSWORD);
        // Sign In to Imbrex's dialog done: closed, the tab showing
        if matches!(
            self.pdm.join.dialog,
            Some(crate::pdm_join::JoinStep::SignIn)
        ) {
            self.pdm.join = Default::default();
            self.pdm_front_door();
        }
    }

    /// Whether `device` is this computer: the one it is signed in as, or
    /// one it was before (Settings' `devices`), so a lock taken here before
    /// a sign-out is still held here.
    pub fn pdm_this_computer(&self, device: pdm_protocol::DeviceId) -> bool {
        self.pdm.me.as_ref().is_some_and(|m| m.device.id == device)
            || self.settings.pdm.devices.contains(&device)
    }

    /// Settings' store, when it has none, from where the organisation says
    /// its store is, if that folder is there on this computer (a share
    /// not mounted is left for the user: the store line says where).
    /// Whether it was filled.
    pub(crate) fn pdm_fill_store(&mut self, location: &str) -> bool {
        let location = location.trim();
        if !self.settings.pdm.store.trim().is_empty()
            || location.is_empty()
            || !std::path::Path::new(location).is_dir()
        {
            return false;
        }
        self.settings.pdm.store = location.to_owned();
        self.save_settings();
        true
    }

    /// `pdm.sign_out`: signs out at once. A lock is the person's, not
    /// this computer's, so
    /// signing out leaves the user's locks and their working copies here
    /// as they are, carried on once they sign in again, here or elsewhere;
    /// it no longer asks first (it did while locks were
    /// held from one computer). `{"confirm": true}` from before is the
    /// same.
    pub(crate) fn pdm_sign_out(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        // Sign Out… asks first: `{}` asks,
        // `{"confirm": true}` signs out, `{"cancel": true}` closes the ask
        let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
        if flag("cancel") {
            self.pdm.sign_out_asking = false;
            self.pdm.view.dialog_error = None;
            return Ok(());
        }
        if flag("confirm") || flag("now") {
            // the user's own: nothing to tell them of it
            self.pdm.signed_out_why = None;
        }
        if !flag("confirm") && !flag("now") {
            self.settings_commit();
            self.pdm.sign_out_asking = true;
            self.pdm.view.dialog_error = None;
            return Ok(());
        }
        self.pdm.sign_out_asking = false;
        if let Some(c) = self.pdm.worker.as_ref().and_then(|w| w.client()) {
            // told, so this computer's token stops working; signed out here
            // whether or not the server hears
            if let Some(w) = self.pdm.worker.as_mut() {
                w.spawn(move || {
                    async move {
                        let _ = c.call::<SignOut>(&NoParams {}).await;
                        Box::new(|_: &mut AppState| {}) as Apply
                    }
                    .boxed()
                });
            }
        }
        self.pdm_forget_token();
        self.pdm_templates_off();
        if let Some(w) = &mut self.pdm.worker {
            w.reset();
        }
        self.settings.pdm.me = None;
        self.save_settings();
        self.pdm.me = None;
        self.pdm_now_signed_out();
        self.pdm_add_waited(Some((words::THIS_COMPUTER_WAS_SIGNED_OUT_OF.into(), None)));
        self.pdm_forget_shown();
        Ok(())
    }

    /// What the views showed of the organisation, forgotten for the next
    /// one's (signed out; connected to another organisation's server).
    fn pdm_forget_shown(&mut self) {
        // what was on its way from its server comes no more
        self.drop_fetches();
        self.pdm_materials_off();
        self.pdm.docs.opening.clear();
        self.pdm.projects.clear();
        // read again for whoever signs in next (the tab
        // said "in no project yet" to nobody)
        self.pdm.projects_loaded = false;
        self.pdm.projects_asked = None;
        self.pdm.browse.mine = None;
        self.pdm.lists.clear();
        self.pdm.details.clear();
        self.pdm.reviews = Reviews::default();
    }

    // ---------------------------------------------------- the store and cache

    /// Whether the store's folder can be reached, and how much the cache
    /// holds; off the UI thread (a NAS can be slow to answer).
    pub(crate) fn pdm_check_store(&mut self) {
        // the app checks the store; the helper only makes outputs
        if self.pdm.helper {
            return;
        }
        let st = self.settings.pdm.clone();
        let Some(store_id) = self.pdm.me.as_ref().map(|m| m.org.store) else {
            return;
        };
        let served = self.pdm.served();
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.spawn(move || {
            async move {
                // a served store is the server's: reached when it is
                let state = if served {
                    StoreState::Reachable
                } else if st.store.trim().is_empty() {
                    StoreState::NotSet
                } else {
                    match crate::pdm_link::store::reachable(PathBuf::from(&st.store), store_id)
                        .await
                    {
                        Ok(true) => StoreState::Reachable,
                        Ok(false) => StoreState::Away(words::NOT_REACHABLE.into()),
                        Err(ClientError::StoreAway(_)) => {
                            StoreState::Away(words::SHARE_NOT_MOUNTED.into())
                        }
                        Err(e @ (ClientError::NotAStore(_) | ClientError::WrongStore(_))) => {
                            StoreState::Wrong(e.text())
                        }
                        Err(e) => StoreState::Away(say(&e)),
                    }
                };
                let root = PathBuf::from(&st.cache).join(store_id.0.to_string());
                let used = tokio::task::spawn_blocking(move || cache_use(&root))
                    .await
                    .unwrap_or_default();
                Box::new(move |s: &mut AppState| {
                    s.pdm.store = state;
                    s.pdm.cache_use = Some(used);
                }) as Apply
            }
            .boxed()
        });
    }

    /// The files open here that are in the cache or use one there (an
    /// assembly's component, a drawing's model): Clear Cache… closes them,
    /// as their files go. Documents by id, drawings by their place.
    pub(crate) fn pdm_cache_open(&self) -> (Vec<cad_core::ids::DocId>, Vec<usize>) {
        let cached = |p: Option<&std::path::Path>| p.is_some_and(|p| self.pdm_in_cache(p));
        // a tab waiting for its file too: it comes into the cache
        let opening = |o: &Option<crate::files::Opening>| {
            o.as_ref()
                .is_some_and(|o| o.fetch().is_some() || cached(o.path()))
        };
        let docs = self
            .documents
            .iter()
            .filter(|d| {
                cached(d.state.path.as_deref())
                    || opening(&d.opening)
                    || d.state.assembly.as_ref().is_some_and(|a| {
                        a.components.iter().any(|c| cached(c.part.path.as_deref()))
                    })
            })
            .map(|d| d.id)
            .collect();
        let drawings = self
            .drawings
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                cached(e.path.as_deref())
                    || opening(&e.opening)
                    || e.drawing
                        .models
                        .iter()
                        .any(|m| cached(m.path.as_deref().map(std::path::Path::new)))
            })
            .map(|(i, _)| i)
            .collect();
        (docs, drawings)
    }

    /// Of what Clear Cache… would close, the user's own files with changes
    /// not saved: those outside the cache that use a file in it (an
    /// assembly's component, a drawing's model). Their changes would be
    /// lost with nothing said, so the cache is not cleared while there are
    /// any; what is in the cache itself goes, as the
    /// question says. Their names, in tab order.
    pub(crate) fn pdm_cache_unsaved(&self) -> Vec<String> {
        let (docs, drawings) = self.pdm_cache_open();
        let own = |p: Option<&std::path::Path>| !p.is_some_and(|p| self.pdm_in_cache(p));
        let mut names: Vec<String> = self
            .documents
            .iter()
            .filter(|d| docs.contains(&d.id) && !d.background)
            .filter(|d| {
                let opening = d.opening.as_ref().and_then(crate::files::Opening::path);
                own(d.state.path.as_deref()) && own(opening)
            })
            .filter(|d| self.has_unsaved_work(d))
            .map(|d| d.state.label.clone())
            .collect();
        names.extend(
            drawings
                .iter()
                .filter_map(|&i| self.drawings.get(i))
                .filter(|e| own(e.path.as_deref()) && e.modified)
                .map(|e| e.label().to_owned()),
        );
        names
    }

    /// What holds Clear Cache… back first: an Add or Commit under way, a
    /// tree's too, whose files the cache holds as they go (staged, or
    /// committed and not yet answered for). Cleared under it, a file is
    /// gone mid-upload, or the server has the version and the app never
    /// hears. The sentence that says so; none when
    /// nothing goes. A part's weighing runs under `committing`, which a
    /// closed tab drops (`Docs::forget`), so nothing here outlives its Add.
    pub(crate) fn pdm_cache_busy(&self) -> Option<cad_words::Msg> {
        let d = &self.pdm.docs;
        let going = !d.committing.is_empty()
            || !d.staged_from.is_empty()
            || self.pdm.tree.as_ref().is_some_and(|t| t.running);
        going.then_some(words::WAIT_FOR_THE_ADD_OR_COMMIT)
    }

    /// `pdm.clear_cache` (Settings › Imbrex › Cache, Clear…), for a
    /// cache gone bad: `{}` asks, `{"confirm":
    /// true}` clears it, `{"cancel": true}` closes the question. Everything
    /// of this server's on this computer goes, working copies and the work
    /// in them too (`clear_store_cache`); the files open from it close
    /// first, Imbrex Link lets go of it and connects again after. A file of
    /// the user's own using it, with changes not saved, holds it back until
    /// saved or closed (`pdm_cache_unsaved`). Locks stay
    /// on the server: a branch locked here gets its working copy again when
    /// it is opened (`pdm_reclaim`).
    pub(crate) fn pdm_clear_cache(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        let flag = |k: &str| args.get(k).and_then(Value::as_bool) == Some(true);
        let going = self.pdm.cache_clear.is_some_and(|c| c.going);
        if flag("cancel") {
            // under way, it finishes: the question says so until then
            if !going {
                self.pdm.cache_clear = None;
                self.pdm.view.dialog_error = None;
            }
            return Ok(());
        }
        if going {
            return Ok(());
        }
        let Some(store) = self.pdm.me.as_ref().map(|m| m.org.store) else {
            return Err(words::SIGN_IN_TO_IMBREX_FIRST.into());
        };
        if !flag("confirm") {
            self.settings_commit();
            self.pdm.cache_clear = Some(CacheClear::default());
            self.pdm.view.dialog_error = None;
            return Ok(());
        }
        if self.pdm.worker.is_none() {
            return Err(words::IMBREX_IS_NOT_RUNNING.into());
        }
        // files on their way to Imbrex from the cache: they finish first
        if let Some(why) = self.pdm_cache_busy() {
            self.pdm.view.dialog_error = Some(why.into());
            return Err(why.into());
        }
        // a file of the user's own would lose its changes, nothing said
        if let Some(why) = cache_unsaved_said(&self.pdm_cache_unsaved()) {
            self.pdm.view.dialog_error = Some(why.clone());
            return Err(why);
        }
        // what would lose its file, closed as it stands: what it holds not
        // committed goes with the cache, as the question said
        let (docs, drawings) = self.pdm_cache_open();
        for d in docs {
            let _ = self.run_result("file.close", json!({ "doc": d.0, "force": true }));
        }
        for i in drawings.into_iter().rev() {
            let _ = self.close_drawing(i, true);
        }
        // opens on their way are dropped with the connection
        self.pdm.docs.opening.clear();
        self.pdm.docs.opening_files.clear();
        // what was found by uid is in the cache: asked again when wanted
        self.pdm.found = Default::default();
        self.pdm.cache_clear = Some(CacheClear { going: true });
        self.pdm.view.dialog_error = None;
        let cache = PathBuf::from(&self.settings.pdm.cache);
        let root = cache.join(store.0.to_string());
        let Some(w) = self.pdm.worker.as_mut() else {
            return Ok(());
        };
        // Imbrex Link closed: it lets go of the cache as it goes
        w.reset();
        self.pdm.link = Link::Connecting;
        w.spawn_any(move |_| {
            async move {
                let r = tokio::task::spawn_blocking(move || clear_store_cache(&cache, &root))
                    .await
                    .map_err(|e| cad_words::Text::verbatim(e.to_string()))
                    .and_then(|r| r);
                Box::new(move |s: &mut AppState| {
                    match r {
                        Ok(()) => {
                            log::info!("{PDM}: the cache on this computer was cleared");
                            s.pdm.cache_clear = None;
                            s.pdm.view.dialog_error = None;
                        }
                        Err(why) => {
                            log::warn!("{PDM}: the cache was not cleared: {why}");
                            if let Some(c) = s.pdm.cache_clear.as_mut() {
                                c.going = false;
                            }
                            s.pdm_dialog_says(&words::the_cache_was_not_cleared_why(why));
                        }
                    }
                    s.pdm_connect();
                    // the row's figure measured again
                    s.pdm_check_store();
                }) as Apply
            }
            .boxed()
        });
        Ok(())
    }

    // ---------------------------------------------------- what the server says

    /// Asks again for what the views show: projects, the lists open, the
    /// reviews, the items whose pages are loaded.
    pub(crate) fn pdm_refresh(&mut self) {
        self.pdm.unseen.clear();
        self.pdm_load_projects();
        self.pdm_load_reviews();
        self.pdm_load_bookmarks();
        self.pdm_load_mine();
        // the bills shown as they were until read again
        let b = &mut self.pdm.browse;
        b.bom_stale = b.boms.keys().copied().collect();
        self.pdm_bom_needs();
        if self.pdm.view.page == crate::pdm_view::Page::Search {
            self.pdm_search_run(true);
        }
        for f in self.pdm.pane_found.values_mut() {
            f.stale = true;
        }
        self.pdm_pane_searches();
        // the start page's Recent: the items opened, of any project, by id
        let recent = self.settings.pdm.recent.clone();
        self.pdm_load_summaries(recent);
        let projects: Vec<ProjectId> = self.pdm.lists.keys().copied().collect();
        for p in projects {
            self.pdm_load_items(p);
        }
        let items: Vec<ItemId> = self.pdm.details.keys().copied().collect();
        for i in items {
            self.pdm_load_item(i);
        }
        // the release queue and the organisation's library, here and not as
        // it connects: the connection is answered before the server is
        // reached, and what is asked then is refused as offline. Asked for
        // there alone, they never came from a server over the internet, and
        // a release's outputs stayed Pending
        self.pdm_queue_load();
        self.pdm_load_bend_tables();
        self.pdm_load_materials();
        self.pdm_load_property_templates();
        self.pdm_load_templates();
        self.pdm_load_entity_templates();
    }

    pub(crate) fn pdm_load_projects(&mut self) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm.projects_asked = Some(std::time::Instant::now());
        w.with_client(
            |c| {
                async move {
                    let r = c.call::<ListProjects>(&NoParams {}).await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(mut ps) => {
                            ps.sort_by_cached_key(|p| p.name.to_lowercase());
                            let first = ps.first().map(|p| p.id);
                            s.pdm.projects = ps;
                            s.pdm.projects_loaded = true;
                            s.pdm_projects_loaded(first);
                            s.pdm_add_waited(None);
                        }
                        Err(e) => {
                            if s.pdm.add_waiting.is_some() {
                                let (why, raw) = s.pdm_why(&e);
                                s.pdm_add_waited(Some((
                                    words::imbrexs_projects_could_not_be_read(why),
                                    raw,
                                )));
                            }
                            s.pdm_load_failed(e);
                        }
                    }) as Apply
                }
                .boxed()
            },
            |s| {
                let why = words::away_your_work_is_saved_try(s.pdm.away());
                s.pdm_add_waited(Some((why, None)));
            },
        );
    }

    /// The Add that waited for the projects (`add_waiting`): its dialog
    /// opens now they are here (none), if its document is still the one
    /// in front and nothing else is open; or it says why it cannot.
    pub(crate) fn pdm_add_waited(&mut self, failed: Option<(cad_words::Text, Option<String>)>) {
        let Some(doc) = self.pdm.add_waiting.take() else {
            return;
        };
        match failed {
            Some((why, raw)) => self.pdm_not_sent(doc, true, why, raw),
            None => {
                if self.pdm_active_doc() == Some(doc) && self.pdm.view.dialog.is_none() {
                    if let Err(why) = self.pdm_open_commit(false) {
                        self.say(why.clone(), true);
                        self.refusal_toast(&why);
                    }
                }
            }
        }
    }

    /// The link is green: then what it promises holds.
    /// Requests held back for a server of another version are let through
    /// and what they would have read is read, and projects or a release
    /// queue that never came are asked for again, each said in the log: a
    /// path to green that leaves them so is a bug, which this keeps from
    /// being the user's.
    pub(crate) fn pdm_keep_green(&mut self, now: std::time::Instant) -> bool {
        if !matches!(self.pdm.link, Link::Online) || self.pdm.worker.is_none() {
            return false;
        }
        if self.pdm.worker.as_ref().is_some_and(|w| w.refused) {
            log::error!(
                "{PDM}: online with every request held back (a version refused before): let through, and read again"
            );
            self.pdm_versions_match();
            self.pdm_refresh();
            return true;
        }
        if !self.pdm.projects_loaded
            && self
                .pdm
                .projects_asked
                .is_none_or(|t| now.saturating_duration_since(t) >= PROJECTS_AGAIN)
        {
            log::warn!("{PDM}: online without its projects: asked for again");
            self.pdm_load_projects();
            return true;
        }
        // the outputs helper has nothing else to ask for it: the server's
        // events do not reach it
        let q = &self.pdm.queue;
        if !q.loaded
            && q.asked
                .is_some_and(|t| now.saturating_duration_since(t) >= PROJECTS_AGAIN)
        {
            log::warn!("{PDM}: online without its release queue: asked for again");
            self.pdm_queue_load();
            return true;
        }
        false
    }

    /// A project's items, all of them (a search filters what is shown).
    pub(crate) fn pdm_load_items(&mut self, project: ProjectId) {
        if !self.pdm.listing.insert(project) {
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    // a page after another until a short one: the whole
                    // list, put in place at once
                    let mut r: Result<Vec<ItemSummary>, ClientError> = Ok(Vec::new());
                    let mut offset = 0u32;
                    loop {
                        let page = c
                            .call::<ListItems>(&ItemQuery {
                                project,
                                q: None,
                                kind: None,
                                offset,
                            })
                            .await;
                        match (&mut r, page) {
                            (Ok(all), Ok(mut page)) => {
                                let full = page.len() >= pdm_protocol::methods::LIST_PAGE;
                                offset += page.len() as u32;
                                all.append(&mut page);
                                if !full {
                                    break;
                                }
                            }
                            (_, Err(e)) => {
                                r = Err(e);
                                break;
                            }
                            (Err(_), _) => break,
                        }
                    }
                    let r = r.map(|mut all| {
                        // a page read as another came in twice: once
                        let mut seen = BTreeSet::new();
                        all.retain(|s| seen.insert(s.id));
                        all
                    });
                    Box::new(move |s: &mut AppState| {
                        s.pdm.listing.remove(&project);
                        match r {
                            Ok(items) => {
                                s.pdm.lists.insert(project, items);
                            }
                            Err(e) => s.pdm_load_failed(e),
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                s.pdm.listing.remove(&project);
            },
        );
    }

    /// An item's branches, versions, revisions and uses.
    pub(crate) fn pdm_load_item(&mut self, item: ItemId) {
        self.pdm.details.entry(item).or_default().loading = true;
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let on = OnItem { item };
                    let got = async {
                        let it = c.call::<GetItem>(&on).await?;
                        let versions = c.call::<ListVersions>(&on).await?;
                        let revisions = c.call::<ListRevisions>(&on).await?;
                        let uses = c.call::<WhereUsed>(&on).await?;
                        Ok::<_, ClientError>(Detail {
                            item: Some(it),
                            versions,
                            revisions,
                            uses,
                            loading: false,
                        })
                    }
                    .await;
                    Box::new(move |s: &mut AppState| match got {
                        Ok(d) => {
                            if let Some(summary) = d.item.as_ref().map(|i| i.summary.clone()) {
                                s.pdm_summary_changed(summary);
                            }
                            // its released versions' files, for its page
                            let mut releases: Vec<pdm_protocol::ReleaseId> = Vec::new();
                            for r in &d.revisions {
                                if !releases.contains(&r.release) {
                                    releases.push(r.release);
                                }
                            }
                            s.pdm.details.insert(item, d);
                            s.pdm_item_loaded(item);
                            s.pdm_queue_load_files(releases);
                        }
                        Err(e) => {
                            if let Some(d) = s.pdm.details.get_mut(&item) {
                                d.loading = false;
                            }
                            s.pdm_load_failed(e);
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                if let Some(d) = s.pdm.details.get_mut(&item) {
                    d.loading = false;
                }
            },
        );
    }

    /// An item's summary as `items.get` said, into the list that has it.
    pub(crate) fn pdm_summary_changed(&mut self, summary: ItemSummary) {
        self.pdm.unseen.remove(&summary.id);
        self.pdm.lists.put(summary);
    }

    /// One item's summary read again, where it shows (its project's list,
    /// or read on its own): what an event about it changes, without its
    /// project's whole list.
    pub(crate) fn pdm_load_summary(&mut self, item: ItemId) {
        if self.pdm.lists.summary(item).is_none() {
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c
                        .call::<ItemSummaries>(&ItemIds { items: vec![item] })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(found) => {
                            for x in found {
                                s.pdm_summary_changed(x);
                            }
                        }
                        Err(e) => s.pdm_load_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    /// The summaries of these items that are not known yet, read by id
    /// (a bookmark links items of any project; reading every project's
    /// list for them grows with the organisation).
    pub(crate) fn pdm_load_summaries(&mut self, items: impl IntoIterator<Item = ItemId>) {
        let p = &self.pdm;
        let want: Vec<ItemId> = items
            .into_iter()
            .filter(|i| {
                p.summary(*i).is_none() && !p.summarising.contains(i) && !p.unseen.contains(i)
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        if want.is_empty() {
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        self.pdm.summarising.extend(want.iter().copied());
        let asked = want.clone();
        w.with_client(
            move |c| {
                async move {
                    let mut found = Vec::new();
                    let mut r = Ok(());
                    for chunk in want.chunks(pdm_protocol::methods::LIST_PAGE) {
                        match c
                            .call::<ItemSummaries>(&ItemIds {
                                items: chunk.to_vec(),
                            })
                            .await
                        {
                            Ok(mut f) => found.append(&mut f),
                            Err(e) => {
                                r = Err(e);
                                break;
                            }
                        }
                    }
                    Box::new(move |s: &mut AppState| {
                        for i in &want {
                            s.pdm.summarising.remove(i);
                        }
                        let got: BTreeSet<ItemId> = found.iter().map(|x| x.id).collect();
                        for x in found {
                            s.pdm_summary_changed(x);
                        }
                        match r {
                            Ok(()) => s
                                .pdm
                                .unseen
                                .extend(want.iter().filter(|i| !got.contains(i))),
                            Err(e) => s.pdm_load_failed(e),
                        }
                    }) as Apply
                }
                .boxed()
            },
            move |s| {
                for i in &asked {
                    s.pdm.summarising.remove(i);
                }
            },
        );
    }

    pub(crate) fn pdm_load_reviews(&mut self) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            |c| {
                async move {
                    let got = async {
                        let waiting = c
                            .call::<ListReleases>(&ReleaseQuery {
                                waiting_for_me: true,
                                ..Default::default()
                            })
                            .await?;
                        let submitted = c
                            .call::<ListReleases>(&ReleaseQuery {
                                submitted_by_me: true,
                                ..Default::default()
                            })
                            .await?;
                        let all = c.call::<ListReleases>(&ReleaseQuery::default()).await?;
                        Ok::<_, ClientError>((waiting, submitted, all))
                    }
                    .await;
                    Box::new(move |s: &mut AppState| match got {
                        Ok((waiting, submitted, all)) => {
                            let me = s.pdm.me_id();
                            let done = all
                                .into_iter()
                                .filter(|r| {
                                    r.state != ReleaseState::InReview
                                        && (r.approvals.iter().any(|a| Some(a.by.id) == me)
                                            || r.rejection
                                                .as_ref()
                                                .is_some_and(|x| Some(x.by.id) == me))
                                })
                                .collect();
                            s.pdm.reviews = Reviews {
                                waiting,
                                submitted,
                                done,
                                loaded: true,
                            };
                        }
                        Err(e) => s.pdm_load_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    /// A click's failure said where it is seen: in the Imbrex dialog open
    /// that shows errors, else a warning's toast (and the status bar), never
    /// the status bar alone, whose few seconds read as the click doing
    /// nothing.
    pub(crate) fn pdm_say_failed(&mut self, message: impl Into<cad_words::Text>) {
        let message = message.into();
        self.say(message.clone(), true);
        if !self.pdm_dialog_says(&message) {
            self.refusal_toast(&message);
        }
    }

    /// A load in the background that failed (the projects, an item, the
    /// reviews, a search): as [`Self::pdm_failed`], but a failure that
    /// repeats on every load is put up once, never again each time it is
    /// asked (some are asked every ten seconds).
    pub(crate) fn pdm_load_failed(&mut self, e: ClientError) {
        if crate::pdm_version::is_no_method(&e) || matches!(e, ClientError::Offline(_)) {
            return self.pdm_failed(e);
        }
        let message = say(&e);
        self.pdm.last_error = Some(message.clone());
        if self.pdm.load_failed.as_ref() == Some(&message) {
            self.say_status(message, true);
            return;
        }
        self.pdm.load_failed = Some(message.clone());
        // a toast, never a dialog's error: the dialog open did not ask
        self.say(message.clone(), true);
        self.refusal_toast(&message);
    }

    /// A call that failed: offline is the link's to say (its toast,
    /// `pdm_trouble`); the rest is said where it is seen.
    pub(crate) fn pdm_failed(&mut self, e: ClientError) {
        if crate::pdm_version::is_no_method(&e) {
            self.pdm_mismatch_heard(None);
            return;
        }
        match e {
            ClientError::Offline(_) => self.pdm_heard_offline(&e),
            e => {
                let message = say(&e);
                self.pdm.last_error = Some(message.clone());
                self.pdm_say_failed(message);
            }
        }
    }

    /// The server out of reach, as a call found: the link says it.
    fn pdm_heard_offline(&mut self, e: &ClientError) {
        if !matches!(self.pdm.link, Link::Offline { .. }) {
            self.pdm.link = Link::Offline {
                since: crate::pdm_time::now_ms(),
                why: say(e),
            };
        }
    }

    /// A user's own action failed (Add, Commit, a lock, Open): always said, what did not happen and
    /// why, offline too. [`Self:: pdm_failed`] leaves offline to the link's pill, enough for what
    /// runs unasked but not for a click that seems to do nothing. Said in an error's toast, in the
    /// log too, never only in the status bar for a few seconds.
    pub(crate) fn pdm_action_failed(&mut self, failed: cad_words::Msg, e: ClientError) {
        let (why, raw) = self.pdm_why(&e);
        self.pdm.last_error = Some(cad_words::app::what_and_why(failed, why.clone()));
        self.toast_failure(failed, Some(why), raw);
    }

    /// An Add (`add`) or a Commit of `doc` the client refused or could not
    /// make: let go and said (`pdm_not_sent`).
    pub(crate) fn pdm_send_failed(&mut self, doc: cad_core::ids::DocId, add: bool, e: ClientError) {
        let (why, raw) = self.pdm_why(&e);
        self.pdm_not_sent(doc, add, why.into(), raw);
    }

    /// A client error in the user's words, and what it said itself where
    /// that differs (a toast's Details); what it means for the link is
    /// heard on the way (another version, offline).
    fn pdm_why(&mut self, e: &ClientError) -> (cad_words::Text, Option<String>) {
        let why = if crate::pdm_version::is_no_method(e) {
            self.pdm_mismatch_heard(None);
            words::THE_IMBREX_SERVER_USES_A_DIFFERENT.into()
        } else {
            if let ClientError::Offline(_) = e {
                self.pdm_heard_offline(e);
            }
            say(e)
        };
        let raw = e.to_string();
        let raw = (raw != why.english()).then_some(raw);
        (why, raw)
    }

    // ---------------------------------------------------- what is heard

    fn pdm_notice(&mut self, n: Notice) {
        match n {
            Notice::Online { protocol, .. } if protocol != pdm_protocol::PROTOCOL => {
                self.pdm_mismatch_heard(Some(protocol));
            }
            // what a server of another version says is not read
            _ if matches!(self.pdm.link, Link::Mismatch { .. })
                && matches!(n, Notice::Event(_)) => {}
            Notice::Updating(u) => self.pdm_updating_heard(u),
            Notice::Online { .. } => {
                // what was held back until now (a version refused before) is
                // read now, whatever the link said meanwhile: green is never
                // over reads that were dropped
                let held = self.pdm.worker.as_ref().is_some_and(|w| w.refused);
                self.pdm_versions_match();
                let was = self.pdm.link.clone();
                self.pdm.link = Link::Online;
                if held || !matches!(was, Link::Online) {
                    self.pdm_refresh();
                    self.pdm_check_store();
                    // parts missing that Imbrex may hold, asked again
                    self.pdm.found.none.clear();
                    self.pdm_find_moved();
                    // a Commit tree's work not read, asked again
                    self.pdm_tree_ask_work_again();
                }
                if !matches!(was, Link::Online) {
                    self.pdm_updating_connected();
                }
            }
            Notice::Offline { why } => {
                if !matches!(self.pdm.link, Link::Offline { .. }) {
                    self.pdm.link = Link::Offline {
                        since: crate::pdm_time::now_ms(),
                        // Imbrex Link's words, made in its own process: ids
                        why: cad_words::Text::verbatim(why),
                    };
                }
            }
            Notice::SignedOut => {
                self.pdm_token_refused(words::THIS_COMPUTER_WAS_SIGNED_OUT_SIGN);
            }
            Notice::Event(h) => self.pdm_event(h),
            n => self.pdm_docs_notice(n),
        }
    }

    /// These items changed (a version, a lock, a release): each read again
    /// where it shows, its page's details or its summary, and the pages
    /// of items that use one of them (their where-used names its
    /// revision). What is read grows with what changed, never with what
    /// this session has seen or with a project's list.
    pub(crate) fn pdm_items_changed(&mut self, items: &[ItemId]) {
        let users: Vec<ItemId> = self
            .pdm
            .details
            .iter()
            .filter(|(id, d)| !items.contains(id) && d.uses.iter().any(|u| items.contains(&u.item)))
            .map(|(id, _)| *id)
            .collect();
        for &i in items {
            if self.pdm.details.contains_key(&i) {
                self.pdm_load_item(i);
            } else {
                self.pdm_load_summary(i);
            }
        }
        for i in users {
            self.pdm_load_item(i);
        }
    }

    /// A release heard of by id: its lines' items read again once it is.
    fn pdm_release_heard(&mut self, release: pdm_protocol::ReleaseId) {
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        w.with_client(
            move |c| {
                async move {
                    let r = c
                        .call::<pdm_protocol::methods::GetRelease>(&pdm_protocol::OnRelease {
                            release,
                        })
                        .await;
                    Box::new(move |s: &mut AppState| match r {
                        Ok(rel) => {
                            let items: Vec<ItemId> = rel.lines.iter().map(|l| l.item).collect();
                            s.pdm_items_changed(&items);
                        }
                        Err(e) => s.pdm_load_failed(e),
                    }) as Apply
                }
                .boxed()
            },
            |_| {},
        );
    }

    /// An event from the server: what it changes in what the views show.
    fn pdm_event(&mut self, h: Happened) {
        self.pdm.last_heard = Some(h.at);
        // who holds a part number may have changed: the open
        // documents' asked again, so This Part's Release… never stays greyed
        // for a number given up since
        if matches!(
            h.event,
            Event::ItemAdded { .. }
                | Event::VersionAdded { .. }
                | Event::BranchDeleted { .. }
                | Event::ReleaseSubmitted { .. }
                | Event::Released { .. }
                | Event::ReleaseRejected { .. }
                | Event::ReleaseNotReleased { .. }
        ) {
            self.pdm_numbers_moved();
        }
        match &h.event {
            Event::ItemAdded { item } => {
                self.pdm_summary_changed(item.clone());
            }
            Event::VersionAdded { item, .. }
            | Event::LockTaken { item, .. }
            | Event::LockReleased { item, .. }
            | Event::BranchDeleted { item, .. } => {
                self.pdm_items_changed(&[*item]);
            }
            Event::BranchAdded { branch } => {
                self.pdm_items_changed(&[branch.item]);
            }
            Event::ProjectAdded { .. } | Event::MemberSet { .. } | Event::MemberRemoved { .. } => {
                // what may be seen changed: items refused before are asked
                // again
                self.pdm.unseen.clear();
                self.pdm_load_projects();
                self.pdm_admin_heard(&h);
            }
            Event::UserChanged { user, admin } => {
                // made an org admin or not: what this computer may do follows
                if let Some(me) = self.pdm.me.as_mut()
                    && me.user.id == user.id
                {
                    me.user.admin = *admin;
                    self.settings.pdm.me = self.pdm.me.clone();
                }
                self.pdm_load_projects();
                self.pdm_admin_heard(&h);
            }
            Event::OutputChanged { output } => {
                self.pdm_queue_heard(output);
            }
            Event::Released { release, .. } => {
                // a release final: its outputs, if submitted here; every
                // line, those it holds as they were too (no longer in
                // review)
                self.pdm_queue_load();
                self.pdm_load_reviews();
                self.pdm_release_heard(*release);
            }
            Event::RevisionObsoleted { revision } => {
                self.pdm_load_reviews();
                self.pdm_items_changed(&[revision.item]);
            }
            // in review or not: its lines' states
            Event::ReleaseSubmitted { release, .. }
            | Event::ReleaseApproved { release, .. }
            | Event::ReleaseRejected { release, .. } => {
                self.pdm_load_reviews();
                self.pdm_release_heard(*release);
            }
            // approved and baking: its configurations' geometry, if it was
            // submitted here; or not made, one of them
            // not building
            Event::ReleaseBaking { release, .. } | Event::ReleaseNotReleased { release, .. } => {
                self.pdm_queue_load();
                self.pdm_load_reviews();
                self.pdm_release_heard(*release);
            }
            Event::SettingsChanged { .. } | Event::UserAdded { .. } => {
                self.pdm_admin_heard(&h);
            }
            Event::BendTablesChanged { .. } => self.pdm_load_bend_tables(),
            Event::MaterialsChanged { .. } => self.pdm_load_materials(),
            Event::PropertyTemplatesChanged { .. } => self.pdm_load_property_templates(),
            Event::SheetLibraryChanged { .. } => self.pdm_load_templates(),
            Event::EntityTemplatesChanged { .. } => self.pdm_load_entity_templates(),
            _ => {}
        }
        self.pdm_browse_heard(&h.event);
        self.pdm_docs_event(&h);
    }

    // ---------------------------------------------------- commands

    /// `pdm.*` commands; `None` when `id` is not one.
    pub(crate) fn pdm_command(
        &mut self,
        id: &str,
        args: &Value,
    ) -> Option<Result<(), cad_words::Text>> {
        if !id.starts_with("pdm.") {
            return None;
        }
        let r = self.pdm_command_run(id, args);
        // a dialog's action refused: said in the dialog, whose scrim hides the
        // status bar, each in its own error line, never a toast in a corner while
        // the dialog looks as if nothing happened; anything that works clears it
        match &r {
            Err(e) => {
                self.pdm_dialog_says(e);
            }
            Ok(()) => self.pdm.view.dialog_error = None,
        }
        Some(r)
    }

    /// Says `e` in the Imbrex dialog open, each in its own error line, and
    /// whether one was open to say it. The one way a click's refusal or
    /// failure reaches a dialog (`pdm_command`, `pdm_say_failed`).
    pub(crate) fn pdm_dialog_says(&mut self, e: &cad_words::Text) -> bool {
        use crate::pdm_join::JoinStep;
        let p = &mut self.pdm;
        let e = Some(e.clone());
        // Update Server's, over the others and Settings
        if p.server_job.open {
            p.server_job.error = e;
        } else if p.cloud.open {
            p.cloud.error = e;
        } else if p.here.open {
            p.here.error = e;
        } else if p.own.open {
            p.own.error = e;
        } else if p.join.dialog == Some(JoinStep::SignIn) {
            p.sign_in_error = e;
        } else if p.join.dialog == Some(JoinStep::Join) {
            p.join.error = e;
        } else if p.view.dialog.is_some()
            || p.disconnect.is_some()
            || p.local_ask.is_some()
            || p.sign_out_asking
            || p.cache_clear.is_some()
        {
            p.view.dialog_error = e;
        } else {
            return false;
        }
        true
    }

    /// Whether one of Imbrex's dialogs that shows errors is open: a
    /// refusal is said in it (`pdm_dialog_says`, which this matches),
    /// not in a toast behind its scrim.
    pub(crate) fn pdm_dialog_open(&self) -> bool {
        use crate::pdm_join::JoinStep;
        let p = &self.pdm;
        p.view.dialog.is_some()
            || p.server_job.open
            || p.cloud.open
            || p.here.open
            || p.own.open
            || matches!(p.join.dialog, Some(JoinStep::SignIn | JoinStep::Join))
            || p.disconnect.is_some()
            || p.local_ask.is_some()
            || p.sign_out_asking
            || p.cache_clear.is_some()
    }

    fn pdm_command_run(&mut self, id: &str, args: &Value) -> Result<(), cad_words::Text> {
        if let Some(why) = self.pdm_refused(id) {
            return Err(why);
        }
        match id {
            "pdm.check_server" => self.pdm_check_server_or_store(args),
            // the cache's folder in the Finder (Settings' Show Folder)
            "pdm.show_cache" => {
                let dir = PathBuf::from(&self.settings.pdm.cache);
                let _ = std::fs::create_dir_all(&dir);
                self.files
                    .dialogs
                    .push(crate::files::FileDialog::Reveal { path: dir });
                Ok(())
            }
            "pdm.clear_cache" => self.pdm_clear_cache(args),
            "pdm.sign_in" => self.pdm_sign_in(args),
            // the status bar's Transfers popover: toggled, or `{"open"}`
            // a stopped one `{"dismiss": id}`, or `{"again": id}` fetched anew
            "pdm.transfers" => {
                let id = |k: &str| args.get(k).and_then(Value::as_u64);
                if let Some(d) = id("dismiss").or(id("again")) {
                    let ts = &mut self.pdm.transfers.list;
                    let item = ts
                        .iter()
                        .find(|t| t.id == d)
                        .and_then(|t| t.files.first().map(|f| f.item));
                    ts.retain(|t| t.id != d);
                    if ts.is_empty() {
                        self.pdm_transfers_close();
                    }
                    if let (Some(item), Some(_)) = (item, id("again")) {
                        self.run("pdm.open_version", json!({ "item": item }));
                    }
                    return Ok(());
                }
                self.pdm.transfers_open = match args.get("open").and_then(Value::as_bool) {
                    Some(o) => o,
                    // hidden on this tab (it opened on its own for another
                    // document's): a click shows it here, not closes it
                    None => !self.pdm_transfers_visible(),
                };
                self.pdm.transfers_by_itself = false;
                Ok(())
            }
            "pdm.set_up_cloud" => self.pdm_cloud_command(&json!({ "what": "open" })),
            "pdm.cloud" => self.pdm_cloud_command(args),
            "pdm.cloud_delete" => self.pdm_cloud_delete_command(args),
            "pdm.own_server" => self.pdm_own(&json!({ "what": "open" })),
            "pdm.own" => self.pdm_own(args),
            "pdm.sign_out" => self.pdm_sign_out(args),
            "pdm.set_up" => self.pdm_here(args),
            "pdm.local_server" => self.pdm_local_server(args),
            "pdm.server_job" => self.pdm_job_command(args),
            "pdm.update_server" => self.pdm_update_command(),
            "pdm.quit_others" => self.pdm_quit_others(args),
            "pdm.servers" => self.pdm_servers(args),
            _ => {
                if let Some(r) = self.pdm_ways_command(id, args) {
                    return r;
                }
                if let Some(r) = self.pdm_join_command(id, args) {
                    return r;
                }
                if let Some(r) = self.pdm_docs_command(id, args) {
                    return r;
                }
                if let Some(r) = self.pdm_refs_command(id, args) {
                    return r;
                }
                if let Some(r) = self.pdm_queue_command(id, args) {
                    return r;
                }
                if let Some(r) = self.pdm_browse_command(id, args) {
                    return r;
                }
                if let Some(r) = self.pdm_view_command(id, args) {
                    return r;
                }
                if let Some(r) = self.pdm_release_command(id, args) {
                    return r;
                }
                if let Some(r) = self.pdm_compare_command(id, args) {
                    return r;
                }
                if let Some(r) = self.pdm_admin_command(id, args) {
                    return r;
                }
                Err(words::id_is_not_built_yet(&id))
            }
        }
    }

    /// Check (or Try Again): the server's address; `{"store": true}` the
    /// store's folder.
    fn pdm_check_server_or_store(&mut self, args: &Value) -> Result<(), cad_words::Text> {
        if args.get("store").and_then(Value::as_bool) == Some(true) {
            self.pdm_check_store();
            return Ok(());
        }
        // Try Again on the toast: connected again now, not at the next
        // retry, the toast gone until it is known whether it worked
        if args.get("connect").and_then(Value::as_bool) == Some(true) {
            self.pdm.connect_again = Some(std::time::Instant::now());
            self.pdm.trouble.retry = true;
        }
        self.pdm_check_server()
    }

    /// The pictures lists drew without, fetched from a served store, each
    /// version once a run; the lists draw them as they land.
    fn pdm_fetch_pictures(&mut self) {
        let wanted: Vec<(pdm_protocol::ItemId, pdm_protocol::VersionId)> =
            match self.pdm.pictures_wanted.lock() {
                Ok(mut w) => w.drain().collect(),
                Err(_) => return,
            };
        let wanted: Vec<_> = wanted
            .into_iter()
            .filter(|v| self.pdm.pictures_asked.insert(*v))
            .collect();
        if wanted.is_empty() {
            return;
        }
        let Some(w) = self.pdm.worker.as_mut() else {
            return;
        };
        let Some(client) = w.client() else {
            return;
        };
        w.spawn(move || {
            async move {
                if let Err(e) = client.fetch_pictures(wanted).await {
                    log::info!("pictures could not be fetched: {e}");
                }
                Box::new(|s: &mut AppState| s.pdm.pictures_fetched += 1) as Apply
            }
            .boxed()
        });
    }

    /// Applies what the worker sent back; whether anything came. Called on
    /// every tick.
    pub(crate) fn pdm_tick(&mut self) -> bool {
        let token = self.cloud_token_tick() | self.cloud_delete_tick();
        let Some(w) = self.pdm.worker.as_mut() else {
            // Imbrex off: a trouble's toast goes with it
            return self.pdm_trouble_tick() | token;
        };
        let answers = w.take();
        // a transfer showing redraws as its words and its done state age
        let any = token | !answers.is_empty();
        // what shows a time redraws once a second, never every tick, so the
        // app still goes idle: a transfer moving or just done, a build
        let timed = self.pdm.cloud.building()
            || self.pdm.here.building()
            || self.pdm.server_job.running()
            || crate::pdm_transfers::shown(&self.pdm.transfers, std::time::Instant::now())
                .iter()
                .any(|t| t.failed.is_none());
        let now = std::time::Instant::now();
        let second = timed
            && self
                .pdm
                .redrawn
                .is_none_or(|r| now.duration_since(r) >= std::time::Duration::from_secs(1));
        if second {
            self.pdm.redrawn = Some(now);
        }
        let any = self.merge_wanted_tick() | any;
        let any = self.pdm_name_scripts() | any;
        self.pdm_browse_tick();
        self.pdm_here_tick();
        self.cloud_keep_made();
        self.pdm_connect_retry();
        self.pdm_servers_tick();
        if any {
            self.pdm.docs.links_changed();
        }
        for (current, apply) in answers {
            if current {
                apply(self);
            }
        }
        // a release, a lock or a version may be why
        if any {
            self.drawing_revisions_heard();
        }
        self.pdm_load_used();
        self.pdm_note_opened();
        self.pdm_fetch_pictures();
        let queue = self.pdm_queue_tick();
        // an Add or a Commit that stalls is said, never left silent
        let now = std::time::Instant::now();
        let watched = self.pdm_watch_sending(now);
        // the Add's tree going on, an item at a time
        let tree = self.pdm_tree_tick();
        // a dialog's accepted tool that stayed open says why
        let accepting = self.pdm_accepting_tick();
        // green is never over requests held back or projects that never came
        let mended = self.pdm_keep_green(now);
        // Update Server's last step: this computer connected again
        let updated = self.pdm_job_tick() | self.pdm_updating_tick();
        // what is wrong said where it is seen, as it begins and ends
        let trouble = self.pdm_trouble_tick();
        // the last transfer's line gone: its popover with it
        let aged = self.pdm_transfers_tick();
        any || second
            || queue
            || watched
            || tree
            || accepting
            || mended
            || updated
            || trouble
            || aged
    }
}

/// What holds Clear Cache… back, said in the question and as it is refused:
/// the user's own files using the cache, changes not saved
/// (`AppState::pdm_cache_unsaved`). None when nothing does.
pub(crate) fn cache_unsaved_said(names: &[String]) -> Option<cad_words::Text> {
    let (first, rest) = names.split_first()?;
    Some(words::save_or_close_first_first(first, rest.len()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use cad_brand::{app, pdm};

    fn hello(org: Option<(Option<pdm_protocol::OrgId>, &str)>) -> pdm_protocol::Hello {
        pdm_protocol::Hello {
            protocol: pdm_protocol::PROTOCOL,
            server_version: "0.0.1".into(),
            set_up: org.is_some(),
            org: org.map(|(id, name)| pdm_protocol::HelloOrg {
                name: name.into(),
                store_location: String::new(),
                id,
            }),
            build: None,
            needs_secret: false,
            served: false,
            link_version: None,
            updates: false,
        }
    }

    /// A token refused at Settings' address is forgotten only when the
    /// organisation that gave it refuses it: another server answering
    /// there (a test's, another build's, while this computer's own is
    /// down) is not believed, the token kept and the right one waited for.
    #[test]
    fn a_token_is_forgotten_only_by_the_organisation_that_gave_it() {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settings.pdm.server = "127.0.0.1:7341".into();
        let ours = pdm_protocol::Org {
            id: pdm_protocol::OrgId::new(),
            name: "Workshop".into(),
            store: pdm_protocol::StoreId::new(),
            store_location: String::new(),
            served: false,
        };
        let refused = |s: &mut AppState, h: pdm_protocol::Hello| {
            s.pdm.token = Some("t0ken".into());
            s.pdm.link = Link::Connecting;
            s.pdm.connect_again = None;
            s.pdm_token_refused_by(Ok(h), &ours, words::SIGNED_OUT_SIGN_IN_AGAIN);
        };
        // another organisation's server: kept, and tried again
        refused(
            &mut s,
            hello(Some((Some(pdm_protocol::OrgId::new()), "Elsewhere"))),
        );
        assert_eq!(
            s.pdm.link,
            Link::Elsewhere {
                org: Some("Elsewhere".into())
            }
        );
        assert_eq!(s.pdm.token.as_deref(), Some("t0ken"));
        assert!(s.pdm.connect_again.is_some());
        let tr = s.pdm.trouble("127.0.0.1:7341").unwrap();
        assert_eq!(
            tr.title,
            concat!(
                "A different ",
                pdm!(),
                " server is running at 127.0.0.1:7341"
            )
        );
        assert!(tr.detail.contains("Elsewhere"));
        // one not set up yet is nobody's
        refused(&mut s, hello(None));
        assert_eq!(s.pdm.link, Link::Elsewhere { org: None });
        // a server from before it said its id: by its name
        refused(&mut s, hello(Some((None, "Elsewhere"))));
        assert!(matches!(s.pdm.link, Link::Elsewhere { .. }));
        refused(&mut s, hello(Some((None, "Workshop"))));
        assert_eq!(s.pdm.link, Link::SignedOut);
        assert_eq!(s.pdm.token, None);
        // the organisation that gave it: signed out, as before
        refused(&mut s, hello(Some((Some(ours.id), "Workshop"))));
        assert_eq!(s.pdm.link, Link::SignedOut);
        assert_eq!(s.pdm.token, None);
        assert_eq!(
            s.pdm.sign_in_error.as_ref().map(|e| e.english()).as_deref(),
            Some("You are signed out. Sign in again.")
        );
        // nothing answering: nothing to believe yet, the token kept
        s.pdm.token = Some("t0ken".into());
        s.pdm.link = Link::Connecting;
        s.pdm_token_refused_by(
            Err(ClientError::Offline("refused".into())),
            &ours,
            words::SIGNED_OUT_SIGN_IN_AGAIN,
        );
        assert!(matches!(s.pdm.link, Link::Offline { .. }));
        assert_eq!(s.pdm.token.as_deref(), Some("t0ken"));
    }

    /// The PDM's files leave the cache folder macOS may empty in one
    /// step, never while another copy of the app holds them, and never into a
    /// folder with files of its own.
    #[test]
    #[cfg_attr(
        windows,
        ignore = "only macOS keeps a cache to move, and Windows moves no locked file"
    )]
    fn the_cache_moves_once_nothing_holds_it() {
        let dir = std::env::temp_dir().join(format!("cad-cache-move-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (from, to) = (dir.join("Caches/Pdm"), dir.join("Support/Pdm"));
        // nothing there: nothing to move, and Settings may point at `to`
        assert_eq!(move_cache(&from, &to), Ok(false));
        let store = pdm_protocol::StoreId::new();
        let held = pdm_client::cache::Cache::open(&from, store).unwrap();
        std::fs::write(from.join(crate::pdm_queue::LOCK_FILE), "").unwrap();
        let work = from.join(store.0.to_string()).join("work.txt");
        std::fs::write(&work, "not committed").unwrap();
        // open in an app: left where it is
        let why = move_cache(&from, &to).unwrap_err();
        assert!(why.contains(concat!("another ", app!())), "{why}");
        assert!(work.is_file() && !to.exists());
        drop(held);
        // a folder there with files of its own: nothing is merged
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(to.join("other"), "").unwrap();
        assert!(
            move_cache(&from, &to)
                .unwrap_err()
                .contains("already contains files")
        );
        std::fs::remove_file(to.join("other")).unwrap();
        // let go: moved whole, the empty folder there giving way
        assert_eq!(move_cache(&from, &to), Ok(true));
        assert!(!from.exists());
        assert_eq!(
            std::fs::read_to_string(to.join(store.0.to_string()).join("work.txt")).unwrap(),
            "not committed"
        );
        // and it opens there
        drop(pdm_client::cache::Cache::open(&to, store).unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The signed-out card names both ways in while no server is found
    /// (it offered only "Sign in to the server at …" where
    /// nothing answered); Set Up first once nothing answers; only signing
    /// in where Check found a server or this computer has its own.
    #[test]
    fn the_signed_out_card_names_both_ways_in_until_a_server_is_found() {
        let mut p = Pdm::default();
        let at = "127.0.0.1:7341";
        // nothing checked yet: both, Sign In first
        let w = p.ways_in(at, "");
        assert!(w.set_up && !w.set_up_first);
        assert!(
            w.body
                .starts_with(concat!("Sign in to your team's ", pdm!(), " server"))
        );
        assert!(w.body.contains("No server yet?"), "{}", w.body);
        assert_eq!(w.note, None);
        p.check = Check::Checking;
        assert_eq!(
            p.ways_in(at, "").note,
            Some(WaysNote::Checking(
                concat!("Looking for an ", pdm!(), " server at 127.0.0.1:7341…").into()
            ))
        );
        // nothing answers: Set Up is the way on, and why is said
        p.check = Check::Failed(cad_words::Text::verbatim(concat!(
            "No ",
            pdm!(),
            " server answers at 127.0.0.1:7341"
        )));
        let w = p.ways_in(at, "");
        assert!(w.set_up && w.set_up_first);
        assert_eq!(
            w.note,
            Some(WaysNote::Refused(
                concat!("No ", pdm!(), " server answers at 127.0.0.1:7341").into()
            ))
        );
        // this computer's own made before: Settings starts it, no second
        let w = p.ways_in(at, "/Users/someone/Pdm");
        assert!(!w.set_up);
        assert!(
            w.body
                .starts_with("Sign in to the server at 127.0.0.1:7341")
        );
        assert!(matches!(w.note, Some(WaysNote::Refused(_))));
        // a server found: signing in to it, by its name
        p.check = Check::Found {
            org: Some("Acme Engineering".into()),
            ms: 0,
        };
        let w = p.ways_in(at, "");
        assert!(!w.set_up && w.note.is_none());
        assert!(
            w.body
                .starts_with("Sign in to Acme Engineering's server at 127.0.0.1:7341 to see")
        );
        p.check = Check::Found { org: None, ms: 0 };
        assert!(!p.ways_in(at, "").set_up);
    }

    #[test]
    fn an_address_without_a_scheme_is_http() {
        assert_eq!(server_url("pdm.example:7341"), "http://pdm.example:7341");
        assert_eq!(server_url(" http://x:1/ "), "http://x:1");
    }

    // ------------------------------------------------ green means it works: a server restarted on this app's build after
    // a version mismatch went green while every read was dropped unsaid.

    fn online() -> AppState {
        let mut s = AppState::new(&crate::LaunchOptions {
            mock_kernel: true,
            ..Default::default()
        })
        .unwrap();
        s.settle();
        s.pdm.worker = Some(PdmWorker::new().unwrap());
        s.pdm.link = Link::Online;
        s
    }

    fn refused(s: &AppState) -> bool {
        s.pdm.worker.as_ref().is_some_and(|w| w.refused)
    }

    fn project(name: &str) -> Project {
        Project {
            id: ProjectId(uuid::Uuid::now_v7()),
            name: name.into(),
            role: pdm_protocol::Role::Editor,
        }
    }

    #[test]
    fn green_after_a_mismatch_holds_nothing_back_and_reads_again() {
        let mut s = online();
        s.pdm_mismatch(Some(pdm_protocol::PROTOCOL - 1));
        assert!(refused(&s));
        // the server run again on this app's build: the connection made
        // to it went green before its Online came, as `pdm_connected`
        // does, with the reads it asked for dropped
        s.pdm.link = Link::Online;
        s.pdm.projects_asked = None;
        s.pdm_notice(Notice::Online {
            seq: 1,
            protocol: pdm_protocol::PROTOCOL,
        });
        assert!(!refused(&s), "requests go through");
        assert_eq!(s.pdm.link, Link::Online);
        assert!(
            s.pdm.projects_asked.is_some(),
            "what was dropped is asked for again, though the link was green already"
        );
    }

    #[test]
    fn green_with_requests_held_back_mends_itself() {
        let mut s = online();
        s.pdm.worker.as_mut().unwrap().refused = true;
        assert!(s.pdm_keep_green(std::time::Instant::now()));
        assert!(!refused(&s));
        assert!(s.pdm.projects_asked.is_some(), "and reads again");
        // nothing to mend over a server of another version, or offline
        let mut s = online();
        s.pdm_mismatch(Some(pdm_protocol::PROTOCOL - 1));
        assert!(!s.pdm_keep_green(std::time::Instant::now()));
        assert!(refused(&s));
    }

    #[test]
    fn green_without_projects_asks_for_them_again_after_a_while() {
        let mut s = online();
        let t = std::time::Instant::now();
        s.pdm.projects_asked = Some(t);
        assert!(!s.pdm_keep_green(t + std::time::Duration::from_secs(1)));
        assert!(s.pdm_keep_green(t + PROJECTS_AGAIN));
        assert!(s.pdm.projects_asked.is_some_and(|a| a > t));
        // once here, nothing more is asked
        s.pdm.projects_loaded = true;
        assert!(!s.pdm_keep_green(t + PROJECTS_AGAIN * 3));
        // offline: the link says so, and its Online reads again
        let mut s = online();
        s.pdm.link = Link::Offline {
            since: 0,
            why: cad_words::Text::verbatim("away"),
        };
        assert!(!s.pdm_keep_green(std::time::Instant::now() + PROJECTS_AGAIN));
    }

    #[test]
    fn the_release_queue_is_asked_for_once_online_and_again_until_it_comes() {
        // connected before the server was reached, what was asked refused
        let mut s = online();
        s.pdm.projects_loaded = true;
        s.pdm.link = Link::Offline {
            since: 0,
            why: cad_words::Text::verbatim("not connected"),
        };
        s.pdm_notice(Notice::Online {
            seq: 1,
            protocol: pdm_protocol::PROTOCOL,
        });
        let t = s.pdm.queue.asked.expect("asked for once online");
        s.pdm.projects_loaded = true;
        assert!(!s.pdm_keep_green(t + std::time::Duration::from_secs(1)));
        assert!(s.pdm_keep_green(t + PROJECTS_AGAIN));
        s.pdm.queue.loaded = true;
        assert!(!s.pdm_keep_green(t + PROJECTS_AGAIN * 3));
    }

    #[test]
    fn an_add_before_the_projects_come_opens_once_they_do() {
        let mut s = online();
        let doc = s.active().unwrap().id;
        assert_eq!(s.pdm_open_commit(false), Ok(()));
        assert_eq!(s.pdm.add_waiting, Some(doc));
        assert!(s.pdm.view.dialog.is_none());
        assert!(s.pdm.projects_asked.is_some(), "asked for, not refused");
        let p = project("Test Rig");
        s.pdm.projects = vec![p.clone()];
        s.pdm.projects_loaded = true;
        s.pdm_add_waited(None);
        assert_eq!(s.pdm.add_waiting, None);
        match &s.pdm.view.dialog {
            Some(crate::pdm_dialogs::Dialog::Commit(d)) => assert_eq!(d.add, Some(p.id)),
            other => panic!("the Add dialog, not {other:?}"),
        }
    }

    #[test]
    fn an_add_waiting_for_projects_that_cannot_come_says_so() {
        let mut s = online();
        assert_eq!(s.pdm_open_commit(false), Ok(()));
        s.pdm_add_waited(Some((
            cad_words::Text::verbatim("The server refused"),
            None,
        )));
        assert_eq!(s.pdm.add_waiting, None);
        let t = s.toasts.last().expect("a toast");
        assert!(
            !t.ok && t.due() == t.shown + crate::app_state::TOAST_ERROR,
            "an error's time"
        );
        assert!(
            t.title.ends_with(concat!("was not added to ", pdm!())),
            "{}",
            t.title
        );
        // offline, an Add is refused at once with why, never left waiting
        let mut s = online();
        s.pdm.link = Link::Offline {
            since: 0,
            why: cad_words::Text::verbatim("away"),
        };
        assert!(s.pdm_open_commit(false).is_err());
        assert_eq!(s.pdm.add_waiting, None);
    }

    #[test]
    fn a_project_no_longer_the_users_is_never_offered() {
        let mut s = online();
        let gone = project("Another organisation's");
        s.pdm.view.pane_project = Some(gone.id);
        let mine = project("Pump Line");
        s.pdm.projects = vec![mine.clone()];
        s.pdm.projects_loaded = true;
        s.pdm_projects_loaded(Some(mine.id));
        assert_eq!(s.pdm.view.pane_project, Some(mine.id));
    }

    #[test]
    fn a_pdm_action_refused_is_a_toast_that_stays() {
        let mut s = online();
        s.refusal_toast(&cad_words::Text::verbatim(
            "Nothing to commit. There are no changes since the last version.",
        ));
        assert_eq!(s.toasts.len(), 1);
        let t = &s.toasts[0];
        assert_eq!(t.title, "Nothing to commit");
        assert_eq!(
            t.detail.as_ref().map(ToString::to_string).as_deref(),
            Some("There are no changes since the last version")
        );
        assert!(t.warning && t.due() == t.shown + crate::app_state::TOAST_WARNING);
        // the same again is one toast, not a pile
        s.refusal_toast(&cad_words::Text::verbatim(
            "Nothing to commit. There are no changes since the last version.",
        ));
        assert_eq!(s.toasts.len(), 1);
        s.refusal_toast(&cad_words::Text::verbatim(
            "Open a part, an assembly or a drawing first",
        ));
        assert_eq!(s.toasts.len(), 2);
        assert_eq!(s.toasts[1].detail, None);
    }
}
