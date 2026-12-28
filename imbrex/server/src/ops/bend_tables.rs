//! The organisation's bend tables: the same figures for all its
//! projects. Anyone in the organisation reads them; its admins change them, as they do
//! its other settings. Each save is a revision kept for good: a part holds its own copy
//! and says which revision it took, so nothing here moves a part's flat pattern, and
//! every list hears of a change (`Event::BendTablesChanged`).

use crate::AppState;
use crate::auth::Caller;
use crate::error::{Failure, Result};
use pdm_protocol::methods::{Done, NoParams};
use pdm_protocol::{
    BendTableBody, BendTableId, Event, OnBendTable, SaveBendTable, SharedBendTable, UserId, UserRef,
};
use serde_json::json;
use sqlx::PgConnection;
use sqlx::types::Json as Jsonb;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    revision: i32,
    body: Jsonb<BendTableBody>,
    by_user: Option<Uuid>,
    by_name: Option<String>,
    at_ms: i64,
}

fn select() -> String {
    format!(
        "select t.id, t.revision, r.body, r.by_user, u.name as by_name, {} as at_ms
           from bend_tables t
           join bend_table_revisions r on r.table_id = t.id and r.revision = t.revision
           left join users u on u.id = r.by_user",
        crate::db::ms("r.at")
    )
}

impl Row {
    fn table(self) -> SharedBendTable {
        SharedBendTable {
            id: BendTableId(self.id),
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

/// The organisation's tables, each at its latest revision, by name.
pub async fn list(s: &AppState, caller: &Caller, _: NoParams) -> Result<Vec<SharedBendTable>> {
    let mut c = s.pool.acquire().await?;
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "{} where t.org_id = $1 and t.deleted_at is null order by lower(t.name), t.id",
        select()
    ))
    .bind(caller.org.0)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows.into_iter().map(Row::table).collect())
}

async fn load(c: &mut PgConnection, table: BendTableId) -> Result<SharedBendTable> {
    let row: Row = sqlx::query_as(&format!("{} where t.id = $1", select()))
        .bind(table.0)
        .fetch_one(&mut *c)
        .await?;
    Ok(row.table())
}

fn need_admin(caller: &Caller, what: &str) -> Result<()> {
    if caller.admin {
        Ok(())
    } else {
        Err(Failure::forbidden(format!(
            "Only an admin can {what} the organisation's bend tables"
        )))
    }
}

/// A name once among those on the list, whatever its case.
async fn check_free(c: &mut PgConnection, caller: &Caller, id: Uuid, name: &str) -> Result<()> {
    let taken: Option<Uuid> = sqlx::query_scalar(
        "select id from bend_tables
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

/// A new table, or the next revision of one. The same figures saved again make no new
/// revision: a revision means the figures changed.
pub async fn save(s: &AppState, caller: &Caller, p: SaveBendTable) -> Result<SharedBendTable> {
    need_admin(caller, "change")?;
    p.body.check().map_err(Failure::invalid)?;
    let mut body = p.body;
    body.name = body.name.trim().to_owned();
    let mut tx = s.pool.begin().await?;
    check_free(&mut tx, caller, p.id.0, &body.name).await?;
    let found: Option<(Uuid, i32, bool)> = sqlx::query_as(
        "select org_id, revision, deleted_at is not null
           from bend_tables where id = $1 for update",
    )
    .bind(p.id.0)
    .fetch_optional(&mut *tx)
    .await?;
    let revision = match (found, p.based_on) {
        (None, None) => {
            sqlx::query(
                "insert into bend_tables (id, org_id, name, revision, created_by)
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
        (None, Some(_)) => return Err(Failure::not_found("That bend table no longer exists")),
        (Some(_), None) => return Err(Failure::conflict("That id is already used")),
        (Some((org, ..)), Some(_)) if org != caller.org.0 => {
            return Err(Failure::not_found("That bend table no longer exists"));
        }
        (Some((_, _, true)), Some(_)) => {
            return Err(Failure::not_found("That bend table was deleted"));
        }
        (Some((_, latest, false)), Some(based_on)) => {
            if latest as u32 != based_on {
                return Err(Failure::conflict(format!(
                    "Someone else has changed this table. You started from revision {based_on}, and the latest is {latest}. Get the latest, then make your change again."
                )));
            }
            let now = load(&mut tx, p.id).await?;
            if now.body == body {
                tx.commit().await?;
                return Ok(now);
            }
            sqlx::query("update bend_tables set name = $2, revision = $3 where id = $1")
                .bind(p.id.0)
                .bind(&body.name)
                .bind(latest + 1)
                .execute(&mut *tx)
                .await?;
            latest + 1
        }
    };
    sqlx::query(
        "insert into bend_table_revisions (table_id, revision, body, by_user)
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
            "bend_table.save",
            p.id.0,
            json!({ "name": body.name, "revision": revision }),
        )
        .await?;
    let table = load(&mut tx, p.id).await?;
    caller
        .emit(&mut tx, None, Event::BendTablesChanged { table: p.id })
        .await?;
    tx.commit().await?;
    Ok(table)
}

/// Off the list; its revisions are kept, as parts still name them.
pub async fn delete(s: &AppState, caller: &Caller, p: OnBendTable) -> Result<Done> {
    need_admin(caller, "change")?;
    let mut tx = s.pool.begin().await?;
    let gone = sqlx::query(
        "update bend_tables set deleted_at = now()
          where id = $1 and org_id = $2 and deleted_at is null",
    )
    .bind(p.table.0)
    .bind(caller.org.0)
    .execute(&mut *tx)
    .await?;
    if gone.rows_affected() == 0 {
        return Err(Failure::not_found("That bend table no longer exists"));
    }
    caller
        .audit(&mut tx, "bend_table.delete", p.table.0, json!({}))
        .await?;
    caller
        .emit(&mut tx, None, Event::BendTablesChanged { table: p.table })
        .await?;
    tx.commit().await?;
    Ok(Done {})
}
