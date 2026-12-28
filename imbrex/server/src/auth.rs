//! Who is asking: passwords kept as argon2id hashes;
//! device tokens, random and kept only as their SHA-256, one per computer
//! signed in; the [`Caller`] every signed-in request is made as; roles in
//! projects; the audit log.

use crate::AppState;
use crate::error::{Failure, Result};
use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use axum::extract::FromRequestParts;
use axum::http::header::AUTHORIZATION;
use axum::http::request::Parts;
use pdm_protocol::{DeviceId, OrgId, ProjectId, Role, UserId};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::sync::OnceLock;
use uuid::Uuid;

/// Every token starts so, which makes one found in a log or a paste easy
/// to recognise.
pub const TOKEN_PREFIX: &str = "pnt_";

/// A new device token: 32 random bytes from the operating system.
pub fn new_token() -> Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| {
        log::error!("randomness: {e}");
        Failure::internal("The server could not sign you in")
    })?;
    Ok(format!("{TOKEN_PREFIX}{}", crate::db::hex(&bytes)))
}

/// What the server keeps of a token.
pub fn token_sha256(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// The argon2id hash of `password` (argon2's default parameters), made off
/// the async threads: it is slow on purpose.
/// Passwords hashed or checked at once, at most: argon2 is costly by
/// design, and a flood of sign-ins must not take every core.
static HASHING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(4);

pub async fn hash_password(password: String) -> Result<String> {
    let _turn = HASHING
        .acquire()
        .await
        .map_err(|_| Failure::internal("The server is stopping"))?;
    tokio::task::spawn_blocking(move || {
        let mut salt = [0u8; 16];
        getrandom::fill(&mut salt).ok()?;
        let salt = SaltString::encode_b64(&salt).ok()?;
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .ok()
            .map(|h| h.to_string())
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| Failure::internal("The server could not save the password"))
}

/// Whether `password` is the one `hash` was made from. With no hash (no
/// such user) it still does the work, so a wrong email takes as long as a
/// wrong password.
pub async fn verify_password(password: String, hash: Option<String>) -> bool {
    static DUMMY: OnceLock<String> = OnceLock::new();
    let Ok(_turn) = HASHING.acquire().await else {
        return false;
    };
    tokio::task::spawn_blocking(move || {
        let known = hash.is_some();
        let hash = hash.unwrap_or_else(|| {
            DUMMY
                .get_or_init(|| {
                    let salt = SaltString::encode_b64(&[7u8; 16]).expect("16 bytes encode");
                    Argon2::default()
                        .hash_password(b"no such user", &salt)
                        .expect("argon2 hashes a fixed password")
                        .to_string()
                })
                .clone()
        });
        let Ok(parsed) = PasswordHash::new(&hash) else {
            return false;
        };
        let ok = Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok();
        known && ok
    })
    .await
    .unwrap_or(false)
}

/// A password good enough to set.
pub fn check_password(password: &str) -> Result<()> {
    if password.chars().count() < 8 {
        return Err(Failure::invalid(
            "A password must have at least 8 characters",
        ));
    }
    Ok(())
}

/// An email good enough to sign in with.
pub fn check_email(email: &str) -> Result<String> {
    let email = email.trim();
    match email.split_once('@') {
        Some((a, b)) if !a.is_empty() && !b.is_empty() => Ok(email.to_string()),
        _ => Err(Failure::invalid("That is not an email address")),
    }
}

/// A name that is not blank.
pub fn check_name(name: &str, what: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(Failure::invalid(format!("Type a name for {what}")));
    }
    Ok(name.to_string())
}

/// The signed-in user and computer a request is made as, from its
/// `Authorization: Bearer <token>`.
#[derive(Clone, Debug)]
pub struct Caller {
    pub user: UserId,
    pub org: OrgId,
    pub device: DeviceId,
    /// An org admin: admin of every project in the org.
    pub admin: bool,
}

impl FromRequestParts<AppState> for Caller {
    type Rejection = Failure;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| Failure::unauthorised("Sign in first"))?;
        let sha = token_sha256(token.trim());
        let row: Option<(Uuid, Uuid, Uuid, bool)> = sqlx::query_as(
            "select u.id, u.org_id, d.id, u.admin
               from devices d join users u on u.id = d.user_id
              where d.token_sha256 = $1 and d.revoked_at is null and not u.disabled",
        )
        .bind(&sha[..])
        .fetch_optional(&state.pool)
        .await?;
        let Some((user, org, device, admin)) = row else {
            return Err(Failure::unauthorised(
                "This computer is signed out. Sign in again.",
            ));
        };
        // when it was last seen, to the minute: not a write per request
        sqlx::query(
            "update devices set last_seen_at = now()
              where id = $1 and last_seen_at < now() - interval '1 minute'",
        )
        .bind(device)
        .execute(&state.pool)
        .await?;
        Ok(Caller {
            user: UserId(user),
            org: OrgId(org),
            device: DeviceId(device),
            admin,
        })
    }
}

/// The caller's role in `project`, which must be their org's: an org
/// admin's is Admin; a member's, theirs; anyone else is refused.
pub async fn role(c: &mut PgConnection, caller: &Caller, project: ProjectId) -> Result<Role> {
    let row: Option<(Option<String>,)> = sqlx::query_as(
        "select m.role from projects p
           left join memberships m on m.project_id = p.id and m.user_id = $2
          where p.id = $1 and p.org_id = $3",
    )
    .bind(project.0)
    .bind(caller.user.0)
    .bind(caller.org.0)
    .fetch_optional(&mut *c)
    .await?;
    let Some((member,)) = row else {
        return Err(Failure::not_found("That project does not exist"));
    };
    if caller.admin {
        return Ok(Role::Admin);
    }
    member
        .as_deref()
        .and_then(Role::parse)
        .ok_or_else(|| Failure::forbidden("You are not in this project"))
}

/// Refuses unless `have` allows what `need` does; `what` is the action as
/// it reads after "Unable to" ("lock this item").
pub fn need(have: Role, need: Role, what: &str) -> Result<()> {
    if have < need {
        return Err(Failure::forbidden(format!(
            "Unable to {what}. Requires the {} role in this project.",
            match need {
                Role::Viewer => "Viewer",
                Role::Editor => "Editor",
                Role::Approver => "Approver",
                Role::Admin => "Admin",
            }
        )));
    }
    Ok(())
}

/// One line of the audit log: who did what to what.
pub async fn audit(
    c: &mut PgConnection,
    org: OrgId,
    user: Option<UserId>,
    device: Option<DeviceId>,
    action: &str,
    subject: Option<Uuid>,
    detail: Value,
) -> Result<()> {
    sqlx::query(
        "insert into audit (org_id, user_id, device_id, action, subject, detail)
         values ($1, $2, $3, $4, $5, $6)",
    )
    .bind(org.0)
    .bind(user.map(|u| u.0))
    .bind(device.map(|d| d.0))
    .bind(action)
    .bind(subject)
    .bind(sqlx::types::Json(detail))
    .execute(&mut *c)
    .await?;
    Ok(())
}

impl Caller {
    /// [`audit`] as this caller.
    pub async fn audit(
        &self,
        c: &mut PgConnection,
        action: &str,
        subject: Uuid,
        detail: Value,
    ) -> Result<()> {
        audit(
            c,
            self.org,
            Some(self.user),
            Some(self.device),
            action,
            Some(subject),
            detail,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_long_random_and_recognisable() {
        let a = new_token().unwrap();
        let b = new_token().unwrap();
        assert!(a.starts_with(TOKEN_PREFIX));
        assert_eq!(a.len(), TOKEN_PREFIX.len() + 64);
        assert_ne!(a, b);
        assert_ne!(token_sha256(&a), token_sha256(&b));
    }

    #[tokio::test]
    async fn a_password_verifies_against_its_own_hash_only() {
        let hash = hash_password("correct horse".into()).await.unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("correct horse".into(), Some(hash.clone())).await);
        assert!(!verify_password("wrong horse".into(), Some(hash)).await);
        assert!(!verify_password("no such user".into(), None).await);
    }

    #[test]
    fn emails_names_and_passwords_are_checked() {
        assert_eq!(check_email("  a@b.co ").unwrap(), "a@b.co");
        assert!(check_email("ab.co").is_err());
        assert!(check_email("@b.co").is_err());
        assert!(check_name("  ", "the project").is_err());
        assert!(check_password("short").is_err());
        assert!(check_password("long enough").is_ok());
    }
}
