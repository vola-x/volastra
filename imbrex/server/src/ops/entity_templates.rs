//! The organisation's sketch entity templates: curves drawn
//! once and put down in any part's sketch. Anyone in the organisation reads
//! them; its admins change them, as they do its sheet templates. Each save is
//! a version kept for good, read back by number: a sketch holds its own copy
//! of the version it put down, so nothing here moves a part, and every list
//! hears of a change (`Event::EntityTemplatesChanged`).

use crate::AppState;
use crate::auth::Caller;
use crate::error::{Failure, Result};
use pdm_protocol::methods::{Done, NoParams};
use pdm_protocol::{
    BranchId, EntityTemplateBody, EntityTemplateId, EntityTemplateMadeIn, EntityTemplateUser,
    EntityTemplateVersion, Event, ItemId, OnEntityTemplate, OnEntityTemplateVersion,
    SaveEntityTemplate, SharedEntityTemplate, UserId, UserRef, VersionId,
};
use serde_json::json;
use sqlx::PgConnection;
use sqlx::types::Json as Jsonb;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    revision: i32,
    body: Jsonb<EntityTemplateBody>,
    by_user: Option<Uuid>,
    by_name: Option<String>,
    at_ms: i64,
}

/// Each template at its latest version.
fn select() -> String {
    format!(
        "select t.id, t.revision, r.body, r.by_user, u.name as by_name, {} as at_ms
           from entity_templates t
           join entity_template_revisions r on r.entry_id = t.id and r.revision = t.revision
           left join users u on u.id = r.by_user",
        crate::db::ms("r.at")
    )
}

fn user(id: Option<Uuid>, name: Option<String>) -> Option<UserRef> {
    id.zip(name).map(|(id, name)| UserRef {
        id: UserId(id),
        name,
    })
}

impl Row {
    fn entry(self) -> SharedEntityTemplate {
        SharedEntityTemplate {
            id: EntityTemplateId(self.id),
            revision: self.revision as u32,
            body: self.body.0,
            by: user(self.by_user, self.by_name),
            at: self.at_ms,
        }
    }
}

/// The organisation's templates, each at its latest version, by name.
pub async fn list(s: &AppState, caller: &Caller, _: NoParams) -> Result<Vec<SharedEntityTemplate>> {
    let mut c = s.pool.acquire().await?;
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "{} where t.org_id = $1 and t.deleted_at is null order by lower(t.name), t.id",
        select()
    ))
    .bind(caller.org.0)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows.into_iter().map(Row::entry).collect())
}

async fn load(c: &mut PgConnection, entry: EntityTemplateId) -> Result<SharedEntityTemplate> {
    let row: Row = sqlx::query_as(&format!("{} where t.id = $1", select()))
        .bind(entry.0)
        .fetch_one(&mut *c)
        .await?;
    Ok(row.entry())
}

/// The organisation's template, or not found: another organisation's is
/// never said to exist.
async fn ours(c: &mut PgConnection, caller: &Caller, entry: EntityTemplateId) -> Result<()> {
    let org: Option<Uuid> = sqlx::query_scalar("select org_id from entity_templates where id = $1")
        .bind(entry.0)
        .fetch_optional(&mut *c)
        .await?;
    match org {
        Some(o) if o == caller.org.0 => Ok(()),
        _ => Err(Failure::not_found(
            "That sketch entity template no longer exists",
        )),
    }
}

/// Every version of a template, newest first, without their files.
pub async fn versions(
    s: &AppState,
    caller: &Caller,
    p: OnEntityTemplate,
) -> Result<Vec<EntityTemplateVersion>> {
    let mut c = s.pool.acquire().await?;
    ours(&mut c, caller, p.entry).await?;
    // its revision, who saved it and when, what changed and where it was made
    type Row = (
        i32,
        Option<Uuid>,
        Option<String>,
        i64,
        Option<String>,
        Option<Jsonb<EntityTemplateMadeIn>>,
    );
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "select r.revision, r.by_user, u.name, {} as at_ms,
                r.body ->> 'changed', r.body -> 'made_in'
           from entity_template_revisions r
           left join users u on u.id = r.by_user
          where r.entry_id = $1
          order by r.revision desc",
        crate::db::ms("r.at")
    ))
    .bind(p.entry.0)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows
        .into_iter()
        .map(
            |(revision, by_user, by_name, at, changed, made_in)| EntityTemplateVersion {
                revision: revision as u32,
                by: user(by_user, by_name),
                at,
                changed: changed.unwrap_or_default(),
                made_in: made_in.map(|m| m.0),
            },
        )
        .collect())
}

/// The branches whose newest versions keep copies of a template, in the projects the caller sees: read from each
/// version's manifest, which lists the templates its sketches keep. A
/// version committed before PROTOCOL 13 lists none.
pub async fn used_in(
    s: &AppState,
    caller: &Caller,
    p: OnEntityTemplate,
) -> Result<Vec<EntityTemplateUser>> {
    let mut c = s.pool.acquire().await?;
    ours(&mut c, caller, p.entry).await?;
    // the item, its kind and title, its branch and version, the template's
    // revision and how many it holds
    type Row = (Uuid, String, String, Uuid, Uuid, Option<i64>, Option<i64>);
    let rows: Vec<Row> = sqlx::query_as(
        "select ui.id, ui.kind, v.title, b.id, v.id,
                    (x ->> 'revision')::bigint, (x ->> 'count')::bigint
               from versions v
               join branches b on b.head_id = v.id and b.deleted_at is null
               join items ui on ui.id = v.item_id
               join projects p on p.id = ui.project_id
              cross join lateral jsonb_array_elements(
                    coalesce(v.manifest -> 'entity_templates', '[]'::jsonb)) x
              where x ->> 'entry' = $1 and p.org_id = $2
                and ($3 or exists (select 1 from memberships m
                                    where m.project_id = p.id and m.user_id = $4))
              order by lower(v.title), b.name",
    )
    .bind(p.entry.0.to_string())
    .bind(caller.org.0)
    .bind(caller.admin)
    .bind(caller.user.0)
    .fetch_all(&mut *c)
    .await?;
    rows.into_iter()
        .map(|(item, kind, title, branch, version, revision, count)| {
            Ok(EntityTemplateUser {
                item: ItemId(item),
                kind: crate::ops::items::parse_kind(&kind)?,
                title,
                branch: BranchId(branch),
                version: VersionId(version),
                revision: revision.unwrap_or(0) as u32,
                count: count.unwrap_or(1) as u32,
            })
        })
        .collect()
}

/// One version of a template, its file with it, the template deleted or not:
/// a sketch that put it down may ask for it again.
pub async fn version(
    s: &AppState,
    caller: &Caller,
    p: OnEntityTemplateVersion,
) -> Result<SharedEntityTemplate> {
    let mut c = s.pool.acquire().await?;
    ours(&mut c, caller, p.entry).await?;
    let row: Option<Row> = sqlx::query_as(&format!(
        "select r.entry_id as id, r.revision, r.body, r.by_user, u.name as by_name, {} as at_ms
           from entity_template_revisions r
           left join users u on u.id = r.by_user
          where r.entry_id = $1 and r.revision = $2",
        crate::db::ms("r.at")
    ))
    .bind(p.entry.0)
    .bind(p.revision as i32)
    .fetch_optional(&mut *c)
    .await?;
    row.map(Row::entry).ok_or_else(|| {
        Failure::not_found(format!(
            "That sketch entity template does not have a version {}",
            p.revision
        ))
    })
}

fn need_admin(caller: &Caller) -> Result<()> {
    if caller.admin {
        Ok(())
    } else {
        Err(Failure::forbidden(
            "Only an admin can change the organisation's sketch entity templates",
        ))
    }
}

/// A name once on the list, whatever its case.
async fn check_free(c: &mut PgConnection, caller: &Caller, id: Uuid, name: &str) -> Result<()> {
    let taken: Option<Uuid> = sqlx::query_scalar(
        "select id from entity_templates
          where org_id = $1 and deleted_at is null and lower(name) = lower($2) and id <> $3",
    )
    .bind(caller.org.0)
    .bind(name)
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    if taken.is_some() {
        return Err(Failure::conflict(format!("{name} already exists")));
    }
    Ok(())
}

/// A new template, or the next version of one. The same file saved again
/// makes no new version: a version means the template changed.
pub async fn save(
    s: &AppState,
    caller: &Caller,
    p: SaveEntityTemplate,
) -> Result<SharedEntityTemplate> {
    need_admin(caller)?;
    p.body.check().map_err(Failure::invalid)?;
    let mut body = p.body;
    body.name = body.name.trim().to_owned();
    let mut tx = s.pool.begin().await?;
    check_free(&mut tx, caller, p.id.0, &body.name).await?;
    let found: Option<(Uuid, i32, bool)> = sqlx::query_as(
        "select org_id, revision, deleted_at is not null
           from entity_templates where id = $1 for update",
    )
    .bind(p.id.0)
    .fetch_optional(&mut *tx)
    .await?;
    let gone = || Failure::not_found("That sketch entity template no longer exists");
    let revision = match (found, p.based_on) {
        (None, None) => {
            sqlx::query(
                "insert into entity_templates (id, org_id, name, revision, created_by)
                 values ($1, $2, $3, 1, $4)",
            )
            .bind(p.id.0)
            .bind(caller.org.0)
            .bind(&body.name)
            .bind(caller.user.0)
            .execute(&mut *tx)
            .await?;
            1
        }
        (None, Some(_)) => return Err(gone()),
        (Some(_), None) => return Err(Failure::conflict("That id is already used")),
        (Some((org, ..)), Some(_)) if org != caller.org.0 => return Err(gone()),
        (Some((_, _, true)), Some(_)) => {
            return Err(Failure::not_found(
                "That sketch entity template was deleted",
            ));
        }
        (Some((_, latest, false)), Some(based_on)) => {
            if latest as u32 != based_on {
                return Err(Failure::conflict(format!(
                    "Someone else has changed this sketch entity template. You started from version {based_on}, and the latest is {latest}. Get the latest, then make your change again.",
                )));
            }
            let now = load(&mut tx, p.id).await?;
            if now.body.same_as(&body) {
                tx.commit().await?;
                return Ok(now);
            }
            sqlx::query("update entity_templates set name = $2, revision = $3 where id = $1")
                .bind(p.id.0)
                .bind(&body.name)
                .bind(latest + 1)
                .execute(&mut *tx)
                .await?;
            latest + 1
        }
    };
    sqlx::query(
        "insert into entity_template_revisions (entry_id, revision, body, by_user)
         values ($1, $2, $3, $4)",
    )
    .bind(p.id.0)
    .bind(revision)
    .bind(Jsonb(&body))
    .bind(caller.user.0)
    .execute(&mut *tx)
    .await?;
    caller
        .audit(
            &mut tx,
            "entity_templates.save",
            p.id.0,
            json!({ "name": body.name, "revision": revision }),
        )
        .await?;
    let entry = load(&mut tx, p.id).await?;
    caller
        .emit(&mut tx, None, Event::EntityTemplatesChanged { entry: p.id })
        .await?;
    tx.commit().await?;
    Ok(entry)
}

/// Off the list; its versions are kept, as sketches still name them.
pub async fn delete(s: &AppState, caller: &Caller, p: OnEntityTemplate) -> Result<Done> {
    need_admin(caller)?;
    let mut tx = s.pool.begin().await?;
    let gone = sqlx::query(
        "update entity_templates set deleted_at = now()
          where id = $1 and org_id = $2 and deleted_at is null",
    )
    .bind(p.entry.0)
    .bind(caller.org.0)
    .execute(&mut *tx)
    .await?;
    if gone.rows_affected() == 0 {
        return Err(Failure::not_found(
            "That sketch entity template no longer exists",
        ));
    }
    caller
        .audit(&mut tx, "entity_templates.delete", p.entry.0, json!({}))
        .await?;
    caller
        .emit(
            &mut tx,
            None,
            Event::EntityTemplatesChanged { entry: p.entry },
        )
        .await?;
    tx.commit().await?;
    Ok(Done {})
}
