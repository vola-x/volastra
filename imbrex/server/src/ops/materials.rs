//! The organisation's materials and finishes, kept as its bend tables
//! are (`bend_tables.rs`): the same for all its projects. Anyone in the organisation
//! reads them; its admins change them, as they do its other settings. Each save is a
//! revision kept for good: a part holds its own copy and says which revision it took,
//! so nothing here changes what a part weighs, and every list hears of a change
//! (`Event::MaterialsChanged`).

use crate::AppState;
use crate::auth::Caller;
use crate::error::{Failure, Result};
use pdm_protocol::methods::{Done, NoParams};
use pdm_protocol::{
    Event, MaterialBody, MaterialId, OnMaterial, SaveMaterial, SharedMaterial, UserId, UserRef,
};
use serde_json::json;
use sqlx::PgConnection;
use sqlx::types::Json as Jsonb;
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Row {
    id: Uuid,
    revision: i32,
    body: Jsonb<MaterialBody>,
    by_user: Option<Uuid>,
    by_name: Option<String>,
    at_ms: i64,
}

fn select() -> String {
    format!(
        "select m.id, m.revision, r.body, r.by_user, u.name as by_name, {} as at_ms
           from materials m
           join material_revisions r
             on r.org_id = m.org_id and r.material_id = m.id and r.revision = m.revision
           left join users u on u.id = r.by_user",
        crate::db::ms("r.at")
    )
}

impl Row {
    fn material(self) -> SharedMaterial {
        SharedMaterial {
            id: MaterialId(self.id),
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

/// The organisation's materials and finishes, each at its latest revision, by name.
pub async fn list(s: &AppState, caller: &Caller, _: NoParams) -> Result<Vec<SharedMaterial>> {
    let mut c = s.pool.acquire().await?;
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "{} where m.org_id = $1 and m.deleted_at is null order by lower(m.name), m.id",
        select()
    ))
    .bind(caller.org.0)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows.into_iter().map(Row::material).collect())
}

async fn load(c: &mut PgConnection, caller: &Caller, id: MaterialId) -> Result<SharedMaterial> {
    let row: Row = sqlx::query_as(&format!("{} where m.org_id = $1 and m.id = $2", select()))
        .bind(caller.org.0)
        .bind(id.0)
        .fetch_one(&mut *c)
        .await?;
    Ok(row.material())
}

fn need_admin(caller: &Caller) -> Result<()> {
    if caller.admin {
        Ok(())
    } else {
        Err(Failure::forbidden(
            "Only an admin can change the organisation's materials and finishes",
        ))
    }
}

/// A new entry, or the next revision of one. The same saved again makes no new
/// revision: a revision means it changed. One deleted and saved again from a part that
/// kept it is back on the list, at its next revision.
pub async fn save(s: &AppState, caller: &Caller, p: SaveMaterial) -> Result<SharedMaterial> {
    need_admin(caller)?;
    p.body.check().map_err(Failure::invalid)?;
    let mut body = p.body;
    body.name = body.name.trim().to_owned();
    let kind = body.kind.word();
    let mut tx = s.pool.begin().await?;
    let taken: Option<Uuid> = sqlx::query_scalar(
        "select id from materials
          where org_id = $1 and kind = $2 and deleted_at is null
            and lower(name) = lower($3) and id <> $4",
    )
    .bind(caller.org.0)
    .bind(kind)
    .bind(&body.name)
    .bind(p.id.0)
    .fetch_optional(&mut *tx)
    .await?;
    if taken.is_some() {
        return Err(Failure::conflict(format!("{} already exists", body.name)));
    }
    let found: Option<(String, i32, bool)> = sqlx::query_as(
        "select kind, revision, deleted_at is not null
           from materials where org_id = $1 and id = $2 for update",
    )
    .bind(caller.org.0)
    .bind(p.id.0)
    .fetch_optional(&mut *tx)
    .await?;
    if found.as_ref().is_some_and(|(k, ..)| k != kind) {
        return Err(Failure::conflict("That id is already used"));
    }
    let revision = match (found, p.based_on) {
        (None, None) => {
            sqlx::query(
                "insert into materials (org_id, id, kind, name, revision, created_by)
                 values ($1, $2, $3, $4, 1, $5)",
            )
            .bind(caller.org.0)
            .bind(p.id.0)
            .bind(kind)
            .bind(&body.name)
            .bind(caller.user.0)
            .execute(&mut *tx)
            .await?;
            1
        }
        (None, Some(_)) => {
            return Err(Failure::not_found(format!("That {kind} no longer exists")));
        }
        (Some((_, _, true)), Some(_)) => {
            return Err(Failure::not_found(format!("That {kind} was deleted")));
        }
        (Some((_, _, false)), None) => {
            return Err(Failure::conflict(format!(
                "{} is already in the organisation's library",
                body.name
            )));
        }
        (Some((_, latest, deleted)), based_on) => {
            if let Some(based_on) = based_on
                && latest as u32 != based_on
            {
                return Err(Failure::conflict(format!(
                    "Someone else has changed this {kind}. The library now has revision {latest}, and your part uses revision {based_on}. Revert to the library's, then make your change again."
                )));
            }
            if !deleted {
                let now = load(&mut tx, caller, p.id).await?;
                if now.body == body {
                    tx.commit().await?;
                    return Ok(now);
                }
            }
            sqlx::query(
                "update materials set name = $3, revision = $4, deleted_at = null
                  where org_id = $1 and id = $2",
            )
            .bind(caller.org.0)
            .bind(p.id.0)
            .bind(&body.name)
            .bind(latest + 1)
            .execute(&mut *tx)
            .await?;
            latest + 1
        }
    };
    sqlx::query(
        "insert into material_revisions (org_id, material_id, revision, body, by_user)
         values ($1, $2, $3, $4, $5)",
    )
    .bind(caller.org.0)
    .bind(p.id.0)
    .bind(revision)
    .bind(Jsonb(&body))
    .bind(caller.user.0)
    .execute(&mut *tx)
    .await?;
    caller
        .audit(
            &mut tx,
            "material.save",
            p.id.0,
            json!({ "kind": kind, "name": body.name, "revision": revision }),
        )
        .await?;
    let material = load(&mut tx, caller, p.id).await?;
    caller
        .emit(&mut tx, None, Event::MaterialsChanged { material: p.id })
        .await?;
    tx.commit().await?;
    Ok(material)
}

/// Off the list; its revisions are kept, as parts still name them.
pub async fn delete(s: &AppState, caller: &Caller, p: OnMaterial) -> Result<Done> {
    need_admin(caller)?;
    let mut tx = s.pool.begin().await?;
    let gone = sqlx::query(
        "update materials set deleted_at = now()
          where org_id = $1 and id = $2 and deleted_at is null",
    )
    .bind(caller.org.0)
    .bind(p.material.0)
    .execute(&mut *tx)
    .await?;
    if gone.rows_affected() == 0 {
        return Err(Failure::not_found("That material no longer exists"));
    }
    caller
        .audit(&mut tx, "material.delete", p.material.0, json!({}))
        .await?;
    caller
        .emit(
            &mut tx,
            None,
            Event::MaterialsChanged {
                material: p.material,
            },
        )
        .await?;
    tx.commit().await?;
    Ok(Done {})
}
