//! # pdm-client
//!
//! What the app does with the PDM, without GPUI and without FreeCAD: a file is
//! bytes with a hash, and what the app learns of a file it tells the server
//! itself.
//!
//! - [`http`]: the few plain requests before there is a token (hello,
//!   setup, signing in).
//! - [`conn`]: the WebSocket, the app's one channel to the server: methods
//!   called by name, events heard, and coming back by itself after a drop,
//!   hearing what it missed.
//! - [`layout`]: where an item's files go, the same in the store and every
//!   cache (`<root>/<item>/<version>/item.vola`), so links between items
//!   are relative and a file opens from any of them unchanged.
//! - [`store`]: the org's files on a NAS or any disk, written once, its
//!   marker naming it.
//! - [`cache`]: this computer's copies, each checked against its hash when
//!   taken in.
//! - [`Client`]: all of them together: opening a version (fetched and
//!   checked with what it references), a bad file in the store named and put
//!   back from any computer's cache, files never committed swept.
//! - [`transfer`]: what moves between the store and this computer, as it
//!   moves: sizes known from the start, the rate and the time left, for the
//!   app to draw.
//! - `work`: main's and branches' heads kept up to date, locking (a version
//!   starts a branch, an unlocked branch is carried on), the working copy,
//!   commit onto the branch locked here, a new item.
//!
//! I/O on the store and the cache is blocking (a NAS share is a folder) and
//! runs on tokio's blocking threads; everything else is async on tokio.

pub mod cache;
pub mod conn;
pub mod files;
pub mod http;
pub mod layout;
pub mod local;
pub mod served;
pub mod store;
pub mod tls;

mod client;
pub mod outputs;
pub mod transfer;
mod work;

pub use client::{Client, Config, Kept, Notice, PutBack, Swept};
pub use conn::Server;
pub use transfer::{Direction, FileState, FileTransfer, Piece, Stop, Transfer, Transfers};
pub use work::{NewWork, Work};

/// Imbrex Link's version and the API each version speaks, kept in the API's
/// crate: the server names the Imbrex Link it needs without this one.
pub use pdm_protocol::link::{LINK_SPEAKS, LINK_VERSION};

// This crate's version is the last row of the table: Imbrex Link says the
// one its program is built as.
const _: () = assert!(
    pdm_protocol::link::same(LINK_VERSION, env!("CARGO_PKG_VERSION")),
    "Imbrex Link's version (crates/pdm-client/Cargo.toml) is not the last row of LINK_SPEAKS (crates/pdm-protocol/src/link.rs): add a row for it"
);

pub mod link;

use pdm_protocol::{ApiError, BranchId, ErrorCode, ItemId, VersionId};
use std::io;
use std::path::PathBuf;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The server refused, saying why.
    #[error("{}", .0.message)]
    Api(Box<ApiError>),
    /// The server cannot be reached now; the connection keeps trying.
    #[error("{}", cad_words::pdm_client::lib::the_server_cannot_be_reached_value(.0))]
    Offline(String),
    /// Connected, but a call went unanswered in time: the server may have
    /// done it all the same, and the connection is still up, so this is
    /// not Offline (one slow answer left the app offline
    /// until Try Again).
    #[error("{}", cad_words::pdm_client::lib::the_server_did_not_answer_value(.0))]
    Timeout(String),
    /// Not a server's address.
    #[error("{}", cad_words::pdm_client::lib::not_a_servers_address_value(.0))]
    BadAddress(String),
    /// The server answered something this client cannot read.
    #[error("{}", cad_words::pdm_client::lib::the_servers_answer_did_not_read(.0))]
    Protocol(String),
    #[error("{what}: {source}")]
    Io {
        what: String,
        #[source]
        source: io::Error,
    },
    /// The store's folder cannot be reached now (a share not mounted, away
    /// from the office): what the cache holds still opens.
    #[error("{}", cad_words::pdm_client::lib::the_store_at_value_cannot_be(&.0.display()))]
    StoreAway(PathBuf),
    #[error("{}", cad_words::pdm_client::lib::not_a_store(&.0.display()))]
    NotAStore(PathBuf),
    #[error("{}", cad_words::pdm_client::lib::value_is_another_organisations_store(&.0.display()))]
    WrongStore(PathBuf),
    /// A store is made only in an empty folder.
    #[error("{}", cad_words::pdm_client::lib::value_has_files_in_it_already(&.0.display()))]
    NotEmpty(PathBuf),
    /// A version's file differs from its hash, or is missing.
    #[error("{}", cad_words::pdm_client::lib::path_is_not_the_file_of(&.path.display()))]
    BadFile {
        item: ItemId,
        version: VersionId,
        path: PathBuf,
    },
    /// Something written once is there already, different.
    #[error("{}", cad_words::pdm_client::lib::value_was_written_already_with_other(&.0.display()))]
    WriteOnce(PathBuf),
    /// Not locked here: commit and edit only what this computer has locked.
    #[error("{}", cad_words::pdm_client::lib::THAT_BRANCH_IS_NOT_LOCKED_ON)]
    NotEditing(BranchId),
    /// The working copy holds work not committed.
    #[error("{}", cad_words::pdm_client::lib::THAT_BRANCH_HAS_WORK_NOT_COMMITTED)]
    Uncommitted(BranchId),
    #[error("{}", cad_words::pdm_client::lib::NOTHING_HAS_CHANGED_SINCE_THE_LAST)]
    NothingToCommit(BranchId),
    /// The branch moved on from another of the user's computers since the
    /// working copy here was taken from it: its work stands on an earlier
    /// version, so it cannot go onto the branch.
    #[error("{}", cad_words::pdm_client::lib::THAT_BRANCH_MOVED_ON_FROM_ANOTHER)]
    MovedOn(BranchId),
    /// Following main of an item with no Production release.
    #[error("{}", cad_words::pdm_client::lib::THAT_ITEM_HAS_NO_PRODUCTION_RELEASE)]
    NoMain(ItemId),
    /// Another copy of the app on this computer uses the cache.
    #[error("{}", cad_words::pdm_client::lib::cache_in_use(&.0.display()))]
    CacheInUse(PathBuf),
    /// An earlier change to this computer's copies (a commit, a head
    /// brought up to date) has not finished in time: this one, `{0}`
    /// ("adding it"), was not waited on for good.
    #[error("{}", cad_words::pdm_client::lib::imbrex_on_this_computer_is_still_busy(.0))]
    Busy(String),
    /// Whoever asked for a download stopped it ([`Stop`]).
    #[error("{}", cad_words::pdm_client::lib::THE_DOWNLOAD_WAS_STOPPED)]
    Stopped,
}

impl Error {
    /// What the user reads, kept as the catalogue's words so it follows
    /// the language when shown later (its Display is the same words now).
    pub fn text(&self) -> cad_words::Text {
        match self {
            // worded otherwise: as it says itself
            Self::Api(..) => cad_words::Text::verbatim(self.to_string()),
            Self::Offline(what) => {
                cad_words::pdm_client::lib::the_server_cannot_be_reached_value(what)
            }
            Self::Timeout(what) => {
                cad_words::pdm_client::lib::the_server_did_not_answer_value(what)
            }
            Self::BadAddress(what) => cad_words::pdm_client::lib::not_a_servers_address_value(what),
            Self::Protocol(what) => {
                cad_words::pdm_client::lib::the_servers_answer_did_not_read(what)
            }
            // worded otherwise: as it says itself
            Self::Io { .. } => cad_words::Text::verbatim(self.to_string()),
            Self::StoreAway(what) => {
                cad_words::pdm_client::lib::the_store_at_value_cannot_be(&what.display())
            }
            Self::NotAStore(what) => cad_words::pdm_client::lib::not_a_store(&what.display()),
            Self::WrongStore(what) => {
                cad_words::pdm_client::lib::value_is_another_organisations_store(&what.display())
            }
            Self::NotEmpty(what) => {
                cad_words::pdm_client::lib::value_has_files_in_it_already(&what.display())
            }
            Self::BadFile { path, .. } => {
                cad_words::pdm_client::lib::path_is_not_the_file_of(&path.display())
            }
            Self::WriteOnce(what) => {
                cad_words::pdm_client::lib::value_was_written_already_with_other(&what.display())
            }
            Self::NotEditing(_) => cad_words::pdm_client::lib::THAT_BRANCH_IS_NOT_LOCKED_ON.into(),
            Self::Uncommitted(_) => {
                cad_words::pdm_client::lib::THAT_BRANCH_HAS_WORK_NOT_COMMITTED.into()
            }
            Self::NothingToCommit(_) => {
                cad_words::pdm_client::lib::NOTHING_HAS_CHANGED_SINCE_THE_LAST.into()
            }
            Self::MovedOn(_) => {
                cad_words::pdm_client::lib::THAT_BRANCH_MOVED_ON_FROM_ANOTHER.into()
            }
            Self::NoMain(_) => {
                cad_words::pdm_client::lib::THAT_ITEM_HAS_NO_PRODUCTION_RELEASE.into()
            }
            Self::CacheInUse(what) => cad_words::pdm_client::lib::cache_in_use(&what.display()),
            Self::Busy(what) => {
                cad_words::pdm_client::lib::imbrex_on_this_computer_is_still_busy(what)
            }
            Self::Stopped => cad_words::pdm_client::lib::THE_DOWNLOAD_WAS_STOPPED.into(),
        }
    }
}

impl Error {
    /// The server's error code, when it was the server that refused.
    pub fn code(&self) -> Option<ErrorCode> {
        match self {
            Error::Api(e) => Some(e.code),
            _ => None,
        }
    }

    pub(crate) fn io(what: impl Into<String>) -> impl FnOnce(io::Error) -> Error {
        let what = what.into();
        move |source| Error::Io { what, source }
    }
}
