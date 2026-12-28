//! Working on items: main's and branches'
//! heads in the cache kept up to date, locking (a version starts a branch,
//! an unlocked branch is carried on), the working copy the app saves into,
//! and commit: the file into the store, then the version on the server with
//! the manifest the app makes.
//!
//! A commit goes onto the branch the user holds the lock of and only
//! there, so it never conflicts with anyone else's; a lock is never broken.
//! A lock is the person's, not a computer's, so a working copy can be parted from its branch
//! by the user's other computers: unlocking or deleting it there (its work
//! kept aside here, `Notice::WorkKept`), or committing there, which moves
//! the branch on past it (`Notice::MovedOn`: it stays as it was until the
//! user carries on, its work kept aside then, so a commit of it is refused
//! rather than put over the new head). Its work is never lost.
//!
//! Heads change under one lock (`Client::heads`), so an event that moves a
//! head waits for a commit or an unlock under way to finish.

use crate::cache::{Head, Held};
use crate::client::{Client, Kept, Notice, blocking};
use crate::files;
use crate::layout::{FEATURES, PICTURE, THUMBNAIL};
use crate::store::Record;
use crate::transfer::{Direction, Planned, STREAMS, Stop};
use crate::{Error, Result};
use cad_words::pdm_client::work as words;
use futures::StreamExt;
use pdm_protocol::methods::{
    AddItem, ClosureAsk, DeleteBranch, FileAt, FileUrl, GetClosure, GetItem, GetVersion, LineHead,
    LineOf, OnBranch, OnItem, OnVersion, ReleaseLock, StartBranch, StoreUpload, StoreUploaded,
    StoreUrls, TakeLock, URLS_MAX, UploadAsk, UploadFile, UploadPurpose, Uploaded, UrlsAsk,
};
use pdm_protocol::{
    Branch, BranchId, Commit, CommitTo, ErrorCode, Event, FileRef, Follow, Happened, Item, ItemId,
    ItemKind, Level, Manifest, NewBranch, NewItem, ProjectId, Version, VersionId,
};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What the app commits of a working copy.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Work {
    /// What the app makes of the file (title, properties, references, BOM
    /// rows, mass); its thumbnail is filled in here.
    pub manifest: Manifest,
    pub message: String,
    pub keep_lock: bool,
    /// The version of another branch the work merged into this one; an Imbrex Link before it reads past it, and is
    /// refused by its API first.
    #[serde(default)]
    pub merged: Option<VersionId>,
    /// The thumbnail the app rendered, kept beside the version.
    pub thumbnail: Option<PathBuf>,
    /// Its large picture (1024 px), kept beside it too.
    pub picture: Option<PathBuf>,
    /// A part's features as the engine read them (`features.json`), kept
    /// beside it for Compare.
    pub features: Option<PathBuf>,
}

impl Work {
    /// What the app made to keep beside the file, by the name each has in
    /// the version's folder.
    fn beside(&self) -> Vec<(&'static str, PathBuf)> {
        [
            (THUMBNAIL, &self.thumbnail),
            (PICTURE, &self.picture),
            (FEATURES, &self.features),
        ]
        .into_iter()
        .filter_map(|(name, p)| p.clone().map(|p| (name, p)))
        .collect()
    }
}

/// A new item from a file the app saved: its first version, on its first
/// branch.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct NewWork {
    pub project: ProjectId,
    pub kind: ItemKind,
    pub file: PathBuf,
    pub branch_name: String,
    pub work: Work,
    /// Copy as New Item: the version it was copied from (the new item
    /// says so).
    pub copied_from: Option<VersionId>,
    /// The uid of the document `file` is: one item per
    /// document, so Imbrex refuses a copy of an item's file.
    #[serde(default)]
    pub uid: Option<String>,
    /// The id the new item takes, chosen by the app so it finds this Add's
    /// upload among the transfers; none: one made here.
    /// An Imbrex Link before it reads past it, making one of its own.
    #[serde(default)]
    pub item: Option<ItemId>,
}

/// What the cache needs to open something: a version, or main's or a
/// branch's head.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Need {
    Version(ItemId, VersionId),
    Head(ItemId, Follow),
}

/// What [`Client::prefetch`] found and fetched: the heads to move once
/// `heads` is held.
pub(crate) struct Plan {
    heads: Vec<(ItemId, Follow, VersionId)>,
}

impl Client {
    /// Main's (the latest Production release) or a branch's head in the
    /// cache, brought up to date, with what it references: the path to open,
    /// read-only unless the branch is locked here (its working copy). Opened
    /// by this path, it follows: a newer version replaces the file
    /// (`Notice::HeadMoved`) and nothing that links to it is rewritten.
    pub async fn follow(&self, item: ItemId, line: Follow) -> Result<PathBuf> {
        self.follow_until(item, line, &Stop::default()).await
    }

    /// [`Client::follow`], its download stopped once `stop` says nobody
    /// waits for it ([`Client::prefetch_until`]).
    pub async fn follow_until(&self, item: ItemId, line: Follow, stop: &Stop) -> Result<PathBuf> {
        let todo = vec![Need::Head(item, line)];
        // fetched before `heads` is held
        let plan = self.prefetch_until(&todo, stop).await?;
        let _heads = self.heads_for(words::OPENING_IT).await?;
        self.settle(plan, todo).await?;
        Ok(self.cache.head_file(item, line))
    }

    /// Adds a new item from a file the app saved: its first version on its
    /// first branch, locked here when `keep_lock`. Answers the item and its
    /// head's path, the working copy when locked.
    ///
    /// `heads` is held only once its file is in the store, for the server's
    /// answer and the head it makes here: a new item has no head to keep still
    /// while its file is copied and sent, and an upload of minutes held it from
    /// every Add behind it, which gave up as Busy.
    pub async fn add_item(&self, new: NewWork) -> Result<(Item, PathBuf)> {
        let item = new.item.unwrap_or_default();
        let (branch, version) = (BranchId::new(), VersionId::new());
        let held = self.snapshot(item, version, &new.file).await?;
        let beside = new.work.beside();
        let mut manifest = new.work.manifest;
        let file = match self
            .write(
                item,
                version,
                branch,
                (None, None),
                &held,
                &mut manifest,
                beside,
                new.kind,
                new.project,
                &new.work.message,
            )
            .await
        {
            Ok(f) => f,
            Err(e) => {
                self.cache.forget(item, version)?;
                return Err(e);
            }
        };
        let _heads = self.heads_for(words::ADDING_IT).await?;
        let req = NewItem {
            id: item,
            project: new.project,
            kind: new.kind,
            branch,
            branch_name: new.branch_name,
            copied_from: new.copied_from,
            uid: new.uid,
            first: Commit {
                version,
                parent: None,
                merged: None,
                file: file.clone(),
                manifest: manifest.clone(),
                message: new.work.message,
                keep_lock: new.work.keep_lock,
            },
        };
        let added = match self.call::<AddItem>(&req).await {
            Ok(a) => a,
            Err(e) => return Err(self.refused(item, version, e).await),
        };
        let held = self.hold(item, version, file, manifest).await?;
        let path = self
            .set_head(held, Follow::Branch(branch), new.work.keep_lock)
            .await?;
        Ok((added, path))
    }

    /// Locks a version: starts a branch from it named `name`, locked here.
    /// Answers the branch and its working copy's path.
    pub async fn start_branch(
        &self,
        item: ItemId,
        from: VersionId,
        name: &str,
    ) -> Result<(Branch, PathBuf)> {
        let _heads = self.heads_for(words::STARTING_THE_BRANCH).await?;
        let id = BranchId::new();
        let branch = self
            .call::<StartBranch>(&NewBranch {
                item,
                id,
                name: name.into(),
                from,
            })
            .await?;
        self.gather(vec![Need::Version(item, from)]).await?;
        let held = self.held(item, from)?;
        let path = self.set_head(held, Follow::Branch(id), true).await?;
        Ok((branch, path))
    }

    /// Locks an unlocked branch here to carry on its work, or the user's
    /// own from another of their computers, which moves it here: its head,
    /// brought to its latest commit, becomes the working copy, work in an
    /// earlier one kept aside. Answers its path; one locked by someone else
    /// is [`ErrorCode::Locked`], with who.
    pub async fn lock(&self, item: ItemId, branch: BranchId) -> Result<PathBuf> {
        let _heads = self.heads_for(words::LOCKING_IT).await?;
        self.call::<TakeLock>(&OnBranch { branch }).await?;
        let latest = self.branch(item, branch).await?.head;
        let line = Follow::Branch(branch);
        if let Some(h) = self.cache.head(item, line)
            && h.editing
        {
            if h.version == latest {
                return Ok(self.cache.head_file(item, line));
            }
            // a working copy of an earlier lock, on a version since moved on
            // (committed from another of the user's computers, or unlocked
            // and carried on since)
            self.keep_work(&h, branch, Kept::MovedOn).await?;
        }
        self.gather(vec![Need::Version(item, latest)]).await?;
        let held = self.held(item, latest)?;
        self.set_head(held, line, true).await
    }

    /// The working copy here of a branch that moved on from another of the
    /// user's computers ([`Notice::MovedOn`]), brought to its latest when it
    /// holds no work, still the working copy: what the app asks once nothing
    /// that shows it has changes not saved. The lock stays where it is (the
    /// other computer's, as it was last committed from there). Answers its
    /// path when it moved; `None` when it holds work, is no working copy, or
    /// is at the latest already.
    pub async fn catch_up(&self, item: ItemId, branch: BranchId) -> Result<Option<PathBuf>> {
        self.catch_up_as(item, branch).await
    }

    /// The branch's latest version fetched into the cache, its working copy
    /// here left as it is: what [`Self::catch_up`] then moves it to, quickly,
    /// so the app holds its tabs only for that.
    pub async fn fetch_head(&self, item: ItemId, branch: BranchId) -> Result<VersionId> {
        let latest = self.branch(item, branch).await?.head;
        let _heads = self.heads_for(words::FETCHING_IT).await?;
        self.gather(vec![Need::Version(item, latest)]).await?;
        Ok(latest)
    }

    async fn catch_up_as(&self, item: ItemId, branch: BranchId) -> Result<Option<PathBuf>> {
        let _heads = self.heads_for(words::BRINGING_IT_UP_TO_DATE).await?;
        let line = Follow::Branch(branch);
        let Some(head) = self.cache.head(item, line).filter(|h| h.editing) else {
            return Ok(None);
        };
        let now = self.branch(item, branch).await?;
        let mine = now.lock.is_some_and(|l| l.user.id == self.me.user.id);
        if !mine || now.head == head.version || self.work_in(&head).await? {
            return Ok(None);
        }
        self.gather(vec![Need::Version(item, now.head)]).await?;
        let held = self.held(item, now.head)?;
        self.set_head(held, line, true).await.map(Some)
    }

    /// Unlocks a branch locked here. A working copy holding work is refused
    /// ([`Error::Uncommitted`]) unless `discard`, which puts it back as its
    /// version was.
    pub async fn unlock(&self, item: ItemId, branch: BranchId, discard: bool) -> Result<()> {
        let _heads = self.heads_for(words::UNLOCKING_IT).await?;
        let line = Follow::Branch(branch);
        let head = self.cache.head(item, line).filter(|h| h.editing);
        let work = match &head {
            Some(h) => self.work_in(h).await?,
            None => false,
        };
        if work && !discard {
            return Err(Error::Uncommitted(branch));
        }
        self.call::<ReleaseLock>(&OnBranch { branch }).await?;
        if let Some(mut h) = head {
            if work {
                let held = self.held(item, h.version)?;
                self.set_head(held, line, false).await?;
            } else {
                h.editing = false;
                self.mark(h).await?;
            }
        }
        Ok(())
    }

    /// Deletes a branch nothing was started from: on the
    /// server, then its head here, a working copy too. One holding work is
    /// refused ([`Error::Uncommitted`]) unless `discard`, which lets the
    /// work go with it.
    pub async fn delete_branch(&self, item: ItemId, branch: BranchId, discard: bool) -> Result<()> {
        let _heads = self.heads_for(words::DELETING_THE_BRANCH).await?;
        let line = Follow::Branch(branch);
        let work = match self.cache.head(item, line).filter(|h| h.editing) {
            Some(h) => self.work_in(&h).await?,
            None => false,
        };
        if work && !discard {
            return Err(Error::Uncommitted(branch));
        }
        self.call::<DeleteBranch>(&OnBranch { branch }).await?;
        let cache = self.cache.clone();
        blocking(move || cache.drop_head(item, line)).await
    }

    /// Lets go of the branch locked here whose working copy stands on
    /// `version`, just released, with nothing new in it: a release never
    /// changes, so a lock on it holds nothing.
    /// Answers the branch let go; `None` when no branch locked here
    /// stands on it, or its working copy holds work (it stays locked).
    pub async fn unlock_released(
        &self,
        item: ItemId,
        version: VersionId,
    ) -> Result<Option<BranchId>> {
        let branch = self
            .call::<GetVersion>(&OnVersion { version })
            .await?
            .branch;
        let on_it = self
            .cache
            .head(item, Follow::Branch(branch))
            .is_some_and(|h| h.editing && h.version == version);
        if !on_it {
            return Ok(None);
        }
        match self.unlock(item, branch, false).await {
            Ok(()) => Ok(Some(branch)),
            Err(Error::Uncommitted(_)) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Whether the working copy of a branch locked here holds work: anything
    /// other than the version it stands on, as saved.
    pub async fn has_work(&self, item: ItemId, branch: BranchId) -> Result<bool> {
        match self.cache.head(item, Follow::Branch(branch)) {
            Some(h) if h.editing => self.work_in(&h).await,
            _ => Ok(false),
        }
    }

    /// Commits the working copy of a branch the user holds: a snapshot of it
    /// into the cache and the store, then the version on the server, with
    /// `work`'s manifest, onto that branch. A working copy with nothing new
    /// is [`Error::NothingToCommit`]; one the branch moved on past from
    /// another of the user's computers is [`Error::MovedOn`].
    pub async fn commit(&self, item: ItemId, branch: BranchId, work: Work) -> Result<Version> {
        // `heads` held while the working copy is copied, and again from
        // the server's answer on, never while the copy is sent: a commit's
        // upload of minutes held every commit and Add behind it, which gave
        // up as Busy. Nothing moves this branch's head
        // meanwhile: only the lock's holder commits, and its own version's
        // event waits for the head it makes
        let heads = self.heads_for(words::COMMITTING_IT).await?;
        let line = Follow::Branch(branch);
        let head = self
            .cache
            .head(item, line)
            .filter(|h| h.editing)
            .ok_or(Error::NotEditing(branch))?;
        let version = VersionId::new();
        let held = self
            .snapshot(item, version, &self.cache.head_file(item, line))
            .await?;
        if held.file == head.file {
            self.cache.forget(item, version)?;
            return Err(Error::NothingToCommit(branch));
        }
        drop(heads);
        let (kind, project) = {
            let it = self.call::<GetItem>(&OnItem { item }).await?;
            (it.summary.kind, it.summary.project)
        };
        let beside = work.beside();
        let mut manifest = work.manifest;
        let file = match self
            .write(
                item,
                version,
                branch,
                (Some(head.version), work.merged),
                &held,
                &mut manifest,
                beside,
                kind,
                project,
                &work.message,
            )
            .await
        {
            Ok(f) => f,
            Err(e) => {
                self.cache.forget(item, version)?;
                return Err(e);
            }
        };
        let _heads = self.heads_for(words::COMMITTING_IT).await?;
        let req = CommitTo {
            branch,
            commit: Commit {
                version,
                parent: Some(head.version),
                merged: work.merged,
                file: file.clone(),
                manifest: manifest.clone(),
                message: work.message,
                keep_lock: work.keep_lock,
            },
        };
        let v = match self
            .call::<pdm_protocol::methods::CommitVersion>(&req)
            .await
        {
            Ok(v) => v,
            // an earlier try went through and its answer was lost: the
            // branch's head is this very work
            Err(e)
                if matches!(
                    e.code(),
                    Some(ErrorCode::Conflict | ErrorCode::LockRequired)
                ) =>
            {
                let latest = self.branch(item, branch).await?.head;
                let there = self
                    .call::<GetVersion>(&OnVersion { version: latest })
                    .await?;
                if there.file != file {
                    let e = self.refused(item, version, e).await;
                    // the head moved on past this work's version: committed
                    // from another of the user's computers, as only the
                    // lock's holder commits
                    let moved = latest != head.version && e.code() == Some(ErrorCode::Conflict);
                    return Err(if moved { Error::MovedOn(branch) } else { e });
                }
                if !self.served() {
                    self.store().await?.forget(item, version)?;
                }
                let snapshot = self.cache.layout().file(item, version);
                let h = Held {
                    item,
                    version: there.id,
                    file: there.file.clone(),
                    manifest: there.manifest.clone(),
                };
                let cache = self.cache.clone();
                blocking(move || cache.take(&h, &snapshot).map(|_| ())).await?;
                self.cache.forget(item, version)?;
                there
            }
            Err(e) => return Err(self.refused(item, version, e).await),
        };
        let editing = if v.id == version {
            self.hold(item, version, file.clone(), manifest).await?;
            work.keep_lock
        } else {
            // adopted: locked as the earlier try left it
            self.branch(item, branch)
                .await?
                .lock
                .is_some_and(|l| l.user.id == self.me.user.id)
        };
        self.mark(Head {
            item,
            line,
            version: v.id,
            file: v.file.clone(),
            editing,
        })
        .await?;
        Ok(v)
    }

    /// Applies an event to the heads in the cache.
    pub(crate) async fn apply(&self, h: &Happened) {
        match &h.event {
            Event::VersionAdded {
                item,
                branch,
                version,
                ..
            } => self.moved(*item, Follow::Branch(*branch), *version).await,
            Event::Released { revisions, .. } => {
                for r in revisions.iter().filter(|r| r.level == Level::Production) {
                    self.moved(r.item, Follow::Main, r.version).await;
                }
            }
            Event::LockReleased { item, branch } => {
                let _heads = self.heads.lock().await;
                if let Err(e) = self.still_locked(*item, *branch).await {
                    log::warn!("a working copy of branch {branch} could not be looked at: {e}");
                }
            }
            // deleted (from another computer): its head here goes, any
            // work in it kept aside first
            Event::BranchDeleted { item, branch, .. } => {
                let _heads = self.heads.lock().await;
                let line = Follow::Branch(*branch);
                let gone = async {
                    if let Some(h) = self.cache.head(*item, line).filter(|h| h.editing) {
                        self.keep_work(&h, *branch, Kept::Deleted).await?;
                    }
                    let (cache, item) = (self.cache.clone(), *item);
                    blocking(move || cache.drop_head(item, line)).await
                };
                if let Err(e) = gone.await {
                    log::warn!("the head of deleted branch {branch} could not be removed: {e}");
                }
            }
            _ => {}
        }
    }

    /// After connecting: every working copy here whose branch is not locked
    /// here any more (unlocked from another computer while away).
    pub(crate) async fn reconcile(&self) {
        let _heads = self.heads.lock().await;
        let cache = self.cache.clone();
        let heads = blocking(move || Ok(cache.heads()))
            .await
            .unwrap_or_default();
        for h in heads.into_iter().filter(|h| h.editing) {
            if let Follow::Branch(b) = h.line
                && let Err(e) = self.still_locked(h.item, b).await
            {
                log::warn!("a working copy of branch {b} could not be looked at: {e}");
            }
        }
    }

    /// Every head here brought to its line's latest and told as moved, in
    /// place of the events missed while away that the server pruned.
    pub(crate) async fn refresh_heads(&self) {
        let cache = self.cache.clone();
        let heads = blocking(move || Ok(cache.heads()))
            .await
            .unwrap_or_default();
        let todo: Vec<Need> = heads
            .iter()
            .filter(|h| !h.editing)
            .map(|h| Need::Head(h.item, h.line))
            .collect();
        if todo.is_empty() {
            return;
        }
        let plan = match self.prefetch(&todo).await {
            Ok(Some(p)) => p,
            Ok(None) => return,
            Err(e) => {
                log::warn!("the heads here could not be looked at again: {e}");
                return;
            }
        };
        let _heads = self.heads.lock().await;
        for (item, line, version) in plan.heads {
            let Some(head) = self.cache.head(item, line) else {
                continue;
            };
            if head.editing || head.version == version {
                continue;
            }
            let moved = async {
                let held = self.held(item, version)?;
                self.set_head(held, line, false).await
            };
            match moved.await {
                Ok(path) => self.tell(Notice::HeadMoved {
                    item,
                    line,
                    version,
                    was: head.version,
                    path,
                }),
                Err(e) => log::warn!("the head of {item} could not move to {version}: {e}"),
            }
        }
    }

    /// A head that may have moved on: brought to `version` unless it is a
    /// working copy, which never is: one whose branch another of the user's
    /// computers committed to is said instead ([`Notice::MovedOn`]).
    async fn moved(&self, item: ItemId, line: Follow, version: VersionId) {
        let _heads = self.heads.lock().await;
        let Some(head) = self.cache.head(item, line) else {
            return;
        };
        if head.version == version {
            return;
        }
        if head.editing {
            if let Follow::Branch(branch) = line
                && let Err(e) = self.moved_on(&head, branch, version).await
            {
                log::warn!("the working copy of branch {branch} could not be looked at: {e}");
            }
            return;
        }
        let was = head.version;
        let done = async {
            self.gather(vec![Need::Version(item, version)]).await?;
            let held = self.held(item, version)?;
            self.set_head(held, line, false).await
        };
        match done.await {
            Ok(path) => self.tell(Notice::HeadMoved {
                item,
                line,
                version,
                was,
                path,
            }),
            Err(e) => log::warn!("the head of {item} could not move to {version}: {e}"),
        }
    }

    /// A working copy whose branch may not be the user's any more: its work
    /// is kept, and its head goes back to following the branch. Still
    /// theirs (from any of their computers) but moved on past it from
    /// another: said, and left as it is ([`Notice::MovedOn`]).
    async fn still_locked(&self, item: ItemId, branch: BranchId) -> Result<()> {
        let line = Follow::Branch(branch);
        let Some(head) = self.cache.head(item, line).filter(|h| h.editing) else {
            return Ok(());
        };
        let now = self.branch(item, branch).await?;
        if now
            .lock
            .as_ref()
            .is_some_and(|l| l.user.id == self.me.user.id)
        {
            if now.head != head.version {
                self.moved_on(&head, branch, now.head).await?;
            }
            return Ok(());
        }
        self.keep_work(&head, branch, Kept::Unlocked).await?;
        self.gather(vec![Need::Version(item, now.head)]).await?;
        let held = self.held(item, now.head)?;
        let path = self.set_head(held, line, false).await?;
        self.tell(Notice::HeadMoved {
            item,
            line,
            version: now.head,
            was: head.version,
            path,
        });
        Ok(())
    }

    /// Keeps a working copy's work aside, when it has any.
    async fn keep_work(&self, head: &Head, branch: BranchId, why: Kept) -> Result<()> {
        if !self.work_in(head).await? {
            return Ok(());
        }
        let (cache, h) = (self.cache.clone(), head.clone());
        let path = blocking(move || cache.keep(&h, branch)).await?;
        self.tell(Notice::WorkKept {
            item: head.item,
            branch,
            version: head.version,
            path,
            why,
        });
        Ok(())
    }

    /// The working copy here of a branch that moved on to `version` from
    /// another of the user's computers: told, never moved under what shows
    /// it. The app carries on from the new head
    /// (`Client::lock`) where nothing here would be lost by it.
    async fn moved_on(&self, head: &Head, branch: BranchId, version: VersionId) -> Result<()> {
        let work = self.work_in(head).await?;
        self.tell(Notice::MovedOn {
            item: head.item,
            branch,
            version,
            work,
        });
        Ok(())
    }

    /// Fetches what `todo` needs into the cache, and what that references:
    /// versions it names, and heads it follows; the caller holds `heads`.
    pub(crate) async fn gather(&self, todo: Vec<Need>) -> Result<()> {
        let plan = self.prefetch(&todo).await?;
        self.settle(plan, todo).await
    }

    /// [`Self::prefetch`] until `stop` is said: the
    /// download is dropped where it stands, off the list of transfers and
    /// with nothing taken into the cache but the files already whole (and,
    /// of a served store, the pieces the next fetch goes on from), and this
    /// is [`Error::Stopped`]. Another open that needs one of its files
    /// fetches it itself.
    ///
    /// Only the download stops, never what comes after it: a head moves on
    /// a thread that goes on when dropped, and `heads` would be let go with
    /// the head still being written, under a lock taken meanwhile.
    pub(crate) async fn prefetch_until(&self, todo: &[Need], stop: &Stop) -> Result<Option<Plan>> {
        tokio::select! {
            biased;
            () = stop.stopped() => Err(Error::Stopped),
            plan = self.prefetch(todo) => plan,
        }
    }

    /// Everything `todo` reaches, asked of the server at once and fetched
    /// into the cache across [`STREAMS`] at a time, without `heads` held:
    /// the heads to move once it is. None when the
    /// server cannot be asked now (away, or a server without
    /// `versions.closure`): [`Self::walk`] then does it as before, from
    /// what the cache holds.
    pub(crate) async fn prefetch(&self, todo: &[Need]) -> Result<Option<Plan>> {
        let cache = self.cache.clone();
        let mine = blocking(move || Ok(cache.heads())).await?;
        // working copies here: the server does not move them, and what
        // follows them reaches the version they stand on
        let editing: HashMap<(ItemId, Follow), VersionId> = mine
            .iter()
            .filter(|h| h.editing)
            .map(|h| ((h.item, h.line), h.version))
            .collect();
        let mut ask = ClosureAsk::default();
        for need in todo {
            match *need {
                Need::Version(_, v) => ask.versions.push(v),
                Need::Head(item, line) => match editing.get(&(item, line)) {
                    Some(v) => ask.versions.push(*v),
                    None => ask.lines.push(LineOf { item, line }),
                },
            }
        }
        ask.pinned = editing
            .iter()
            .map(|(&(item, line), &v)| LineHead {
                item,
                line,
                version: Some(v),
            })
            .collect();
        let closure = match self.call::<GetClosure>(&ask).await {
            Ok(c) => c,
            Err(Error::Offline(_) | Error::Timeout(_)) => return Ok(None),
            Err(e) if e.code() == Some(ErrorCode::NoMethod) => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut heads = Vec::new();
        for h in closure.heads {
            if editing.contains_key(&(h.item, h.line)) {
                continue;
            }
            match (h.version, h.line) {
                (Some(v), _) => heads.push((h.item, h.line, v)),
                (None, Follow::Main) => return Err(Error::NoMain(h.item)),
                (None, Follow::Branch(b)) => {
                    return Err(Error::Protocol(
                        words::item_has_no_branch_b(&b, &h.item).to_string(),
                    ));
                }
            }
        }
        let versions = closure.versions;
        self.fetch_all(versions.clone()).await?;
        self.fetch_baked(&versions).await;
        Ok(Some(Plan { heads }))
    }

    /// Every version the cache lacks of `versions`, fetched [`STREAMS`] at a
    /// time as one transfer the app can watch: its size known from the
    /// start.
    pub(crate) async fn fetch_all(&self, versions: Vec<pdm_protocol::Version>) -> Result<()> {
        let cache = self.cache.clone();
        let wanted: Vec<pdm_protocol::Version> = blocking(move || {
            Ok(versions
                .into_iter()
                .filter(|v| cache.held(v.item, v.id).is_none())
                .collect())
        })
        .await?;
        if wanted.is_empty() {
            return Ok(());
        }
        // a served store: every file's URL, and its pieces, asked at once
        let mut urls: HashMap<VersionId, FileUrl> = HashMap::new();
        if self.served() {
            for batch in wanted.chunks(URLS_MAX) {
                let ask = UrlsAsk {
                    files: batch
                        .iter()
                        .map(|v| FileAt {
                            version: v.id,
                            name: crate::layout::FILE.to_owned(),
                        })
                        .collect(),
                };
                for u in self.call::<StoreUrls>(&ask).await? {
                    urls.insert(u.version, u);
                }
            }
        }
        let pieces = |v: &pdm_protocol::Version| {
            urls.get(&v.id)
                .and_then(|u| u.chunks.as_ref())
                .filter(|_| v.file.size > crate::served::RANGED_FROM)
                .map_or(0, |c| c.sha256.len())
        };
        let transfer = self.board.begin(
            Direction::Down,
            wanted
                .iter()
                .map(|v| Planned {
                    item: v.item,
                    version: v.id,
                    title: v.manifest.title.clone(),
                    name: String::new(),
                    size: v.file.size,
                    pieces: pieces(v),
                })
                .collect(),
        );
        let _unended = transfer.unended();
        let results: Vec<Result<Held>> = futures::stream::iter(wanted.into_iter().enumerate())
            .map(|(i, v)| {
                let url = urls.remove(&v.id);
                let held = Held {
                    item: v.item,
                    version: v.id,
                    file: v.file,
                    manifest: v.manifest,
                };
                self.take_in(held, Some((transfer.clone(), i)), url)
            })
            .buffer_unordered(STREAMS)
            .collect()
            .await;
        let failed = results
            .iter()
            .find_map(|r| r.as_ref().err())
            .map(|e| e.to_string());
        transfer.end(failed);
        results.into_iter().collect::<Result<Vec<_>>>().map(|_| ())
    }

    /// Moves the heads `plan` found, or walks `todo` as before where there
    /// is none; the caller holds `heads`. A plan whose versions went from
    /// the cache meanwhile is walked again.
    pub(crate) async fn settle(&self, plan: Option<Plan>, todo: Vec<Need>) -> Result<()> {
        match plan {
            Some(p) => match self.install(p).await {
                Ok(()) => Ok(()),
                Err(Error::Protocol(_)) => self.walk(todo).await,
                Err(e) => Err(e),
            },
            None => self.walk(todo).await,
        }
    }

    /// The heads a plan found, each moved unless it is a working copy here
    /// or there already; the helper leaves the app's heads as they are.
    async fn install(&self, plan: Plan) -> Result<()> {
        if self.cache.shared() {
            return Ok(());
        }
        for (item, line, version) in plan.heads {
            if self
                .cache
                .head(item, line)
                .is_some_and(|h| h.editing || h.version == version)
            {
                continue;
            }
            let held = self.held(item, version)?;
            self.set_head(held, line, false).await?;
        }
        Ok(())
    }

    /// What `todo` needs, one version at a time from what the cache holds
    /// and the server says: away from the server, or with one from before
    /// `versions.closure`.
    async fn walk(&self, mut todo: Vec<Need>) -> Result<()> {
        let mut seen = HashSet::new();
        while let Some(need) = todo.pop() {
            if !seen.insert(need) {
                continue;
            }
            let held = match need {
                Need::Version(i, v) => self.held_or_fetch(i, v).await?,
                Need::Head(i, line) => self.refresh_head(i, line).await?,
            };
            for r in &held.manifest.references {
                todo.push(Need::Version(r.item, r.version));
                if let Some(f) = r.follows {
                    todo.push(Need::Head(r.item, f));
                }
            }
        }
        Ok(())
    }

    /// Brings a head to main's or the branch's latest, unless it is a
    /// working copy here; answers what it stands on. Away from the server,
    /// the head the cache has stays as it was.
    async fn refresh_head(&self, item: ItemId, line: Follow) -> Result<Held> {
        if let Some(h) = self.cache.head(item, line)
            && h.editing
        {
            return self.held_or_fetch(item, h.version).await;
        }
        let it = match self.call::<GetItem>(&OnItem { item }).await {
            Ok(it) => it,
            // away from the server, or it did not answer: the head as it
            // was last heard
            Err(e @ (Error::Offline(_) | Error::Timeout(_))) => match self.cache.head(item, line) {
                Some(h) => return self.held_or_fetch(item, h.version).await,
                None => return Err(e),
            },
            Err(e) => return Err(e),
        };
        let version = match line {
            Follow::Main => it.summary.main.ok_or(Error::NoMain(item))?.version,
            Follow::Branch(b) => {
                it.branches
                    .iter()
                    .find(|x| x.id == b)
                    .ok_or_else(|| {
                        Error::Protocol(words::item_has_no_branch_b(&b, &item).to_string())
                    })?
                    .head
            }
        };
        let held = self.held_or_fetch(item, version).await?;
        // the helper leaves the app's heads as they are: what moved on
        // since a release is said by its output
        if !self.cache.shared() && self.cache.head(item, line).map(|h| h.version) != Some(version) {
            self.set_head(held.clone(), line, false).await?;
        }
        Ok(held)
    }

    pub(crate) async fn held_or_fetch(&self, item: ItemId, version: VersionId) -> Result<Held> {
        match self.cache.held(item, version) {
            Some(h) => Ok(h),
            None => self.fetch(item, version).await,
        }
    }

    fn held(&self, item: ItemId, version: VersionId) -> Result<Held> {
        self.cache.held(item, version).ok_or_else(|| {
            Error::Protocol(words::version_version_is_not_in_the(&version).to_string())
        })
    }

    async fn branch(&self, item: ItemId, branch: BranchId) -> Result<Branch> {
        self.call::<GetItem>(&OnItem { item })
            .await?
            .branches
            .into_iter()
            .find(|b| b.id == branch)
            .ok_or_else(|| {
                Error::Protocol(words::item_has_no_branch_branch(&branch, &item).to_string())
            })
    }

    async fn set_head(&self, held: Held, line: Follow, editing: bool) -> Result<PathBuf> {
        let cache = self.cache.clone();
        blocking(move || cache.set_head(&held, line, editing)).await
    }

    async fn mark(&self, head: Head) -> Result<()> {
        let cache = self.cache.clone();
        blocking(move || cache.mark(&head)).await
    }

    async fn work_in(&self, head: &Head) -> Result<bool> {
        let (cache, h) = (self.cache.clone(), head.clone());
        blocking(move || cache.has_work(&h)).await
    }

    /// Copies `src` into the cache as `version`'s file (not held yet): what
    /// is committed, whatever the app saves meanwhile. Its hash is the
    /// returned `file`.
    async fn snapshot(&self, item: ItemId, version: VersionId, src: &Path) -> Result<Held> {
        // named for its engine's files as `src` is
        let dst = self.cache.layout().file_from(item, version, src);
        let src = src.to_path_buf();
        let file = blocking(move || {
            let (files::Copied::Done(r) | files::Copied::Differs(r)) =
                files::copy(&src, &dst, None).map_err(Error::io(
                    words::src_cannot_be_read(&src.display()).to_string(),
                ))?;
            Ok(r)
        })
        .await?;
        Ok(Held {
            item,
            version,
            file,
            manifest: Manifest::default(),
        })
    }

    /// Writes a snapshot, what is kept beside it (thumbnail, picture,
    /// features) and its record into the store; answers the file's hash,
    /// `manifest` given what was kept.
    #[allow(clippy::too_many_arguments)]
    async fn write(
        &self,
        item: ItemId,
        version: VersionId,
        branch: BranchId,
        (parent, merged): (Option<VersionId>, Option<VersionId>),
        snapshot: &Held,
        manifest: &mut Manifest,
        beside: Vec<(&'static str, PathBuf)>,
        kind: ItemKind,
        project: ProjectId,
        message: &str,
    ) -> Result<FileRef> {
        if self.served() {
            return self
                .write_served(item, version, snapshot, manifest, beside, project)
                .await;
        }
        let store = self.store().await?;
        let src = self.cache.layout().file(item, version);
        let s = store.clone();
        let (file, kept) = blocking(move || {
            let file = s.put(item, version, &src)?;
            let kept = beside
                .into_iter()
                .map(|(name, p)| Ok((name, s.put_as(item, version, name, &p)?)))
                .collect::<Result<Vec<_>>>()?;
            Ok((file, kept))
        })
        .await?;
        if file != snapshot.file {
            return Err(Error::BadFile {
                item,
                version,
                path: store.layout().file(item, version),
            });
        }
        for (name, f) in kept {
            match name {
                THUMBNAIL => manifest.thumbnail = Some(f),
                PICTURE => manifest.picture = Some(f),
                _ => manifest.features = Some(f),
            }
        }
        let record = Record {
            item,
            project,
            kind,
            version,
            branch,
            parent,
            merged,
            file: file.clone(),
            manifest: manifest.clone(),
            message: message.to_string(),
            by: self.me.user.id,
            device: self.me.device.id,
        };
        blocking(move || store.put_record(&record)).await?;
        Ok(file)
    }

    /// A snapshot and what is kept beside it sent to a served store before
    /// its commit: in parts for a big file, its
    /// pieces' hashes with it; the server writes its record at the commit.
    async fn write_served(
        &self,
        item: ItemId,
        version: VersionId,
        snapshot: &Held,
        manifest: &mut Manifest,
        beside: Vec<(&'static str, PathBuf)>,
        project: ProjectId,
    ) -> Result<FileRef> {
        let src = self.cache.layout().file(item, version);
        let name = crate::layout::file_name_for(&src).to_owned();
        let (from, others) = (src.clone(), beside.clone());
        let (chunks, kept) = blocking(move || {
            let chunks = crate::served::chunks_of(&from).map_err(Error::io(
                words::from_cannot_be_read(&from.display()).to_string(),
            ))?;
            let kept = others
                .iter()
                .map(|(n, p)| {
                    Ok((
                        *n,
                        files::hash(p).map_err(Error::io(
                            words::p_cannot_be_read(&p.display()).to_string(),
                        ))?,
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            Ok((chunks, kept))
        })
        .await?;
        let mut up = vec![UploadFile {
            name: name.clone(),
            file: snapshot.file.clone(),
            chunks,
        }];
        let mut paths = vec![(name, src)];
        for ((n, f), (_, p)) in kept.iter().zip(&beside) {
            up.push(UploadFile {
                name: (*n).to_owned(),
                file: f.clone(),
                chunks: None,
            });
            paths.push(((*n).to_owned(), p.clone()));
        }
        let title = manifest.title.clone();
        self.send_upload(
            UploadAsk {
                project,
                item,
                version,
                purpose: UploadPurpose::Commit,
                files: up,
            },
            paths,
            &title,
        )
        .await?;
        for (n, f) in kept {
            match n {
                THUMBNAIL => manifest.thumbnail = Some(f),
                PICTURE => manifest.picture = Some(f),
                _ => manifest.features = Some(f),
            }
        }
        Ok(snapshot.file.clone())
    }

    /// Files sent to a served store as one transfer the app can watch:
    /// `store.upload`, each part PUT, `store.uploaded`.
    pub(crate) async fn send_upload(
        &self,
        ask: UploadAsk,
        paths: Vec<(String, PathBuf)>,
        title: &str,
    ) -> Result<()> {
        let sizes: HashMap<String, u64> = ask
            .files
            .iter()
            .map(|f| (f.name.clone(), f.file.size))
            .collect();
        let upload = self.call::<StoreUpload>(&ask).await?;
        let transfer = self.board.begin(
            Direction::Up,
            upload
                .files
                .iter()
                .map(|t| Planned {
                    item: ask.item,
                    version: ask.version,
                    title: title.to_owned(),
                    name: t.name.clone(),
                    size: sizes.get(&t.name).copied().unwrap_or(0),
                    pieces: if t.parts.len() > 1 { t.parts.len() } else { 0 },
                })
                .collect(),
        );
        let done =
            match crate::served::send(&self.http, &upload, &paths, Some(transfer.clone())).await {
                Ok(files) => self
                    .call::<StoreUploaded>(&Uploaded {
                        upload: upload.id,
                        files,
                    })
                    .await
                    .map(|_| ()),
                Err(e) => Err(e),
            };
        transfer.end(done.as_ref().err().map(|e| e.to_string()));
        done
    }

    /// Marks a snapshot held: committed.
    async fn hold(
        &self,
        item: ItemId,
        version: VersionId,
        file: FileRef,
        manifest: Manifest,
    ) -> Result<Held> {
        let held = Held {
            item,
            version,
            file,
            manifest,
        };
        let (cache, h) = (self.cache.clone(), held.clone());
        blocking(move || cache.hold(&h)).await?;
        Ok(held)
    }

    /// A commit the server refused: what was written for it goes, unless
    /// the answer was lost (it may have gone through; a sweep removes it if
    /// not).
    async fn refused(&self, item: ItemId, version: VersionId, e: Error) -> Error {
        // unanswered: the server may have it, so what it would read stays
        if matches!(e, Error::Offline(_) | Error::Timeout(_)) {
            return e;
        }
        // a served store's upload is let go by the server's sweep
        if !self.served()
            && let Ok(store) = self.store().await
            && let Err(f) = store.forget(item, version)
        {
            log::warn!("{f}");
        }
        if let Err(f) = self.cache.forget(item, version) {
            log::warn!("{f}");
        }
        e
    }
}
