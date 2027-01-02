//! What is kept about updates from one start of the app to the next, beside
//! the downloads. Losing it loses nothing but that: the list is asked again.

use crate::news::News;
use crate::{Offer, Version, stage};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;

const FILE: &str = "memory.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Memory {
    /// The serial of the newest list read, so an older one served again is
    /// refused after a restart too.
    pub serial: u64,
    /// Downloaded and checked, and not installed yet.
    pub ready: Option<Offer>,
    /// A version that did not open, so the one before was put back: offered
    /// again only when the person asks for updates.
    pub put_back: Option<Version>,
    /// The version last installed without being asked for, as the app started.
    /// It is tried once: one that fails every time would otherwise keep the app
    /// from ever opening.
    pub tried: Option<Version>,
    /// What is new in the version installed, for What's New: as the update
    /// that installed it said, or as the list does where it came by hand.
    pub news: Option<News>,
}

/// One writer at a time: the thread that looks and the app's own.
static WRITING: Mutex<()> = Mutex::new(());

impl Memory {
    /// What is kept under `root`, the app's data folder; nothing where it does
    /// not read.
    pub fn read(root: &Path) -> Memory {
        std::fs::read(stage::updates(root).join(FILE))
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default()
    }

    /// Changes what is kept under `root`.
    pub fn change(root: &Path, change: impl FnOnce(&mut Memory)) {
        let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let was = Memory::read(root);
        let mut now = was.clone();
        change(&mut now);
        if now == was {
            return;
        }
        let dir = stage::updates(root);
        let written = std::fs::create_dir_all(&dir)
            .and_then(|()| Ok(serde_json::to_vec_pretty(&now)?))
            .and_then(|text| stage::whole(&dir.join(FILE), &text));
        if let Err(e) = written {
            log::warn!("what is known of updates was not kept: {e}");
        }
    }
}
