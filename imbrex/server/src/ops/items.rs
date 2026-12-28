//! Items, their branches and versions, locks, commit and where-used.
//!
//!
//! A version is committed onto the branch whose lock this computer holds,
//! and only there, so a commit never conflicts. A branch is started from any
//! version, locked to whoever starts it, and is nobody's after: whoever
//! locks it carries on. A lock is never broken; others ask its holder, or
//! wait to be told it is unlocked. No branch is main: an item's main is its
//! Production releases (`ops::lifecycle`).
//!
//! A commit, a branch started and a new item are each one transaction: the
//! branch's row is held, the lock and the head checked, the version and
//! what it references written (write-once), the head moved on, the events
//! written. A version's number is its item's next, taken while the item's
//! row is held.

use crate::AppState;
use crate::auth::{self, Caller};
use crate::db::{hex, ms, sha256_from_hex};
use crate::error::{Failure, Result};
use pdm_protocol::methods::{
    Ask, Done, ItemIds, ItemQuery, LIST_PAGE, OnBranch, OnItem, OnVersion, Uids,
};
use pdm_protocol::{
    Branch, BranchId, ByUid, Commit, CommitTo, DeviceId, DeviceRef, ErrorCode, Event, FileRef,
    Follow, Item, ItemId, ItemKind, ItemSummary, Level, Lock, Manifest, NewBranch, NewItem,
    ProjectId, RefKind, Reference, ReleaseId, Revision, Role, Use, UserId, UserRef, Version,
    VersionId,
};
use serde_json::json;
use sqlx::PgConnection;
use sqlx::types::Json as Jsonb;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// What an item's Production releases are called; no branch is.
const MAIN: &str = "main";

// ------------------------------------------------------------------ methods

/// A new item, its first branch and that branch's first version, whose file
/// is in the store already. With `keep_lock` the branch stays locked to the
/// caller on this computer.
pub async fn add(s: &AppState, caller: &Caller, req: NewItem) -> Result<Item> {
    let mut tx = s.pool.begin().await?;
    let role = auth::role(&mut tx, caller, req.project).await?;
    auth::need(role, Role::Editor, "add items")?;
    let name = branch_name(&req.branch_name)?;
    if req.first.parent.is_some() {
        return Err(Failure::invalid(
            "The first version of an item cannot have an earlier version",
        ));
    }
    if let Some(from) = req.copied_from {
        let of: Option<Uuid> = sqlx::query_scalar("select item_id from versions where id = $1")
            .bind(from.0)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(of) = of else {
            return Err(Failure::invalid(
                "That version does not exist, so it cannot be copied",
            ));
        };
        item_ctx(&mut tx, caller, ItemId(of)).await?;
    }
    let sha = check(&mut tx, caller, req.id, req.kind, &req.first).await?;
    // a document that is an item already
    if let Some(uid) = &req.uid {
        refuse_known(&mut tx, caller, uid, req.kind).await?;
    }
    // a part number of its own, for it and each of its configurations, and none another item holds
    crate::ops::part_numbers::refuse_unnumbered(&req.first.manifest)?;
    crate::ops::part_numbers::refuse_held(&mut tx, caller.org.0, req.id, &req.first.manifest)
        .await?;
    sqlx::query("insert into items (id, project_id, kind, created_by) values ($1, $2, $3, $4)")
        .bind(req.id.0)
        .bind(req.project.0)
        .bind(req.kind.as_str())
        .bind(caller.user.0)
        .execute(&mut *tx)
        .await?;
    sqlx::query("insert into branches (id, item_id, name, created_by) values ($1, $2, $3, $4)")
        .bind(req.branch.0)
        .bind(req.id.0)
        .bind(&name)
        .bind(caller.user.0)
        .execute(&mut *tx)
        .await?;
    let v = insert_version(
        &mut tx,
        caller,
        NewVersion {
            id: req.first.version,
            item: req.id,
            branch: req.branch,
            parent: None,
            merged: None,
            sha,
            size: req.first.file.size,
            manifest: &req.first.manifest,
            message: &req.first.message,
            copied_from: req.copied_from,
        },
    )
    .await?;
    move_head(&mut tx, req.branch, v.id).await?;
    // the document it is, and the version its file became
    if let Some(uid) = &req.uid {
        sqlx::query(
            "insert into item_uids (org_id, uid, item_id, version_id) values ($1, $2, $3, $4)",
        )
        .bind(caller.org.0)
        .bind(uid)
        .bind(req.id.0)
        .bind(v.id.0)
        .execute(&mut *tx)
        .await?;
    }
    // a served store: its files into place before the version is
    crate::ops::store::place_commit(
        s,
        &mut tx,
        caller,
        req.id,
        req.first.version,
        &files_of(&req.first),
        record(
            req.id,
            req.project,
            req.kind.as_str(),
            req.branch,
            None,
            &req.first,
            caller,
        ),
    )
    .await?;
    if req.first.keep_lock {
        lock(&mut tx, caller, req.branch).await?;
    }
    caller
        .audit(
            &mut tx,
            "item.add",
            req.id.0,
            json!({"kind": req.kind, "version": v.id, "copied_from": req.copied_from}),
        )
        .await?;
    let item = load_item(&mut tx, caller, req.id).await?;
    caller
        .emit(
            &mut tx,
            Some(req.project),
            Event::ItemAdded {
                item: item.summary.clone(),
            },
        )
        .await?;
    for lock in &item.summary.locks {
        caller
            .emit(
                &mut tx,
                Some(req.project),
                Event::LockTaken {
                    item: req.id,
                    lock: lock.clone(),
                },
            )
            .await?;
    }
    tx.commit().await?;
    Ok(item)
}

/// Refuses an Add of the document `uid` where it is an item already: its file a copy of the item's, made in a file browser
/// or put back from where the item's Add moved it. Says which item where the
/// caller may see it.
async fn refuse_known(
    c: &mut PgConnection,
    caller: &Caller,
    uid: &str,
    kind: ItemKind,
) -> Result<()> {
    // the document's turn: of two Adds of it at once, the second waits
    // for the first and is refused as a copy, never failing on the key as
    // both insert it
    sqlx::query("select pg_advisory_xact_lock(hashtext('pdm_item_uids'), hashtext($1))")
        .bind(format!("{}:{uid}", caller.org.0))
        .execute(&mut *c)
        .await?;
    let known: Option<Uuid> =
        sqlx::query_scalar("select item_id from item_uids where org_id = $1 and uid = $2")
            .bind(caller.org.0)
            .bind(uid)
            .fetch_optional(&mut *c)
            .await?;
    let Some(item) = known else {
        return Ok(());
    };
    let pdm = cad_brand::PDM;
    let kind = kind.as_str();
    let title: Option<String> = sqlx::query_scalar(
        "select ic.title from items i
           join projects p on p.id = i.project_id
           join item_current ic on ic.item_id = i.id
          where i.id = $1 and p.org_id = $2
            and ($3 or exists (select 1 from memberships m
                                where m.project_id = p.id and m.user_id = $4))",
    )
    .bind(item)
    .bind(caller.org.0)
    .bind(caller.admin)
    .bind(caller.user.0)
    .fetch_optional(&mut *c)
    .await?;
    Err(Failure::conflict(match title {
        Some(t) => format!(
            "This file is a copy of {t}, which is in {pdm}. Open {t} from {pdm}, or use Save As to make it a new {kind}."
        ),
        None => format!(
            "This file is a copy of an item in {pdm}, in a project you are not in. Use Save As to make it a new {kind}."
        ),
    }))
}

/// The items documents' uids are, with the version each
/// one's file became: those the caller may see, unknown and hidden ones left
/// out, as [`summaries`].
pub async fn by_uid(s: &AppState, caller: &Caller, p: Uids) -> Result<Vec<ByUid>> {
    if p.uids.len() > LIST_PAGE {
        return Err(Failure::invalid(format!(
            "You can ask for at most {LIST_PAGE} documents at a time"
        )));
    }
    let rows: Vec<(String, Uuid, Uuid)> = {
        let mut c = s.pool.acquire().await?;
        sqlx::query_as(
            "select uid, item_id, version_id from item_uids
              where org_id = $1 and uid = any($2)",
        )
        .bind(caller.org.0)
        .bind(&p.uids)
        .fetch_all(&mut *c)
        .await?
    };
    let items = summaries(
        s,
        caller,
        ItemIds {
            items: rows.iter().map(|(_, i, _)| ItemId(*i)).collect(),
        },
    )
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(uid, item, version)| {
            let item = items.iter().find(|s| s.id.0 == item)?.clone();
            Some(ByUid {
                uid,
                item,
                version: VersionId(version),
            })
        })
        .collect())
}

/// Items by id, as a list shows them: those the caller may see (an org
/// admin: any of the org's; else those of projects they are in), unknown
/// or hidden ones left out. What a bookmark or a bill shows, without every
/// project's list.
pub async fn summaries(s: &AppState, caller: &Caller, p: ItemIds) -> Result<Vec<ItemSummary>> {
    if p.items.len() > LIST_PAGE {
        return Err(Failure::invalid(format!(
            "You can ask for at most {LIST_PAGE} items at a time"
        )));
    }
    let mut c = s.pool.acquire().await?;
    let ids: Vec<Uuid> = p.items.iter().map(|i| i.0).collect();
    let rows: Vec<SummaryRow> = sqlx::query_as(&format!(
        "{} join (select distinct id from unnest($1::uuid[]) as want (id)) want
              on want.id = i.id
          where p.org_id = $2
            and ($3 or exists (select 1 from memberships m
                                where m.project_id = p.id and m.user_id = $4))
          order by lower(v.title), i.id",
        summary_select()
    ))
    .bind(&ids)
    .bind(caller.org.0)
    .bind(caller.admin)
    .bind(caller.user.0)
    .fetch_all(&mut *c)
    .await?;
    let found: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let mut locks = locks_of(&mut c, &found).await?;
    rows.into_iter()
        .map(|r| {
            let l = locks.remove(&r.id).unwrap_or_default();
            summary(r, l)
        })
        .collect()
}

pub async fn get(s: &AppState, caller: &Caller, p: OnItem) -> Result<Item> {
    let mut c = s.pool.acquire().await?;
    item_ctx(&mut c, caller, p.item).await?;
    load_item(&mut c, caller, p.item).await
}

/// A project's items, as their mains say; with `q`, those whose title, part
/// number or a property's value match it, closest first. [`LIST_PAGE`] at a
/// time from `offset`, in an order that holds from one page to the next.
pub async fn list(s: &AppState, caller: &Caller, p: ItemQuery) -> Result<Vec<ItemSummary>> {
    let mut c = s.pool.acquire().await?;
    auth::role(&mut c, caller, p.project).await?;
    let q =
        p.q.as_deref()
            .map(str::trim)
            .filter(|q| !q.is_empty())
            .map(str::to_string);
    let pattern = q.as_deref().map(|q| format!("%{}%", escape_like(q)));
    let rows: Vec<SummaryRow> = sqlx::query_as(&format!(
        "{} where i.project_id = $1 and p.org_id = $5
            and ($2::text is null or i.kind = $2)
            and ($3::text is null
                 or v.title ilike $4 or v.part_number ilike $4 or v.title % $3
                 or exists (select 1 from jsonb_each_text(v.properties) pv
                             where pv.value ilike $4))
          order by case when $3::text is null then 0
                        else greatest(similarity(v.title, $3),
                                      similarity(coalesce(v.part_number, ''), $3)) end desc,
                   lower(v.title), i.id
          limit $6 offset $7",
        summary_select()
    ))
    .bind(p.project.0)
    .bind(p.kind.map(ItemKind::as_str))
    .bind(&q)
    .bind(&pattern)
    .bind(caller.org.0)
    .bind(LIST_PAGE as i64)
    .bind(i64::from(p.offset))
    .fetch_all(&mut *c)
    .await?;
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let mut locks = locks_of(&mut c, &ids).await?;
    rows.into_iter()
        .map(|r| {
            let l = locks.remove(&r.id).unwrap_or_default();
            summary(r, l)
        })
        .collect()
}

/// Every version of an item, on all its branches, in the order committed.
pub async fn versions(s: &AppState, caller: &Caller, p: OnItem) -> Result<Vec<Version>> {
    let mut c = s.pool.acquire().await?;
    item_ctx(&mut c, caller, p.item).await?;
    let rows: Vec<VersionRow> = sqlx::query_as(&format!(
        "{} where v.item_id = $1 and {LIVE} order by v.number",
        version_select()
    ))
    .bind(p.item.0)
    .fetch_all(&mut *c)
    .await?;
    let mut versions: Vec<Version> = rows.into_iter().map(VersionRow::into_version).collect();
    crate::ops::lifecycle::attach(&mut c, &mut versions).await?;
    Ok(versions)
}

pub async fn version(s: &AppState, caller: &Caller, p: OnVersion) -> Result<Version> {
    let mut c = s.pool.acquire().await?;
    let item: Option<Uuid> = sqlx::query_scalar("select item_id from versions where id = $1")
        .bind(p.version.0)
        .fetch_optional(&mut *c)
        .await?;
    let Some(item) = item else {
        return Err(Failure::not_found("That version does not exist"));
    };
    item_ctx(&mut c, caller, ItemId(item)).await?;
    load_version(&mut c, p.version).await
}

/// Everything an open reaches: a query per level of
/// references, not per version, so an assembly of hundreds of parts is a
/// handful of round trips to Postgres and one to the app. Each item reached
/// is checked as `versions.get` checks it; followed lines come to their
/// heads as they are now, or to the version the caller pins them at.
pub async fn closure(
    s: &AppState,
    caller: &Caller,
    p: pdm_protocol::methods::ClosureAsk,
) -> Result<pdm_protocol::methods::Closure> {
    use pdm_protocol::methods::{CLOSURE_MAX, Closure, LineHead, LineOf};
    let mut c = s.pool.acquire().await?;
    let pinned: HashMap<LineOf, VersionId> = p
        .pinned
        .iter()
        .filter_map(|h| {
            h.version.map(|v| {
                (
                    LineOf {
                        item: h.item,
                        line: h.line,
                    },
                    v,
                )
            })
        })
        .collect();
    let mut seen: HashSet<VersionId> = HashSet::new();
    let mut lines_seen: HashSet<LineOf> = HashSet::new();
    let mut allowed: HashSet<Uuid> = HashSet::new();
    let mut out: Vec<Version> = Vec::new();
    let mut heads: Vec<LineHead> = Vec::new();
    let mut frontier: Vec<VersionId> = p.versions.clone();
    let mut lines: Vec<LineOf> = p.lines.clone();
    while !frontier.is_empty() || !lines.is_empty() {
        // the lines met at this level, to their heads in one query each kind
        let new_lines: Vec<LineOf> = lines.drain(..).filter(|l| lines_seen.insert(*l)).collect();
        for (line, version) in line_heads(&mut c, caller, &new_lines, &pinned).await? {
            heads.push(LineHead {
                item: line.item,
                line: line.line,
                version,
            });
            if let Some(v) = version {
                frontier.push(v);
            }
        }
        let ids: Vec<Uuid> = frontier
            .drain(..)
            .filter(|v| seen.insert(*v))
            .map(|v| v.0)
            .collect();
        if ids.is_empty() {
            continue;
        }
        if seen.len() > CLOSURE_MAX {
            return Err(Failure::invalid(format!(
                "This uses more than {CLOSURE_MAX} versions, too many to open at once"
            )));
        }
        let rows: Vec<VersionRow> =
            sqlx::query_as(&format!("{} where v.id = any($1)", version_select()))
                .bind(&ids)
                .fetch_all(&mut *c)
                .await?;
        if rows.len() != ids.len() {
            return Err(Failure::not_found("That version does not exist"));
        }
        let level: Vec<Version> = rows.into_iter().map(VersionRow::into_version).collect();
        // every item reached is one the caller may see, as `versions.get`
        // checks it: a query for the level's new items, a role per project
        let new_items: Vec<ItemId> = level
            .iter()
            .map(|v| v.item)
            .filter(|i| !allowed.contains(&i.0))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        for item in new_items {
            item_ctx(&mut c, caller, item).await?;
            allowed.insert(item.0);
        }
        for v in &level {
            for r in &v.manifest.references {
                frontier.push(r.version);
                if let Some(line) = r.follows {
                    lines.push(LineOf { item: r.item, line });
                }
            }
        }
        out.extend(level);
    }
    crate::ops::lifecycle::attach(&mut c, &mut out).await?;
    Ok(Closure {
        versions: out,
        heads,
    })
}

/// Each line's head now (main: the latest Production release; a branch:
/// its latest commit), or the version the caller pins it at; none where
/// main has no release yet or the branch is gone.
async fn line_heads(
    c: &mut PgConnection,
    caller: &Caller,
    lines: &[pdm_protocol::methods::LineOf],
    pinned: &HashMap<pdm_protocol::methods::LineOf, VersionId>,
) -> Result<Vec<(pdm_protocol::methods::LineOf, Option<VersionId>)>> {
    let mut out = Vec::with_capacity(lines.len());
    let mut mains: Vec<Uuid> = Vec::new();
    let mut branches: Vec<Uuid> = Vec::new();
    for l in lines {
        if let Some(v) = pinned.get(l) {
            out.push((*l, Some(*v)));
            continue;
        }
        match l.line {
            Follow::Main => mains.push(l.item.0),
            Follow::Branch(b) => branches.push(b.0),
        }
    }
    let main_of: HashMap<Uuid, Option<Uuid>> = if mains.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_as::<_, (Uuid, Option<Uuid>)>(
            "select ic.item_id, ic.main_version from item_current ic
               join items i on i.id = ic.item_id join projects p on p.id = i.project_id
              where ic.item_id = any($1) and p.org_id = $2",
        )
        .bind(&mains)
        .bind(caller.org.0)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .collect()
    };
    let head_of: HashMap<Uuid, Uuid> = if branches.is_empty() {
        HashMap::new()
    } else {
        sqlx::query_as::<_, (Uuid, Uuid)>(
            "select b.id, b.head_id from branches b
               join items i on i.id = b.item_id join projects p on p.id = i.project_id
              where b.id = any($1) and b.deleted_at is null and p.org_id = $2",
        )
        .bind(&branches)
        .bind(caller.org.0)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .collect()
    };
    for l in lines.iter().filter(|l| !pinned.contains_key(l)) {
        let v = match l.line {
            Follow::Main => main_of.get(&l.item.0).copied().flatten(),
            Follow::Branch(b) => head_of.get(&b.0).copied(),
        };
        out.push((*l, v.map(VersionId)));
    }
    Ok(out)
}

/// A branch started from one of the item's versions, locked to the caller
/// on this computer: what locking a version does. Its head is that version
/// until it has its own.
pub async fn start_branch(s: &AppState, caller: &Caller, req: NewBranch) -> Result<Branch> {
    let mut tx = s.pool.begin().await?;
    let ctx = item_ctx(&mut tx, caller, req.item).await?;
    auth::need(ctx.role, Role::Editor, "lock this item")?;
    let name = branch_name(&req.name)?;
    // its branch's row shared: a delete of it waits, or is seen
    let deleted: Option<bool> = sqlx::query_scalar(
        "select b.deleted_at is not null from versions v join branches b on b.id = v.branch_id
          where v.id = $1 and v.item_id = $2 for share of b",
    )
    .bind(req.from.0)
    .bind(req.item.0)
    .fetch_optional(&mut *tx)
    .await?;
    match deleted {
        None => return Err(Failure::invalid("That version belongs to another item")),
        Some(true) => return Err(Failure::not_found("That version's branch was deleted")),
        Some(false) => {}
    }
    sqlx::query(
        "insert into branches (id, item_id, name, from_version, head_id, created_by)
         values ($1, $2, $3, $4, $4, $5)",
    )
    .bind(req.id.0)
    .bind(req.item.0)
    .bind(&name)
    .bind(req.from.0)
    .bind(caller.user.0)
    .execute(&mut *tx)
    .await
    .map_err(|e| match Failure::from(e) {
        f if f.code == ErrorCode::Conflict => {
            Failure::conflict("This item already has a branch with that name")
        }
        f => f,
    })?;
    lock(&mut tx, caller, req.id).await?;
    caller
        .audit(
            &mut tx,
            "branch.start",
            req.id.0,
            json!({"item": req.item, "name": name, "from": req.from}),
        )
        .await?;
    let branch = load_branch(&mut tx, req.id).await?;
    let lock = branch
        .lock
        .clone()
        .ok_or_else(|| Failure::internal("The new branch could not be locked"))?;
    caller
        .emit(
            &mut tx,
            Some(ctx.project),
            Event::BranchAdded {
                branch: branch.clone(),
            },
        )
        .await?;
    caller
        .emit(
            &mut tx,
            Some(ctx.project),
            Event::LockTaken {
                item: req.item,
                lock,
            },
        )
        .await?;
    tx.commit().await?;
    Ok(branch)
}

/// Deletes a branch nothing was started from, as git deletes one: its row kept, marked deleted, and its versions
/// with it (write-once, their files untouched in the store), so history
/// and the audit stay; no list shows them after. Refused while it is the
/// item's only branch, a branch was started from one of its versions,
/// one of them was released, waits for review or is used by another
/// item, or someone else holds its lock. The caller's lock here goes
/// with it.
pub async fn delete_branch(s: &AppState, caller: &Caller, p: OnBranch) -> Result<Done> {
    let mut tx = s.pool.begin().await?;
    // held: no commit lands on it, no branch starts from it, meanwhile
    let ctx = branch_ctx(&mut tx, caller, p.branch, true).await?;
    auth::need(ctx.role, Role::Editor, "delete branches")?;
    let name = &ctx.name;
    let live: i64 = sqlx::query_scalar(
        "select count(*) from branches where item_id = $1 and deleted_at is null",
    )
    .bind(ctx.item.0)
    .fetch_one(&mut *tx)
    .await?;
    if live <= 1 {
        return Err(Failure::invalid(format!(
            "{name} is the item's only branch"
        )));
    }
    let child: Option<String> = sqlx::query_scalar(
        "select c.name from branches c join versions v on v.id = c.from_version
          where v.branch_id = $1 and c.deleted_at is null
          order by c.created_at limit 1",
    )
    .bind(p.branch.0)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(child) = child {
        return Err(Failure::invalid(format!(
            "{child} was started from {name}. Delete {child} first."
        )));
    }
    let released: Option<(i32, String)> = sqlx::query_as(
        "select v.number, r.label from revisions r join versions v on v.id = r.version_id
          where v.branch_id = $1 order by v.number limit 1",
    )
    .bind(p.branch.0)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((n, label)) = released {
        return Err(Failure::invalid(format!(
            "v{n} of {name} is released as {label}, and a release cannot be deleted"
        )));
    }
    let reviewed: Option<i32> = sqlx::query_scalar(
        "select v.number from release_lines l join releases r on r.id = l.release_id
           join versions v on v.id = l.version_id
          where v.branch_id = $1 and r.state = 'in_review' order by v.number limit 1",
    )
    .bind(p.branch.0)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(n) = reviewed {
        return Err(Failure::invalid(format!(
            "v{n} of {name} is waiting for review"
        )));
    }
    // used by another item's version (on a branch not deleted), or
    // followed by one
    let used: Option<(String, i32)> = sqlx::query_as(
        "select uv.title, uv.number from version_refs r
           join versions uv on uv.id = r.version_id
           join branches ub on ub.id = uv.branch_id and ub.deleted_at is null
          where r.follows = $1
             or r.to_version in (select id from versions where branch_id = $1)
          order by uv.number desc limit 1",
    )
    .bind(p.branch.0)
    .fetch_optional(&mut *tx)
    .await?;
    let used = match used {
        Some(u) => Some(u),
        None => super::interfaces::copied_from_branch(&mut tx, p.branch).await?,
    };
    if let Some((title, n)) = used {
        return Err(Failure::invalid(format!("{title} v{n} uses {name}")));
    }
    // the caller's lock from any of their computers:
    // a working copy of it on another is kept aside there, as its
    // `branch_deleted` arrives
    let lock = load_lock(&mut tx, p.branch).await?;
    match &lock {
        Some(l) if l.user.id == caller.user => {}
        Some(l) => return Err(Failure::locked(l.clone())),
        None => {}
    }
    for table in ["locks", "lock_waits"] {
        sqlx::query(&format!("delete from {table} where branch_id = $1"))
            .bind(p.branch.0)
            .execute(&mut *tx)
            .await?;
    }
    let versions: i64 = sqlx::query_scalar("select count(*) from versions where branch_id = $1")
        .bind(p.branch.0)
        .fetch_one(&mut *tx)
        .await?;
    sqlx::query("update branches set deleted_at = now(), deleted_by = $2 where id = $1")
        .bind(p.branch.0)
        .bind(caller.user.0)
        .execute(&mut *tx)
        .await?;
    caller
        .audit(
            &mut tx,
            "branch.delete",
            p.branch.0,
            json!({"item": ctx.item, "name": name, "versions": versions}),
        )
        .await?;
    caller
        .emit(
            &mut tx,
            Some(ctx.project),
            Event::BranchDeleted {
                item: ctx.item,
                branch: p.branch,
                name: name.clone(),
            },
        )
        .await?;
    tx.commit().await?;
    Ok(Done {})
}

/// Locks the branch for the caller, to carry on its work from this
/// computer. A lock is the person's: the caller's own answers it, taken from another
/// of their computers it moves here, where the work goes on now; one
/// held by anyone else answers `locked` with its holder.
pub async fn take_lock(s: &AppState, caller: &Caller, p: OnBranch) -> Result<Lock> {
    for _ in 0..3 {
        let mut tx = s.pool.begin().await?;
        let ctx = branch_ctx(&mut tx, caller, p.branch, false).await?;
        auth::need(ctx.role, Role::Editor, "edit this item")?;
        let took = sqlx::query(
            "insert into locks (branch_id, user_id, device_id) values ($1, $2, $3)
             on conflict (branch_id) do nothing",
        )
        .bind(p.branch.0)
        .bind(caller.user.0)
        .bind(caller.device.0)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        let moved = !took && here(&mut tx, caller, p.branch).await?;
        let lock = load_lock(&mut tx, p.branch).await?;
        if (took || moved)
            && let Some(l) = &lock
        {
            let what = if took { "lock.take" } else { "lock.move" };
            caller.audit(&mut tx, what, p.branch.0, json!({})).await?;
            caller
                .emit(
                    &mut tx,
                    Some(ctx.project),
                    Event::LockTaken {
                        item: ctx.item,
                        lock: l.clone(),
                    },
                )
                .await?;
        }
        tx.commit().await?;
        match lock {
            Some(l) if l.user.id == caller.user => return Ok(l),
            Some(l) => return Err(Failure::locked(l)),
            // unlocked between the two: try again
            None => continue,
        }
    }
    Err(Failure::conflict(
        "Other people kept locking and unlocking this. Try again.",
    ))
}

/// The caller's lock on the branch, held from another of their computers,
/// moved to this one: where it was last taken or committed from is what
/// others see (`Lock::device`). Whether it moved.
async fn here(c: &mut PgConnection, caller: &Caller, branch: BranchId) -> Result<bool> {
    Ok(sqlx::query(
        "update locks set device_id = $3
          where branch_id = $1 and user_id = $2 and device_id <> $3",
    )
    .bind(branch.0)
    .bind(caller.user.0)
    .bind(caller.device.0)
    .execute(&mut *c)
    .await?
    .rows_affected()
        == 1)
}

/// Unlocks the caller's branch, from any of their computers; whoever waited
/// for it is told. Someone else's lock stays: it is never broken.
pub async fn release_lock(s: &AppState, caller: &Caller, p: OnBranch) -> Result<Done> {
    let mut tx = s.pool.begin().await?;
    let ctx = branch_ctx(&mut tx, caller, p.branch, true).await?;
    let gone: Option<Uuid> = sqlx::query_scalar(
        "delete from locks where branch_id = $1 and user_id = $2 returning device_id",
    )
    .bind(p.branch.0)
    .bind(caller.user.0)
    .fetch_optional(&mut *tx)
    .await?;
    match gone {
        Some(device) => {
            caller
                .audit(
                    &mut tx,
                    "lock.release",
                    p.branch.0,
                    json!({"device": device}),
                )
                .await?;
            unlocked(&mut tx, caller, ctx.project, ctx.item, p.branch).await?;
        }
        None => {
            if let Some(l) = load_lock(&mut tx, p.branch).await? {
                return Err(Failure::locked(l));
            }
        }
    }
    tx.commit().await?;
    Ok(Done {})
}

/// Asks the branch's holder to unlock it; the caller waits for it too.
pub async fn ask_unlock(s: &AppState, caller: &Caller, p: Ask) -> Result<Done> {
    ask(s, caller, p, true).await
}

/// Asks the branch's holder to commit what they have.
pub async fn ask_commit(s: &AppState, caller: &Caller, p: Ask) -> Result<Done> {
    ask(s, caller, p, false).await
}

/// Told to the holder alone.
async fn ask(s: &AppState, caller: &Caller, p: Ask, unlock: bool) -> Result<Done> {
    let mut tx = s.pool.begin().await?;
    let ctx = branch_ctx(&mut tx, caller, p.branch, true).await?;
    let Some(lock) = load_lock(&mut tx, p.branch).await? else {
        return Err(Failure::not_found(format!(
            "Nobody has {} locked",
            ctx.name
        )));
    };
    if lock.user.id == caller.user {
        return Err(Failure::invalid(format!(
            "You already have {} locked",
            ctx.name
        )));
    }
    let (item, branch, message) = (ctx.item, p.branch, p.message.trim().to_string());
    let (action, event) = if unlock {
        wait(&mut tx, branch, caller.user).await?;
        (
            "lock.ask_unlock",
            Event::UnlockAsked {
                item,
                branch,
                message,
            },
        )
    } else {
        (
            "lock.ask_commit",
            Event::CommitAsked {
                item,
                branch,
                message,
            },
        )
    };
    caller
        .audit(&mut tx, action, branch.0, json!({"holder": lock.user.id}))
        .await?;
    caller
        .emit_to(&mut tx, ctx.project, lock.user.id, event)
        .await?;
    tx.commit().await?;
    Ok(Done {})
}

/// Tells the caller when the branch is unlocked: at once when it is not
/// locked now.
pub async fn wait_unlock(s: &AppState, caller: &Caller, p: OnBranch) -> Result<Done> {
    let mut tx = s.pool.begin().await?;
    // held, so an unlock cannot slip between looking and waiting
    let ctx = branch_ctx(&mut tx, caller, p.branch, true).await?;
    match load_lock(&mut tx, p.branch).await? {
        Some(l) if l.user.id == caller.user => {
            return Err(Failure::invalid(format!(
                "You already have {} locked",
                ctx.name
            )));
        }
        Some(_) => wait(&mut tx, p.branch, caller.user).await?,
        None => {
            caller
                .emit_to(
                    &mut tx,
                    ctx.project,
                    caller.user,
                    Event::WaitOver {
                        item: ctx.item,
                        branch: p.branch,
                    },
                )
                .await?
        }
    }
    tx.commit().await?;
    Ok(Done {})
}

/// A new version on the branch, from any of the computers of the person
/// who holds its lock, started from its head: never in anyone's way. Two
/// of their computers with work on it are told apart by the head: the
/// second's commit stands on a version no longer the head, and is refused.
pub async fn commit(s: &AppState, caller: &Caller, p: CommitTo) -> Result<Version> {
    let (branch, req) = (p.branch, p.commit);
    let mut tx = s.pool.begin().await?;
    let ctx = branch_ctx(&mut tx, caller, branch, true).await?;
    auth::need(ctx.role, Role::Editor, "commit")?;
    hold_lock(&mut tx, caller, branch, &ctx.name).await?;
    if req.parent != Some(ctx.head) {
        let number: i32 = sqlx::query_scalar("select number from versions where id = $1")
            .bind(ctx.head.0)
            .fetch_one(&mut *tx)
            .await?;
        return Err(Failure::conflict(format!(
            "{} now has a newer version, v{number}. Update to it, then commit.",
            ctx.name
        )));
    }
    let kind: String = sqlx::query_scalar("select kind from items where id = $1")
        .bind(ctx.item.0)
        .fetch_one(&mut *tx)
        .await?;
    let kind = ItemKind::parse(&kind)
        .ok_or_else(|| Failure::internal("The server could not read a saved item type"))?;
    let sha = check(&mut tx, caller, ctx.item, kind, &req).await?;
    crate::ops::part_numbers::refuse_unnumbered(&req.manifest)?;
    crate::ops::part_numbers::refuse_held(&mut tx, caller.org.0, ctx.item, &req.manifest).await?;
    if let Some(merged) = req.merged {
        check_merged(&mut tx, ctx.item, ctx.head, merged).await?;
    }
    let v = insert_version(
        &mut tx,
        caller,
        NewVersion {
            id: req.version,
            item: ctx.item,
            branch,
            parent: Some(ctx.head),
            merged: req.merged,
            sha,
            size: req.file.size,
            manifest: &req.manifest,
            message: &req.message,
            copied_from: None,
        },
    )
    .await?;
    move_head(&mut tx, branch, v.id).await?;
    // a served store: its files into place before the version is
    if s.store.is_some() {
        let kind: String = sqlx::query_scalar("select kind from items where id = $1")
            .bind(ctx.item.0)
            .fetch_one(&mut *tx)
            .await?;
        crate::ops::store::place_commit(
            s,
            &mut tx,
            caller,
            ctx.item,
            req.version,
            &files_of(&req),
            record(
                ctx.item,
                ctx.project,
                &kind,
                branch,
                Some(ctx.head),
                &req,
                caller,
            ),
        )
        .await?;
    }
    if req.keep_lock {
        here(&mut tx, caller, branch).await?;
    } else {
        sqlx::query("delete from locks where branch_id = $1")
            .bind(branch.0)
            .execute(&mut *tx)
            .await?;
    }
    caller
        .audit(
            &mut tx,
            "version.commit",
            v.id.0,
            json!({"branch": branch, "number": v.number}),
        )
        .await?;
    caller
        .emit(&mut tx, Some(ctx.project), version_added(&v))
        .await?;
    if !req.keep_lock {
        unlocked(&mut tx, caller, ctx.project, ctx.item, branch).await?;
    }
    tx.commit().await?;
    Ok(v)
}

/// A commit's files the store must hold: its own, and what was kept beside
/// it (thumbnail, picture, features).
fn files_of(c: &Commit) -> Vec<&FileRef> {
    std::iter::once(&c.file)
        .chain(c.manifest.thumbnail.as_ref())
        .chain(c.manifest.picture.as_ref())
        .chain(c.manifest.features.as_ref())
        .collect()
}

/// A version as the store keeps it beside its file (`version.json`, the
/// client's `store::Record`): enough to rebuild the index from the store
/// alone.
fn record(
    item: ItemId,
    project: ProjectId,
    kind: &str,
    branch: BranchId,
    parent: Option<VersionId>,
    c: &Commit,
    caller: &Caller,
) -> serde_json::Value {
    let mut r = json!({
        "item": item,
        "project": project,
        "kind": kind,
        "version": c.version,
        "branch": branch,
        "file": c.file,
        "manifest": c.manifest,
        "message": c.message,
        "by": caller.user,
        "device": caller.device,
    });
    if let Some(p) = parent {
        r["parent"] = json!(p);
    }
    if let Some(m) = c.merged {
        r["merged"] = json!(m);
    }
    r
}

/// That a commit on a branch at `head` may say it merged `merged`: a version
/// of the same item the branch does not come from already, through its
/// parents and what was merged before. A version whose branch was deleted
/// since the merge began is accepted: what it held is in the work, and the
/// row stays.
async fn check_merged(
    c: &mut PgConnection,
    item: ItemId,
    head: VersionId,
    merged: VersionId,
) -> Result<()> {
    let there: Option<i32> =
        sqlx::query_scalar("select number from versions where id = $1 and item_id = $2")
            .bind(merged.0)
            .bind(item.0)
            .fetch_optional(&mut *c)
            .await?;
    let Some(number) = there else {
        return Err(Failure::invalid(
            "The version to merge belongs to another item",
        ));
    };
    let already: bool = sqlx::query_scalar(
        "with recursive up (id) as (
             select $1::uuid
             union
             select p.id from up join versions v on v.id = up.id
               cross join lateral (values (v.parent_id), (v.merged_id)) p (id)
              where p.id is not null
         )
         select exists (select 1 from up where id = $2)",
    )
    .bind(head.0)
    .bind(merged.0)
    .fetch_one(&mut *c)
    .await?;
    if already {
        return Err(Failure::invalid(format!(
            "v{number} has already been merged into this branch"
        )));
    }
    Ok(())
}

/// The branches whose heads use the item (assemblies' components, drawings'
/// models), in the projects the caller sees.
pub async fn where_used(s: &AppState, caller: &Caller, p: OnItem) -> Result<Vec<Use>> {
    let mut c = s.pool.acquire().await?;
    item_ctx(&mut c, caller, p.item).await?;
    let rows: Vec<UseRow> = sqlx::query_as(
        "select ui.id as user_item, ui.kind, v.title, b.id as branch, v.id as version,
                r.to_version, r.follows, r.follows_main, r.kind as ref_kind, r.count,
                (select x -> 'configurations'
                   from jsonb_array_elements(coalesce(v.manifest -> 'references', '[]'::jsonb)) x
                  where x ->> 'item' = r.to_item::text and x ->> 'kind' = r.kind
                  limit 1) as configurations,
                (select x -> 'sets'
                   from jsonb_array_elements(coalesce(v.manifest -> 'references', '[]'::jsonb)) x
                  where x ->> 'item' = r.to_item::text and x ->> 'kind' = r.kind
                  limit 1) as sets
           from version_refs r
           join versions v on v.id = r.version_id
           join branches b on b.head_id = v.id and b.deleted_at is null
           join items ui on ui.id = v.item_id
           join projects p on p.id = ui.project_id
          where r.to_item = $1 and p.org_id = $2
            and ($3 or exists (select 1 from memberships m
                                where m.project_id = p.id and m.user_id = $4))
          order by lower(v.title), b.name",
    )
    .bind(p.item.0)
    .bind(caller.org.0)
    .bind(caller.admin)
    .bind(caller.user.0)
    .fetch_all(&mut *c)
    .await?;
    let copies = super::interfaces::used_by(&mut c, caller, p.item).await?;
    rows.into_iter()
        .map(|r| {
            Ok(Use {
                interface: vec![],
                item: ItemId(r.user_item),
                kind: parse_kind(&r.kind)?,
                title: r.title,
                branch: BranchId(r.branch),
                version: VersionId(r.version),
                reference: Reference {
                    item: p.item,
                    version: VersionId(r.to_version),
                    follows: follow(r.follows, r.follows_main),
                    kind: RefKind::parse(&r.ref_kind).ok_or_else(|| {
                        Failure::internal("The server could not read a saved item type")
                    })?,
                    count: r.count as u32,
                    in_default: None,
                    configurations: r
                        .configurations
                        .and_then(|v| serde_json::from_value(v).ok())
                        .unwrap_or_default(),
                    // which sets of an algorithmic part's arguments
                    sets: r
                        .sets
                        .and_then(|v| serde_json::from_value(v).ok())
                        .unwrap_or_default(),
                },
            })
        })
        .chain(copies.into_iter().map(Ok))
        .collect()
}

/// One use, from [`where_used`]'s query.
#[derive(sqlx::FromRow)]
struct UseRow {
    user_item: Uuid,
    kind: String,
    title: String,
    branch: Uuid,
    version: Uuid,
    to_version: Uuid,
    follows: Option<Uuid>,
    follows_main: bool,
    ref_kind: String,
    count: i32,
    /// Which of the item's configurations the use is, as its manifest says.
    configurations: Option<serde_json::Value>,
    /// Which sets of an algorithmic part's arguments it uses.
    sets: Option<serde_json::Value>,
}

fn version_added(v: &Version) -> Event {
    Event::VersionAdded {
        item: v.item,
        branch: v.branch,
        version: v.id,
        number: v.number,
        title: v.manifest.title.clone(),
    }
}

/// A stored reference's follow.
pub(crate) fn follow(branch: Option<Uuid>, main: bool) -> Option<Follow> {
    match (branch, main) {
        (Some(b), _) => Some(Follow::Branch(BranchId(b))),
        (None, true) => Some(Follow::Main),
        (None, false) => None,
    }
}

/// A branch's name, which is not main's.
fn branch_name(name: &str) -> Result<String> {
    let name = auth::check_name(name, "the branch")?;
    if name.eq_ignore_ascii_case(MAIN) {
        return Err(Failure::invalid(
            "Main is the name for an item's Production releases. Use another name for the branch.",
        ));
    }
    Ok(name)
}

/// Locks the branch for the caller, taken from this computer.
async fn lock(c: &mut PgConnection, caller: &Caller, branch: BranchId) -> Result<()> {
    sqlx::query("insert into locks (branch_id, user_id, device_id) values ($1, $2, $3)")
        .bind(branch.0)
        .bind(caller.user.0)
        .bind(caller.device.0)
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// `user` waits for the branch to be unlocked.
async fn wait(c: &mut PgConnection, branch: BranchId, user: UserId) -> Result<()> {
    sqlx::query(
        "insert into lock_waits (branch_id, user_id) values ($1, $2) on conflict do nothing",
    )
    .bind(branch.0)
    .bind(user.0)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// The branch was unlocked: the project hears it, and whoever waited is
/// told and forgotten.
async fn unlocked(
    c: &mut PgConnection,
    caller: &Caller,
    project: ProjectId,
    item: ItemId,
    branch: BranchId,
) -> Result<()> {
    caller
        .emit(c, Some(project), Event::LockReleased { item, branch })
        .await?;
    let waiting: Vec<Uuid> =
        sqlx::query_scalar("delete from lock_waits where branch_id = $1 returning user_id")
            .bind(branch.0)
            .fetch_all(&mut *c)
            .await?;
    for user in waiting {
        caller
            .emit_to(c, project, UserId(user), Event::WaitOver { item, branch })
            .await?;
    }
    Ok(())
}

// ------------------------------------------------------------------ checks

pub(crate) struct ItemCtx {
    pub project: ProjectId,
    pub role: Role,
}

/// The item, which must be in the caller's org, and the caller's role in
/// its project.
pub(crate) async fn item_ctx(
    c: &mut PgConnection,
    caller: &Caller,
    item: ItemId,
) -> Result<ItemCtx> {
    let project: Option<Uuid> = sqlx::query_scalar(
        "select i.project_id from items i join projects p on p.id = i.project_id
          where i.id = $1 and p.org_id = $2",
    )
    .bind(item.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *c)
    .await?;
    let Some(project) = project else {
        return Err(Failure::not_found("That item does not exist"));
    };
    let project = ProjectId(project);
    let role = auth::role(c, caller, project).await?;
    Ok(ItemCtx { project, role })
}

struct BranchCtx {
    item: ItemId,
    project: ProjectId,
    name: String,
    head: VersionId,
    role: Role,
}

/// The branch, which must be in the caller's org, and the caller's role in
/// its item's project; with `for_update` its row is held to the end of the
/// transaction.
async fn branch_ctx(
    c: &mut PgConnection,
    caller: &Caller,
    branch: BranchId,
    for_update: bool,
) -> Result<BranchCtx> {
    let row: Option<(Uuid, String, Uuid, Uuid, bool)> = sqlx::query_as(&format!(
        "select b.item_id, b.name, b.head_id, i.project_id, b.deleted_at is not null
           from branches b join items i on i.id = b.item_id join projects p on p.id = i.project_id
          where b.id = $1 and p.org_id = $2{}",
        if for_update { " for update of b" } else { "" }
    ))
    .bind(branch.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *c)
    .await?;
    let Some((item, name, head, project, deleted)) = row else {
        return Err(Failure::not_found("That branch does not exist"));
    };
    if deleted {
        return Err(Failure::not_found(format!("{name} was deleted")));
    }
    let project = ProjectId(project);
    let role = auth::role(c, caller, project).await?;
    Ok(BranchCtx {
        item: ItemId(item),
        project,
        name,
        head: VersionId(head),
        role,
    })
}

/// Refuses unless the caller holds the branch's lock, from whichever of
/// their computers.
async fn hold_lock(
    c: &mut PgConnection,
    caller: &Caller,
    branch: BranchId,
    name: &str,
) -> Result<()> {
    match load_lock(c, branch).await? {
        Some(l) if l.user.id == caller.user => Ok(()),
        Some(l) => Err(Failure::locked(l)),
        None => Err(Failure::lock_required(format!("Lock {name} first"))),
    }
}

/// A commit's file hash, after checking what it says: a title, hashes
/// that read, nothing its file uses outside the server, and
/// references to versions that exist in the org, each item once per kind,
/// of a kind that fits (an assembly's components and a drawing's models,
/// each a part or an assembly), in projects the caller is in, and never the
/// item itself, directly or through what they use.
async fn check(
    c: &mut PgConnection,
    caller: &Caller,
    item: ItemId,
    kind: ItemKind,
    ci: &Commit,
) -> Result<[u8; 32]> {
    let bad_hash = || Failure::invalid("The hash of a file must be a SHA-256 of 64 hex digits");
    let sha = sha256_from_hex(&ci.file.sha256).ok_or_else(bad_hash)?;
    if i64::try_from(ci.file.size).is_err() {
        return Err(Failure::invalid("That file is too large"));
    }
    for f in [
        &ci.manifest.thumbnail,
        &ci.manifest.picture,
        &ci.manifest.features,
    ]
    .into_iter()
    .flatten()
    {
        sha256_from_hex(&f.sha256).ok_or_else(bad_hash)?;
    }
    if ci.manifest.title.trim().is_empty() {
        return Err(Failure::invalid("Type a title for the item"));
    }
    // what its file uses that is not an item: nobody else could open it
    if !ci.manifest.outside.is_empty() {
        return Err(Failure::invalid(outside_said(&ci.manifest.outside)));
    }
    let mut seen = HashSet::new();
    let mut titles: HashMap<Uuid, String> = HashMap::new();
    for r in &ci.manifest.references {
        if r.item == item {
            return Err(Failure::invalid("An item cannot use itself"));
        }
        if r.count == 0 {
            return Err(Failure::invalid(
                "The number of times an item is used must be at least 1",
            ));
        }
        if !seen.insert((r.item, r.kind)) {
            return Err(Failure::invalid(
                "Each item can only be listed once for each type of reference",
            ));
        }
        let row: Option<(String, Uuid, String)> = sqlx::query_as(
            "select i.kind, i.project_id, v.title from versions v
               join items i on i.id = v.item_id
               join projects p on p.id = i.project_id
               join branches b on b.id = v.branch_id
              where v.id = $1 and v.item_id = $2 and p.org_id = $3
                and b.deleted_at is null",
        )
        .bind(r.version.0)
        .bind(r.item.0)
        .bind(caller.org.0)
        .fetch_optional(&mut *c)
        .await?;
        let Some((used_kind, project, title)) = row else {
            return Err(Failure::invalid(
                "This uses a version of an item that has not been committed",
            ));
        };
        // an assembly's components and a drawing's models, each a part or
        // an assembly: never a drawing, and nothing else uses anything
        match (r.kind, kind) {
            (RefKind::Component, ItemKind::Assembly) | (RefKind::Model, ItemKind::Drawing) => {}
            (RefKind::Component, _) => {
                return Err(Failure::invalid(format!(
                    "Only an assembly can have components, so this {} cannot use {title}",
                    kind.as_str()
                )));
            }
            (RefKind::Interface, _) => {
                return Err(Failure::invalid(
                    "Items copied from another part cannot be sent as references",
                ));
            }
            (RefKind::Model, _) => {
                return Err(Failure::invalid(format!(
                    "Only a drawing can show models, so this {} cannot show {title}",
                    kind.as_str()
                )));
            }
        }
        if ItemKind::parse(&used_kind) == Some(ItemKind::Drawing) {
            return Err(Failure::invalid(format!(
                "{title} is a drawing, and other items cannot use a drawing"
            )));
        }
        // what it uses, everyone it is shared with must be able to open
        if !caller.admin {
            let member: bool = sqlx::query_scalar(
                "select exists (select 1 from memberships
                                 where project_id = $1 and user_id = $2)",
            )
            .bind(project)
            .bind(caller.user.0)
            .fetch_one(&mut *c)
            .await?;
            if !member {
                return Err(Failure::forbidden(format!(
                    "{title} is in a project you are not in. Ask an admin to add you to it."
                )));
            }
        }
        titles.insert(r.version.0, title);
        match r.follows {
            Some(Follow::Branch(b)) => {
                let ok: bool = sqlx::query_scalar(
                    "select exists (select 1 from branches
                                     where id = $1 and item_id = $2 and deleted_at is null)",
                )
                .bind(b.0)
                .bind(r.item.0)
                .fetch_one(&mut *c)
                .await?;
                if !ok {
                    return Err(Failure::invalid(
                        "This follows a branch that belongs to another item",
                    ));
                }
            }
            Some(Follow::Main) => {
                let ok: bool = sqlx::query_scalar(
                    "select exists (select 1 from revisions
                                     where item_id = $1 and level = 'production')",
                )
                .bind(r.item.0)
                .fetch_one(&mut *c)
                .await?;
                if !ok {
                    return Err(Failure::invalid(
                        "This follows main of an item that does not have a Production release",
                    ));
                }
            }
            None => {}
        }
    }
    // never itself through what it uses: an assembly inside itself
    if let Some(title) = uses_itself(c, item, &titles).await? {
        return Err(Failure::invalid(format!(
            "{title} already uses this {kind}, so this {kind} cannot use {title}",
            kind = kind.as_str()
        )));
    }
    super::interfaces::check(c, caller, item, kind, &ci.manifest).await?;
    Ok(sha)
}

/// The title of the first of `used` (versions, by their titles) that uses a
/// version of `item` through what it uses, at any depth, if one does.
async fn uses_itself(
    c: &mut PgConnection,
    item: ItemId,
    used: &HashMap<Uuid, String>,
) -> Result<Option<String>> {
    if used.is_empty() {
        return Ok(None);
    }
    let roots: Vec<Uuid> = used.keys().copied().collect();
    // each version reached with the reference it was reached from; union
    // keeps each pair once, so a shared sub-assembly is walked once a root
    let root: Option<Uuid> = sqlx::query_scalar(
        "with recursive reached (root, id) as (
             select x, x from unnest($1::uuid[]) x
             union
             select reached.root, r.to_version from version_refs r
               join reached on r.version_id = reached.id
         )
         select reached.root from reached join versions v on v.id = reached.id
          where v.item_id = $2 limit 1",
    )
    .bind(&roots)
    .bind(item.0)
    .fetch_optional(&mut *c)
    .await?;
    Ok(root.and_then(|r| used.get(&r).cloned()))
}

/// Why a commit using files that are not items is refused:
/// "Add Bracket and 14 more to Imbrex first: …".
fn outside_said(outside: &[pdm_protocol::OutsideFile]) -> String {
    let pdm = cad_brand::PDM;
    let names = |list: &[&str]| match list {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first, rest @ ..] => format!("{first} and {} more", rest.len()),
    };
    let missing: Vec<&str> = outside
        .iter()
        .filter(|o| o.missing)
        .map(|o| o.label.as_str())
        .collect();
    if !missing.is_empty() {
        let (verb, them) = if missing.len() == 1 {
            ("was", "it")
        } else {
            ("were", "them")
        };
        return format!(
            "{} {verb} not found on your computer. Find {them} and add {them} to {pdm} first.",
            names(&missing)
        );
    }
    let all: Vec<&str> = outside.iter().map(|o| o.label.as_str()).collect();
    format!(
        "Add {} to {pdm} first. Otherwise other people cannot open this, because those files are only on your computer.",
        names(&all)
    )
}

// ------------------------------------------------------------------ writes

struct NewVersion<'a> {
    id: VersionId,
    item: ItemId,
    branch: BranchId,
    parent: Option<VersionId>,
    merged: Option<VersionId>,
    sha: [u8; 32],
    size: u64,
    manifest: &'a Manifest,
    message: &'a str,
    copied_from: Option<VersionId>,
}

/// Writes a version and what it references; its number is the item's next.
async fn insert_version(
    c: &mut PgConnection,
    caller: &Caller,
    v: NewVersion<'_>,
) -> Result<Version> {
    sqlx::query("select 1 from items where id = $1 for update")
        .bind(v.item.0)
        .execute(&mut *c)
        .await?;
    let number: i32 =
        sqlx::query_scalar("select coalesce(max(number), 0) + 1 from versions where item_id = $1")
            .bind(v.item.0)
            .fetch_one(&mut *c)
            .await?;
    let mut manifest = v.manifest.clone();
    manifest.title = manifest.title.trim().to_string();
    manifest.part_number = manifest
        .part_number
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());
    sqlx::query(
        "insert into versions (id, item_id, branch_id, number, parent_id, file_sha256, file_size,
                               title, part_number, properties, manifest, message,
                               copied_from, created_by, device_id, merged_id)
         values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
    )
    .bind(v.id.0)
    .bind(v.item.0)
    .bind(v.branch.0)
    .bind(number)
    .bind(v.parent.map(|p| p.0))
    .bind(&v.sha[..])
    .bind(v.size as i64)
    .bind(&manifest.title)
    .bind(&manifest.part_number)
    .bind(Jsonb(&manifest.properties))
    .bind(Jsonb(&manifest))
    .bind(v.message)
    .bind(v.copied_from.map(|p| p.0))
    .bind(caller.user.0)
    .bind(caller.device.0)
    .bind(v.merged.map(|m| m.0))
    .execute(&mut *c)
    .await?;
    // the part numbers it gives, for which item holds each
    crate::ops::part_numbers::record(&mut *c, caller.org.0, v.item, v.id, &manifest).await?;
    for r in &manifest.references {
        sqlx::query(
            "insert into version_refs (version_id, to_item, to_version, follows, follows_main,
                                       kind, count)
             values ($1, $2, $3, $4, $5, $6, $7)",
        )
        .bind(v.id.0)
        .bind(r.item.0)
        .bind(r.version.0)
        .bind(match r.follows {
            Some(Follow::Branch(b)) => Some(b.0),
            _ => None,
        })
        .bind(r.follows == Some(Follow::Main))
        .bind(r.kind.as_str())
        .bind(r.count as i32)
        .execute(&mut *c)
        .await?;
    }
    super::interfaces::record(c, v.id, &manifest.interface_uses).await?;
    load_version(c, v.id).await
}

async fn move_head(c: &mut PgConnection, branch: BranchId, head: VersionId) -> Result<()> {
    sqlx::query("update branches set head_id = $1 where id = $2")
        .bind(head.0)
        .bind(branch.0)
        .execute(&mut *c)
        .await?;
    Ok(())
}

// ------------------------------------------------------------------ reads

/// A lock's columns, from [`LOCK_JOIN`]: all none when nobody holds it.
#[derive(sqlx::FromRow)]
struct LockCols {
    lock_user: Option<Uuid>,
    lock_user_name: Option<String>,
    lock_device: Option<Uuid>,
    lock_device_name: Option<String>,
    lock_taken_at: Option<i64>,
}

/// A version `v` on a branch not deleted.
pub(crate) const LIVE: &str = "not exists (select 1 from branches db
     where db.id = v.branch_id and db.deleted_at is not null)";

const LOCK_JOIN: &str = "left join locks l on l.branch_id = b.id
     left join users lu on lu.id = l.user_id
     left join devices ld on ld.id = l.device_id";

fn lock_cols() -> String {
    format!(
        "l.user_id as lock_user, lu.name as lock_user_name, l.device_id as lock_device,
         ld.name as lock_device_name, {} as lock_taken_at",
        ms("l.taken_at")
    )
}

fn lock_of(branch: Uuid, l: LockCols) -> Option<Lock> {
    Some(Lock {
        branch: BranchId(branch),
        user: UserRef {
            id: UserId(l.lock_user?),
            name: l.lock_user_name?,
        },
        device: DeviceRef {
            id: DeviceId(l.lock_device?),
            name: l.lock_device_name?,
        },
        taken_at: l.lock_taken_at?,
    })
}

async fn load_lock(c: &mut PgConnection, branch: BranchId) -> Result<Option<Lock>> {
    let row: Option<LockCols> = sqlx::query_as(&format!(
        "select {} from branches b {LOCK_JOIN} where b.id = $1",
        lock_cols()
    ))
    .bind(branch.0)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.and_then(|l| lock_of(branch.0, l)))
}

#[derive(sqlx::FromRow)]
struct VersionRow {
    id: Uuid,
    item_id: Uuid,
    branch_id: Uuid,
    number: i32,
    parent_id: Option<Uuid>,
    merged_id: Option<Uuid>,
    file_sha256: Vec<u8>,
    file_size: i64,
    manifest: Jsonb<Manifest>,
    message: String,
    copied_from: Option<Uuid>,
    created_by: Uuid,
    created_by_name: String,
    created_at: i64,
}

impl VersionRow {
    fn into_version(self) -> Version {
        Version {
            id: VersionId(self.id),
            item: ItemId(self.item_id),
            branch: BranchId(self.branch_id),
            number: self.number as u32,
            parent: self.parent_id.map(VersionId),
            merged: self.merged_id.map(VersionId),
            file: FileRef {
                sha256: hex(&self.file_sha256),
                size: self.file_size as u64,
            },
            manifest: self.manifest.0,
            message: self.message,
            copied_from: self.copied_from.map(VersionId),
            created_by: UserRef {
                id: UserId(self.created_by),
                name: self.created_by_name,
            },
            created_at: self.created_at,
            revisions: Vec::new(),
            in_review: None,
        }
    }
}

fn version_select() -> String {
    format!(
        "select v.id, v.item_id, v.branch_id, v.number, v.parent_id, v.merged_id, v.file_sha256,
                v.file_size,
                v.manifest, v.message, v.copied_from, v.created_by,
                u.name as created_by_name, {} as created_at
           from versions v join users u on u.id = v.created_by",
        ms("v.created_at")
    )
}

async fn load_version(c: &mut PgConnection, id: VersionId) -> Result<Version> {
    let row: Option<VersionRow> = sqlx::query_as(&format!("{} where v.id = $1", version_select()))
        .bind(id.0)
        .fetch_optional(&mut *c)
        .await?;
    let mut v = [row
        .map(VersionRow::into_version)
        .ok_or_else(|| Failure::not_found("That version does not exist"))?];
    crate::ops::lifecycle::attach(c, &mut v).await?;
    let [v] = v;
    Ok(v)
}

#[derive(sqlx::FromRow)]
pub(crate) struct SummaryRow {
    pub(crate) id: Uuid,
    project_id: Uuid,
    kind: String,
    title: String,
    part_number: Option<String>,
    latest_id: Uuid,
    rev_level: Option<String>,
    rev_label: Option<String>,
    rev_version: Option<Uuid>,
    rev_release: Option<Uuid>,
    rev_at: Option<i64>,
    rev_obsolete: Option<bool>,
    main_label: Option<String>,
    main_version: Option<Uuid>,
    main_release: Option<Uuid>,
    main_at: Option<i64>,
    main_obsolete: Option<bool>,
    created_by: Uuid,
    created_by_name: String,
    in_review: bool,
    changed_at: i64,
    /// The shown version's `configurations`, as its manifest lists them.
    configurations: Option<serde_json::Value>,
}

/// Items as their row of `item_current` (migration 0010) says: their latest
/// version, their latest revision at the highest level (`rev_`), main
/// (`main_`, the latest Production release, obsolete or not), titled as
/// main says or else the latest version. `v` is that row (its `title`,
/// `part_number` and `properties` the shown version's), `i` the item, `p`
/// its project.
pub(crate) fn summary_select() -> String {
    format!(
        "select i.id, i.project_id, i.kind, v.title, v.part_number, v.latest_id,
                v.rev_level, v.rev_label, v.rev_version, v.rev_release, {} as rev_at,
                v.rev_obsolete, v.main_label, v.main_version, v.main_release,
                {} as main_at, v.main_obsolete,
                i.created_by, cu.name as created_by_name, v.in_review,
                {} as changed_at,
                (select sv.manifest -> 'configurations' from versions sv
                  where sv.id = v.shown_id) as configurations
           from items i
           join projects p on p.id = i.project_id
           join users cu on cu.id = i.created_by
           join item_current v on v.item_id = i.id",
        ms("v.rev_at"),
        ms("v.main_at"),
        ms("v.latest_at")
    )
}

pub(crate) fn summary(r: SummaryRow, locks: Vec<Lock>) -> Result<ItemSummary> {
    let item = ItemId(r.id);
    let revision = match (
        r.rev_level,
        r.rev_label,
        r.rev_version,
        r.rev_release,
        r.rev_at,
    ) {
        (Some(level), Some(label), Some(version), Some(release), Some(at)) => Some(Revision {
            item,
            level: Level::parse(&level).ok_or_else(|| {
                Failure::internal("The server could not read a saved release level")
            })?,
            label,
            version: VersionId(version),
            release: ReleaseId(release),
            at,
            obsolete: r.rev_obsolete.unwrap_or(false),
        }),
        _ => None,
    };
    let main = match (r.main_label, r.main_version, r.main_release, r.main_at) {
        (Some(label), Some(version), Some(release), Some(at)) => Some(Revision {
            item,
            level: Level::Production,
            label,
            version: VersionId(version),
            release: ReleaseId(release),
            at,
            obsolete: r.main_obsolete.unwrap_or(false),
        }),
        _ => None,
    };
    Ok(ItemSummary {
        id: item,
        project: ProjectId(r.project_id),
        kind: parse_kind(&r.kind)?,
        title: r.title,
        part_number: r.part_number,
        latest: VersionId(r.latest_id),
        main,
        revision,
        locks,
        in_review: r.in_review,
        created_by: Some(UserRef {
            id: UserId(r.created_by),
            name: r.created_by_name,
        }),
        changed_at: r.changed_at,
        // one that does not read (a manifest from elsewhere) lists none
        configurations: r
            .configurations
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default(),
    })
}

#[derive(sqlx::FromRow)]
struct ItemLockRow {
    item_id: Uuid,
    branch_id: Uuid,
    #[sqlx(flatten)]
    lock: LockCols,
}

/// The locks on these items' branches, oldest first. From the locks (few)
/// to their branches, the ids joined as a set: with `= any($1)` a cached
/// generic plan scans every branch for every id.
pub(crate) async fn locks_of(
    c: &mut PgConnection,
    items: &[Uuid],
) -> Result<HashMap<Uuid, Vec<Lock>>> {
    let rows: Vec<ItemLockRow> = sqlx::query_as(&format!(
        "select b.item_id, b.id as branch_id, {} from locks l
           join branches b on b.id = l.branch_id
           join (select distinct id from unnest($1::uuid[]) as want (id)) want
             on want.id = b.item_id
           left join users lu on lu.id = l.user_id
           left join devices ld on ld.id = l.device_id
          order by l.taken_at",
        lock_cols()
    ))
    .bind(items)
    .fetch_all(&mut *c)
    .await?;
    let mut out: HashMap<Uuid, Vec<Lock>> = HashMap::new();
    for r in rows {
        if let Some(l) = lock_of(r.branch_id, r.lock) {
            out.entry(r.item_id).or_default().push(l);
        }
    }
    Ok(out)
}

#[derive(sqlx::FromRow)]
struct BranchRow {
    id: Uuid,
    item_id: Uuid,
    name: String,
    from_version: Option<Uuid>,
    head_id: Uuid,
    #[sqlx(flatten)]
    lock: LockCols,
}

fn branch_select() -> String {
    format!(
        "select b.id, b.item_id, b.name, b.from_version, b.head_id, {} from branches b {LOCK_JOIN}",
        lock_cols()
    )
}

fn branch_of(r: BranchRow) -> Branch {
    Branch {
        id: BranchId(r.id),
        item: ItemId(r.item_id),
        name: r.name,
        from: r.from_version.map(VersionId),
        head: VersionId(r.head_id),
        lock: lock_of(r.id, r.lock),
    }
}

async fn load_branch(c: &mut PgConnection, id: BranchId) -> Result<Branch> {
    let row: BranchRow = sqlx::query_as(&format!("{} where b.id = $1", branch_select()))
        .bind(id.0)
        .fetch_one(&mut *c)
        .await?;
    Ok(branch_of(row))
}

async fn load_item(c: &mut PgConnection, caller: &Caller, id: ItemId) -> Result<Item> {
    let row: Option<SummaryRow> = sqlx::query_as(&format!(
        "{} where i.id = $1 and p.org_id = $2",
        summary_select()
    ))
    .bind(id.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Err(Failure::not_found("That item does not exist"));
    };
    let branches: Vec<BranchRow> = sqlx::query_as(&format!(
        "{} where b.item_id = $1 and b.deleted_at is null order by b.created_at",
        branch_select()
    ))
    .bind(id.0)
    .fetch_all(&mut *c)
    .await?;
    let (by, by_name, at): (Uuid, String, i64) = sqlx::query_as(&format!(
        "select u.id, u.name, {} from items i join users u on u.id = i.created_by where i.id = $1",
        ms("i.created_at")
    ))
    .bind(id.0)
    .fetch_one(&mut *c)
    .await?;
    let locks = locks_of(c, &[id.0])
        .await?
        .remove(&id.0)
        .unwrap_or_default();
    Ok(Item {
        summary: summary(row, locks)?,
        branches: branches.into_iter().map(branch_of).collect(),
        created_by: UserRef {
            id: UserId(by),
            name: by_name,
        },
        created_at: at,
    })
}

pub(crate) fn parse_kind(s: &str) -> Result<ItemKind> {
    ItemKind::parse(s)
        .ok_or_else(|| Failure::internal("The server could not read a saved item type"))
}

/// `q` with `%`, `_` and `\` taken literally by `ilike`.
pub(crate) fn escape_like(q: &str) -> String {
    let mut s = String::with_capacity(q.len());
    for ch in q.chars() {
        if matches!(ch, '%' | '_' | '\\') {
            s.push('\\');
        }
        s.push(ch);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_patterns_take_wildcards_literally() {
        assert_eq!(escape_like("50%_a\\b"), "50\\%\\_a\\\\b");
        assert_eq!(escape_like("Bracket"), "Bracket");
    }
}
