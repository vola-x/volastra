//! The connection, the store and this computer's cache together, as the
//! app uses them.
//!
//! The app runs [`Client::next`] in a loop: it hears the server, applies
//! what concerns the cache (a head moved on, a bad file another computer
//! found put back from this one's) and tells the app what happened.
//! Everything else is a method the app awaits; working on items (heads,
//! locks, commit) is `crate::work`'s.

use crate::cache::{Cache, Held};
use crate::conn::{Conn, Heard, Server};
use crate::store::{Check, SWEPT_KEPT, Store};
use crate::transfer::{Board, FileState, Handle, Stop, Transfers};
use crate::work::Need;
use crate::{Error, Result, files, http};
use cad_brand::PDM;
use cad_words::pdm_client::client as words;
use futures::{FutureExt, StreamExt};
use pdm_protocol::methods::{
    FileAt, FileUrl, GetMe, GetVersion, NoParams, OnVersion, ReportBadFile, ReportPutBack,
    StoreUrls, UNKNOWN_MAX, UnknownVersions, UrlsAsk, Versions,
};
use pdm_protocol::{BranchId, Event, Follow, Happened, ItemId, Me, Method, VersionId};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

/// The longest something the user asked (an Add, a Commit, a lock, an
/// Open) waits for an earlier change to this computer's copies to finish
/// ([`Client::heads_for`]): a change takes seconds, so one past this is
/// stuck, and saying so beats a wait with nothing on screen.
pub const HEADS_WAIT: Duration = Duration::from_secs(20);

/// Where this computer finds the PDM.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Config {
    pub server: Server,
    /// The release outputs helper's: the cache opened shared while the app
    /// holds it ([`Cache::open_shared`]); the server's events are not
    /// applied to it, only whether it is online is told.
    pub shared_cache: bool,
    /// This computer's device token (the system's keychain keeps it).
    pub token: String,
    /// The store's folder as this computer sees it: a NAS share's mount.
    pub store: PathBuf,
    /// Where this computer keeps its copies, one folder per store under it.
    pub cache: PathBuf,
    /// Who this computer was signed in as when it last heard the server:
    /// with it, a server that cannot be reached now still opens the cache,
    /// so what it holds opens, and the connection keeps trying.
    pub me: Option<Me>,
    /// The app's own version, which the server keeps for the admins
    /// (`running::VERSION`); Imbrex Link's is [`crate::LINK_VERSION`].
    pub app_version: String,
}

/// What the app hears from [`Client::next`].
// told once and gone: its size costs nothing worth a box
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Notice {
    /// Connected; events missed while away follow. `protocol` is the
    /// server's API version: one other than this client's
    /// ([`pdm_protocol::PROTOCOL`]) cannot work with it, and the app
    /// says so instead of calling it.
    Online { seq: u64, protocol: u32 },
    /// Not connected; it keeps trying. Calls fail meanwhile.
    Offline { why: String },
    /// The server refused this computer's token: sign in again.
    SignedOut,
    /// Everything the server tells, for the views.
    Event(Happened),
    /// The server is being updated, or was: told by servers of other API
    /// versions too.
    Updating(pdm_protocol::ServerUpdate),
    /// A version's file in the store differs from its hash, or is missing:
    /// named here, and every computer that may hold a good copy told.
    BadFile {
        item: ItemId,
        version: VersionId,
        path: PathBuf,
    },
    /// This computer put a version's file back in the store.
    PutBack(PutBack),
    /// Main's or a branch's head in the cache is a newer version now: what
    /// shows it reopens `path`.
    HeadMoved {
        item: ItemId,
        line: Follow,
        version: VersionId,
        /// The version it showed before (what a Pin keeps).
        was: VersionId,
        path: PathBuf,
    },
    /// A working copy here held work its branch can no longer take: the
    /// work is kept at `path`, on `version`, to start a branch from or let
    /// go; `why` says what parted them.
    WorkKept {
        item: ItemId,
        branch: BranchId,
        version: VersionId,
        path: PathBuf,
        why: Kept,
    },
    /// A branch whose working copy is here moved on to `version` from
    /// another of the user's computers (a lock is the person's). The working copy stays as it was: what shows it
    /// may have changes not saved, and its version stays honest so a commit
    /// of it is refused rather than put over the new one. `work`: it holds
    /// work saved, which carrying on keeps aside (`Client::lock`).
    MovedOn {
        item: ItemId,
        branch: BranchId,
        version: VersionId,
        work: bool,
    },
}

/// What parted a working copy from its branch ([`Notice::WorkKept`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kept {
    /// Unlocked from another computer.
    Unlocked,
    /// Deleted from another computer.
    Deleted,
    /// It moved on from another of the user's computers, and this one
    /// carried on from there.
    MovedOn,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PutBack {
    pub item: ItemId,
    pub version: VersionId,
    /// Where the file found in its place is kept; none when it was missing.
    pub kept: Option<PathBuf>,
}

/// What [`Client::sweep`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swept {
    /// Versions never committed, whose folders were moved aside.
    pub versions: Vec<(ItemId, VersionId)>,
    /// Copies into the store that never finished, removed.
    pub temps: usize,
    /// Earlier sweeps' folders removed, past [`SWEPT_KEPT`].
    pub emptied: usize,
}

pub struct Client {
    conn: Conn,
    pub(crate) me: Me,
    store_root: PathBuf,
    /// Opened when first reached, and again after it went away.
    store: Mutex<Option<Store>>,
    pub(crate) cache: Cache,
    heard: tokio::sync::Mutex<mpsc::UnboundedReceiver<Heard>>,
    told: Mutex<VecDeque<Notice>>,
    /// Held while heads change: one change at a time.
    pub(crate) heads: tokio::sync::Mutex<()>,
    /// What moves between the store and the cache, for the app to watch.
    pub(crate) board: Arc<Board>,
    /// One fetch of a version at a time: two opens sharing parts fetch
    /// each once, the second finding it held.
    gates: Gates,
    /// A served store's transfers, kept alive.
    pub(crate) http: crate::served::Http,
}

impl Client {
    /// Signs in to the server with the token, opens the cache and connects,
    /// hearing what happened since the cache last heard. The store need not
    /// be reachable: away from it, what the cache holds still opens. Nor
    /// need the server, given who it last said this computer is
    /// ([`Config::me`]): calls fail until it answers.
    pub async fn connect(cfg: Config) -> Result<Client> {
        let me = match http::call::<GetMe>(&cfg.server, &cfg.token, &NoParams {}).await {
            Ok(me) => me,
            // away from the server: as it last said, if it ever did
            Err(Error::Offline(why)) => cfg.me.clone().ok_or(Error::Offline(why))?,
            Err(e) => return Err(e),
        };
        let (root, id) = (cfg.cache.clone(), me.org.store);
        let shared = cfg.shared_cache;
        let cache = blocking(move || match shared {
            true => Cache::open_shared(root, id),
            false => Cache::open(root, id),
        })
        .await?;
        let (conn, heard) = Conn::open(cfg.server, cfg.token, cfg.app_version, cache.seq());
        Ok(Client {
            conn,
            me,
            store_root: cfg.store,
            store: Mutex::new(None),
            cache,
            heard: tokio::sync::Mutex::new(heard),
            told: Mutex::new(VecDeque::new()),
            heads: tokio::sync::Mutex::new(()),
            board: Arc::new(Board::default()),
            gates: Mutex::new(HashMap::new()),
            http: crate::served::Http::default(),
        })
    }

    /// What is moving between the store and this computer, the latest of
    /// it whenever asked: the app draws it where the open or commit was
    /// asked.
    pub fn transfers(&self) -> tokio::sync::watch::Receiver<Transfers> {
        self.board.watch()
    }

    /// Who and where this computer is signed in as.
    pub fn me(&self) -> &Me {
        &self.me
    }

    /// [`Self::heads`] for something the user asked (`what`: "adding it"),
    /// waited on at most [`HEADS_WAIT`]: an earlier change that never ends
    /// is said as [`Error::Busy`], never waited on for good with nothing on
    /// screen.
    pub(crate) async fn heads_for(
        &self,
        what: cad_words::Msg,
    ) -> Result<tokio::sync::MutexGuard<'_, ()>> {
        tokio::time::timeout(HEADS_WAIT, self.heads.lock())
            .await
            .map_err(|_| {
                log::error!(
                    "{PDM}: {} waited {} s for an earlier change here and gave up",
                    what.english(),
                    HEADS_WAIT.as_secs()
                );
                // the action, in the language showing, travels in the error
                Error::Busy(what.text().to_owned())
            })
    }

    pub fn cache(&self) -> &Cache {
        &self.cache
    }

    pub fn is_online(&self) -> bool {
        self.conn.is_up()
    }

    /// Any method, over the connection.
    pub async fn call<M: Method>(&self, params: &M::Params) -> Result<M::Result> {
        self.conn.call::<M>(params).await
    }

    /// Any method by its name, its params and result as they are (Imbrex
    /// Link's program, calling for the app).
    pub async fn call_named(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value> {
        self.conn.call_named(method, params).await
    }

    /// The next thing to tell the app, once applied to the cache; none once
    /// the connection has ended.
    pub async fn next(&self) -> Option<Notice> {
        if let Some(n) = self.told.lock().expect("notices").pop_front() {
            return Some(n);
        }
        // a shared cache (the outputs helper's) is the app's to change: the
        // server's events pass it by, and only being online is told
        let shared = self.cache.shared();
        let heard = loop {
            let heard = self.heard.lock().await.recv().await?;
            if !(shared && matches!(heard, Heard::Event(_) | Heard::Updating(_))) {
                break heard;
            }
        };
        let h = match heard {
            Heard::Up { seq, protocol, .. } if shared => {
                return Some(Notice::Online { seq, protocol });
            }
            Heard::Up { seq, protocol, .. } if protocol != pdm_protocol::PROTOCOL => {
                // nothing of this computer's is reconciled with a server
                // it cannot speak to
                return Some(Notice::Online { seq, protocol });
            }
            Heard::Up {
                seq,
                protocol,
                missed,
            } => {
                // a new cache hears from here on, after a restart too
                if self.cache.seq().is_none()
                    && let Err(e) = self.cache.set_seq(seq)
                {
                    log::warn!("{e}");
                }
                // what changed while away about this computer's own locks
                self.reconcile().await;
                // events missed were pruned: heard from now on, and every
                // head looked at again in their place
                if missed {
                    if let Err(e) = self.cache.set_seq(seq) {
                        log::warn!("{e}");
                    }
                    self.refresh_heads().await;
                }
                return Some(Notice::Online { seq, protocol });
            }
            Heard::Down { why } => return Some(Notice::Offline { why }),
            Heard::SignedOut => return Some(Notice::SignedOut),
            Heard::Updating(u) => return Some(Notice::Updating(u)),
            Heard::Event(h) => h,
        };
        if let Event::FileBad { item, version, .. } = h.event {
            match self.put_back(item, version).await {
                Ok(Some(p)) => self.tell(Notice::PutBack(p)),
                Ok(None) => {}
                Err(e) => log::warn!("version {version} could not be put back: {e}"),
            }
        }
        self.apply(&h).await;
        if let Err(e) = self.cache.set_seq(h.seq) {
            log::warn!("{e}");
        }
        Some(Notice::Event(h))
    }

    /// A version's file in the cache, with everything it references (the
    /// versions it names, the heads it follows), fetched from the store and
    /// checked against their hashes where not held yet: the path to open,
    /// read-only. Two versions of one item are two paths.
    pub async fn open(&self, item: ItemId, version: VersionId) -> Result<PathBuf> {
        self.open_until(item, version, &Stop::default()).await
    }

    /// [`Client::open`], its download stopped once `stop` says nobody waits
    /// for it: [`Error::Stopped`], as `Client::prefetch_until` says.
    pub async fn open_until(
        &self,
        item: ItemId,
        version: VersionId,
        stop: &Stop,
    ) -> Result<PathBuf> {
        let todo = vec![Need::Version(item, version)];
        // fetched before `heads` is held: a long fetch holds up no Add,
        // Commit or lock meanwhile
        let plan = self.prefetch_until(&todo, stop).await?;
        let _heads = self.heads_for(words::OPENING_IT).await?;
        self.settle(plan, todo).await?;
        Ok(self.cache.layout().file(item, version))
    }

    /// Checks the store's copy of every version this computer holds and puts
    /// back from the cache any that differs or is missing. It reads each of
    /// them from the store: one for when the app is idle.
    pub async fn check_store(&self) -> Result<Vec<PutBack>> {
        // only the server writes a served store: nothing to find
        if self.served() {
            return Ok(Vec::new());
        }
        let cache = self.cache.clone();
        let all = blocking(move || Ok(cache.all())).await?;
        let mut out = Vec::new();
        for h in all {
            if let Some(p) = self.put_back(h.item, h.version).await? {
                out.push(p);
            }
        }
        Ok(out)
    }

    /// Moves aside the store's folders of versions the server has no record
    /// of, made more than `age` ago (a UUIDv7 says when); removes copies
    /// into the store that never finished and earlier sweeps past
    /// [`SWEPT_KEPT`]. A day is plenty: a commit's file is written seconds
    /// before the server records it.
    pub async fn sweep(&self, age: Duration) -> Result<Swept> {
        // a served store is the server's to sweep
        if self.served() {
            return Ok(Swept::default());
        }
        let store = self.store().await?;
        let s = store.clone();
        let (old, temps) = blocking(move || {
            let old: Vec<(ItemId, VersionId)> = s
                .versions()?
                .into_iter()
                .filter(|(_, v, _)| files::age(v.0).is_some_and(|a| a > age))
                .map(|(i, v, _)| (i, v))
                .collect();
            Ok((old, s.stale_temps(age)?))
        })
        .await?;
        let mut unknown = Vec::new();
        for chunk in old.chunks(UNKNOWN_MAX) {
            let ask = Versions {
                versions: chunk.iter().map(|&(_, v)| v).collect(),
            };
            let not: HashSet<VersionId> = self
                .call::<UnknownVersions>(&ask)
                .await?
                .into_iter()
                .collect();
            unknown.extend(chunk.iter().filter(|(_, v)| not.contains(v)));
        }
        let gone = unknown.clone();
        let (temps, emptied) = blocking(move || {
            let temps = temps
                .iter()
                .filter(|t| std::fs::remove_file(t).is_ok())
                .count();
            store.sweep(&gone)?;
            Ok((temps, store.empty_swept(SWEPT_KEPT)?))
        })
        .await?;
        Ok(Swept {
            versions: unknown,
            temps,
            emptied,
        })
    }

    pub(crate) fn tell(&self, n: Notice) {
        self.told.lock().expect("notices").push_back(n);
    }

    /// The store, when it can be reached now.
    pub(crate) async fn store(&self) -> Result<Store> {
        let open = self.store.lock().expect("the store").clone();
        let s = match open {
            Some(s) => s,
            None => {
                let (root, id) = (self.store_root.clone(), self.me.org.store);
                let s = blocking(move || Store::open(root, id)).await?;
                *self.store.lock().expect("the store") = Some(s.clone());
                s
            }
        };
        let probe = s.clone();
        if blocking(move || Ok(probe.reachable())).await? {
            Ok(s)
        } else {
            *self.store.lock().expect("the store") = None;
            Err(Error::StoreAway(self.store_root.clone()))
        }
    }

    /// Takes a version into the cache from the store, checked; a bad file
    /// is named and told to the computers that may hold a good copy.
    pub(crate) async fn fetch(&self, item: ItemId, version: VersionId) -> Result<Held> {
        let v = self.call::<GetVersion>(&OnVersion { version }).await?;
        if v.item != item {
            return Err(Error::Protocol(
                words::version_version_is_not_of_item(&item, &version).to_string(),
            ));
        }
        let held = Held {
            item,
            version,
            file: v.file,
            manifest: v.manifest,
        };
        self.take_in(held, None, None).await
    }

    /// Whether the org's store is served: fetched and sent by the
    /// URLs the server signs, no folder.
    pub fn served(&self) -> bool {
        self.me.org.served
    }

    /// Where to fetch a version's file `name` from a served store.
    pub(crate) async fn url_of(&self, version: VersionId, name: &str) -> Result<FileUrl> {
        self.call::<StoreUrls>(&UrlsAsk {
            files: vec![FileAt {
                version,
                name: name.to_owned(),
            }],
        })
        .await?
        .pop()
        .ok_or_else(|| Error::Protocol(words::THE_SERVER_NAMED_NO_URL_FOR.text().into()))
    }

    /// The thumbnails and pictures of `versions`, fetched from a served
    /// store into the cache where they are not there: what lists show.
    /// A version committed without one is passed by.
    /// Not checked against the manifest's hash, which a list does not hold:
    /// they are only shown, and TLS guards them on the way.
    pub async fn fetch_pictures(&self, versions: Vec<(ItemId, VersionId)>) -> Result<()> {
        use crate::layout::{PICTURE, THUMBNAIL};
        if !self.served() {
            return Ok(());
        }
        let layout = self.cache.layout().clone();
        let mut ask: Vec<(ItemId, FileAt)> = Vec::new();
        for (item, version) in versions {
            for name in [THUMBNAIL, PICTURE] {
                if !layout.version(item, version).join(name).is_file() {
                    ask.push((
                        item,
                        FileAt {
                            version,
                            name: name.to_owned(),
                        },
                    ));
                }
            }
        }
        for batch in ask.chunks(pdm_protocol::methods::URLS_MAX) {
            let item_of: HashMap<VersionId, ItemId> =
                batch.iter().map(|(i, f)| (f.version, *i)).collect();
            let urls = self
                .call::<StoreUrls>(&UrlsAsk {
                    files: batch.iter().map(|(_, f)| f.clone()).collect(),
                })
                .await?;
            let fetched: Vec<()> = futures::stream::iter(urls)
                .map(|u| {
                    let item = item_of.get(&u.version).copied();
                    let layout = &layout;
                    async move {
                        let Some(item) = item else {
                            return;
                        };
                        let dst = layout.version(item, u.version).join(&u.name);
                        let part = crate::served::part_of(&dst);
                        match crate::served::fetch_any(&self.http, u, &part).await {
                            Ok(Some(_)) => {
                                if std::fs::rename(&part, &dst).is_ok() {
                                    files::read_only(&dst);
                                }
                            }
                            Ok(None) => {}
                            Err(e) => log::info!("a picture could not be fetched: {e}"),
                        }
                    }
                })
                .buffer_unordered(crate::transfer::STREAMS)
                .collect()
                .await;
            drop(fetched);
        }
        Ok(())
    }

    /// The baked geometry of each configuration `versions` use, put in the
    /// cache beside the version it was baked from, where it is not there
    /// yet: what the engine reads in place of building that configuration. Best effort: a configuration never baked is built
    /// as before.
    pub(crate) async fn fetch_baked(&self, versions: &[pdm_protocol::Version]) {
        // each baked file by its name: a configuration's, and a set of an
        // algorithmic part's arguments
        let mut wanted: HashSet<(ItemId, VersionId, String)> = HashSet::new();
        for v in versions {
            for r in &v.manifest.references {
                for c in &r.configurations {
                    wanted.insert((r.item, r.version, pdm_protocol::baked_name(c.id)));
                }
                for x in &r.sets {
                    wanted.insert((r.item, r.version, pdm_protocol::baked_set_name(&x.key)));
                }
            }
        }
        if wanted.is_empty() {
            return;
        }
        let store = if self.served() {
            None
        } else {
            match self.store().await {
                Ok(s) => Some(s),
                Err(_) => return,
            }
        };
        let layout = self.cache.layout().clone();
        let names: Vec<(ItemId, VersionId, String)> = wanted.iter().cloned().collect();
        let fetched: Vec<()> = futures::stream::iter(wanted)
            .map(|(item, version, name)| {
                let (store, layout) = (store.clone(), layout.clone());
                async move {
                    let dst = layout.version(item, version).join(&name);
                    if dst.is_file() {
                        return;
                    }
                    let done = match store {
                        Some(store) => {
                            let src = store.layout().version(item, version).join(&name);
                            blocking(move || {
                                if src.is_file() {
                                    files::copy(&src, &dst, None)
                                        .map(|_| files::read_only(&dst))
                                        .map_err(Error::io(words::A_BAKED_CONFIGURATION.text()))?;
                                }
                                Ok(())
                            })
                            .await
                        }
                        None => self
                            .fetch_named(item, version, &name, None)
                            .await
                            .map(|_| ()),
                    };
                    if let Err(e) = done {
                        log::info!("a baked configuration was not fetched: {e}");
                    }
                }
            })
            .buffer_unordered(crate::transfer::STREAMS)
            .collect()
            .await;
        drop(fetched);
        // beside each head standing on its version too: a part that follows
        // a line is read from its head
        let cache = self.cache.clone();
        let _ = blocking(move || {
            for (item, version, name) in &names {
                cache.baked_beside_heads(*item, *version, name);
            }
            Ok(())
        })
        .await;
    }

    /// `held`'s file fetched from a served store into the cache, checked
    /// (each piece as it lands, then whole), taken in as held.
    async fn fetch_served(
        &self,
        held: &Held,
        progress: Option<(Handle, usize)>,
        url: Option<FileUrl>,
        turn: Arc<tokio::sync::OwnedMutexGuard<()>>,
    ) -> Result<PathBuf> {
        let (item, version) = (held.item, held.version);
        let url = match url {
            Some(u) => u,
            None => self.url_of(version, crate::layout::FILE).await?,
        };
        let dst = self
            .cache
            .layout()
            .version(item, version)
            .join(crate::layout::FILE);
        let part = crate::served::part_of(&dst);
        let renew = || self.url_of(version, crate::layout::FILE).boxed();
        crate::served::fetch(&self.http, item, url, &held.file, &part, progress, &renew).await?;
        let (cache, h) = (self.cache.clone(), held.clone());
        blocking(move || {
            // its turn kept until the file is in its place, even where the
            // fetch is dropped: the next one starts the `.part` file anew,
            // and this would take that in for the whole file
            let _turn = turn;
            cache.adopt(&h, &part, crate::layout::FILE)
        })
        .await
    }

    /// A version's file `name` (kept beside it, or an output) in this
    /// computer's cache, fetched from a served store where it is not there
    /// yet, checked against `want` where it is known: its path; none where
    /// the store has no such file.
    pub(crate) async fn fetch_named(
        &self,
        item: ItemId,
        version: VersionId,
        name: &str,
        want: Option<&pdm_protocol::FileRef>,
    ) -> Result<Option<PathBuf>> {
        let dst = self.cache.layout().version(item, version).join(name);
        let there = dst.clone();
        let have =
            blocking(move || Ok(there.is_file().then(|| files::hash(&there).ok()).flatten()))
                .await?;
        if let Some(h) = &have
            && want.is_none_or(|w| w == h)
        {
            return Ok(Some(dst));
        }
        let url = self.url_of(version, name).await?;
        let part = crate::served::part_of(&dst);
        let Some(got) = crate::served::fetch_any(&self.http, url, &part).await? else {
            return Ok(None);
        };
        if want.is_some_and(|w| *w != got) {
            let _ = std::fs::remove_file(&part);
            return Err(Error::BadFile {
                item,
                version,
                path: dst,
            });
        }
        if dst.exists() {
            let _ = files::writable(&dst);
        }
        std::fs::rename(&part, &dst).map_err(Error::io(
            words::dst_cannot_be_written(&dst.display()).to_string(),
        ))?;
        files::read_only(&dst);
        Ok(Some(dst))
    }

    /// Takes `held`'s file into the cache from the store, checked, telling
    /// its progress as file `i` of a transfer when given one; one already
    /// held, or fetched meanwhile by another open, is taken as it is.
    ///
    /// Dropped part way, it lets the next that waits for
    /// this file fetch it.
    pub(crate) async fn take_in(
        &self,
        held: Held,
        progress: Option<(Handle, usize)>,
        url: Option<FileUrl>,
    ) -> Result<Held> {
        let (item, version) = (held.item, held.version);
        let turn = self.turn(version);
        let done = async {
            let one = Arc::new(turn.gate.clone().lock_owned().await);
            if let Some(h) = self.cache.held(item, version) {
                return Ok(h);
            }
            if let Some((t, i)) = &progress {
                t.start(*i);
            }
            let taken = if self.served() {
                self.fetch_served(&held, progress.clone(), url, one.clone())
                    .await
            } else {
                let store = self.store().await?;
                let (cache, h) = (self.cache.clone(), held.clone());
                let src = store.layout().file(item, version);
                let told = progress.clone();
                // the copy runs on a thread, which goes on when this is
                // dropped: it stops once `waits` is gone with this
                let waits = Arc::new(());
                let waited = Arc::downgrade(&waits);
                let taken = blocking(move || {
                    let mut moved = |n: u64| {
                        if let Some((t, i)) = &told {
                            t.bytes(*i, n);
                        }
                        waited.strong_count() > 0
                    };
                    cache.take_with(&h, &src, &mut moved)
                })
                .await;
                drop(waits);
                taken
            };
            match taken {
                Ok(_) => Ok(held.clone()),
                Err(Error::BadFile { path, .. }) => {
                    // a share that went away is not a bad file
                    if !self.served() {
                        self.store().await?;
                    }
                    self.tell(Notice::BadFile {
                        item,
                        version,
                        path: path.clone(),
                    });
                    if let Err(e) = self.call::<ReportBadFile>(&OnVersion { version }).await {
                        log::warn!("a bad file could not be reported: {e}");
                    }
                    Err(Error::BadFile {
                        item,
                        version,
                        path,
                    })
                }
                Err(e) => Err(e),
            }
        };
        let out = done.await;
        if let Some((t, i)) = &progress {
            t.file(
                *i,
                if out.is_ok() {
                    FileState::Done
                } else {
                    FileState::Failed
                },
            );
        }
        out
    }

    /// Its turn to fetch `version`, one fetch of it at a time.
    fn turn(&self, version: VersionId) -> Turn<'_> {
        let gate = self
            .gates
            .lock()
            .expect("the fetches")
            .entry(version)
            .or_default()
            .clone();
        Turn {
            gates: &self.gates,
            version,
            gate,
        }
    }

    /// Puts a version's file back in the store from the cache, when the
    /// cache holds a good copy and the store's differs; says so to the
    /// server. None: nothing to do.
    async fn put_back(&self, item: ItemId, version: VersionId) -> Result<Option<PutBack>> {
        let Some(held) = self.cache.held(item, version) else {
            return Ok(None);
        };
        if self.served() {
            return self.put_back_served(held).await;
        }
        let (store, cache) = (self.store().await?, self.cache.clone());
        let done = blocking(move || {
            if !cache.verify(&held) {
                // this copy went bad too: fetched again when next opened
                cache.forget(item, version)?;
                return Ok(None);
            }
            if store.check(item, version, &held.file)? == Check::Good {
                return Ok(None);
            }
            let good = cache.layout().file(item, version);
            store.put_back(item, version, &good, &held.file).map(Some)
        })
        .await?;
        let Some(kept) = done else {
            return Ok(None);
        };
        if let Err(e) = self.call::<ReportPutBack>(&OnVersion { version }).await {
            log::warn!("a file put back could not be reported: {e}");
        }
        Ok(Some(PutBack {
            item,
            version,
            kept,
        }))
    }
}

impl Client {
    /// A good copy sent to a served store, which the server copies into
    /// place only where the store's is missing, the wrong size or was
    /// reported bad.
    async fn put_back_served(&self, held: Held) -> Result<Option<PutBack>> {
        let (item, version) = (held.item, held.version);
        let (cache, h) = (self.cache.clone(), held.clone());
        if !blocking(move || Ok(cache.verify(&h))).await? {
            self.cache.forget(item, version)?;
            return Ok(None);
        }
        let project = self
            .call::<pdm_protocol::methods::GetItem>(&pdm_protocol::methods::OnItem { item })
            .await?
            .summary
            .project;
        let src = self.cache.layout().file(item, version);
        let name = crate::layout::file_name_for(&src).to_owned();
        self.send_upload(
            pdm_protocol::methods::UploadAsk {
                project,
                item,
                version,
                purpose: pdm_protocol::methods::UploadPurpose::PutBack,
                files: vec![pdm_protocol::methods::UploadFile {
                    name: name.clone(),
                    file: held.file.clone(),
                    chunks: None,
                }],
            },
            vec![(name, src)],
            &held.manifest.title,
        )
        .await?;
        match self.call::<ReportPutBack>(&OnVersion { version }).await {
            Ok(_) => Ok(Some(PutBack {
                item,
                version,
                kept: None,
            })),
            // the store's copy was there and good after all
            Err(e) if e.code() == Some(pdm_protocol::ErrorCode::Conflict) => {
                log::info!("version {version} was not put back: {e}");
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }
}

/// The fetches going, a gate each.
type Gates = Mutex<HashMap<VersionId, Arc<tokio::sync::Mutex<()>>>>;

/// A fetch's place at the gate of its version. The gate goes once no other
/// fetch of it waits, however this one ended: done, failed or dropped.
struct Turn<'a> {
    gates: &'a Gates,
    version: VersionId,
    gate: Arc<tokio::sync::Mutex<()>>,
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let Ok(mut gates) = self.gates.lock() else {
            return;
        };
        // the list's and this one's
        if gates
            .get(&self.version)
            .is_some_and(|g| Arc::strong_count(g) <= 2)
        {
            gates.remove(&self.version);
        }
    }
}

/// `f` on tokio's blocking threads: the store may be a share on the
/// network.
pub(crate) async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| Error::Io {
            what: words::A_FILE_TASK_STOPPED.text().into(),
            source: std::io::Error::other(e),
        })?
}
