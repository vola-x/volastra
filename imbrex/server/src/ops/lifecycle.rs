//! The lifecycle: settings, releases and their
//! reviews, revisions and obsoletions.
//!
//! A release holds items at exact versions, each item once, and everything
//! they use among them: an assembly's components, a drawing's models, pinned
//! at the version it names, followed at main (the latest Production
//! release, or the version this release makes it) or at the latest commit
//! of the branch it follows. Main is an item's Production releases: a
//! release at Production of any version, on any branch, makes it main's
//! next revision, whatever it is based on.
//! A production release uses production releases only, so every line ends
//! released at the level asked or above: one released so already stays as
//! it is, the rest get their next revision. Where the level asks for
//! approval the release waits in review until that many approvers (not who
//! submitted it) approve; a rejection makes it all Draft again.
//!
//! A part with copies of another part's items (`interfaces`) is released with
//! that part, or where it is released already with the same items: never
//! against what that part has changed since.
//!
//! The items a release holds are held (row locks, in id order) while it is
//! submitted and while it is made final, and an item in a release waiting
//! for review is in no other, so the revision computed at submit is still
//! the next one when the last approver approves.

use crate::AppState;
use crate::auth::{self, Caller};
use crate::db::ms;
use crate::error::{Failure, Result};
use crate::ops::interfaces::{self, Stands};
use pdm_protocol::methods::{MaybeProject, OnItem};
use pdm_protocol::*;
use serde_json::json;
use sqlx::PgConnection;
use sqlx::types::Json as Jsonb;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use uuid::Uuid;

// ------------------------------------------------------------------ settings

async fn org_lifecycle(c: &mut PgConnection, org: OrgId) -> Result<Lifecycle> {
    let row: Option<Jsonb<Lifecycle>> = sqlx::query_scalar(
        "select settings from lifecycle_settings where org_id = $1 and project_id is null",
    )
    .bind(org.0)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.map(|j| j.0).unwrap_or_default())
}

async fn project_overrides(c: &mut PgConnection, project: ProjectId) -> Result<Overrides> {
    let row: Option<Jsonb<Overrides>> =
        sqlx::query_scalar("select settings from lifecycle_settings where project_id = $1")
            .bind(project.0)
            .fetch_optional(&mut *c)
            .await?;
    Ok(row.map(|j| j.0).unwrap_or_default())
}

/// What applies in `project`: its org's settings with its overrides.
pub(crate) async fn effective(
    c: &mut PgConnection,
    org: OrgId,
    project: ProjectId,
) -> Result<Lifecycle> {
    let org = org_lifecycle(c, org).await?;
    Ok(org.with(&project_overrides(c, project).await?))
}

async fn view(
    c: &mut PgConnection,
    caller: &Caller,
    project: Option<ProjectId>,
) -> Result<SettingsView> {
    let org = org_lifecycle(c, caller.org).await?;
    Ok(match project {
        None => SettingsView {
            effective: org.clone(),
            org,
            overrides: None,
        },
        Some(p) => {
            let overrides = project_overrides(c, p).await?;
            SettingsView {
                effective: org.with(&overrides),
                org,
                overrides: Some(overrides),
            }
        }
    })
}

pub async fn settings(s: &AppState, caller: &Caller, p: MaybeProject) -> Result<SettingsView> {
    let mut c = s.pool.acquire().await?;
    if let Some(project) = p.project {
        auth::role(&mut c, caller, project).await?;
    }
    view(&mut c, caller, p.project).await
}

/// The org's lifecycle settings (org admins).
pub async fn set_org_settings(
    s: &AppState,
    caller: &Caller,
    settings: Lifecycle,
) -> Result<SettingsView> {
    if !caller.admin {
        return Err(Failure::forbidden(
            "Only an admin can change the organisation's settings",
        ));
    }
    settings.check().map_err(Failure::invalid)?;
    let mut tx = s.pool.begin().await?;
    sqlx::query(
        "insert into lifecycle_settings (org_id, project_id, settings, updated_by)
         values ($1, null, $2, $3)
         on conflict (org_id) where project_id is null
         do update set settings = excluded.settings, updated_by = excluded.updated_by,
                       updated_at = now()",
    )
    .bind(caller.org.0)
    .bind(Jsonb(&settings))
    .bind(caller.user.0)
    .execute(&mut *tx)
    .await?;
    caller
        .audit(&mut tx, "settings.org", caller.org.0, json!(settings))
        .await?;
    caller
        .emit(&mut tx, None, Event::SettingsChanged { project: None })
        .await?;
    let v = view(&mut tx, caller, None).await?;
    tx.commit().await?;
    Ok(v)
}

/// What a project sets differently from its org (its admins).
pub async fn set_project_settings(
    s: &AppState,
    caller: &Caller,
    p: ProjectSettings,
) -> Result<SettingsView> {
    let mut tx = s.pool.begin().await?;
    let role = auth::role(&mut tx, caller, p.project).await?;
    auth::need(role, Role::Admin, "change this project's settings")?;
    org_lifecycle(&mut tx, caller.org)
        .await?
        .with(&p.overrides)
        .check()
        .map_err(Failure::invalid)?;
    sqlx::query(
        "insert into lifecycle_settings (org_id, project_id, settings, updated_by)
         values ($1, $2, $3, $4)
         on conflict (project_id) where project_id is not null
         do update set settings = excluded.settings, updated_by = excluded.updated_by,
                       updated_at = now()",
    )
    .bind(caller.org.0)
    .bind(p.project.0)
    .bind(Jsonb(&p.overrides))
    .bind(caller.user.0)
    .execute(&mut *tx)
    .await?;
    caller
        .audit(&mut tx, "settings.project", p.project.0, json!(p.overrides))
        .await?;
    caller
        .emit(
            &mut tx,
            Some(p.project),
            Event::SettingsChanged {
                project: Some(p.project),
            },
        )
        .await?;
    let v = view(&mut tx, caller, Some(p.project)).await?;
    tx.commit().await?;
    Ok(v)
}

// ------------------------------------------------------------------ revisions

#[derive(sqlx::FromRow)]
struct RevisionRow {
    item_id: Uuid,
    level: String,
    label: String,
    version_id: Uuid,
    release_id: Uuid,
    at: i64,
    obsolete: bool,
}

impl RevisionRow {
    fn into_revision(self) -> Result<Revision> {
        Ok(Revision {
            item: ItemId(self.item_id),
            level: Level::parse(&self.level).ok_or_else(|| {
                Failure::internal("The server could not read a saved release level")
            })?,
            label: self.label,
            version: VersionId(self.version_id),
            release: ReleaseId(self.release_id),
            at: self.at,
            obsolete: self.obsolete,
        })
    }
}

fn revision_select() -> String {
    format!(
        "select r.item_id, r.level, r.label, r.version_id, r.release_id, {} as at,
                exists (select 1 from obsoletions o
                         where o.item_id = r.item_id and o.level = r.level
                           and o.label = r.label) as obsolete
           from revisions r",
        ms("r.at")
    )
}

async fn revisions_where(c: &mut PgConnection, filter: &str, id: Uuid) -> Result<Vec<Revision>> {
    let rows: Vec<RevisionRow> = sqlx::query_as(&format!(
        "{} where {filter} order by r.at, r.level",
        revision_select()
    ))
    .bind(id)
    .fetch_all(&mut *c)
    .await?;
    rows.into_iter().map(RevisionRow::into_revision).collect()
}

/// The revisions an item was released as, oldest first.
pub async fn item_revisions(s: &AppState, caller: &Caller, p: OnItem) -> Result<Vec<Revision>> {
    let mut c = s.pool.acquire().await?;
    item_info(&mut c, caller, p.item).await?;
    revisions_where(&mut c, "r.item_id = $1", p.item.0).await
}

/// What an item was released as so far, for its next revision.
async fn history(c: &mut PgConnection, item: ItemId) -> Result<History> {
    let latest = |level: &'static str| {
        format!(
            "select label from revisions where item_id = $1 and level = '{level}'
              order by at desc limit 1"
        )
    };
    let production: Option<String> = sqlx::query_scalar(&latest("production"))
        .bind(item.0)
        .fetch_optional(&mut *c)
        .await?;
    let prototype: Option<String> = sqlx::query_scalar(&latest("prototype"))
        .bind(item.0)
        .fetch_optional(&mut *c)
        .await?;
    let since: i64 = sqlx::query_scalar(
        "select count(*) from revisions
          where item_id = $1 and level = 'prototype'
            and at > coalesce((select max(at) from revisions
                                where item_id = $1 and level = 'production'),
                              '-infinity'::timestamptz)",
    )
    .bind(item.0)
    .fetch_one(&mut *c)
    .await?;
    Ok(History {
        production,
        prototype,
        prototypes_since_production: since as u32,
    })
}

/// Fills in what each version was released as, and the release waiting for
/// review that holds it.
pub(crate) async fn attach(c: &mut PgConnection, versions: &mut [Version]) -> Result<()> {
    if versions.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = versions.iter().map(|v| v.id.0).collect();
    let rows: Vec<RevisionRow> = sqlx::query_as(&format!(
        "{} where r.version_id = any($1) order by r.at, r.level",
        revision_select()
    ))
    .bind(&ids)
    .fetch_all(&mut *c)
    .await?;
    let mut by_version: HashMap<Uuid, Vec<Revision>> = HashMap::new();
    for r in rows {
        let r = r.into_revision()?;
        by_version.entry(r.version.0).or_default().push(r);
    }
    let reviews: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "select l.version_id, l.release_id from release_lines l
           join releases r on r.id = l.release_id
          where r.state = 'in_review' and l.version_id = any($1)",
    )
    .bind(&ids)
    .fetch_all(&mut *c)
    .await?;
    let reviews: HashMap<Uuid, Uuid> = reviews.into_iter().collect();
    for v in versions {
        v.revisions = by_version.remove(&v.id.0).unwrap_or_default();
        v.in_review = reviews.get(&v.id.0).copied().map(ReleaseId);
    }
    Ok(())
}

/// A revision made Obsolete: never undone. Releasing at its level is what
/// it asks (an approver's, where the level needs approval).
pub async fn make_obsolete(s: &AppState, caller: &Caller, p: Obsolete) -> Result<Revision> {
    let mut tx = s.pool.begin().await?;
    let info = item_info(&mut tx, caller, p.item).await?;
    let lifecycle = effective(&mut tx, caller.org, info.project).await?;
    // who approves the level's releases (approvers, or admins only)
    let approval = lifecycle.approval.get(p.level);
    let need = if approval.needed {
        approval.by
    } else {
        Role::Editor
    };
    auth::need(info.role, need, "make revisions obsolete")?;
    let label = p.revision.trim();
    let exists: bool = sqlx::query_scalar(
        "select exists (select 1 from revisions where item_id = $1 and level = $2 and label = $3)",
    )
    .bind(p.item.0)
    .bind(p.level.as_str())
    .bind(label)
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        return Err(Failure::not_found(format!(
            "{} does not have a {} revision {label}",
            info.title,
            p.level.as_str()
        )));
    }
    sqlx::query(
        "insert into obsoletions (item_id, level, label, by_user, reason) values ($1, $2, $3, $4, $5)",
    )
    .bind(p.item.0)
    .bind(p.level.as_str())
    .bind(label)
    .bind(caller.user.0)
    .bind(p.reason.trim())
    .execute(&mut *tx)
    .await
    .map_err(|e| match Failure::from(e) {
        f if f.code == ErrorCode::Conflict => Failure::conflict(format!("{label} is already obsolete")),
        f => f,
    })?;
    let revision = revisions_where(&mut tx, "r.item_id = $1", p.item.0)
        .await?
        .into_iter()
        .find(|r| r.level == p.level && r.label == label)
        .ok_or_else(|| Failure::internal("The revision could not be found"))?;
    caller
        .audit(
            &mut tx,
            "revision.obsolete",
            p.item.0,
            json!({"level": p.level, "label": label, "reason": p.reason}),
        )
        .await?;
    caller
        .emit(
            &mut tx,
            Some(info.project),
            Event::RevisionObsoleted {
                revision: revision.clone(),
            },
        )
        .await?;
    tx.commit().await?;
    Ok(revision)
}

// ------------------------------------------------------------------ plan

struct ItemInfo {
    project: ProjectId,
    title: String,
    role: Role,
}

/// The item, in the caller's org, its latest title and the caller's role
/// in its project.
async fn item_info(c: &mut PgConnection, caller: &Caller, item: ItemId) -> Result<ItemInfo> {
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "select i.project_id,
                (select v.title from versions v where v.item_id = i.id
                  order by v.number desc limit 1)
           from items i join projects p on p.id = i.project_id
          where i.id = $1 and p.org_id = $2",
    )
    .bind(item.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *c)
    .await?;
    let Some((project, title)) = row else {
        return Err(Failure::not_found("That item does not exist"));
    };
    let project = ProjectId(project);
    let role = auth::role(c, caller, project).await?;
    Ok(ItemInfo {
        project,
        title,
        role,
    })
}

/// A version of an item, as a release needs it.
struct Held {
    item: ItemId,
    version: VersionId,
    branch: BranchId,
    number: u32,
    title: String,
    kind: ItemKind,
    project: ProjectId,
}

async fn version_of(c: &mut PgConnection, caller: &Caller, at: At) -> Result<Held> {
    // its branch's row shared: a delete of it waits, or is seen
    let row: Option<(Uuid, i32, String, String, Uuid, bool)> = sqlx::query_as(
        "select v.branch_id, v.number, v.title, i.kind, i.project_id, b.deleted_at is not null
           from versions v join items i on i.id = v.item_id
           join projects p on p.id = i.project_id
           join branches b on b.id = v.branch_id
          where v.id = $1 and v.item_id = $2 and p.org_id = $3
            for share of b",
    )
    .bind(at.version.0)
    .bind(at.item.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *c)
    .await?;
    let Some((branch, number, title, kind, project, deleted)) = row else {
        return Err(Failure::invalid("That version belongs to another item"));
    };
    if deleted {
        return Err(Failure::invalid(format!(
            "The branch of {title} v{number} was deleted"
        )));
    }
    Ok(Held {
        item: at.item,
        version: at.version,
        branch: BranchId(branch),
        number: number as u32,
        title,
        kind: ItemKind::parse(&kind)
            .ok_or_else(|| Failure::internal("The server could not read a saved item type"))?,
        project: ProjectId(project),
    })
}

/// What a version uses: `(item, version it names, what it follows, kind,
/// count)`.
async fn uses_of(
    c: &mut PgConnection,
    version: VersionId,
) -> Result<Vec<(Uuid, Uuid, Option<Follow>, String, i32)>> {
    let rows: Vec<(Uuid, Uuid, Option<Uuid>, bool, String, i32)> = sqlx::query_as(
        "select to_item, to_version, follows, follows_main, kind, count from version_refs
          where version_id = $1 order by to_item",
    )
    .bind(version.0)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(item, v, branch, main, kind, count)| {
            (
                item,
                v,
                crate::ops::items::follow(branch, main),
                kind,
                count,
            )
        })
        .collect())
}

/// Main: the item's latest Production release's version, if it has one.
async fn main_of(c: &mut PgConnection, item: Uuid) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar(
        "select version_id from revisions where item_id = $1 and level = 'production'
          order by at desc limit 1",
    )
    .bind(item)
    .fetch_optional(&mut *c)
    .await?)
}

/// The newest Production revision a version comes from through its parents
/// and what was merged into them (not itself): what it is based on.
async fn based_on(c: &mut PgConnection, version: VersionId) -> Result<Option<Revision>> {
    let at: Option<Uuid> = sqlx::query_scalar(
        "with recursive up (id, depth) as (
             select p.id, 1 from versions v
               cross join lateral (values (v.parent_id), (v.merged_id)) p (id)
              where v.id = $1 and p.id is not null
             union
             select p.id, up.depth + 1 from versions v join up on v.id = up.id
               cross join lateral (values (v.parent_id), (v.merged_id)) p (id)
              where p.id is not null
         )
         select up.id from up
          where exists (select 1 from revisions r
                         where r.version_id = up.id and r.level = 'production')
          order by up.depth limit 1",
    )
    .bind(version.0)
    .fetch_optional(&mut *c)
    .await?;
    let Some(at) = at else {
        return Ok(None);
    };
    Ok(
        revisions_where(c, "r.version_id = $1 and r.level = 'production'", at)
            .await?
            .pop(),
    )
}

async fn head_of(c: &mut PgConnection, branch: Uuid) -> Result<Uuid> {
    Ok(
        sqlx::query_scalar("select head_id from branches where id = $1")
            .bind(branch)
            .fetch_one(&mut *c)
            .await?,
    )
}

/// The release waiting for review that holds the item, if one does.
async fn in_review(c: &mut PgConnection, item: ItemId) -> Result<Option<ReleaseId>> {
    let r: Option<Uuid> = sqlx::query_scalar(
        "select r.id from release_lines l join releases r on r.id = l.release_id
          where l.item_id = $1 and r.state in ('in_review', 'baking') limit 1",
    )
    .bind(item.0)
    .fetch_optional(&mut *c)
    .await?;
    Ok(r.map(ReleaseId))
}

/// The revision the version has at `level` or above, if any.
fn released_as(revs: &[Revision], level: Level) -> Option<&Revision> {
    revs.iter()
        .filter(|r| r.level >= level)
        .max_by_key(|r| (r.level == level, r.at))
}

/// What a line uses: `(item, version, kind, count)`.
type UseKey = (ItemId, VersionId, String, i32);

/// What a release froze that `item` uses in it, a copy of an interface apart:
/// `(item, version, kind, count)`.
async fn frozen_uses(
    c: &mut PgConnection,
    release: Uuid,
    item: Uuid,
) -> Result<Vec<(Uuid, Uuid, String, i32)>> {
    Ok(sqlx::query_as(
        "select uses_item, uses_version, kind, count from release_uses
          where release_id = $1 and item_id = $2 and kind <> 'interface'
          order by uses_item",
    )
    .bind(release)
    .bind(item)
    .fetch_all(&mut *c)
    .await?)
}

/// Whether the revision the line `l` has at `level` was released using `u`.
async fn froze(c: &mut PgConnection, level: Level, l: &Line, u: &Held) -> Result<bool> {
    let revs = revisions_where(c, "r.version_id = $1", l.version.0).await?;
    let Some(r) = released_as(&revs, level) else {
        return Ok(false);
    };
    let uses = frozen_uses(c, r.release.0, l.item.0).await?;
    Ok((uses.iter()).any(|(item, version, ..)| (*item, *version) == (u.item.0, u.version.0)))
}

/// The revision each line keeps, or none where it gets a new one. A line
/// keeps the revision it has at `level` or above only where it was released
/// using exactly what it uses now, and everything it uses keeps theirs: an
/// assembly at the same version that follows a part to a new revision holds
/// something new, so it is revised too.
async fn kept(
    c: &mut PgConnection,
    level: Level,
    lines: &HashMap<ItemId, (VersionId, Vec<UseKey>)>,
) -> Result<HashMap<ItemId, Option<Revision>>> {
    let mut out = HashMap::new();
    for (item, (version, uses)) in lines {
        let revs = revisions_where(c, "r.version_id = $1", version.0).await?;
        let Some(r) = released_as(&revs, level).cloned() else {
            out.insert(*item, None);
            continue;
        };
        let mut frozen = frozen_uses(c, r.release.0, item.0).await?;
        let mut now: Vec<(Uuid, Uuid, String, i32)> = uses
            .iter()
            .map(|(i, v, k, n)| (i.0, v.0, k.clone(), *n))
            .collect();
        frozen.sort();
        now.sort();
        out.insert(*item, (frozen == now).then_some(r));
    }
    // what uses something revised is revised too, all the way up
    loop {
        let mut changed = false;
        for (item, (_, uses)) in lines {
            let revised = |child: &ItemId| matches!(out.get(child), Some(None));
            if matches!(out.get(item), Some(Some(_)))
                && uses.iter().any(|(child, ..)| revised(child))
            {
                out.insert(*item, None);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Ok(out)
}

/// The required properties a version's model had no value for at its
/// commit, as its manifest says them.
async fn unset_of(c: &mut PgConnection, version: Uuid) -> Result<Vec<UnsetProperty>> {
    let v: Option<Option<sqlx::types::Json<Vec<UnsetProperty>>>> =
        sqlx::query_scalar("select manifest -> 'unset' from versions where id = $1")
            .bind(version)
            .fetch_optional(&mut *c)
            .await?;
    Ok(v.flatten().map(|j| j.0).unwrap_or_default())
}

/// The part numbers given to bodies of different shapes a version's manifest
/// lists: the app worked them out at the commit, so this
/// reads one stored field and works nothing out.
async fn clashes_of(c: &mut PgConnection, version: Uuid) -> Result<Vec<BodyNumberClash>> {
    let v: Option<Option<sqlx::types::Json<Vec<BodyNumberClash>>>> =
        sqlx::query_scalar("select manifest -> 'clashes' from versions where id = $1")
            .bind(version)
            .fetch_optional(&mut *c)
            .await?;
    Ok(v.flatten().map(|j| j.0).unwrap_or_default())
}

/// Why an algorithmic part's version cannot be released, as its manifest
/// says: its script does not build at its defaults, or its
/// part number does not change with every argument. The app worked it out at
/// the commit; this reads one stored field and runs nothing.
async fn script_refused(c: &mut PgConnection, version: Uuid) -> Result<Option<String>> {
    let v: Option<Option<String>> =
        sqlx::query_scalar("select manifest -> 'algo' ->> 'refused' from versions where id = $1")
            .bind(version)
            .fetch_optional(&mut *c)
            .await?;
    Ok(v.flatten())
}

/// "2 part numbers are given to bodies of different shapes".
fn clashes_said(n: usize) -> String {
    format!(
        "{n} part {} used for bodies with different shapes",
        if n == 1 { "number is" } else { "numbers are" }
    )
}

/// What releasing the picked items would hold; changes nothing.
pub async fn plan(s: &AppState, caller: &Caller, p: PlanRelease) -> Result<Plan> {
    let mut c = s.pool.acquire().await?;
    let role = auth::role(&mut c, caller, p.project).await?;
    auth::need(role, Role::Editor, "release")?;
    if p.items.is_empty() {
        return Err(Failure::invalid("Choose the items to release"));
    }
    let lifecycle = effective(&mut c, caller.org, p.project).await?;

    // a release at Production makes what it picks main
    let picked: HashMap<ItemId, VersionId> = p.items.iter().map(|a| (a.item, a.version)).collect();

    // what the picked use, and what that uses: each item once, at the first
    // version found; a second version is a problem
    let mut found: Vec<Held> = Vec::new();
    let mut seen: HashMap<ItemId, BTreeSet<VersionId>> = HashMap::new();
    let mut lines_uses: HashMap<ItemId, (VersionId, Vec<UseKey>)> = HashMap::new();
    // each with the release it is taken as it is in: one released already that
    // something uses pinned or by main, and what is in it, stay as they were
    // released, so the plan holds what the assembly shows.
    // What is picked is released anew, with what it follows now
    let mut queue: VecDeque<(At, Option<ReleaseId>)> =
        p.items.iter().map(|at| (*at, None)).collect();
    // the copies each part found has of other parts' items; those parts go
    // with the release where they are not released with the same
    let mut copies: HashMap<ItemId, BTreeMap<ItemId, Vec<InterfaceUse>>> = HashMap::new();
    let mut stood: HashMap<(ItemId, ItemId), Stands> = HashMap::new();
    let mut read = 0;
    loop {
        // what follows first: one used both ways is released anew, never left
        // as it was under something that shows it as it is now
        let next = queue.iter().position(|q| q.1.is_none()).unwrap_or(0);
        let Some((at, was)) = queue.remove(next) else {
            // everything found and used: what the parts since have copies of
            let versions: Vec<VersionId> = found[read..].iter().map(|v| v.version).collect();
            let of = interfaces::copies_of(&mut c, &versions).await?;
            let mut goes: Vec<ItemId> = vec![];
            for v in &found[read..] {
                let Some(of) = of.get(&v.version).cloned() else {
                    continue;
                };
                let revs = revisions_where(&mut c, "r.version_id = $1", v.version.0).await?;
                let stays = released_as(&revs, p.level).is_some();
                for (source, uses) in &of {
                    // one released already asks for nothing new
                    if stays || seen.contains_key(source) || goes.contains(source) {
                        continue;
                    }
                    let st = interfaces::stands(&mut c, p.level, *source, uses).await?;
                    if let Stands::Goes(version) = st {
                        goes.push(*source);
                        let at = At {
                            item: *source,
                            version,
                        };
                        queue.push_back((at, None));
                    } else {
                        stood.insert((v.item, *source), st);
                    }
                }
                copies.insert(v.item, of);
            }
            read = found.len();
            if queue.is_empty() {
                break;
            }
            continue;
        };
        let first = !seen.contains_key(&at.item);
        seen.entry(at.item).or_default().insert(at.version);
        if !first {
            continue;
        }
        let v = version_of(&mut c, caller, at).await?;
        let mut uses = Vec::new();
        if let Some(release) = was {
            for (item, version, kind, count) in frozen_uses(&mut c, release.0, at.item.0).await? {
                let (item, version) = (ItemId(item), VersionId(version));
                uses.push((item, version, kind, count));
                queue.push_back((At { item, version }, was));
            }
            lines_uses.insert(at.item, (at.version, uses));
            found.push(v);
            continue;
        }
        for (item, version, follows, kind, count) in uses_of(&mut c, at.version).await? {
            let version = match follows {
                Some(Follow::Branch(b)) => head_of(&mut c, b.0).await?,
                Some(Follow::Main) => match picked.get(&ItemId(item)) {
                    Some(v) if p.level == Level::Production => v.0,
                    _ => main_of(&mut c, item).await?.unwrap_or(version),
                },
                None => version,
            };
            let (item, version) = (ItemId(item), VersionId(version));
            uses.push((item, version, kind, count));
            let stays = !picked.contains_key(&item) && !matches!(follows, Some(Follow::Branch(_)));
            let was = match stays {
                true => {
                    let revs = revisions_where(&mut c, "r.version_id = $1", version.0).await?;
                    released_as(&revs, p.level).map(|r| r.release)
                }
                false => None,
            };
            queue.push_back((At { item, version }, was));
        }
        lines_uses.insert(at.item, (at.version, uses));
        found.push(v);
    }
    let kept = kept(&mut c, p.level, &lines_uses).await?;
    let version_in: HashMap<ItemId, VersionId> =
        found.iter().map(|v| (v.item, v.version)).collect();
    let beside: Vec<ItemId> = found.iter().map(|v| v.item).collect();

    let mut lines = Vec::with_capacity(found.len());
    for v in found {
        let revs = revisions_where(&mut c, "r.version_id = $1", v.version.0).await?;
        let mut problems = Vec::new();
        let (now, becomes) = match &kept[&v.item] {
            Some(r) => (Some(r.clone()), None),
            None => {
                if let Some(proto) = revs.iter().find(|r| r.level == Level::Prototype) {
                    problems.push(Problem::OnlyPrototype {
                        label: proto.label.clone(),
                    });
                }
                let latest = revisions_where(&mut c, "r.item_id = $1", v.item.0)
                    .await?
                    .into_iter()
                    .max_by_key(|r| (r.level, r.at));
                let next =
                    lifecycle
                        .schemes(v.kind)
                        .next(p.level, &history(&mut c, v.item).await?, None);
                if next.is_err() {
                    problems.push(Problem::NeedsLabel);
                }
                (latest, next.ok())
            }
        };
        let holder: Option<(Uuid, String)> = sqlx::query_as(
            "select u.id, u.name from locks l join users u on u.id = l.user_id
              where l.branch_id = $1",
        )
        .bind(v.branch.0)
        .fetch_optional(&mut *c)
        .await?;
        if let Some((user, name)) = holder
            && user != caller.user.0
        {
            problems.push(Problem::Editing {
                by: UserRef {
                    id: UserId(user),
                    name,
                },
            });
        }
        if let Some(release) = in_review(&mut c, v.item).await? {
            problems.push(Problem::InReview { release });
        }
        let unset = unset_of(&mut c, v.version.0).await?;
        if !unset.is_empty() {
            problems.push(Problem::RequiredUnset { unset });
        }
        let clashes = clashes_of(&mut c, v.version.0).await?;
        if !clashes.is_empty() {
            problems.push(Problem::BodyNumbersClash { clashes });
        }
        if let Some(why) = script_refused(&mut c, v.version.0).await? {
            problems.push(Problem::ScriptRefused { why });
        }
        let mut from: Vec<ItemId> = vec![];
        for (source, uses) in copies.get(&v.item).into_iter().flatten() {
            let (changed, gone) = match version_in.get(source) {
                Some(at) => {
                    from.push(*source);
                    interfaces::moved(&mut c, at.0, uses).await?
                }
                None => match stood.remove(&(v.item, *source)) {
                    Some(Stands::Moved(changed, gone)) => (changed, gone),
                    _ => continue,
                },
            };
            if !changed.is_empty() || !gone.is_empty() {
                problems.push(Problem::InterfaceMoved {
                    item: *source,
                    title: item_title(&mut c, *source).await?,
                    changed,
                    gone,
                });
            }
        }
        // released parts its new revision leaves with its old items: said,
        // never refused
        if v.kind == ItemKind::Part && kept[&v.item].is_none() {
            let users =
                interfaces::left_behind(&mut c, caller, p.level, v.item, v.version, &beside)
                    .await?;
            if !users.is_empty() {
                problems.push(Problem::InterfaceUsers { users });
            }
        }
        let versions = &seen[&v.item];
        if versions.len() > 1 {
            problems.push(Problem::TwoVersions {
                versions: versions.iter().copied().collect(),
            });
        }
        let based_on = based_on(&mut c, v.version).await?;
        // what it uses among the lines, each once, for the tree
        let mut uses: Vec<ItemId> = Vec::new();
        for (child, ..) in &lines_uses[&v.item].1 {
            if *child != v.item && !uses.contains(child) {
                uses.push(*child);
            }
        }
        lines.push(PlanLine {
            item: v.item,
            kind: v.kind,
            title: v.title,
            version: v.version,
            number: v.number,
            now,
            becomes,
            based_on,
            problems,
            uses,
            interfaces: from,
        });
    }
    // part numbers other items hold, or its configurations share: worked out for the release as a whole, its lines
    // against each other too
    let at: Vec<_> = lines
        .iter()
        .map(|l| (l.item, l.version, l.title.clone()))
        .collect();
    let mut numbers = crate::ops::part_numbers::problems(&mut c, caller.org.0, &at).await?;
    for l in &mut lines {
        if let Some(mut ps) = numbers.remove(&l.item) {
            // a holder in a project the caller is not in: its number alone
            for p in &mut ps {
                if let Problem::NumberHeld { holders } = p {
                    crate::ops::part_numbers::hide_unseen(&mut c, caller, holders).await?;
                }
            }
            l.problems.extend(ps);
        }
    }
    Ok(Plan {
        level: p.level,
        lines,
        approval: *lifecycle.approval.get(p.level),
    })
}

// ------------------------------------------------------------------ submit

/// Releases the lines at once, or sends them for review where the level
/// asks for approval.
pub async fn submit(s: &AppState, caller: &Caller, p: SubmitRelease) -> Result<Release> {
    let mut tx = s.pool.begin().await?;
    let role = auth::role(&mut tx, caller, p.project).await?;
    auth::need(role, Role::Editor, "release")?;
    if p.lines.is_empty() {
        return Err(Failure::invalid("A release needs at least one item"));
    }
    let mut items: Vec<Uuid> = p.lines.iter().map(|l| l.item.0).collect();
    items.sort();
    if items.windows(2).any(|w| w[0] == w[1]) {
        return Err(Failure::invalid("An item can only be in a release once"));
    }
    // two releases in one organisation take turns, first of all: one of two
    // giving one part number at once is refused
    sqlx::query("select pg_advisory_xact_lock(hashtext('pdm_part_numbers'), hashtext($1))")
        .bind(caller.org.0.to_string())
        .execute(&mut *tx)
        .await?;
    // two releases of the same items take turns
    for id in &items {
        sqlx::query("select 1 from items where id = $1 for update")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }

    let mut held: HashMap<ItemId, Held> = HashMap::new();
    for l in &p.lines {
        let v = version_of(
            &mut tx,
            caller,
            At {
                item: l.item,
                version: l.version,
            },
        )
        .await?;
        if v.project != p.project {
            let r = auth::role(&mut tx, caller, v.project).await?;
            auth::need(r, Role::Editor, &format!("release {}", v.title))?;
        }
        if in_review(&mut tx, l.item).await?.is_some() {
            return Err(Failure::conflict(format!(
                "{} is in another release that is still waiting for review",
                v.title
            )));
        }
        // required properties not set: not released, whoever asks
        let unset: usize = unset_of(&mut tx, l.version.0)
            .await?
            .iter()
            .map(UnsetProperty::count)
            .sum();
        if unset > 0 {
            return Err(Failure::invalid(format!(
                "{} cannot be released yet, because {unset} required {} not set",
                v.title,
                if unset == 1 { "value is" } else { "values are" }
            )));
        }
        // part numbers given to bodies of different shapes: not released,
        // whoever asks
        let clashes = clashes_of(&mut tx, l.version.0).await?.len();
        if clashes > 0 {
            return Err(Failure::invalid(format!(
                "{} cannot be released yet. {}",
                v.title,
                clashes_said(clashes)
            )));
        }
        // an algorithmic part whose script does not build: not released,
        // whoever asks
        if let Some(why) = script_refused(&mut tx, l.version.0).await? {
            return Err(Failure::invalid(format!(
                "{} cannot be released yet. {why}",
                v.title
            )));
        }
        held.insert(l.item, v);
    }
    // part numbers other items hold, or its configurations share: not
    // released, whoever asks
    let at: Vec<_> = p
        .lines
        .iter()
        .map(|l| (l.item, l.version, held[&l.item].title.clone()))
        .collect();
    let numbers = crate::ops::part_numbers::problems(&mut tx, caller.org.0, &at).await?;
    for (item, _, title) in &at {
        if let Some(why) = numbers.get(item).and_then(|ps| {
            ps.iter()
                .find_map(|p| crate::ops::part_numbers::refused(title, p))
        }) {
            return Err(Failure::invalid(why));
        }
    }

    // everything a line uses is in the release, at the version it uses
    let mut uses = Vec::new();
    for l in &p.lines {
        let v = &held[&l.item];
        for (item, version, follows, kind, count) in uses_of(&mut tx, l.version).await? {
            let item = ItemId(item);
            let Some(u) = held.get(&item) else {
                let title = item_title(&mut tx, item).await?;
                return Err(Failure::invalid(format!(
                    "{} uses {title}, which is not in this release",
                    v.title
                )));
            };
            match follows {
                None if u.version.0 != version => {
                    return Err(Failure::invalid(format!(
                        "{} uses a different version of {} from the one in this release",
                        v.title, u.title
                    )));
                }
                Some(Follow::Branch(b)) if u.branch != b => {
                    return Err(Failure::invalid(format!(
                        "{} follows a branch of {}, but the version in this release is on another branch",
                        v.title, u.title
                    )));
                }
                // main as it is, as this release makes it, or as it was when
                // this version was released, which it keeps
                Some(Follow::Main)
                    if main_of(&mut tx, item.0).await? != Some(u.version.0)
                        && !froze(&mut tx, p.level, l, u).await?
                        && !(p.level == Level::Production
                            && revisions_where(
                                &mut tx,
                                "r.version_id = $1 and r.level = 'production'",
                                u.version.0,
                            )
                            .await?
                            .is_empty()) =>
                {
                    return Err(Failure::conflict(format!(
                        "{} follows main of {}, which now has a newer version. Start the release again.",
                        v.title, u.title
                    )));
                }
                _ => {}
            }
            uses.push((l.item, item, u.version, kind, count));
        }
    }
    // what a part has copies of is in the release as the copies are, or
    // released so already: whoever asks
    let versions: Vec<VersionId> = p.lines.iter().map(|l| l.version).collect();
    let copies = interfaces::copies_of(&mut tx, &versions).await?;
    let mut from = Vec::new();
    for l in &p.lines {
        let Some(of) = copies.get(&l.version) else {
            continue;
        };
        let title = &held[&l.item].title;
        let revs = revisions_where(&mut tx, "r.version_id = $1", l.version.0).await?;
        let stays = released_as(&revs, p.level).is_some();
        for (source, copied) in of {
            let (changed, gone) = match held.get(source) {
                Some(u) => {
                    from.push((l.item, *source, u.version, copied.len() as i32));
                    interfaces::moved(&mut tx, u.version.0, copied).await?
                }
                None if stays => continue,
                None => match interfaces::stands(&mut tx, p.level, *source, copied).await? {
                    Stands::Released => continue,
                    Stands::Moved(changed, gone) => (changed, gone),
                    Stands::Goes(_) => {
                        let source = item_title(&mut tx, *source).await?;
                        return Err(Failure::invalid(format!(
                            "{title} uses the interface of {source}. Release {source} with it."
                        )));
                    }
                },
            };
            if !changed.is_empty() || !gone.is_empty() {
                let source = item_title(&mut tx, *source).await?;
                return Err(Failure::invalid(interfaces::moved_said(
                    title, &source, &changed, &gone,
                )));
            }
        }
    }

    // each line's revision: the one it keeps (kept), or its next
    let lifecycle = effective(&mut tx, caller.org, p.project).await?;
    let lines_uses: HashMap<ItemId, (VersionId, Vec<UseKey>)> = p
        .lines
        .iter()
        .map(|l| {
            let uses = uses
                .iter()
                .filter(|u| u.0 == l.item)
                .map(|(_, item, version, kind, count)| (*item, *version, kind.clone(), *count))
                .collect();
            (l.item, (l.version, uses))
        })
        .collect();
    let kept = kept(&mut tx, p.level, &lines_uses).await?;
    uses.extend(
        from.into_iter()
            .map(|(item, source, version, n)| (item, source, version, "interface".into(), n)),
    );
    let mut named: Vec<(&Line, String, bool)> = Vec::with_capacity(p.lines.len());
    for l in &p.lines {
        let v = &held[&l.item];
        if let Some(r) = &kept[&l.item] {
            named.push((l, r.label.clone(), true));
            continue;
        }
        let schemes = lifecycle.schemes(v.kind);
        let hist = history(&mut tx, l.item).await?;
        let label = match l.revision.as_deref() {
            Some(label) => {
                schemes
                    .check(p.level, &hist, label)
                    .map_err(|e| Failure::invalid(format!("{}: {e}", v.title)))?;
                label.trim().to_string()
            }
            None => schemes
                .next(p.level, &hist, l.raise)
                .map_err(|e| Failure::invalid(format!("{}: {e}", v.title)))?,
        };
        named.push((l, label, false));
    }

    let approval = *lifecycle.approval.get(p.level);
    // a part with configurations it revises is baked before it is made, and
    // an assembly using sets of an algorithmic part's arguments
    let mut bakes = false;
    for (l, _, stays) in &named {
        bakes |= !*stays
            && match held[&l.item].kind {
                ItemKind::Part => {
                    super::outputs::configurations_of(&mut tx, l.version.0)
                        .await?
                        .len()
                        > 1
                }
                ItemKind::Assembly => !super::outputs::sets_of(&mut tx, l.version.0)
                    .await?
                    .is_empty(),
                ItemKind::Drawing => false,
            };
    }
    let state = if approval.needed {
        ReleaseState::InReview
    } else if bakes {
        ReleaseState::Baking
    } else {
        ReleaseState::Released
    };
    sqlx::query(
        "insert into releases (id, project_id, level, state, message, approvers_needed,
                               submitted_by, decided_at, submitted_device, approved_by)
         values ($1, $2, $3, $4, $5, $6, $7,
                 case when $4 = 'released' then now() end, $8, $9)",
    )
    .bind(p.id.0)
    .bind(p.project.0)
    .bind(p.level.as_str())
    .bind(state.as_str())
    .bind(p.message.trim())
    .bind(if approval.needed {
        approval.approvers as i32
    } else {
        0
    })
    .bind(caller.user.0)
    .bind(caller.device.0)
    // kept with it: a change to the level's rule later is not this one's
    .bind(approval.by.as_str())
    .execute(&mut *tx)
    .await?;
    for (l, label, stays) in &named {
        // an item's own message, where it is released anew: one that stays
        // as it was is released by nothing here
        let message = if *stays {
            ""
        } else {
            l.message.as_deref().map_or("", str::trim)
        };
        sqlx::query(
            "insert into release_lines (release_id, item_id, version_id, revision, stays, message)
             values ($1, $2, $3, $4, $5, $6)",
        )
        .bind(p.id.0)
        .bind(l.item.0)
        .bind(l.version.0)
        .bind(label)
        .bind(stays)
        .bind(message)
        .execute(&mut *tx)
        .await?;
    }
    for (item, uses_item, version, kind, count) in &uses {
        sqlx::query(
            "insert into release_uses (release_id, item_id, uses_item, uses_version, kind, count)
             values ($1, $2, $3, $4, $5, $6)",
        )
        .bind(p.id.0)
        .bind(item.0)
        .bind(uses_item.0)
        .bind(version.0)
        .bind(kind)
        .bind(count)
        .execute(&mut *tx)
        .await?;
    }
    caller
        .audit(
            &mut tx,
            "release.submit",
            p.id.0,
            json!({"level": p.level, "lines": p.lines.len(), "state": state}),
        )
        .await?;
    if state != ReleaseState::InReview {
        settle(&mut tx, caller, p.id, p.project, p.level, state).await?;
    } else {
        caller
            .emit(
                &mut tx,
                Some(p.project),
                Event::ReleaseSubmitted {
                    release: p.id,
                    level: p.level,
                    lines: p.lines.len() as u32,
                    approvers_needed: approval.approvers,
                },
            )
            .await?;
    }
    let release = load_release(&mut tx, p.id).await?;
    tx.commit().await?;
    Ok(release)
}

/// A release approved, or needing no approval: made final at once, or
/// where it holds parts with configurations, baking: a
/// `geometry` output waits for each configuration, and it is made when the
/// last is done ([`baked`]) or not at all when one does not build
/// ([`not_released`]). `from` is the state its row has. Its items are
/// locked by the caller.
async fn settle(
    c: &mut PgConnection,
    caller: &Caller,
    id: ReleaseId,
    project: ProjectId,
    level: Level,
    from: ReleaseState,
) -> Result<()> {
    let configurations = super::outputs::create_geometry(c, id).await?;
    if configurations == 0 {
        if from != ReleaseState::Released {
            sqlx::query("update releases set state = 'released', decided_at = now() where id = $1")
                .bind(id.0)
                .execute(&mut *c)
                .await?;
        }
        return finish(c, caller, id, project, level).await;
    }
    if from != ReleaseState::Baking {
        sqlx::query("update releases set state = 'baking' where id = $1")
            .bind(id.0)
            .execute(&mut *c)
            .await?;
    }
    caller
        .emit(
            c,
            Some(project),
            Event::ReleaseBaking {
                release: id,
                level,
                configurations,
            },
        )
        .await
}

/// Every configuration a baking release holds is baked: it is made.
pub(crate) async fn baked(
    c: &mut PgConnection,
    caller: &Caller,
    id: ReleaseId,
    project: ProjectId,
    level: Level,
) -> Result<()> {
    let mut items: Vec<Uuid> =
        sqlx::query_scalar("select item_id from release_lines where release_id = $1")
            .bind(id.0)
            .fetch_all(&mut *c)
            .await?;
    items.sort();
    for item in &items {
        sqlx::query("select 1 from items where id = $1 for update")
            .bind(item)
            .execute(&mut *c)
            .await?;
    }
    sqlx::query("update releases set state = 'released', decided_at = now() where id = $1")
        .bind(id.0)
        .execute(&mut *c)
        .await?;
    finish(c, caller, id, project, level).await
}

/// A configuration a baking release holds does not build: no release is
/// made, and what it held is Draft again.
pub(crate) async fn not_released(
    c: &mut PgConnection,
    caller: &Caller,
    id: ReleaseId,
    project: ProjectId,
    why: &str,
) -> Result<()> {
    sqlx::query(
        "update releases set state = 'not_released', decided_at = now(), comment = $2
          where id = $1",
    )
    .bind(id.0)
    .bind(why)
    .execute(&mut *c)
    .await?;
    caller
        .audit(c, "release.not_released", id.0, json!({"why": why}))
        .await?;
    caller
        .emit(
            c,
            Some(project),
            Event::ReleaseNotReleased {
                release: id,
                why: why.to_string(),
            },
        )
        .await
}

/// The release made final: its new revisions written, told.
async fn finish(
    c: &mut PgConnection,
    caller: &Caller,
    id: ReleaseId,
    project: ProjectId,
    level: Level,
) -> Result<()> {
    sqlx::query(
        "insert into revisions (item_id, level, label, version_id, release_id, at)
         select l.item_id, $2, l.revision, l.version_id, l.release_id, clock_timestamp()
           from release_lines l where l.release_id = $1 and not l.stays",
    )
    .bind(id.0)
    .bind(level.as_str())
    .execute(&mut *c)
    .await
    .map_err(|e| match Failure::from(e) {
        f if f.code == ErrorCode::Conflict => Failure::conflict(
            "One of the revisions in this release already exists. Start the release again.",
        ),
        f => f,
    })?;
    // what it hands on, made on the computer that submitted it
    super::outputs::create(c, id).await?;
    let revisions = revisions_where(c, "r.release_id = $1", id.0).await?;
    caller
        .emit(
            c,
            Some(project),
            Event::Released {
                release: id,
                level,
                revisions,
            },
        )
        .await
}

// ------------------------------------------------------------------ review

struct Pending {
    project: ProjectId,
    level: Level,
    approvers_needed: u32,
}

/// A role as the database keeps it.
fn stored_role(s: &str) -> Result<Role> {
    Role::parse(s).ok_or_else(|| Failure::internal("The server could not read a saved role"))
}

/// A release waiting for review, held to the end of the transaction, and
/// the caller's role in its project, which must allow approving.
async fn pending(c: &mut PgConnection, caller: &Caller, id: ReleaseId) -> Result<Pending> {
    let row: Option<(Uuid, String, String, Uuid, i32, String)> = sqlx::query_as(
        "select r.project_id, r.level, r.state, r.submitted_by, r.approvers_needed,
                r.approved_by
           from releases r join projects p on p.id = r.project_id
          where r.id = $1 and p.org_id = $2 for update of r",
    )
    .bind(id.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *c)
    .await?;
    let Some((project, level, state, submitted_by, needed, by)) = row else {
        return Err(Failure::not_found("That release does not exist"));
    };
    let project = ProjectId(project);
    let role = auth::role(c, caller, project).await?;
    // approvers and admins, or admins only, as the release was submitted
    auth::need(role, stored_role(&by)?, "review this release")?;
    if state != "in_review" {
        return Err(Failure::conflict(format!(
            "This release is already {}",
            state.replace('_', " ")
        )));
    }
    if submitted_by == caller.user.0 {
        return Err(Failure::forbidden(
            "You submitted this release, so someone else must review it",
        ));
    }
    Ok(Pending {
        project,
        level: Level::parse(&level)
            .ok_or_else(|| Failure::internal("The server could not read a saved release level"))?,
        approvers_needed: needed as u32,
    })
}

/// An approver approves the exact versions it holds; the last one needed
/// makes it final.
pub async fn approve(s: &AppState, caller: &Caller, p: OnRelease) -> Result<Release> {
    let mut tx = s.pool.begin().await?;
    let r = pending(&mut tx, caller, p.release).await?;
    sqlx::query("insert into approvals (release_id, user_id) values ($1, $2)")
        .bind(p.release.0)
        .bind(caller.user.0)
        .execute(&mut *tx)
        .await
        .map_err(|e| match Failure::from(e) {
            f if f.code == ErrorCode::Conflict => {
                Failure::conflict("You have already approved this release")
            }
            f => f,
        })?;
    let approvals: i64 = sqlx::query_scalar("select count(*) from approvals where release_id = $1")
        .bind(p.release.0)
        .fetch_one(&mut *tx)
        .await?;
    caller
        .audit(
            &mut tx,
            "release.approve",
            p.release.0,
            json!({"approvals": approvals}),
        )
        .await?;
    if approvals as u32 >= r.approvers_needed {
        let mut items: Vec<Uuid> =
            sqlx::query_scalar("select item_id from release_lines where release_id = $1")
                .bind(p.release.0)
                .fetch_all(&mut *tx)
                .await?;
        items.sort();
        for id in &items {
            sqlx::query("select 1 from items where id = $1 for update")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        settle(
            &mut tx,
            caller,
            p.release,
            r.project,
            r.level,
            ReleaseState::InReview,
        )
        .await?;
    } else {
        caller
            .emit(
                &mut tx,
                Some(r.project),
                Event::ReleaseApproved {
                    release: p.release,
                    approvals: approvals as u32,
                    approvers_needed: r.approvers_needed,
                },
            )
            .await?;
    }
    let release = load_release(&mut tx, p.release).await?;
    tx.commit().await?;
    Ok(release)
}

/// An approver rejects it, saying why: everything it held is Draft again.
pub async fn reject(s: &AppState, caller: &Caller, p: Reject) -> Result<Release> {
    let comment = p.comment.trim();
    if comment.is_empty() {
        return Err(Failure::invalid("Type the reason for rejecting it"));
    }
    let mut tx = s.pool.begin().await?;
    let r = pending(&mut tx, caller, p.release).await?;
    sqlx::query(
        "update releases set state = 'rejected', decided_at = now(), rejected_by = $2, comment = $3
          where id = $1",
    )
    .bind(p.release.0)
    .bind(caller.user.0)
    .bind(comment)
    .execute(&mut *tx)
    .await?;
    caller
        .audit(
            &mut tx,
            "release.reject",
            p.release.0,
            json!({"comment": comment}),
        )
        .await?;
    caller
        .emit(
            &mut tx,
            Some(r.project),
            Event::ReleaseRejected {
                release: p.release,
                comment: comment.to_string(),
            },
        )
        .await?;
    let release = load_release(&mut tx, p.release).await?;
    tx.commit().await?;
    Ok(release)
}

pub async fn get(s: &AppState, caller: &Caller, p: OnRelease) -> Result<Release> {
    let mut c = s.pool.acquire().await?;
    let project: Option<Uuid> = sqlx::query_scalar(
        "select r.project_id from releases r join projects p on p.id = r.project_id
          where r.id = $1 and p.org_id = $2",
    )
    .bind(p.release.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *c)
    .await?;
    let Some(project) = project else {
        return Err(Failure::not_found("That release does not exist"));
    };
    auth::role(&mut c, caller, ProjectId(project)).await?;
    load_release(&mut c, p.release).await
}

/// Releases in the projects the caller sees, newest first; waiting for the
/// caller: in review, theirs to approve (an admins-only release an admin's
/// alone), not approved by them yet.
pub async fn list(s: &AppState, caller: &Caller, q: ReleaseQuery) -> Result<Vec<Release>> {
    let mut c = s.pool.acquire().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "select r.id from releases r join projects p on p.id = r.project_id
          where p.org_id = $1
            and ($2::uuid is null or r.project_id = $2)
            and ($3::text is null or r.state = $3)
            and ($6 or exists (select 1 from memberships m
                                where m.project_id = r.project_id and m.user_id = $5))
            and (not $4 or (r.state = 'in_review' and r.submitted_by <> $5
                 and not exists (select 1 from approvals a
                                  where a.release_id = r.id and a.user_id = $5)
                 and ($6 or exists (select 1 from memberships m
                                     where m.project_id = r.project_id and m.user_id = $5
                                       and (m.role = 'admin'
                                            or (m.role = 'approver'
                                                and r.approved_by = 'approver'))))))
            and (not $7 or r.submitted_by = $5)
          order by r.submitted_at desc limit 200",
    )
    .bind(caller.org.0)
    .bind(q.project.map(|p| p.0))
    .bind(q.state.map(ReleaseState::as_str))
    .bind(q.waiting_for_me)
    .bind(caller.user.0)
    .bind(caller.admin)
    .bind(q.submitted_by_me)
    .fetch_all(&mut *c)
    .await?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        out.push(load_release(&mut c, ReleaseId(id)).await?);
    }
    Ok(out)
}

async fn item_title(c: &mut PgConnection, item: ItemId) -> Result<String> {
    let t: Option<String> = sqlx::query_scalar(&format!(
        "select title from versions v where item_id = $1 and {}
              order by number desc limit 1",
        crate::ops::items::LIVE
    ))
    .bind(item.0)
    .fetch_optional(&mut *c)
    .await?;
    Ok(t.unwrap_or_else(|| "an item".into()))
}

#[derive(sqlx::FromRow)]
struct ReleaseRow {
    project_id: Uuid,
    level: String,
    state: String,
    message: String,
    approvers_needed: i32,
    approved_by: String,
    submitted_by: Uuid,
    submitted_by_name: String,
    submitted_at: i64,
    decided_at: Option<i64>,
    rejected_by: Option<Uuid>,
    rejected_by_name: Option<String>,
    comment: Option<String>,
}

pub(crate) async fn load_release(c: &mut PgConnection, id: ReleaseId) -> Result<Release> {
    let r: ReleaseRow = sqlx::query_as(&format!(
        "select r.project_id, r.level, r.state, r.message, r.approvers_needed, r.approved_by,
                r.submitted_by, su.name as submitted_by_name, {} as submitted_at,
                {} as decided_at, r.rejected_by, ru.name as rejected_by_name, r.comment
           from releases r join users su on su.id = r.submitted_by
           left join users ru on ru.id = r.rejected_by
          where r.id = $1",
        ms("r.submitted_at"),
        ms("r.decided_at")
    ))
    .bind(id.0)
    .fetch_one(&mut *c)
    .await?;
    #[allow(clippy::type_complexity)]
    let lines: Vec<(Uuid, String, String, Uuid, i32, String, bool, String)> = sqlx::query_as(
        "select l.item_id, i.kind, v.title, l.version_id, v.number, l.revision, l.stays,
                l.message
           from release_lines l join items i on i.id = l.item_id
           join versions v on v.id = l.version_id
          where l.release_id = $1 order by lower(v.title)",
    )
    .bind(id.0)
    .fetch_all(&mut *c)
    .await?;
    let uses: Vec<(Uuid, Uuid, Uuid, String, i32)> = sqlx::query_as(
        "select item_id, uses_item, uses_version, kind, count from release_uses
          where release_id = $1 order by item_id, uses_item",
    )
    .bind(id.0)
    .fetch_all(&mut *c)
    .await?;
    let approvals: Vec<(Uuid, String, i64)> = sqlx::query_as(&format!(
        "select a.user_id, u.name, {} from approvals a join users u on u.id = a.user_id
          where a.release_id = $1 order by a.at",
        ms("a.at")
    ))
    .bind(id.0)
    .fetch_all(&mut *c)
    .await?;
    let bad = || Failure::internal("The server could not read a saved release");
    let not_released = (r.state == "not_released")
        .then(|| r.comment.clone())
        .flatten();
    Ok(Release {
        id,
        project: ProjectId(r.project_id),
        level: Level::parse(&r.level).ok_or_else(bad)?,
        state: ReleaseState::parse(&r.state).ok_or_else(bad)?,
        message: r.message,
        submitted_by: UserRef {
            id: UserId(r.submitted_by),
            name: r.submitted_by_name,
        },
        submitted_at: r.submitted_at,
        lines: lines
            .into_iter()
            .map(
                |(item, kind, title, version, number, revision, stays, message)| {
                    Ok(ReleaseLine {
                        item: ItemId(item),
                        kind: ItemKind::parse(&kind).ok_or_else(bad)?,
                        title,
                        version: VersionId(version),
                        number: number as u32,
                        revision,
                        stays,
                        message: (!message.is_empty()).then_some(message),
                    })
                },
            )
            .collect::<Result<_>>()?,
        uses: uses
            .into_iter()
            .map(|(item, uses, version, kind, count)| {
                Ok(Uses {
                    item: ItemId(item),
                    uses: ItemId(uses),
                    version: VersionId(version),
                    kind: RefKind::parse(&kind).ok_or_else(bad)?,
                    count: count as u32,
                })
            })
            .collect::<Result<_>>()?,
        approvers_needed: r.approvers_needed as u32,
        approved_by: stored_role(&r.approved_by)?,
        approvals: approvals
            .into_iter()
            .map(|(id, name, at)| Approved {
                by: UserRef {
                    id: UserId(id),
                    name,
                },
                at,
            })
            .collect(),
        decided_at: r.decided_at,
        rejection: match (r.rejected_by, r.rejected_by_name, r.comment) {
            (Some(by), Some(name), Some(comment)) => Some(Rejection {
                by: UserRef {
                    id: UserId(by),
                    name,
                },
                at: r.decided_at.unwrap_or_default(),
                comment,
            }),
            _ => None,
        },
        not_released,
    })
}
