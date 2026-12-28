//! The caller and their computers.

use crate::AppState;
use crate::auth::Caller;
use crate::db::ms;
use crate::error::{Failure, Result};
use crate::events;
use pdm_protocol::methods::{Done, NoParams, OnDevice};
use pdm_protocol::{Device, DeviceId, Event, Me, Org, OrgId, StoreId, User, UserId};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

pub async fn get(s: &AppState, caller: &Caller, _: NoParams) -> Result<Me> {
    let mut c = s.pool.acquire().await?;
    load_me(&mut c, caller.user, caller.device).await
}

/// This computer signs out: its token stops working.
pub async fn sign_out(s: &AppState, caller: &Caller, _: NoParams) -> Result<Done> {
    let mut tx = s.pool.begin().await?;
    revoke(&mut tx, caller.device).await?;
    caller
        .audit(&mut tx, "sign_out", caller.device.0, json!({}))
        .await?;
    revoked(&mut tx, caller, caller.user, caller.device).await?;
    tx.commit().await?;
    Ok(Done {})
}

/// The caller's signed-in computers, newest first.
pub async fn devices(s: &AppState, caller: &Caller, _: NoParams) -> Result<Vec<Device>> {
    let rows: Vec<(Uuid, String, i64, i64)> = sqlx::query_as(&format!(
        "select id, name, {}, {} from devices
          where user_id = $1 and revoked_at is null
          order by created_at desc",
        ms("created_at"),
        ms("last_seen_at")
    ))
    .bind(caller.user.0)
    .fetch_all(&s.pool)
    .await?;
    Ok(rows.into_iter().map(device).collect())
}

/// Signs a computer out: the caller's own, or, for an org admin, anyone's in
/// the org.
pub async fn revoke_device(s: &AppState, caller: &Caller, p: OnDevice) -> Result<Done> {
    let mut tx = s.pool.begin().await?;
    let owner: Option<(Uuid, Uuid)> = sqlx::query_as(
        "select u.id, u.org_id from devices d join users u on u.id = d.user_id where d.id = $1",
    )
    .bind(p.device.0)
    .fetch_optional(&mut *tx)
    .await?;
    let user = match owner {
        Some((user, org)) if org == caller.org.0 && (user == caller.user.0 || caller.admin) => {
            UserId(user)
        }
        Some((_, org)) if org == caller.org.0 => {
            return Err(Failure::forbidden(
                "Only an admin can sign out someone else's computer",
            ));
        }
        _ => return Err(Failure::not_found("That computer does not exist")),
    };
    revoke(&mut tx, p.device).await?;
    caller
        .audit(&mut tx, "device.revoke", p.device.0, json!({}))
        .await?;
    revoked(&mut tx, caller, user, p.device).await?;
    tx.commit().await?;
    Ok(Done {})
}

pub(crate) async fn new_device(
    c: &mut PgConnection,
    user: UserId,
    name: &str,
) -> Result<(DeviceId, String)> {
    let device = DeviceId::new();
    let token = crate::auth::new_token()?;
    sqlx::query("insert into devices (id, user_id, name, token_sha256) values ($1, $2, $3, $4)")
        .bind(device.0)
        .bind(user.0)
        .bind(name)
        .bind(&crate::auth::token_sha256(&token)[..])
        .execute(&mut *c)
        .await?;
    Ok((device, token))
}

async fn revoke(c: &mut PgConnection, device: DeviceId) -> Result<()> {
    sqlx::query("update devices set revoked_at = now() where id = $1 and revoked_at is null")
        .bind(device.0)
        .execute(&mut *c)
        .await?;
    Ok(())
}

/// Tells the device's user (only them) it is signed out; its connection
/// ends on hearing it.
async fn revoked(
    c: &mut PgConnection,
    caller: &Caller,
    user: UserId,
    device: DeviceId,
) -> Result<()> {
    events::emit(
        c,
        caller.org,
        None,
        Some(user),
        Some(caller.user),
        &Event::DeviceRevoked { user, device },
    )
    .await
}

fn device((id, name, created_at, last_seen_at): (Uuid, String, i64, i64)) -> Device {
    Device {
        id: DeviceId(id),
        name,
        created_at,
        last_seen_at,
    }
}

pub(crate) async fn load_me(c: &mut PgConnection, user: UserId, device_id: DeviceId) -> Result<Me> {
    #[allow(clippy::type_complexity)]
    let (uid, email, name, admin, org, org_name, store, store_location): (
        Uuid,
        String,
        String,
        bool,
        Uuid,
        String,
        Uuid,
        String,
    ) = sqlx::query_as(
        "select u.id, u.email, u.name, u.admin, o.id, o.name, o.store_id, o.store_location
           from users u join orgs o on o.id = u.org_id where u.id = $1",
    )
    .bind(user.0)
    .fetch_one(&mut *c)
    .await?;
    let d: (Uuid, String, i64, i64) = sqlx::query_as(&format!(
        "select id, name, {}, {} from devices where id = $1",
        ms("created_at"),
        ms("last_seen_at")
    ))
    .bind(device_id.0)
    .fetch_one(&mut *c)
    .await?;
    Ok(Me {
        user: User {
            id: UserId(uid),
            email,
            name,
            admin,
        },
        org: Org {
            id: OrgId(org),
            name: org_name,
            store: StoreId(store),
            store_location,
            served: crate::served(),
        },
        device: device(d),
    })
}
