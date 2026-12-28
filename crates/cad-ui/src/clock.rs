//! The time the app moves by: camera moves, holds, status lines, and when a
//! kernel job was asked. The system's clock, but while the harness records a
//! film (`film`), which steps it a frame at a time, so motion
//! is smooth however long a frame takes to capture.

use std::time::Instant;

#[cfg(feature = "harness")]
static FILM: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

/// Now, on the app's clock.
pub fn now() -> Instant {
    #[cfg(feature = "harness")]
    if let Some(t) = filming() {
        return t;
    }
    Instant::now()
}

/// The film's time, while one is being recorded.
#[cfg(feature = "harness")]
pub fn filming() -> Option<Instant> {
    *FILM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Sets the film's time; `None` gives the system's back.
#[cfg(feature = "harness")]
pub(crate) fn film(t: Option<Instant>) {
    *FILM
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = t;
}
