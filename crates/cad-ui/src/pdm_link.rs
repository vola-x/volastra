//! The one seam between the app and Imbrex Link. Everything the app asks of Imbrex goes through [`Link`]:
//! the server's methods (`call`), the client's own operations (open, lock,
//! commit, outputs…), its notices and transfers, and the few reads of this
//! computer's cache the app makes. No view and no job reaches
//! `pdm_client`'s cache, store, layout, files or outputs by itself;
//! data types (ids, `Notice`, `Transfers`, errors) pass through as they are.
//!
//! Imbrex Link is a program of its own (`imbrex-link`, crate
//! `pdm-link`): [`Link`] starts it and speaks to it over its standard
//! input and output (`pdm_client::local`), found as the engine is
//! ([`program`]). Where it is not found, and in tests, the client runs in
//! this process as before (`CAD_LINK=here` asks for that,
//! `CAD_LINK=<path>` names the program). Each method takes and answers
//! only what crosses a connection: ids, paths, plain data.
//!
//! The calls made with no connection (setting a server up, signing in,
//! joining, a method called with a token alone, a store's folder, the cache
//! with no connection) go to a program started for that one request
//! ([`once`]), which ends once it has answered.
//!
//! What stays in this process, frozen: the server's `hello`, which is how a
//! device learns which Imbrex Link a server needs before it has that one, and
//! how its update goes (both only ever added to); and the reads of files on this computer by their
//! names (the cache's lock and who holds it, a version folder's file names,
//! a working copy's records, an output's name, a file's hash). Those are the
//! cache's and the store's format on disk, which every Imbrex Link keeps.

use crate::pdm_as_it_was::{self, Known, Opened, Want};
use cad_words::ui::pdm_link as words;
use pdm_client::Client;
use pdm_client::local::{Connected, FromLink, LOCAL, Request, ToLink, WireError};
pub(crate) use pdm_client::{Config, Error, NewWork, Notice, Transfers, Work};
use pdm_protocol::methods::Method;
use pdm_protocol::{
    Branch, BranchId, Follow, Item, ItemId, Me, OutputFile, Release, Version, VersionId,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot, watch};

pub(crate) type Result<T> = std::result::Result<T, Error>;

// What crosses the seam as it is: data, names and errors.
pub(crate) use pdm_client::link as builds;
pub(crate) use pdm_client::transfer::STREAMS;
pub(crate) use pdm_client::{
    Direction, FileState, FileTransfer, Kept, LINK_VERSION, Piece, Server, Stop, Transfer,
};

/// Calls made with no connection: the server's hello, setting it up,
/// signing in and joining, and a method called with a token alone. All but
/// `hello` are asked of a program started for each ([`once`]).
pub(crate) mod http {
    use super::{Result, Server, once};
    use pdm_client::local::Request;
    use pdm_protocol::methods::Method;
    use pdm_protocol::{Hello, InvitedAs, Join, JoinCode, Session, Setup, SignIn};

    /// Frozen: how a device learns which Imbrex Link a server needs.
    pub(crate) async fn hello(server: &Server) -> Result<Hello> {
        pdm_client::http::hello(server).await
    }

    /// Frozen, as `hello`: an update is how the versions come to match.
    pub(crate) async fn updating(server: &Server) -> Result<pdm_protocol::ServerUpdate> {
        pdm_client::http::updating(server).await
    }

    pub(crate) async fn setup(server: &Server, setup: &Setup) -> Result<Session> {
        let asked = Request::Setup {
            server: server.clone(),
            setup: Box::new(setup.clone()),
        };
        match once(asked).await {
            Some(r) => r,
            None => pdm_client::http::setup(server, setup).await,
        }
    }

    pub(crate) async fn sign_in(server: &Server, sign_in: &SignIn) -> Result<Session> {
        let asked = Request::SignIn {
            server: server.clone(),
            sign_in: Box::new(sign_in.clone()),
        };
        match once(asked).await {
            Some(r) => r,
            None => pdm_client::http::sign_in(server, sign_in).await,
        }
    }

    pub(crate) async fn join(server: &Server, join: &Join) -> Result<Session> {
        let asked = Request::Join {
            server: server.clone(),
            join: Box::new(join.clone()),
        };
        match once(asked).await {
            Some(r) => r,
            None => pdm_client::http::join(server, join).await,
        }
    }

    pub(crate) async fn join_peek(server: &Server, code: &JoinCode) -> Result<InvitedAs> {
        let asked = Request::JoinPeek {
            server: server.clone(),
            code: code.clone(),
        };
        match once(asked).await {
            Some(r) => r,
            None => pdm_client::http::join_peek(server, code).await,
        }
    }

    pub(crate) async fn call<M: Method>(
        server: &Server,
        token: &str,
        params: &M::Params,
    ) -> Result<M::Result> {
        let asked = Request::CallAs {
            server: server.clone(),
            token: token.to_owned(),
            method: M::NAME.to_owned(),
            params: serde_json::to_value(params)
                .map_err(|e| super::Error::Protocol(e.to_string()))?,
        };
        match once(asked).await {
            Some(r) => r,
            None => pdm_client::http::call::<M>(server, token, params).await,
        }
    }
}

/// This computer's cache as files: who holds it, a working copy's records,
/// the files that only say what shows, and emptied whole (Clear Cache…).
pub(crate) mod cache {
    use std::path::{Path, PathBuf};

    pub(crate) use pdm_client::cache::{
        HEAD, HELD, Head, Held, Holder, note_shown_only, note_shown_only_since, only_shown_saved,
    };

    /// The lock file of the cache at `dir`.
    pub(crate) fn lock_path(dir: impl AsRef<Path>) -> PathBuf {
        pdm_client::cache::Cache::lock_path(dir)
    }

    /// Who holds the cache at `dir`, as its lock says.
    pub(crate) fn holder(dir: impl AsRef<Path>) -> Option<Holder> {
        pdm_client::cache::Cache::holder(dir)
    }

    /// Deletes everything in the cache at `dir` but its lock, which the
    /// caller holds meanwhile: the files are read-only, made writable first.
    pub(crate) fn empty(dir: &Path) -> std::io::Result<()> {
        let lock = lock_path(dir);
        for e in std::fs::read_dir(dir)? {
            let path = e?.path();
            if path == lock {
                continue;
            }
            let gone = if path.is_dir() {
                pdm_client::files::remove_all(&path)
            } else {
                let _ = pdm_client::files::writable(&path);
                std::fs::remove_file(&path)
            };
            gone.map_err(|e| std::io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        }
        Ok(())
    }
}

/// The cache's layout: what a version's folder holds and which folder is
/// which.
pub(crate) mod layout {
    use std::path::Path;

    #[cfg(test)]
    pub(crate) use pdm_client::layout::BESIDE;
    pub(crate) use pdm_client::layout::{
        AS_IT_WAS, FEATURES, FILE, Layout, MAIN, PICTURE, THUMBNAIL, file_in, id_of, is_file_name,
        link, link_head,
    };

    /// How many versions the cache at `root` holds.
    pub(crate) fn versions_in(root: &Path) -> usize {
        pdm_client::layout::Layout::new(root)
            .versions()
            .map(|v| v.len())
            .unwrap_or(0)
    }
}

/// A store in a folder (a NAS share) this computer reaches, asked of a
/// program started for it ([`once`]); here when none is found, off the
/// threads that answer (a NAS can be slow to).
pub(crate) mod store {
    use super::{Error, Result, once};
    use pdm_client::local::Request;
    use pdm_protocol::StoreId;
    use std::path::PathBuf;

    /// Whether the store at `root` is there and can be reached now.
    pub(crate) async fn reachable(root: PathBuf, store: StoreId) -> Result<bool> {
        let asked = Request::StoreReachable {
            root: root.clone(),
            store,
        };
        match once(asked).await {
            Some(r) => r,
            None => {
                here(move || pdm_client::store::Store::open(root, store).map(|s| s.reachable()))
                    .await
            }
        }
    }

    pub(super) async fn here<T: Send + 'static>(
        f: impl FnOnce() -> Result<T> + Send + 'static,
    ) -> Result<T> {
        tokio::task::spawn_blocking(f)
            .await
            .map_err(|e| Error::Protocol(e.to_string()))?
    }
}

/// A release's outputs, as the release queue names and checks them.
pub(crate) mod outputs {
    pub(crate) use pdm_client::outputs::{clean_name, output_name_of, released_root};

    /// A file's hash and size, as the store records it.
    pub(crate) fn hash(path: &std::path::Path) -> std::io::Result<pdm_protocol::FileRef> {
        pdm_client::files::hash(path)
    }
}

/// Whether an address is this computer's or a private network's (plain
/// http is allowed to it).
pub(crate) use pdm_client::tls::private as private_address;

/// Imbrex Link, signed in to one server: its program, or the client here.
pub(crate) struct Link {
    body: Body,
}

enum Body {
    /// In this process (tests, or no program found).
    Here(Client),
    /// Imbrex Link's program.
    Program(Box<Remote>),
}

impl Link {
    /// Signs in and connects: Imbrex Link's program when it is found, else
    /// the client in this process.
    pub(crate) async fn connect(cfg: Config) -> Result<Link> {
        let wanted = wanted(&cfg.server).await;
        // the kept build first, when one runs, then this app's own
        let mut exes: Vec<PathBuf> = program(wanted.as_deref()).into_iter().collect();
        if wanted.is_some()
            && let Some(own) = program(None)
            && !exes.contains(&own)
        {
            exes.push(own);
        }
        let last = exes.len();
        for (i, exe) in exes.iter().enumerate() {
            match Remote::connect(exe, cfg.clone()).await {
                Ok(r) => {
                    return Ok(Link {
                        body: Body::Program(Box::new(r)),
                    });
                }
                // a program of another local protocol (a build left over):
                // the next, else the client here, said in the log
                Err(Started::Other(why)) => {
                    log::warn!("{why}: the client runs in {APP}", APP = cad_brand::APP)
                }
                // a kept build that cannot sign in (it stopped, or answered
                // what does not read) is passed over for this app's own; a
                // refusal of the account is the server's, the same through
                // either, and the cache in use waits as ever
                Err(Started::Failed(e))
                    if i + 1 < last && !matches!(e, Error::Api(_) | Error::CacheInUse(_)) =>
                {
                    log::warn!(
                        "{} at {} did not sign in ({e}): this {APP}'s own runs",
                        cad_brand::LINK,
                        exe.display(),
                        APP = cad_brand::APP
                    );
                }
                Err(Started::Failed(e)) => return Err(e),
            }
        }
        Ok(Link {
            body: Body::Here(Client::connect(cfg).await?),
        })
    }

    /// Whether Imbrex Link runs as its own program. Only then does the end
    /// of its notices mean it stopped: the client in this process ends them
    /// after telling it was signed out, which is handled as that.
    pub(crate) fn is_program(&self) -> bool {
        matches!(self.body, Body::Program(_))
    }

    async fn ask<T: DeserializeOwned>(&self, r: &Remote, request: Request) -> Result<T> {
        self.ask_until(r, request, &Stop::default()).await
    }

    async fn ask_until<T: DeserializeOwned>(
        &self,
        r: &Remote,
        request: Request,
        stop: &Stop,
    ) -> Result<T> {
        let _ = self;
        let v = r.pipe.ask_until(request, stop).await?;
        serde_json::from_value(v).map_err(|e| Error::Protocol(format!("{}: {e}", cad_brand::LINK)))
    }

    // what it is and how it stands

    /// The Imbrex Link that runs: the program's own version (a kept build
    /// may be newer than this app's), else this app's.
    pub(crate) fn version(&self) -> &str {
        match &self.body {
            Body::Here(_) => LINK_VERSION,
            Body::Program(r) => &r.link,
        }
    }

    pub(crate) fn me(&self) -> &Me {
        match &self.body {
            Body::Here(c) => c.me(),
            Body::Program(r) => &r.me,
        }
    }

    pub(crate) fn is_online(&self) -> bool {
        match &self.body {
            Body::Here(c) => c.is_online(),
            Body::Program(r) => r.online.load(Ordering::SeqCst),
        }
    }

    /// The transfers as they go, to draw.
    pub(crate) fn transfers(&self) -> watch::Receiver<Transfers> {
        match &self.body {
            Body::Here(c) => c.transfers(),
            Body::Program(r) => r.transfers.clone(),
        }
    }

    /// The next notice (an event, offline, a head moved on); none once
    /// the connection is gone.
    pub(crate) async fn next(&self) -> Option<Notice> {
        let notice = match &self.body {
            Body::Here(c) => c.next().await,
            Body::Program(r) => r.notices.lock().await.recv().await,
        }?;
        // what is open on it is read again once told: anything it is pinned to
        // since is to be as it was by then
        if let Notice::HeadMoved {
            item, line, path, ..
        } = &notice
        {
            let line = Opened::Line(*line);
            let read = self.as_it_was(path, *item, line, &Stop::default()).await;
            if let Err(e) = read {
                log::warn!("what {item} is pinned to was not read as it was: {e}");
            }
        }
        Some(notice)
    }

    // the server's methods

    pub(crate) async fn call<M: Method>(&self, params: &M::Params) -> Result<M::Result> {
        match &self.body {
            Body::Here(c) => c.call::<M>(params).await,
            Body::Program(r) => {
                let params =
                    serde_json::to_value(params).map_err(|e| Error::Protocol(e.to_string()))?;
                let v = r
                    .ask(Request::Call {
                        method: M::NAME.to_owned(),
                        params,
                    })
                    .await?;
                serde_json::from_value(v).map_err(|e| Error::Protocol(format!("{}: {e}", M::NAME)))
            }
        }
    }

    // versions, branches and work

    pub(crate) async fn open(&self, item: ItemId, version: VersionId) -> Result<PathBuf> {
        self.open_until(item, version, &Stop::default()).await
    }

    /// [`Link::open`], its download stopped once `stop` says nobody waits
    /// for it, which is [`Error::Stopped`].
    pub(crate) async fn open_until(
        &self,
        item: ItemId,
        version: VersionId,
        stop: &Stop,
    ) -> Result<PathBuf> {
        let path = self.fetch_until(item, version, stop).await?;
        self.as_it_was(&path, item, Opened::Version(version), stop)
            .await?;
        Ok(path)
    }

    /// The version in the cache, with all it reaches.
    async fn fetch_until(&self, item: ItemId, version: VersionId, stop: &Stop) -> Result<PathBuf> {
        match &self.body {
            Body::Here(c) => c.open_until(item, version, stop).await,
            Body::Program(r) => {
                let asked = Request::Open { item, version };
                self.ask_until(r, asked, stop).await
            }
        }
    }

    pub(crate) async fn follow(&self, item: ItemId, line: Follow) -> Result<PathBuf> {
        self.follow_until(item, line, &Stop::default()).await
    }

    /// [`Link::follow`], stopped as [`Link::open_until`] is.
    pub(crate) async fn follow_until(
        &self,
        item: ItemId,
        line: Follow,
        stop: &Stop,
    ) -> Result<PathBuf> {
        let path = match &self.body {
            Body::Here(c) => c.follow_until(item, line, stop).await?,
            Body::Program(r) => {
                let asked = Request::Follow { item, line };
                self.ask_until(r, asked, stop).await?
            }
        };
        self.as_it_was(&path, item, Opened::Line(line), stop)
            .await?;
        Ok(path)
    }

    /// A line opened to look at: its head, which follows, or, where that is a
    /// release nobody carries on, the release with what it was released with.
    pub(crate) async fn open_line(
        &self,
        item: ItemId,
        line: Follow,
        stop: &Stop,
    ) -> Result<PathBuf> {
        let path = self.follow_until(item, line, stop).await?;
        let Some(root) = path.ancestors().nth(3).map(Path::to_owned) else {
            return Ok(path);
        };
        let at = tokio::task::spawn_blocking(move || {
            pdm_as_it_was::as_a_version(&layout::Layout::new(root), item, line)
        });
        let at = at.await.map_err(|e| Error::Protocol(e.to_string()))?;
        let Some((version, was)) = at else {
            return Ok(path);
        };
        let released = match line {
            Follow::Main => true,
            // away: as it was last known
            Follow::Branch(b) => self.only_a_release(item, b, version).await.unwrap_or(was),
        };
        match released {
            true => self.open_until(item, version, stop).await,
            false => Ok(path),
        }
    }

    /// Whether `version`, `branch`'s latest here, is a release and nobody
    /// carries the branch on.
    async fn only_a_release(
        &self,
        item: ItemId,
        branch: BranchId,
        version: VersionId,
    ) -> Result<bool> {
        use pdm_protocol::methods::{GetItem, GetVersion, OnItem, OnVersion};
        let it = self.call::<GetItem>(&OnItem { item }).await?;
        let free = |b: &Branch| b.id == branch && b.head == version && b.lock.is_none();
        if !it.branches.iter().any(free) {
            return Ok(false);
        }
        let v = self.call::<GetVersion>(&OnVersion { version }).await?;
        Ok(v.branch == branch && !v.revisions.is_empty())
    }

    /// The versions reached from `item`, at `path` in the cache, read with
    /// what they were committed or released with
    /// ([`crate::pdm_as_it_was`]). Only a stop fails it: what cannot be
    /// asked for now is read as near as the cache has it.
    async fn as_it_was(
        &self,
        path: &Path,
        item: ItemId,
        opened: Opened,
        stop: &Stop,
    ) -> Result<()> {
        // <root>/<item>/<version or line>/<file>
        let Some(root) = path.ancestors().nth(3) else {
            return Ok(());
        };
        let layout = layout::Layout::new(root);
        let mut known = Known::default();
        loop {
            let at = layout.clone();
            let asked = tokio::task::spawn_blocking(move || {
                let wants = pdm_as_it_was::settle(&at, item, opened, &known);
                (wants, known)
            });
            let wants;
            (wants, known) = asked.await.map_err(|e| Error::Protocol(e.to_string()))?;
            if wants.is_empty() {
                return Ok(());
            }
            for want in wants {
                match want {
                    Want::Version(i, v) if !known.away.contains(&v) => {
                        match self.fetch_until(i, v, stop).await {
                            Ok(_) => {}
                            Err(Error::Stopped) => return Err(Error::Stopped),
                            Err(e) => {
                                log::warn!("{v}, as an older version had it, was not read: {e}");
                                known.away.insert(v);
                            }
                        }
                    }
                    Want::Release(v) if !known.releases.contains_key(&v) => {
                        let release = self.release_of(v).await.unwrap_or_else(|e| {
                            log::warn!("whether {v} was released was not read: {e}");
                            None
                        });
                        known.releases.insert(v, release);
                    }
                    _ => {}
                }
            }
        }
    }

    /// The last release of a version, if it was released.
    async fn release_of(&self, version: VersionId) -> Result<Option<Release>> {
        use pdm_protocol::OnRelease;
        use pdm_protocol::methods::{GetRelease, GetVersion, OnVersion};
        let v = self.call::<GetVersion>(&OnVersion { version }).await?;
        let Some(last) = v.revisions.iter().max_by_key(|r| r.at) else {
            return Ok(None);
        };
        let release = last.release;
        let asked = self.call::<GetRelease>(&OnRelease { release }).await?;
        Ok(Some(asked))
    }

    /// `work`'s manifest given what it follows, as it is here now
    /// (`Manifest::followed`).
    async fn note_followed(&self, item: ItemId, work: &mut Work) -> Result<()> {
        let references = work.manifest.references.clone();
        if references.iter().all(|r| r.follows.is_none()) {
            return Ok(());
        }
        // any version's: the cache it would be in
        let path = self.file_path(item, VersionId::new()).await?;
        let Some(root) = path.ancestors().nth(3) else {
            return Ok(());
        };
        let layout = layout::Layout::new(root);
        let followed = move || pdm_as_it_was::followed(&layout, &references);
        work.manifest.followed = tokio::task::spawn_blocking(followed)
            .await
            .map_err(|e| Error::Protocol(e.to_string()))?;
        Ok(())
    }

    pub(crate) async fn add_item(&self, mut new: NewWork) -> Result<(Item, PathBuf)> {
        self.note_followed(new.item.unwrap_or_default(), &mut new.work)
            .await?;
        match &self.body {
            Body::Here(c) => c.add_item(new).await,
            Body::Program(r) => self.ask(r, Request::AddItem { new: Box::new(new) }).await,
        }
    }

    pub(crate) async fn start_branch(
        &self,
        item: ItemId,
        from: VersionId,
        name: &str,
    ) -> Result<(Branch, PathBuf)> {
        match &self.body {
            Body::Here(c) => c.start_branch(item, from, name).await,
            Body::Program(r) => {
                let name = name.to_owned();
                self.ask(r, Request::StartBranch { item, from, name }).await
            }
        }
    }

    pub(crate) async fn lock(&self, item: ItemId, branch: BranchId) -> Result<PathBuf> {
        match &self.body {
            Body::Here(c) => c.lock(item, branch).await,
            Body::Program(r) => self.ask(r, Request::Lock { item, branch }).await,
        }
    }

    pub(crate) async fn catch_up(&self, item: ItemId, branch: BranchId) -> Result<Option<PathBuf>> {
        match &self.body {
            Body::Here(c) => c.catch_up(item, branch).await,
            Body::Program(r) => self.ask(r, Request::CatchUp { item, branch }).await,
        }
    }

    pub(crate) async fn fetch_head(&self, item: ItemId, branch: BranchId) -> Result<VersionId> {
        match &self.body {
            Body::Here(c) => c.fetch_head(item, branch).await,
            Body::Program(r) => self.ask(r, Request::FetchHead { item, branch }).await,
        }
    }

    pub(crate) async fn unlock(&self, item: ItemId, branch: BranchId, discard: bool) -> Result<()> {
        match &self.body {
            Body::Here(c) => c.unlock(item, branch, discard).await,
            Body::Program(r) => {
                self.ask(
                    r,
                    Request::Unlock {
                        item,
                        branch,
                        discard,
                    },
                )
                .await
            }
        }
    }

    pub(crate) async fn delete_branch(
        &self,
        item: ItemId,
        branch: BranchId,
        discard: bool,
    ) -> Result<()> {
        match &self.body {
            Body::Here(c) => c.delete_branch(item, branch, discard).await,
            Body::Program(r) => {
                self.ask(
                    r,
                    Request::DeleteBranch {
                        item,
                        branch,
                        discard,
                    },
                )
                .await
            }
        }
    }

    pub(crate) async fn unlock_released(
        &self,
        item: ItemId,
        version: VersionId,
    ) -> Result<Option<BranchId>> {
        match &self.body {
            Body::Here(c) => c.unlock_released(item, version).await,
            Body::Program(r) => self.ask(r, Request::UnlockReleased { item, version }).await,
        }
    }

    pub(crate) async fn has_work(&self, item: ItemId, branch: BranchId) -> Result<bool> {
        match &self.body {
            Body::Here(c) => c.has_work(item, branch).await,
            Body::Program(r) => self.ask(r, Request::HasWork { item, branch }).await,
        }
    }

    pub(crate) async fn commit(
        &self,
        item: ItemId,
        branch: BranchId,
        mut work: Work,
    ) -> Result<Version> {
        self.note_followed(item, &mut work).await?;
        match &self.body {
            Body::Here(c) => c.commit(item, branch, work).await,
            Body::Program(r) => {
                let work = Box::new(work);
                self.ask(r, Request::Commit { item, branch, work }).await
            }
        }
    }

    // the store and this computer's cache

    pub(crate) async fn fetch_pictures(&self, versions: Vec<(ItemId, VersionId)>) -> Result<()> {
        match &self.body {
            Body::Here(c) => c.fetch_pictures(versions).await,
            Body::Program(r) => self.ask(r, Request::FetchPictures { versions }).await,
        }
    }

    /// The branch of `item` last worked on here, if any.
    pub(crate) async fn worked_on(&self, item: ItemId) -> Result<Option<BranchId>> {
        match &self.body {
            Body::Here(c) => Ok(c.cache().worked_on(item)),
            Body::Program(r) => self.ask(r, Request::WorkedOn { item }).await,
        }
    }

    /// The branches this computer holds a working copy of.
    pub(crate) async fn heads(&self) -> Result<Vec<cache::Head>> {
        match &self.body {
            Body::Here(c) => Ok(c.cache().heads()),
            Body::Program(r) => self.ask(r, Request::Heads).await,
        }
    }

    /// Where a version's file is in the cache.
    pub(crate) async fn file_path(&self, item: ItemId, version: VersionId) -> Result<PathBuf> {
        match &self.body {
            Body::Here(c) => Ok(c.cache().layout().file(item, version)),
            Body::Program(r) => self.ask(r, Request::FilePath { item, version }).await,
        }
    }

    /// Forgets every version downloaded here but those of a working copy
    /// being edited, and the heads of branches not being edited: Disconnect…
    /// with its files deleted. How many versions went.
    pub(crate) async fn forget_downloads(&self) -> Result<usize> {
        match &self.body {
            Body::Here(c) => Ok(c.cache().forget_downloads()),
            Body::Program(r) => self.ask(r, Request::ForgetDownloads).await,
        }
    }

    /// [`Link::forget_downloads`] with no connection: this computer's cache
    /// at `root` (Disconnect… while the server cannot be reached), asked of
    /// a program started for it.
    pub(crate) async fn forget_downloads_at(
        root: PathBuf,
        store: pdm_protocol::StoreId,
    ) -> Result<usize> {
        let asked = Request::ForgetDownloadsAt {
            root: root.clone(),
            store,
        };
        match once(asked).await {
            Some(r) => r,
            None => {
                store::here(move || {
                    pdm_client::cache::Cache::open(root, store)
                        .map(|cache| cache.forget_downloads())
                })
                .await
            }
        }
    }

    // a release's outputs (the release queue's helper, `cad --outputs`)

    pub(crate) async fn put_output(
        &self,
        item: ItemId,
        version: VersionId,
        name: &str,
        src: &Path,
        unrecorded: bool,
    ) -> Result<OutputFile> {
        match &self.body {
            Body::Here(c) => c.put_output(item, version, name, src, unrecorded).await,
            Body::Program(r) => {
                let (name, src) = (name.to_owned(), src.to_owned());
                self.ask(
                    r,
                    Request::PutOutput {
                        item,
                        version,
                        name,
                        src,
                        unrecorded,
                    },
                )
                .await
            }
        }
    }

    pub(crate) async fn output_in_store(
        &self,
        item: ItemId,
        version: VersionId,
        name: &str,
    ) -> Result<Option<PathBuf>> {
        match &self.body {
            Body::Here(c) => c.output_in_store(item, version, name).await,
            Body::Program(r) => {
                let name = name.to_owned();
                self.ask(
                    r,
                    Request::OutputInStore {
                        item,
                        version,
                        name,
                    },
                )
                .await
            }
        }
    }

    pub(crate) async fn save_output(
        &self,
        item: ItemId,
        version: VersionId,
        file: &OutputFile,
        dst: &Path,
    ) -> Result<()> {
        match &self.body {
            Body::Here(c) => c.save_output(item, version, file, dst).await,
            Body::Program(r) => {
                let (file, dst) = (file.clone(), dst.to_owned());
                self.ask(
                    r,
                    Request::SaveOutput {
                        item,
                        version,
                        file,
                        dst,
                    },
                )
                .await
            }
        }
    }

    pub(crate) async fn open_released(
        &self,
        release: &Release,
        item: ItemId,
        version: VersionId,
    ) -> Result<PathBuf> {
        match &self.body {
            Body::Here(c) => c.open_released(release, item, version).await,
            Body::Program(r) => {
                let release = Box::new(release.clone());
                self.ask(
                    r,
                    Request::OpenReleased {
                        release,
                        item,
                        version,
                    },
                )
                .await
            }
        }
    }

    pub(crate) async fn read_beside(
        &self,
        item: ItemId,
        version: VersionId,
        name: &str,
        file: &pdm_protocol::FileRef,
    ) -> Result<Vec<u8>> {
        match &self.body {
            Body::Here(c) => c.read_beside(item, version, name, file).await,
            Body::Program(r) => {
                let (name, file) = (name.to_owned(), file.clone());
                self.ask(
                    r,
                    Request::ReadBeside {
                        item,
                        version,
                        name,
                        file,
                    },
                )
                .await
            }
        }
    }
}

/// The Imbrex Link the server needs, asked of it only when another build
/// could run in place of this app's own: a release key compiled in and a
/// build kept on this computer (`builds::kept`).
async fn wanted(server: &Server) -> Option<String> {
    let root = crate::settings::support_dir()?;
    if builds::release_key().is_none() || builds::kept(&root).is_empty() {
        return None;
    }
    http::hello(server).await.ok()?.link_version
}

/// The kept build to run for a server that needs `wanted`: one newer than
/// this app's own that checks (`builds::runnable`); why another is passed
/// over goes in the log.
fn kept_for(wanted: Option<&str>) -> Option<PathBuf> {
    let builds::Needed::Newer(w) = builds::needed(LINK_VERSION, wanted) else {
        return None;
    };
    let root = crate::settings::support_dir()?;
    match builds::runnable(&root, &w) {
        Ok(exe) => {
            log::info!("{} v{w}, kept on this computer, runs", cad_brand::LINK);
            Some(exe)
        }
        Err(why) => {
            log::warn!(
                "{} {why}: this {APP}'s own runs",
                cad_brand::LINK,
                APP = cad_brand::APP
            );
            None
        }
    }
}

/// Where Imbrex Link's program is, when the app is to run it: named by
/// `CAD_LINK` (a path; `here` for none), else the build kept for a
/// server that needs a newer one (`wanted`, when one checks), else beside
/// this program (a release's, its alone), else the newest built in the
/// checkout's target folder, as the engine is found. None in tests unless
/// named.
pub(crate) fn program(wanted: Option<&str>) -> Option<PathBuf> {
    match std::env::var("CAD_LINK").ok().as_deref().map(str::trim) {
        Some("here") => return None,
        Some(p) if !p.is_empty() => return Some(PathBuf::from(p)),
        _ => {}
    }
    if cfg!(test) {
        return None;
    }
    if let Some(kept) = kept_for(wanted) {
        return Some(kept);
    }
    let exe = builds::program();
    let mut looked = Vec::new();
    let beside = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_owned));
    // a packaged app runs its own and never a checkout's, however newer
    // (the engine's rule, cad_kernel::launcher::packaged_dir)
    if cad_kernel::launcher::packaged_dir().is_some() {
        return beside.map(|d| d.join(&exe)).filter(|p| p.is_file());
    }
    if let Some(dir) = beside {
        looked.push(dir.join(&exe));
        if let Some(up) = dir.parent() {
            looked.push(up.join(&exe));
        }
    }
    let target = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
    looked.push(target.join("release").join(&exe));
    looked.push(target.join("debug").join(&exe));
    looked
        .into_iter()
        .filter_map(|p| {
            let modified = std::fs::metadata(&p).ok()?.modified().ok()?;
            Some((modified, p))
        })
        .max_by_key(|(m, _)| *m)
        .map(|(_, p)| p)
}

/// Why the program did not take over.
enum Started {
    /// It speaks another local protocol, or would not start: the client
    /// runs here instead.
    Other(String),
    /// It started and refused to sign in: said as the client would.
    Failed(Error),
}

type Waiting = Arc<Mutex<HashMap<u64, oneshot::Sender<std::result::Result<Value, WireError>>>>>;

/// The program's pipe: requests out, each answer to whoever asked.
struct Pipe {
    to: mpsc::UnboundedSender<String>,
    waiting: Waiting,
    next: AtomicU64,
    /// The program has ended (its output closed, or writing to it failed):
    /// a request is answered at once, never left waiting.
    closed: Arc<AtomicBool>,
}

/// What a request is told once the program has ended.
fn stopped() -> WireError {
    WireError::Offline { why: stopped_why() }
}

/// In English whatever the language, as the app knows it by
/// (`pdm_state::say`).
fn stopped_why() -> String {
    words::IMBREX_LINK_STOPPED.english().to_owned()
}

/// Answers everything waiting with `stopped()`.
fn drain(waiting: &Waiting) {
    for (_, tx) in waiting.lock().expect("waiting").drain() {
        let _ = tx.send(Err(stopped()));
    }
}

/// Imbrex Link's program, running and signed in.
struct Remote {
    pipe: Pipe,
    notices: tokio::sync::Mutex<mpsc::UnboundedReceiver<Notice>>,
    transfers: watch::Receiver<Transfers>,
    me: Me,
    online: Arc<AtomicBool>,
    /// Its version, as its hello said.
    link: String,
    /// Killed when the link goes (signed out, another server): its standard
    /// input closing ends it too.
    _child: tokio::process::Child,
}

/// A program just started: its pipe, and what it tells unasked.
struct Running {
    pipe: Pipe,
    notices: mpsc::UnboundedReceiver<Notice>,
    transfers: watch::Receiver<Transfers>,
    online: Arc<AtomicBool>,
    child: tokio::process::Child,
    link: String,
}

/// A program that never answers is not waited on for good.
async fn within<T>(
    secs: u64,
    what: &str,
    f: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    tokio::time::timeout(std::time::Duration::from_secs(secs), f)
        .await
        .unwrap_or_else(|_| Err(Error::Timeout(what.to_owned())))
}

/// Starts the program at `exe` and greets it: refused when it speaks
/// another local protocol.
async fn start(exe: &Path) -> std::result::Result<Running, Started> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    let mut command = tokio::process::Command::new(exe);
    command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::inherit())
        .kill_on_drop(true);
    // Windows: Imbrex Link is a console program and the app has no console,
    // so it would open a console window of its own; it runs without one, its
    // pipes as they are (cad-app's main.rs)
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|e| Started::Other(words::exe_did_not_start_e(&e, &exe.display()).to_string()))?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(Started::Other(
            words::IMBREX_LINKS_PIPES_DID_NOT_OPEN.text().to_owned(),
        ));
    };
    let (to, mut lines) = mpsc::unbounded_channel::<String>();
    let waiting: Waiting = Arc::default();
    let closed = Arc::new(AtomicBool::new(false));
    {
        let (waiting, closed) = (waiting.clone(), closed.clone());
        tokio::spawn(async move {
            while let Some(mut l) = lines.recv().await {
                l.push('\n');
                if stdin.write_all(l.as_bytes()).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
            closed.store(true, Ordering::SeqCst);
            drain(&waiting);
        });
    }
    let online = Arc::new(AtomicBool::new(false));
    let (notices_tx, notices) = mpsc::unbounded_channel();
    let (transfers_tx, transfers) = watch::channel(Transfers::default());
    {
        let (waiting, online, closed) = (waiting.clone(), online.clone(), closed.clone());
        tokio::spawn(async move {
            let mut read = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = read.next_line().await {
                match serde_json::from_str::<FromLink>(&line) {
                    Ok(FromLink::Reply { id, ok, err }) => {
                        let tx = waiting.lock().expect("waiting").remove(&id);
                        if let Some(tx) = tx {
                            let _ = tx.send(match err {
                                Some(e) => Err(e),
                                None => Ok(ok.unwrap_or(Value::Null)),
                            });
                        }
                    }
                    Ok(FromLink::Notice { notice }) => {
                        match &notice {
                            Notice::Online { .. } => online.store(true, Ordering::SeqCst),
                            Notice::Offline { .. } | Notice::SignedOut => {
                                online.store(false, Ordering::SeqCst)
                            }
                            _ => {}
                        }
                        let _ = notices_tx.send(notice);
                    }
                    Ok(FromLink::Transfers { transfers }) => {
                        let _ = transfers_tx.send(transfers);
                    }
                    // a reply that does not read is still its request's
                    // answer, so nothing waits for it for good
                    Err(e) => {
                        log::warn!("{} said what does not read: {e}", cad_brand::LINK);
                        let id = serde_json::from_str::<Value>(&line)
                            .ok()
                            .and_then(|v| v.get("id").and_then(Value::as_u64));
                        let tx = id.and_then(|id| waiting.lock().expect("waiting").remove(&id));
                        if let Some(tx) = tx {
                            let _ = tx.send(Err(WireError::Protocol {
                                why: words::imbrex_links_answer_does_not_read(&e).to_string(),
                            }));
                        }
                    }
                }
            }
            // it ended: what waits is told, and the notices end (the
            // app starts it again: `pdm_link_ended`)
            online.store(false, Ordering::SeqCst);
            closed.store(true, Ordering::SeqCst);
            drain(&waiting);
        });
    }
    let pipe = Pipe {
        to,
        waiting,
        next: AtomicU64::new(1),
        closed,
    };
    let hello: pdm_client::local::Hello = within(
        10,
        &words::IMBREX_LINKS_HELLO.text().to_owned(),
        pipe.ask(Request::Hello {
            local: LOCAL,
            link: LINK_VERSION.to_owned(),
        }),
    )
    .await
    .and_then(|v| serde_json::from_value(v).map_err(|e| Error::Protocol(e.to_string())))
    .map_err(|e| Started::Other(words::imbrex_link_did_not_answer_e(&e).to_string()))?;
    if hello.local != LOCAL {
        return Err(Started::Other(
            words::imbrex_link_link_uses_local_protocol(&hello.link, &hello.local, &LOCAL)
                .to_string(),
        ));
    }
    Ok(Running {
        pipe,
        notices,
        transfers,
        online,
        child,
        link: hello.link,
    })
}

/// One request with no connection, asked of a program started for it
/// alone, which ends as it is let go (its input closed, and killed). None
/// when no program is found or it speaks another local protocol: the caller
/// runs the request in this process.
async fn once<T: DeserializeOwned>(request: Request) -> Option<Result<T>> {
    debug_assert!(!request.needs_connection());
    // a call to a server goes through the build that server needs, as its
    // connection would; a kept build that stops without answering is passed
    // over for this app's own, as at Connect
    let wanted = match request.server() {
        Some(server) => wanted(server).await,
        None => None,
    };
    let mut exes: Vec<PathBuf> = program(wanted.as_deref()).into_iter().collect();
    if wanted.is_some()
        && let Some(own) = program(None)
        && !exes.contains(&own)
    {
        exes.push(own);
    }
    let last = exes.len();
    for (i, exe) in exes.iter().enumerate() {
        match once_of(exe, request.clone()).await {
            None => continue,
            Some(Err(Error::Offline(why))) if i + 1 < last && why.starts_with(cad_brand::LINK) => {
                log::warn!(
                    "{} at {}: {why}: this {APP}'s own is asked",
                    cad_brand::LINK,
                    exe.display(),
                    APP = cad_brand::APP
                );
            }
            r => return r,
        }
    }
    None
}

/// [`once`] of the program at `exe`. None when it speaks another local
/// protocol or would not start.
async fn once_of<T: DeserializeOwned>(exe: &Path, request: Request) -> Option<Result<T>> {
    let running = match start(exe).await {
        Ok(r) => r,
        // a program of another local protocol, or one that would not start:
        // asked here, said in the log
        Err(Started::Other(why)) => {
            log::warn!("{why}: asked in {APP}", APP = cad_brand::APP);
            return None;
        }
        Err(Started::Failed(e)) => return Some(Err(e)),
    };
    // a store's folder on a NAS, or a server, can be slow: each has its own
    // limit in the program, and this one is past them all
    let r = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        running.pipe.ask(request),
    )
    .await
    .unwrap_or_else(|_| {
        Err(Error::Offline(
            words::IMBREX_LINK_DID_NOT_ANSWER_WITHIN.text().to_owned(),
        ))
    })
    // it ended without answering: nothing starts it again
    .map_err(|e| match e {
        Error::Offline(why) if why == stopped_why() => Error::Offline(
            words::IMBREX_LINK_STOPPED_BEFORE_IT_ANSWERED
                .text()
                .to_owned(),
        ),
        e => e,
    })
    .and_then(|v| {
        serde_json::from_value(v).map_err(|e| Error::Protocol(format!("{}: {e}", cad_brand::LINK)))
    });
    drop(running);
    Some(r)
}

impl Remote {
    async fn connect(exe: &Path, cfg: Config) -> std::result::Result<Remote, Started> {
        let Running {
            pipe,
            notices,
            transfers,
            online,
            child,
            link,
        } = start(exe).await?;
        let connected: Connected = within(
            90,
            words::SIGNING_IN.text(),
            pipe.ask(Request::Connect { cfg: Box::new(cfg) }),
        )
        .await
        .and_then(|v| serde_json::from_value(v).map_err(|e| Error::Protocol(e.to_string())))
        .map_err(Started::Failed)?;
        online.store(connected.online, Ordering::SeqCst);
        log::info!("{} v{link} runs as its own program", cad_brand::LINK);
        Ok(Remote {
            pipe,
            notices: tokio::sync::Mutex::new(notices),
            transfers,
            me: connected.me,
            online,
            link,
            _child: child,
        })
    }

    async fn ask(&self, request: Request) -> Result<Value> {
        self.pipe.ask(request).await
    }
}

impl Pipe {
    /// One request, and its answer.
    async fn ask(&self, request: Request) -> Result<Value> {
        self.ask_until(request, &Stop::default()).await
    }

    /// [`Pipe::ask`]; the program is told once `stop` says nobody waits for
    /// it, and answers it all the same.
    async fn ask_until(&self, request: Request, stop: &Stop) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::SeqCst);
        let line = serde_json::to_string(&ToLink { id, request })
            .map_err(|e| Error::Protocol(e.to_string()))?;
        let (tx, mut rx) = oneshot::channel();
        self.waiting.lock().expect("waiting").insert(id, tx);
        // ended before or while it was put in: answered now, never waited on
        if self.closed.load(Ordering::SeqCst) || self.to.send(line).is_err() {
            self.waiting.lock().expect("waiting").remove(&id);
            return Err(stopped().into());
        }
        let answer = tokio::select! {
            a = &mut rx => a,
            () = stop.stopped() => {
                let told = ToLink {
                    id: self.next.fetch_add(1, Ordering::SeqCst),
                    request: Request::Stop { of: id },
                };
                if let Ok(line) = serde_json::to_string(&told) {
                    let _ = self.to.send(line);
                }
                rx.await
            }
        };
        match answer {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(e.into()),
            Err(_) => Err(stopped().into()),
        }
    }
}
