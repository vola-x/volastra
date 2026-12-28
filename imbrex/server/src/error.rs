//! Failures as the API answers them: an [`ApiError`] in plain words, with
//! the HTTP status its code names. Database errors that mean something to
//! the caller (a taken id, a write-once row) say so; the rest are logged and
//! answer `internal`.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use pdm_protocol::{ApiError, ErrorCode, Lock};

#[derive(Debug, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct Failure {
    pub code: ErrorCode,
    pub message: String,
    /// Boxed: a lock is big, and every `Result` here carries a `Failure`.
    pub lock: Option<Box<Lock>>,
}

pub type Result<T> = std::result::Result<T, Failure>;

impl Failure {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Failure {
            code,
            message: message.into(),
            lock: None,
        }
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Invalid, message)
    }

    pub fn unauthorised(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Unauthorised, message)
    }

    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Forbidden, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NotFound, message)
    }

    /// No method by that name: the caller speaks another version of the API.
    pub fn no_method(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::NoMethod, message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Conflict, message)
    }

    pub fn lock_required(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::LockRequired, message)
    }

    /// Someone else holds `lock`.
    pub fn locked(lock: Lock) -> Self {
        Failure {
            code: ErrorCode::Locked,
            message: format!("{} has {} locked", lock.user.name, lock.device.name),
            lock: Some(Box::new(lock)),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Internal, message)
    }
}

impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        if let sqlx::Error::Database(db) = &e {
            match db.code().as_deref() {
                Some("23505") => return Failure::conflict("That name is already used"),
                Some("23503") => {
                    return Failure::invalid("Something this change refers to no longer exists");
                }
                Some("P0001") if db.message().contains("write-once") => {
                    return Failure::new(
                        ErrorCode::WriteOnce,
                        "A committed version cannot be changed",
                    );
                }
                _ => {}
            }
        }
        log::error!("database: {e}");
        Failure::internal("The server's database had a problem")
    }
}

impl Failure {
    /// As the API says it, over HTTP or the WebSocket.
    pub fn into_api_error(self) -> ApiError {
        ApiError {
            code: self.code,
            message: self.message,
            lock: self.lock.map(|l| *l),
        }
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.code.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (status, Json(self.into_api_error())).into_response()
    }
}
