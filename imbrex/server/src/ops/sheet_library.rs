//! The organisation's sheet templates: one title
//! block and one set of drawing settings for all its projects. Anyone in the organisation
//! reads them; its admins change them, as they do its bend tables. Each save is a
//! revision kept for good: a drawing holds its own copy of a template and says which
//! revision it took, so nothing here moves a drawing, and every list hears of a change
//! (`Event::SheetLibraryChanged`).

use crate::AppState;
use crate::auth::Caller;
use crate::error::{Failure, Result};
use pdm_protocol::methods::{Done, NoParams};
use pdm_protocol::{
    Event, OnSheetLibraryEntry, SaveSheetLibraryEntry, SharedSheetLibraryEntry, SheetLibraryBody,
    SheetLibraryId, SheetLibraryKind, UserId, UserRef,
};
use serde_json::json;
use sqlx::PgConnection;
use sqlx::types::Json as Jsonb;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    revision: i32,
    body: Jsonb<SheetLibraryBody>,
    by_user: Option<Uuid>,
    by_name: Option<String>,
    at_ms: i64,
}

fn select() -> String {
    format!(
        "select t.id, t.revision, r.body, r.by_user, u.name as by_name, {} as at_ms
           from sheet_library t
           join sheet_library_revisions r on r.entry_id = t.id and r.revision = t.revision
           left join users u on u.id = r.by_user",
        crate::db::ms("r.at")
    )
}

impl Row {
    fn entry(self) -> SharedSheetLibraryEntry {
        SharedSheetLibraryEntry {
            id: SheetLibraryId(self.id),
            revision: self.revision as u32,
            body: self.body.0,
            by: self.by_user.zip(self.by_name).map(|(id, name)| UserRef {
                id: UserId(id),
                name,
            }),
            at: self.at_ms,
        }
    }
}

fn kind_text(k: SheetLibraryKind) -> &'static str {
    match k {
        SheetLibraryKind::Template => "template",
    }
}

/// The organisation's sheet templates, each at its latest revision, by kind then name.
pub async fn list(
    s: &AppState,
    caller: &Caller,
    _: NoParams,
) -> Result<Vec<SharedSheetLibraryEntry>> {
    let mut c = s.pool.acquire().await?;
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "{} where t.org_id = $1 and t.deleted_at is null order by t.kind, lower(t.name), t.id",
        select()
    ))
    .bind(caller.org.0)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows.into_iter().map(Row::entry).collect())
}

async fn load(c: &mut PgConnection, entry: SheetLibraryId) -> Result<SharedSheetLibraryEntry> {
    let row: Row = sqlx::query_as(&format!("{} where t.id = $1", select()))
        .bind(entry.0)
        .fetch_one(&mut *c)
        .await?;
    Ok(row.entry())
}

fn need_admin(caller: &Caller) -> Result<()> {
    if caller.admin {
        Ok(())
    } else {
        Err(Failure::forbidden(
            "Only an admin can change the organisation's sheet templates",
        ))
    }
}

/// A name once among those of its kind on the list, whatever its case.
async fn check_free(
    c: &mut PgConnection,
    caller: &Caller,
    id: Uuid,
    kind: SheetLibraryKind,
    name: &str,
) -> Result<()> {
    let taken: Option<Uuid> = sqlx::query_scalar(
        "select id from sheet_library
          where org_id = $1 and kind = $2 and deleted_at is null
            and lower(name) = lower($3) and id <> $4",
    )
    .bind(caller.org.0)
    .bind(kind_text(kind))
    .bind(name)
    .bind(id)
    .fetch_optional(&mut *c)
    .await?;
    if taken.is_some() {
        return Err(Failure::conflict(format!("{name} already exists")));
    }
    Ok(())
}

/// A new entry, or the next revision of one. The same content saved again makes no new
/// revision: a revision means the template changed. An entry keeps its kind.
pub async fn save(
    s: &AppState,
    caller: &Caller,
    p: SaveSheetLibraryEntry,
) -> Result<SharedSheetLibraryEntry> {
    need_admin(caller)?;
    p.body.check().map_err(Failure::invalid)?;
    let mut body = p.body;
    body.name = body.name.trim().to_owned();
    let mut tx = s.pool.begin().await?;
    check_free(&mut tx, caller, p.id.0, body.kind, &body.name).await?;
    let found: Option<(Uuid, i32, bool, String)> = sqlx::query_as(
        "select org_id, revision, deleted_at is not null, kind
           from sheet_library where id = $1 for update",
    )
    .bind(p.id.0)
    .fetch_optional(&mut *tx)
    .await?;
    let gone = || Failure::not_found(format!("That {} no longer exists", body.kind.noun()));
    let revision = match (found, p.based_on) {
        (None, None) => {
            sqlx::query(
                "insert into sheet_library (id, org_id, kind, name, revision, created_by)
                 values ($1, $2, $3, $4, 1, $5)",
            )
            .bind(p.id.0)
            .bind(caller.org.0)
            .bind(kind_text(body.kind))
            .bind(&body.name)
            .bind(caller.user.0)
            .execute(&mut *tx)
            .await?;
            1
        }
        (None, Some(_)) => return Err(gone()),
        (Some(_), None) => return Err(Failure::conflict("That id is already used")),
        (Some((org, ..)), Some(_)) if org != caller.org.0 => return Err(gone()),
        (Some((_, _, true, _)), Some(_)) => {
            return Err(Failure::not_found(format!(
                "That {} was deleted",
                body.kind.noun()
            )));
        }
        (Some((_, _, _, kind)), Some(_)) if kind != kind_text(body.kind) => {
            return Err(Failure::invalid(format!(
                "That is a {kind}, not a {}",
                body.kind.noun()
            )));
        }
        (Some((_, latest, false, _)), Some(based_on)) => {
            if latest as u32 != based_on {
                return Err(Failure::conflict(format!(
                    "Someone else has changed this {}. You started from revision {based_on}, and the latest is {latest}. Get the latest, then make your change again.",
                    body.kind.noun()
                )));
            }
            let now = load(&mut tx, p.id).await?;
            if now.body == body {
                tx.commit().await?;
                return Ok(now);
            }
            sqlx::query("update sheet_library set name = $2, revision = $3 where id = $1")
                .bind(p.id.0)
                .bind(&body.name)
                .bind(latest + 1)
                .execute(&mut *tx)
                .await?;
            latest + 1
        }
    };
    sqlx::query(
        "insert into sheet_library_revisions (entry_id, revision, body, by_user)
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
            "sheet_library.save",
            p.id.0,
            json!({ "kind": kind_text(body.kind), "name": body.name, "revision": revision }),
        )
        .await?;
    let entry = load(&mut tx, p.id).await?;
    caller
        .emit(&mut tx, None, Event::SheetLibraryChanged { entry: p.id })
        .await?;
    tx.commit().await?;
    Ok(entry)
}

/// Off the list; its revisions are kept, as drawings still name them.
pub async fn delete(s: &AppState, caller: &Caller, p: OnSheetLibraryEntry) -> Result<Done> {
    need_admin(caller)?;
    let mut tx = s.pool.begin().await?;
    let gone = sqlx::query(
        "update sheet_library set deleted_at = now()
          where id = $1 and org_id = $2 and deleted_at is null",
    )
    .bind(p.entry.0)
    .bind(caller.org.0)
    .execute(&mut *tx)
    .await?;
    if gone.rows_affected() == 0 {
        return Err(Failure::not_found(
            "That format or template no longer exists",
        ));
    }
    caller
        .audit(&mut tx, "sheet_library.delete", p.entry.0, json!({}))
        .await?;
    caller
        .emit(&mut tx, None, Event::SheetLibraryChanged { entry: p.entry })
        .await?;
    tx.commit().await?;
    Ok(Done {})
}
