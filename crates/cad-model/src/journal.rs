//! The journal: the undo log written as it goes, so a crash loses
//! nothing. An engine that dies (a crash inside OCCT, a Stop that killed
//! a hung operation) is started again and reopens the document from its
//! last save plus its journal, at the step it was at, its undo history
//! with it.
//!
//! A journal is a file of entries, each a frame (its length, its xxh3
//! checksum, its JSON), written whole by one write as each request ends:
//! a crash in the middle of one leaves a cut last frame, which a reading
//! stops at (everything before it is whole). It starts at a document's
//! save, or at a new document ([`Entry::Start`]); after a save it carries
//! the undo history the file does not keep ([`Entry::History`]); then
//! every committed step, undo, redo and change outside the history, as
//! the model made them ([`crate::Record`]: only what each change set, the
//! rest is the replayed document's own). Recovery is the save, the
//! history put back, and every record replayed ([`recover`]).

use crate::history::{History, Model, Record, ReplayError};
use crate::object::Data;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

/// The first bytes of every journal.
pub const MAGIC: &[u8] = b"CAD-JOURNAL 1\n";

/// What a journal starts from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "base", rename_all = "snake_case")]
pub enum Base {
    /// A document made new: its kind and label, and what it starts with
    /// where that is not nothing (a part's own template opened to be
    /// edited, which no file holds).
    New {
        kind: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        content: Option<serde_json::Value>,
    },
    /// A save: its file, and the stamp the file's manifest carries (a
    /// journal never replays onto another save of the file).
    Saved { file: PathBuf, stamp: String },
}

/// One entry of a journal.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(bound = "D: Data", tag = "entry", rename_all = "snake_case")]
pub enum Entry<D: Data> {
    Start {
        /// The document's lasting identity.
        uid: String,
        base: Base,
    },
    /// The undo history as it was when the journal started.
    History {
        history: History<D>,
    },
    Record {
        record: Record<D>,
    },
    /// The engine's own (a rename outside the history, the app's data
    /// sections): kept, unread here.
    Note {
        note: serde_json::Value,
    },
}

/// Why a journal could not be used.
#[derive(Debug, thiserror::Error)]
pub enum JournalError {
    #[error("{}", cad_words::model::journal::the_journal_could_not_be_read(.0))]
    Io(#[from] std::io::Error),
    #[error("{}", cad_words::model::journal::IT_IS_NOT_A_JOURNAL)]
    NotAJournal,
    #[error("{}", cad_words::model::journal::THE_JOURNAL_STARTS_WITH_NO_DOCUMENT)]
    NoStart,
    #[error(transparent)]
    Replay(#[from] ReplayError),
}

impl JournalError {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            Self::Io(what) => cad_words::model::journal::the_journal_could_not_be_read(what),
            Self::NotAJournal => cad_words::model::journal::IT_IS_NOT_A_JOURNAL.into(),
            Self::NoStart => cad_words::model::journal::THE_JOURNAL_STARTS_WITH_NO_DOCUMENT.into(),
            // worded otherwise: as it says itself
            Self::Replay(..) => cad_words::Text::verbatim(self.to_string()),
        }
    }
}

/// One entry's frame: its length, its checksum, its bytes.
fn frame(payload: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&xxhash_rust::xxh3::xxh3_64(payload).to_le_bytes());
    out.extend_from_slice(payload);
}

/// A journal being written.
#[derive(Debug)]
pub struct JournalWriter {
    file: std::fs::File,
    path: PathBuf,
    written: u64,
}

impl JournalWriter {
    /// Starts a journal at `path` (any journal there is replaced) with its
    /// first entries.
    pub fn create<D: Data>(path: &Path, first: &[Entry<D>]) -> std::io::Result<JournalWriter> {
        if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let mut bytes = MAGIC.to_vec();
        for e in first {
            let payload = serde_json::to_vec(e).map_err(std::io::Error::other)?;
            frame(&payload, &mut bytes);
        }
        // written beside it and renamed: a crash never leaves a journal
        // that starts nowhere
        let tmp = path.with_extension("journal-new");
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, path)?;
        let file = std::fs::OpenOptions::new().append(true).open(path)?;
        Ok(JournalWriter {
            file,
            path: path.to_owned(),
            written: bytes.len() as u64,
        })
    }

    /// Adds entries, all in one write.
    pub fn append<D: Data>(&mut self, entries: &[Entry<D>]) -> std::io::Result<()> {
        if entries.is_empty() {
            return Ok(());
        }
        let mut bytes = vec![];
        for e in entries {
            let payload = serde_json::to_vec(e).map_err(std::io::Error::other)?;
            frame(&payload, &mut bytes);
        }
        self.file.write_all(&bytes)?;
        self.written += bytes.len() as u64;
        Ok(())
    }

    /// Adds the model's records not written yet.
    pub fn records<D: Data>(&mut self, model: &mut Model<D>) -> std::io::Result<()> {
        let entries: Vec<Entry<D>> = model
            .take_records()
            .into_iter()
            .map(|record| Entry::Record { record })
            .collect();
        self.append(&entries)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Renames the journal to `path`, over any journal there, its writes
    /// going on there: a journal started beside another takes its place in
    /// one step (a save's, which starts it before it puts its file in
    /// place).
    pub fn move_to(&mut self, path: &Path) -> std::io::Result<()> {
        std::fs::rename(&self.path, path)?;
        self.path = path.to_owned();
        Ok(())
    }

    /// Bytes written so far.
    pub fn len(&self) -> u64 {
        self.written
    }

    pub fn is_empty(&self) -> bool {
        self.written <= MAGIC.len() as u64
    }
}

/// A journal as read: its whole entries, and whether a cut or damaged
/// tail was left (what a crash in the middle of a write leaves).
#[derive(Clone, Debug, PartialEq)]
pub struct Journal<D: Data> {
    pub entries: Vec<Entry<D>>,
    pub cut: bool,
}

impl<D: Data> Journal<D> {
    pub fn read(path: &Path) -> Result<Journal<D>, JournalError> {
        let mut bytes = vec![];
        std::fs::File::open(path)?.read_to_end(&mut bytes)?;
        Self::from_bytes(&bytes)
    }

    /// The entries up to the first frame that is not whole.
    pub fn from_bytes(bytes: &[u8]) -> Result<Journal<D>, JournalError> {
        let Some(mut rest) = bytes.strip_prefix(MAGIC) else {
            return Err(JournalError::NotAJournal);
        };
        let mut entries = vec![];
        let mut cut = false;
        while !rest.is_empty() {
            if rest.len() < 12 {
                cut = true;
                break;
            }
            let len = u32::from_le_bytes(rest[..4].try_into().expect("four bytes")) as usize;
            let sum = u64::from_le_bytes(rest[4..12].try_into().expect("eight bytes"));
            let Some(payload) = rest.get(12..12 + len) else {
                cut = true;
                break;
            };
            if xxhash_rust::xxh3::xxh3_64(payload) != sum {
                cut = true;
                break;
            }
            match serde_json::from_slice::<Entry<D>>(payload) {
                Ok(e) => entries.push(e),
                Err(_) => {
                    cut = true;
                    break;
                }
            }
            rest = &rest[12 + len..];
        }
        if !matches!(entries.first(), Some(Entry::Start { .. })) {
            return Err(JournalError::NoStart);
        }
        Ok(Journal { entries, cut })
    }

    /// What it starts from.
    pub fn start(&self) -> Option<(&str, &Base)> {
        match self.entries.first() {
            Some(Entry::Start { uid, base }) => Some((uid.as_str(), base)),
            _ => None,
        }
    }

    /// The engine's notes, in order.
    pub fn notes(&self) -> impl Iterator<Item = &serde_json::Value> {
        self.entries.iter().filter_map(|e| match e {
            Entry::Note { note } => Some(note),
            _ => None,
        })
    }
}

/// The document the journal leaves: `base` (the save it starts from, or
/// an empty model for a new document) with the history it carries put
/// back and every record replayed. The same document, history and all,
/// as the one that wrote it was after its last whole entry.
pub fn recover<D: Data>(base: Model<D>, journal: &Journal<D>) -> Result<Model<D>, JournalError> {
    let mut model = base;
    for e in &journal.entries {
        match e {
            Entry::Start { .. } | Entry::Note { .. } => {}
            Entry::History { history } => {
                model = Model::with_history(model.doc, history.clone());
            }
            Entry::Record { record } => model.replay(record)?,
        }
    }
    model.take_records();
    Ok(model)
}
