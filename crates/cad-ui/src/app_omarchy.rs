//! Following Omarchy's theme. Where Omarchy is installed its theme is
//! one more choice beside the bundled ones, the Omarchy theme
//! (`cad_theme::omarchy::ID`); chosen, the app takes the palette
//! Omarchy shows and changes with it.
//!
//! Omarchy says nothing to other programs when its theme changes, so the
//! file is read every half second on the tick, as an algorithmic part's
//! script is (`app_script_file.rs`): a file of a few hundred bytes. A
//! switch is seen by the file's text and the theme's name, never its time:
//! Omarchy replaces the whole folder. While the file is missing, in the
//! middle of a switch, the theme last read stays.

use crate::app_state::AppState;
use cad_theme::omarchy::{self, Omarchy};
use cad_theme::{Theme, builtin};
use std::time::{Duration, Instant};

/// How often the file is read.
const EVERY: Duration = Duration::from_millis(500);

/// Omarchy's theme as last read, and when.
#[derive(Default)]
pub struct OmarchyWatch {
    pub current: Option<Omarchy>,
    checked: Option<Instant>,
    /// The last reason the file made no theme, logged once.
    refused: Option<String>,
}

impl OmarchyWatch {
    /// Reads Omarchy's theme at once (the app starting).
    pub fn read_now() -> Self {
        let mut w = Self::default();
        w.read();
        w
    }

    /// Reads the file: whether the theme changed. One that cannot make a
    /// theme is logged once and the last one kept.
    fn read(&mut self) -> bool {
        match omarchy::read() {
            Some(Ok(o)) => {
                if self.current.as_ref().is_some_and(|c| c.stamp == o.stamp) {
                    return false;
                }
                self.current = Some(o);
                true
            }
            Some(Err(e)) => {
                let why = e.to_string();
                if self.refused.as_ref() != Some(&why) {
                    log::warn!("Omarchy's theme cannot be used: {why}");
                    self.refused = Some(why);
                }
                false
            }
            None => false,
        }
    }

    /// A theme by its Settings id: Omarchy's, or a bundled one.
    pub fn theme_by_id(&self, id: &str) -> Option<Theme> {
        if id == omarchy::ID {
            return self.current.as_ref().map(|o| o.theme.clone());
        }
        builtin::theme(id)
    }
}

impl AppState {
    /// Reads Omarchy's theme every half second: where it changed and the
    /// app shows it, the app takes the new one. Whether anything changed.
    pub(crate) fn watch_omarchy(&mut self, now: Instant) -> bool {
        if self
            .omarchy
            .checked
            .is_some_and(|t| now.saturating_duration_since(t) < EVERY)
        {
            return false;
        }
        self.omarchy.checked = Some(now);
        if !self.omarchy.read() {
            return false;
        }
        // the theme showing, or the one Settings has where the file could
        // not be read as the app started (Choose Theme… open shows another)
        let shown = self.theme_id == omarchy::ID
            || (self.settings.theme == omarchy::ID && self.theme_picker.is_none());
        if shown {
            let _ = self.set_theme(omarchy::ID);
        }
        true
    }
}
