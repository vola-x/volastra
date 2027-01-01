//! Plain HTTP: what comes before a token (the server's hello, its first
//! setup, signing in) and `POST /v1/call/<method>`, the methods for scripts
//! and tests. The app speaks over the WebSocket ([`crate::ws`]).

use crate::AppState;
use crate::auth::{self, Caller};
use crate::error::{Failure, Result};
use crate::ops::me::{load_me, new_device};
use crate::throttle::{Peer, say_wait};
use axum::Json;
use axum::body::Bytes;
use axum::extract::{FromRequest, FromRequestParts, Request, State};
use axum::http::request::Parts;
use pdm_protocol::{
    ErrorCode, Hello, HelloOrg, InvitedAs, Join, JoinCode, OrgId, PROTOCOL, Session, Setup, SignIn,
    StoreId, UserId,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use uuid::Uuid;

pub async fn hello(State(s): State<AppState>) -> Result<Json<Hello>> {
    let set_up: bool = sqlx::query_scalar("select exists (select 1 from users)")
        .fetch_one(&s.pool)
        .await?;
    // named only when the server is one org's (a hosted one of many says
    // none of them before signing in)
    let orgs: Vec<(Uuid, String, String)> =
        sqlx::query_as("select id, name, store_location from orgs order by created_at limit 2")
            .fetch_all(&s.pool)
            .await?;
    let org = match orgs.as_slice() {
        [(id, name, store_location)] => Some(HelloOrg {
            name: name.clone(),
            store_location: store_location.clone(),
            id: Some(OrgId(*id)),
        }),
        _ => None,
    };
    Ok(Json(Hello {
        protocol: PROTOCOL,
        server_version: crate::VERSION.to_string(),
        set_up,
        org,
        build: crate::build(),
        needs_secret: s.opts.setup_secret.is_some() && !set_up,
        served: s.store.is_some(),
        link_version: Some(pdm_protocol::link::LINK_VERSION.to_owned()),
        updates: s.updates.ready(),
    }))
}

/// Refuses a try from `keys` that must still wait.
fn throttled(s: &AppState, keys: &[String]) -> Result<()> {
    match s.throttle.wait(keys) {
        Some(wait) => Err(Failure::new(ErrorCode::TooMany, say_wait(wait))),
        None => Ok(()),
    }
}

/// Whether `given` is `secret`, compared in time that does not depend on
/// where they differ.
fn same_secret(given: &str, secret: &str) -> bool {
    use sha2::{Digest, Sha256};
    let (a, b) = (Sha256::digest(given.trim()), Sha256::digest(secret.trim()));
    a.iter().zip(b.iter()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

/// The org and its first user, an admin, on a server with no users yet;
/// with its setup secret where it has one.
pub async fn setup(
    State(s): State<AppState>,
    peer: Peer,
    Body(req): Body<Setup>,
) -> Result<Json<Session>> {
    if let Some(secret) = &s.opts.setup_secret {
        let keys: Vec<String> = peer.key().into_iter().chain(["setup".into()]).collect();
        throttled(&s, &keys)?;
        if !req
            .secret
            .as_deref()
            .is_some_and(|given| same_secret(given, secret))
        {
            s.throttle.failed(&keys);
            return Err(Failure::unauthorised(
                "The setup code is wrong. Use the one the server printed when it was installed.",
            ));
        }
    }
    let device_name = auth::check_name(&req.device_name, "this computer")?;
    let (session, _) = first_admin(&s.pool, req, Some(&device_name)).await?;
    // first_admin signs in the device it is given, always
    Ok(Json(session.expect("a session for the device asked")))
}

/// The org and its first user, an admin, on a server with no users yet:
/// what `/v1/setup` makes, and `imbrex-server setup` on the server's own
/// machine, which signs no computer in (`device` none) and so needs no
/// setup secret. Answers the device's session, and
/// the org's name as checked.
pub async fn first_admin(
    pool: &sqlx::PgPool,
    req: Setup,
    device: Option<&str>,
) -> Result<(Option<Session>, String)> {
    let org_name = auth::check_name(&req.org_name, "the organisation")?;
    let email = auth::check_email(&req.email)?;
    let name = auth::check_name(&req.name, "the person")?;
    auth::check_password(&req.password)?;
    let hash = auth::hash_password(req.password).await?;

    let mut tx = pool.begin().await?;
    // two setups at once: the second waits here, then finds the first's user
    sqlx::query("lock table users in exclusive mode")
        .execute(&mut *tx)
        .await?;
    let set_up: bool = sqlx::query_scalar("select exists (select 1 from users)")
        .fetch_one(&mut *tx)
        .await?;
    if set_up {
        return Err(Failure::new(
            ErrorCode::AlreadySetUp,
            "This server has already been set up. Sign in.",
        ));
    }
    let org = OrgId::new();
    sqlx::query("insert into orgs (id, name, store_id, store_location) values ($1, $2, $3, $4)")
        .bind(org.0)
        .bind(&org_name)
        .bind(StoreId::new().0)
        .bind(req.store_location.trim())
        .execute(&mut *tx)
        .await?;
    let user = UserId::new();
    sqlx::query(
        "insert into users (id, org_id, email, name, password_hash, admin)
         values ($1, $2, $3, $4, $5, true)",
    )
    .bind(user.0)
    .bind(org.0)
    .bind(&email)
    .bind(&name)
    .bind(&hash)
    .execute(&mut *tx)
    .await?;
    let signed_in = match device {
        Some(d) => Some(new_device(&mut tx, user, d).await?),
        None => None,
    };
    auth::audit(
        &mut tx,
        org,
        Some(user),
        signed_in.as_ref().map(|(device, _)| *device),
        "setup",
        Some(org.0),
        json!({"org": org_name}),
    )
    .await?;
    let session = match signed_in {
        Some((device, token)) => Some(Session {
            token,
            me: load_me(&mut tx, user, device).await?,
        }),
        None => None,
    };
    tx.commit().await?;
    Ok((session, org_name))
}

/// Signing in on a computer: a new device and its token. Tries that fail
/// are slowed down, per address and per account.
pub async fn sign_in(
    State(s): State<AppState>,
    peer: Peer,
    Body(req): Body<SignIn>,
) -> Result<Json<Session>> {
    let keys: Vec<String> = peer
        .key()
        .into_iter()
        .chain([format!("email:{}", req.email.trim().to_lowercase())])
        .collect();
    throttled(&s, &keys)?;
    let device_name = auth::check_name(&req.device_name, "this computer")?;
    let row: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "select id, org_id, password_hash from users
          where lower(email) = lower($1) and not disabled",
    )
    .bind(req.email.trim())
    .fetch_optional(&s.pool)
    .await?;
    // an account invited and not joined has no password: as no account
    let ok = auth::verify_password(
        req.password,
        row.as_ref().map(|r| r.2.clone()).filter(|h| !h.is_empty()),
    )
    .await;
    let Some((user, org, _)) = row.filter(|_| ok) else {
        let set_up: bool = sqlx::query_scalar("select exists (select 1 from users)")
            .fetch_one(&s.pool)
            .await?;
        if !set_up {
            return Err(Failure::new(
                ErrorCode::NotSetUp,
                "This server has not been set up yet. Set it up first.",
            ));
        }
        s.throttle.failed(&keys);
        return Err(Failure::unauthorised(
            "The email address or password is wrong",
        ));
    };
    s.throttle.succeeded(&keys);
    let (user, org) = (UserId(user), OrgId(org));
    let mut tx = s.pool.begin().await?;
    let (device, token) = new_device(&mut tx, user, &device_name).await?;
    auth::audit(
        &mut tx,
        org,
        Some(user),
        Some(device),
        "sign_in",
        Some(device.0),
        json!({"device": device_name}),
    )
    .await?;
    let me = load_me(&mut tx, user, device).await?;
    tx.commit().await?;
    Ok(Json(Session { token, me }))
}

/// What Join says when an invitation's code is spent or replaced, and
/// when its time is past (what happened, then what to do).
const USED: &str = "This invitation has already been used. Ask an Admin for a new one.";

/// "This invitation expired on 3 December. Ask an Admin for a new one.",
/// the day as Postgres writes it (`to_char`, `FMDD FMMonth`).
fn expired(on: &str) -> String {
    format!("This invitation expired on {on}. Ask an Admin for a new one.")
}

/// When an invitation's time is past, as `expired` says it.
const EXPIRED_ON: &str = "to_char(i.expires_at at time zone 'UTC', 'FMDD FMMonth')";

/// `POST /v1/join/peek`: who an invitation is for, so Join can say it
/// before a password is chosen. Takes nothing; tries slowed down as
/// joining's are, since a code is as good as a password until taken.
pub async fn join_peek(
    State(s): State<AppState>,
    peer: Peer,
    Body(req): Body<JoinCode>,
) -> Result<Json<InvitedAs>> {
    let keys: Vec<String> = peer.key().into_iter().chain(["join".into()]).collect();
    throttled(&s, &keys)?;
    let code = auth::token_sha256(req.code.trim());
    let row: Option<(Uuid, String, String, String, String, bool)> = sqlx::query_as(&format!(
        "select u.id, o.name, u.name, u.email, {EXPIRED_ON}, i.expires_at > now() from invites i
           join users u on u.id = i.user_id
           join orgs o on o.id = u.org_id
          where i.code_sha256 = $1 and not u.disabled"
    ))
    .bind(code.as_slice())
    .fetch_optional(&s.pool)
    .await?;
    let Some((user, org, name, email, expires, good)) = row else {
        s.throttle.failed(&keys);
        return Err(Failure::unauthorised(USED));
    };
    if !good {
        return Err(Failure::unauthorised(expired(&expires)));
    }
    // what they are invited to be: their role in their first project
    let roles: Vec<(String, String)> = sqlx::query_as(
        "select p.name, m.role from memberships m join projects p on p.id = m.project_id
          where m.user_id = $1 order by p.name",
    )
    .bind(user)
    .fetch_all(&s.pool)
    .await?;
    let first = roles.first();
    Ok(Json(InvitedAs {
        org,
        name,
        email,
        role: first.and_then(|(_, r)| serde_json::from_value(serde_json::json!(r)).ok()),
        project: first.map(|(p, _)| p.clone()),
        projects: roles.len() as u32,
    }))
}

/// An invited person's first sign-in: their
/// password chosen with the one-time code they were sent, which is then
/// spent, and this computer signed in. Tries that fail are slowed down,
/// per address, as sign-in's are.
pub async fn join(
    State(s): State<AppState>,
    peer: Peer,
    Body(req): Body<Join>,
) -> Result<Json<Session>> {
    let keys: Vec<String> = peer.key().into_iter().chain(["join".into()]).collect();
    throttled(&s, &keys)?;
    let device_name = auth::check_name(&req.device_name, "this computer")?;
    auth::check_password(&req.password)?;
    let code = auth::token_sha256(req.code.trim());
    let mut tx = s.pool.begin().await?;
    let row: Option<(Uuid, Uuid, String, bool)> = sqlx::query_as(&format!(
        "select u.id, u.org_id, {EXPIRED_ON}, i.expires_at > now() from invites i
           join users u on u.id = i.user_id
          where i.code_sha256 = $1 and not u.disabled
          for update of i"
    ))
    .bind(code.as_slice())
    .fetch_optional(&mut *tx)
    .await?;
    let Some((user, org, expires, good)) = row else {
        s.throttle.failed(&keys);
        return Err(Failure::unauthorised(USED));
    };
    if !good {
        return Err(Failure::unauthorised(expired(&expires)));
    }
    s.throttle.succeeded(&keys);
    let hash = auth::hash_password(req.password).await?;
    let (user, org) = (UserId(user), OrgId(org));
    sqlx::query("update users set password_hash = $2 where id = $1")
        .bind(user.0)
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
    sqlx::query("delete from invites where user_id = $1")
        .bind(user.0)
        .execute(&mut *tx)
        .await?;
    let (device, token) = new_device(&mut tx, user, &device_name).await?;
    auth::audit(
        &mut tx,
        org,
        Some(user),
        Some(device),
        "user.join",
        Some(device.0),
        json!({"device": device_name}),
    )
    .await?;
    let me = load_me(&mut tx, user, device).await?;
    tx.commit().await?;
    Ok(Json(Session { token, me }))
}

/// `GET /join`: the page an invitation's link opens. The code is in the
/// link's fragment, which a browser never sends, so the page reads it
/// itself and offers it to the app by its own scheme. It holds no style
/// but the browser's own colours, light or dark.
pub async fn join_page(State(s): State<AppState>) -> Result<axum::response::Response> {
    use axum::response::IntoResponse;
    let org: Option<String> = sqlx::query_scalar("select name from orgs limit 1")
        .fetch_optional(&s.pool)
        .await?;
    let org = escape_html(org.as_deref().unwrap_or(cad_brand::PDM));
    let (app, pdm, scheme) = (cad_brand::APP, cad_brand::PDM, cad_brand::APP_ID);
    let source = escape_html(s.opts.source_url());
    let page = format!(
        r##"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="color-scheme" content="light dark">
<title>Join {org}</title>
<style>
body {{ font: 16px/1.5 system-ui, sans-serif; background: Canvas; color: CanvasText;
       max-width: 32rem; margin: 15vh auto; padding: 0 1rem; }}
a.open {{ display: inline-block; padding: .6rem 1.2rem; border: 1px solid ButtonBorder;
          border-radius: .4rem; background: ButtonFace; color: ButtonText; text-decoration: none; }}
code {{ user-select: all; word-break: break-all; }}
</style></head><body>
<h1>Join {org}</h1>
<p>You've been invited to join {org} on {pdm}.</p>
<p><a class="open" id="open" href="#">Open in {app}</a></p>
<p>Or paste this link into {app}, under Settings › {pdm}:<br><code id="link"></code></p>
<p>Don't have {app}? Ask the person who invited you.</p>
<p><small>{pdm} is open source, under the AGPL 3 licence. <a href="{source}">Get its source code</a></small></p>
<script>
const code = location.hash.slice(1);
const server = location.origin;
document.getElementById("open").href =
  "{scheme}://join?server=" + encodeURIComponent(server) + "&code=" + encodeURIComponent(code);
document.getElementById("link").textContent = location.href;
</script>
</body></html>
"##
    );
    Ok((
        [
            (axum::http::header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (
                axum::http::header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'",
            ),
            (axum::http::header::REFERRER_POLICY, "no-referrer"),
        ],
        page,
    )
        .into_response())
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// `POST /v1/call/<method>`: its params in the body (none reads as `{}`),
/// its result in the answer.
pub async fn call(
    State(s): State<AppState>,
    caller: Caller,
    Path(method): Path<String>,
    body: Bytes,
) -> Result<Json<Value>> {
    let params = if body.iter().all(u8::is_ascii_whitespace) {
        Value::Null
    } else {
        serde_json::from_slice(&body)
            .map_err(|e| Failure::invalid(format!("The request is not valid JSON: {e}")))?
    };
    Ok(Json(
        crate::dispatch::call(&s, &caller, &method, params).await?,
    ))
}

pub async fn no_such_request() -> Failure {
    Failure::not_found("The server does not have that request")
}

/// A JSON body; one that does not read answers `invalid`.
pub struct Body<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for Body<T> {
    type Rejection = Failure;

    async fn from_request(req: Request, state: &S) -> std::result::Result<Self, Failure> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(v)) => Ok(Body(v)),
            Err(e) => Err(Failure::invalid(e.body_text())),
        }
    }
}

/// The path's parts; one that does not read answers `invalid`.
pub struct Path<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned + Send> FromRequestParts<S> for Path<T> {
    type Rejection = Failure;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> std::result::Result<Self, Failure> {
        match axum::extract::Path::<T>::from_request_parts(parts, state).await {
            Ok(axum::extract::Path(v)) => Ok(Path(v)),
            Err(e) => Err(Failure::invalid(e.body_text())),
        }
    }
}

/// The query string; one that does not read answers `invalid`.
pub struct Query<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequestParts<S> for Query<T> {
    type Rejection = Failure;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &S,
    ) -> std::result::Result<Self, Failure> {
        match axum::extract::Query::<T>::from_request_parts(parts, state).await {
            Ok(axum::extract::Query(v)) => Ok(Query(v)),
            Err(e) => Err(Failure::invalid(e.body_text())),
        }
    }
}
