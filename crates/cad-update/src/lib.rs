//! Volastra's updates. What is here reads the list of releases ([`list`]),
//! chooses the one to offer ([`choose`]), downloads its file ([`fetch`]) and
//! unpacks and checks it ([`stage`]), the two together as the app asks for them
//! ([`work`]). It also puts a new version in the installed one's place
//! ([`install`]), once the app says so and has quit. What it keeps from one
//! start to the next is [`memory`]'s. It shows nothing and has no GPUI: the app
//! asks it, off the UI thread, and says what came of it in words of its own.
//!
//! What is trusted: a file only by the size and SHA-256 the list gives it.
//! The list, while there is no release key ([`KEYS`]), by the address it came
//! from over https: whoever can change what is at that address can put any
//! program on every computer that updates. With a key, by its signature alone,
//! and that address need not be trusted.

pub mod choose;
pub mod fetch;
pub mod install;
pub mod list;
pub mod memory;
pub mod news;
pub mod stage;
pub mod version;
pub mod work;

pub use choose::{Offer, choose};
pub use list::{File, List, Release};
pub use version::Version;

/// The release key's public half, and the next one's, so the key can be
/// changed: a list signed by either is taken, its signature at the list's
/// address with `.sig` after it. None: there is no key, and no signature is
/// asked for. Once a build has one it takes no list without.
pub const KEYS: [Option<[u8; 32]>; 2] = [None, None];

/// A list's address and the keys it may be signed with; no keys, no
/// signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub address: String,
    pub keys: Vec<[u8; 32]>,
}

impl Source {
    /// This build's source: the published list (`cad_brand::RELEASES`). A
    /// debug build takes one from the environment instead (`CAD_UPDATES`, the
    /// address, and `CAD_UPDATES_KEY`, 64 hex digits, where the list is
    /// signed), to try updates on this computer alone: only an address on
    /// this computer is taken. None: what the environment gives is no source.
    pub fn here() -> Option<Source> {
        if cfg!(debug_assertions)
            && let Ok(address) = std::env::var("CAD_UPDATES")
        {
            if !fetch::on_this_computer(&address) {
                return None;
            }
            let keys = match std::env::var("CAD_UPDATES_KEY") {
                // one that is no key is a mistake, never a list unsigned
                Ok(key) => vec![key_of(&key)?],
                Err(_) => Vec::new(),
            };
            return Some(Source { address, keys });
        }
        Some(Source {
            address: cad_brand::RELEASES.to_owned(),
            keys: KEYS.into_iter().flatten().collect(),
        })
    }
}

/// A public key as 64 hex digits.
pub fn key_of(hex: &str) -> Option<[u8; 32]> {
    list::unhex(hex.trim())
}

/// The system a file is for, as a list names it and Imbrex Link's builds
/// are named (`pdm_client::link::system`).
pub fn system() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "macos-arm64",
        ("macos", _) => "macos-x86_64",
        ("windows", "aarch64") => "windows-arm64",
        ("windows", _) => "windows-x86_64",
        ("linux", "aarch64") => "linux-arm64",
        _ => "linux-x86_64",
    }
}

/// Why there is no update to install. What it prints is for the log, in
/// English; what a person reads is the app's, by the kind.
#[derive(Debug, thiserror::Error)]
pub enum Why {
    /// No connection, or the server did not answer in time.
    #[error("no answer from {host}: {why}")]
    Offline { host: String, why: String },
    /// The server answered with something other than the file.
    #[error("{host} answered {status}")]
    Refused { host: String, status: u16 },
    /// An address that is not https, or a chain of them too long.
    #[error("{0} is not an address a file is taken from")]
    Address(String),
    /// The download stopped before its end; what came is kept, and the next
    /// try carries on from there.
    #[error("the download stopped at {had} of {size} bytes")]
    CutOff { had: u64, size: u64 },
    /// Not the file the list names, or not signed as it has to be.
    #[error("{0} is not what was published")]
    NotOurs(&'static str),
    /// A list older than one read before, served again.
    #[error("list {serial} is older than list {seen}, read before")]
    OldList { serial: u64, seen: u64 },
    /// A list written for a later app: this one cannot read it, and is
    /// updated by hand.
    #[error("the list is of format {0}, later than this build reads")]
    NewerFormat(u32),
    #[error("the list cannot be read: {0}")]
    BadList(String),
    /// The disk is full.
    #[error("no room on the disk")]
    NoRoom,
    #[error("{what}: {why}")]
    Io { what: String, why: std::io::Error },
    /// The archive did not unpack, or not to the app it should hold.
    #[error("the download cannot be unpacked: {0}")]
    Unpack(String),
    /// Asked to stop.
    #[error("stopped")]
    Stopped,
}

impl Why {
    pub(crate) fn io(what: impl std::fmt::Display) -> impl FnOnce(std::io::Error) -> Why {
        move |why| match why.kind() {
            std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => Why::NoRoom,
            _ => Why::Io {
                what: what.to_string(),
                why,
            },
        }
    }
}

pub type Result<T, E = Why> = std::result::Result<T, E>;
