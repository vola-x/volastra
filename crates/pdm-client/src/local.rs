//! The local protocol between the app and Imbrex Link's
//! program: one JSON message a line over the program's standard
//! input and output.
//!
//! The app sends [`ToLink`]: a request numbered by the app, each one of
//! the client's operations ([`Request`]). The program sends [`FromLink`]:
//! each request's answer by its number, and, unasked, the client's notices
//! and its transfers as they move. The program's standard error is its log.
//!
//! Most requests are asked of the program the app keeps while signed in.
//! The calls made with no connection (setting a server up, signing in,
//! joining, a method called with a token alone, a store's folder, the cache
//! with no connection) are asked of a program started for that one request,
//! which then ends ([`Request::needs_connection`] says which).
//!
//! Both sides are built together for now (`LOCAL` must match, checked by
//! `Hello`): an app is not answered by a newer Imbrex Link yet. Any change
//! to [`Request`], [`FromLink`] or what they carry raises `LOCAL`, so a
//! program left over from another build is refused rather than misread.

use crate::cache::Head;
use crate::{Config, Error, NewWork, Notice, Server, Transfers, Work};
use pdm_protocol::{
    ApiError, BranchId, FileRef, Follow, ItemId, Join, JoinCode, Me, OutputFile, Release, Setup,
    SignIn, StoreId, VersionId,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

/// The local protocol's version: the app and the program it starts speak
/// the same one. 3: a manifest carries what its
/// file uses outside the server (`Manifest::outside`), which a program from
/// before would drop. 4: an Add carries its
/// document's uid (`NewWork::uid`), which a program from before would drop,
/// adding a copy and an item no assembly finds by it. 5: a request is told that nobody waits for it
/// ([`Request::Stop`]). 6: the server's update is told ([`Notice::Updating`]),
/// which an app from before could not read.
pub const LOCAL: u32 = 6;

/// One of the client's operations, asked of the program.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// The first message: which local protocol and Imbrex Link the app
    /// speaks. Answered with the program's ([`Hello`]).
    Hello {
        local: u32,
        link: String,
    },
    /// Signs in and connects; answered with [`Connected`].
    Connect {
        cfg: Box<Config>,
    },
    Call {
        method: String,
        params: Value,
    },
    /// Nobody waits for request `of` any more: an Open or a Follow still
    /// downloading stops, and is answered [`Error::Stopped`]. Any other, or
    /// one past its download, goes on and is answered as ever. This one has
    /// no answer.
    Stop {
        of: u64,
    },
    Open {
        item: ItemId,
        version: VersionId,
    },
    Follow {
        item: ItemId,
        line: Follow,
    },
    AddItem {
        new: Box<NewWork>,
    },
    StartBranch {
        item: ItemId,
        from: VersionId,
        name: String,
    },
    Lock {
        item: ItemId,
        branch: BranchId,
    },
    CatchUp {
        item: ItemId,
        branch: BranchId,
    },
    FetchHead {
        item: ItemId,
        branch: BranchId,
    },
    Unlock {
        item: ItemId,
        branch: BranchId,
        discard: bool,
    },
    DeleteBranch {
        item: ItemId,
        branch: BranchId,
        discard: bool,
    },
    UnlockReleased {
        item: ItemId,
        version: VersionId,
    },
    HasWork {
        item: ItemId,
        branch: BranchId,
    },
    Commit {
        item: ItemId,
        branch: BranchId,
        work: Box<Work>,
    },
    FetchPictures {
        versions: Vec<(ItemId, VersionId)>,
    },
    WorkedOn {
        item: ItemId,
    },
    Heads,
    FilePath {
        item: ItemId,
        version: VersionId,
    },
    ForgetDownloads,
    PutOutput {
        item: ItemId,
        version: VersionId,
        name: String,
        src: PathBuf,
        unrecorded: bool,
    },
    OutputInStore {
        item: ItemId,
        version: VersionId,
        name: String,
    },
    SaveOutput {
        item: ItemId,
        version: VersionId,
        file: OutputFile,
        dst: PathBuf,
    },
    OpenReleased {
        release: Box<Release>,
        item: ItemId,
        version: VersionId,
    },
    ReadBeside {
        item: ItemId,
        version: VersionId,
        name: String,
        file: FileRef,
    },

    // with no connection: each asked of a program started for it alone
    /// Sets a new server up: its organisation and first admin
    /// (`POST /v1/setup`); answered with the session.
    Setup {
        server: Server,
        setup: Box<Setup>,
    },
    SignIn {
        server: Server,
        sign_in: Box<SignIn>,
    },
    Join {
        server: Server,
        join: Box<Join>,
    },
    /// Who an invitation is for.
    JoinPeek {
        server: Server,
        code: JoinCode,
    },
    /// A server's method called with a token alone, not signed in here.
    CallAs {
        server: Server,
        token: String,
        method: String,
        params: Value,
    },
    /// Whether the store in the folder `root` is there and can be reached.
    StoreReachable {
        root: PathBuf,
        store: StoreId,
    },
    /// [`Request::ForgetDownloads`] of the cache at `root`, with no
    /// connection (Disconnect… while the server cannot be reached).
    ForgetDownloadsAt {
        root: PathBuf,
        store: StoreId,
    },
}

impl Request {
    /// The server a request with no connection is to.
    pub fn server(&self) -> Option<&Server> {
        match self {
            Request::Setup { server, .. }
            | Request::SignIn { server, .. }
            | Request::Join { server, .. }
            | Request::JoinPeek { server, .. }
            | Request::CallAs { server, .. } => Some(server),
            _ => None,
        }
    }

    /// Whether it is asked of the program signed in ([`Request::Connect`]
    /// first), or of one started for it alone.
    pub fn needs_connection(&self) -> bool {
        !matches!(
            self,
            Request::Hello { .. }
                | Request::Setup { .. }
                | Request::SignIn { .. }
                | Request::Join { .. }
                | Request::JoinPeek { .. }
                | Request::CallAs { .. }
                | Request::StoreReachable { .. }
                | Request::ForgetDownloadsAt { .. }
        )
    }
}

/// A request and its number.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToLink {
    pub id: u64,
    #[serde(flatten)]
    pub request: Request,
}

/// What the program says.
// told once and gone: its size costs nothing worth a box
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FromLink {
    /// Request `id`'s answer.
    Reply {
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        ok: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        err: Option<WireError>,
    },
    Notice {
        notice: Notice,
    },
    Transfers {
        transfers: Transfers,
    },
}

/// The answer to [`Request::Hello`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    pub local: u32,
    pub link: String,
}

/// The answer to [`Request::Connect`]: who signed in, and whether the
/// server is reached now.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Connected {
    pub me: Me,
    pub online: bool,
}

/// What the heads read gives back ([`Request::Heads`]).
pub type Heads = Vec<Head>;

/// [`Error`] as it crosses: the same cases, an I/O error as what it was
/// doing, its kind and its words.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum WireError {
    Api {
        api: Box<ApiError>,
    },
    Offline {
        why: String,
    },
    Timeout {
        what: String,
    },
    BadAddress {
        why: String,
    },
    Protocol {
        why: String,
    },
    Io {
        what: String,
        kind: String,
        words: String,
    },
    StoreAway {
        path: PathBuf,
    },
    NotAStore {
        path: PathBuf,
    },
    WrongStore {
        path: PathBuf,
    },
    NotEmpty {
        path: PathBuf,
    },
    BadFile {
        item: ItemId,
        version: VersionId,
        path: PathBuf,
    },
    WriteOnce {
        path: PathBuf,
    },
    NotEditing {
        branch: BranchId,
    },
    Uncommitted {
        branch: BranchId,
    },
    NothingToCommit {
        branch: BranchId,
    },
    MovedOn {
        branch: BranchId,
    },
    NoMain {
        item: ItemId,
    },
    CacheInUse {
        path: PathBuf,
    },
    Busy {
        what: String,
    },
    Stopped,
}

impl From<&Error> for WireError {
    fn from(e: &Error) -> WireError {
        match e {
            Error::Api(a) => WireError::Api { api: a.clone() },
            Error::Offline(w) => WireError::Offline { why: w.clone() },
            Error::Timeout(w) => WireError::Timeout { what: w.clone() },
            Error::BadAddress(w) => WireError::BadAddress { why: w.clone() },
            Error::Protocol(w) => WireError::Protocol { why: w.clone() },
            Error::Io { what, source } => WireError::Io {
                what: what.clone(),
                kind: format!("{:?}", source.kind()),
                words: source.to_string(),
            },
            Error::StoreAway(p) => WireError::StoreAway { path: p.clone() },
            Error::NotAStore(p) => WireError::NotAStore { path: p.clone() },
            Error::WrongStore(p) => WireError::WrongStore { path: p.clone() },
            Error::NotEmpty(p) => WireError::NotEmpty { path: p.clone() },
            Error::BadFile {
                item,
                version,
                path,
            } => WireError::BadFile {
                item: *item,
                version: *version,
                path: path.clone(),
            },
            Error::WriteOnce(p) => WireError::WriteOnce { path: p.clone() },
            Error::NotEditing(b) => WireError::NotEditing { branch: *b },
            Error::Uncommitted(b) => WireError::Uncommitted { branch: *b },
            Error::NothingToCommit(b) => WireError::NothingToCommit { branch: *b },
            Error::MovedOn(b) => WireError::MovedOn { branch: *b },
            Error::NoMain(i) => WireError::NoMain { item: *i },
            Error::CacheInUse(p) => WireError::CacheInUse { path: p.clone() },
            Error::Busy(w) => WireError::Busy { what: w.clone() },
            Error::Stopped => WireError::Stopped,
        }
    }
}

impl From<WireError> for Error {
    fn from(e: WireError) -> Error {
        match e {
            WireError::Api { api } => Error::Api(api),
            WireError::Offline { why } => Error::Offline(why),
            WireError::Timeout { what } => Error::Timeout(what),
            WireError::BadAddress { why } => Error::BadAddress(why),
            WireError::Protocol { why } => Error::Protocol(why),
            WireError::Io { what, kind, words } => Error::Io {
                what,
                source: std::io::Error::new(io_kind(&kind), words),
            },
            WireError::StoreAway { path } => Error::StoreAway(path),
            WireError::NotAStore { path } => Error::NotAStore(path),
            WireError::WrongStore { path } => Error::WrongStore(path),
            WireError::NotEmpty { path } => Error::NotEmpty(path),
            WireError::BadFile {
                item,
                version,
                path,
            } => Error::BadFile {
                item,
                version,
                path,
            },
            WireError::WriteOnce { path } => Error::WriteOnce(path),
            WireError::NotEditing { branch } => Error::NotEditing(branch),
            WireError::Uncommitted { branch } => Error::Uncommitted(branch),
            WireError::NothingToCommit { branch } => Error::NothingToCommit(branch),
            WireError::MovedOn { branch } => Error::MovedOn(branch),
            WireError::NoMain { item } => Error::NoMain(item),
            WireError::CacheInUse { path } => Error::CacheInUse(path),
            WireError::Busy { what } => Error::Busy(what),
            WireError::Stopped => Error::Stopped,
        }
    }
}

/// An I/O error's kind from its name; one not known is `Other`.
fn io_kind(name: &str) -> std::io::ErrorKind {
    use std::io::ErrorKind as K;
    match name {
        "NotFound" => K::NotFound,
        "PermissionDenied" => K::PermissionDenied,
        "AlreadyExists" => K::AlreadyExists,
        "WouldBlock" => K::WouldBlock,
        "InvalidInput" => K::InvalidInput,
        "InvalidData" => K::InvalidData,
        "TimedOut" => K::TimedOut,
        "WriteZero" => K::WriteZero,
        "Interrupted" => K::Interrupted,
        "UnexpectedEof" => K::UnexpectedEof,
        "ConnectionRefused" => K::ConnectionRefused,
        "ConnectionReset" => K::ConnectionReset,
        "BrokenPipe" => K::BrokenPipe,
        "StorageFull" => K::StorageFull,
        "ReadOnlyFilesystem" => K::ReadOnlyFilesystem,
        "QuotaExceeded" => K::QuotaExceeded,
        "FileTooLarge" => K::FileTooLarge,
        "DirectoryNotEmpty" => K::DirectoryNotEmpty,
        "NotADirectory" => K::NotADirectory,
        "IsADirectory" => K::IsADirectory,
        "ResourceBusy" => K::ResourceBusy,
        "StaleNetworkFileHandle" => K::StaleNetworkFileHandle,
        "NetworkUnreachable" => K::NetworkUnreachable,
        "HostUnreachable" => K::HostUnreachable,
        "AddrInUse" => K::AddrInUse,
        "AddrNotAvailable" => K::AddrNotAvailable,
        "NotConnected" => K::NotConnected,
        "Unsupported" => K::Unsupported,
        "OutOfMemory" => K::OutOfMemory,
        _ => K::Other,
    }
}
