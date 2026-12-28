//! The agents' sessions of each document: those open in
//! its terminals when it was last open, which go on when its Terminal next
//! shows. Kept for this user on this computer alone, in a file of the
//! app's own: a document's file has nothing of it, and nor has Imbrex.
//! What was said in a session is its agent's to keep; this has its number.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// How many documents' are kept, the longest unused going first.
const MOST: usize = 500;

/// A session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Its agent, by id.
    pub agent: String,
    pub id: String,
    /// Where it was started, which is where it can go on.
    pub folder: Option<PathBuf>,
}

impl Session {
    /// Whether an id is one an agent gives: it goes into a shell's command.
    pub fn is_id(id: &str) -> bool {
        (1..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    documents: BTreeMap<String, Document>,
}

#[derive(Default, Serialize, Deserialize)]
struct Document {
    /// When, in seconds.
    used: u64,
    sessions: Vec<Session>,
}

/// The file, read anew each time: another of the app may have written it.
fn read(file: &Path) -> Kept {
    std::fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn write(file: &Path, mut kept: Kept) {
    kept.documents.retain(|_, d| !d.sessions.is_empty());
    while kept.documents.len() > MOST {
        let Some(oldest) = kept
            .documents
            .iter()
            .min_by_key(|(_, d)| d.used)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        kept.documents.remove(&oldest);
    }
    if let Err(e) = put(file, &kept) {
        log::warn!("terminal: the agents' sessions could not be kept: {e}");
    }
}

/// Whole or not at all, and the user's alone to read.
fn put(file: &Path, kept: &Kept) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = file.with_extension(format!("{}.part", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    options
        .open(&part)?
        .write_all(&serde_json::to_vec_pretty(kept)?)?;
    std::fs::rename(&part, file)
}

/// A document's.
pub fn of(file: &Path, document: &str) -> Vec<Session> {
    read(file)
        .documents
        .remove(document)
        .map(|d| d.sessions)
        .unwrap_or_default()
}

pub fn keep(file: &Path, document: &str, session: Session) {
    let mut kept = read(file);
    let d = kept.documents.entry(document.to_owned()).or_default();
    d.used = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_secs());
    d.sessions.retain(|s| s.id != session.id);
    d.sessions.push(session);
    write(file, kept);
}

pub fn forget(file: &Path, document: &str, id: &str) {
    let mut kept = read(file);
    if let Some(d) = kept.documents.get_mut(document) {
        d.sessions.retain(|s| s.id != id);
        write(file, kept);
    }
}
