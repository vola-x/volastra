//! The list of releases: one JSON file, signed where there is a release key
//! ([`crate::KEYS`]). It
//! holds several releases, not the newest alone, since a team's Imbrex
//! server may need one that is not the newest ([`crate::choose`]).

use crate::{Result, Version, Why};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The format this build reads. A field added keeps it, since an older app
/// passes over what it does not know; a field whose meaning changes raises
/// it, and every app before then has to be updated by hand.
pub const FORMAT: u32 = 1;

/// No list is near this; what is longer is not read.
pub const LARGEST: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    pub format: u32,
    /// One more at every publishing. The app keeps the highest it has read
    /// and takes none below it: a list signed long ago, served again, would
    /// hide a newer release, or a release since withdrawn.
    pub serial: u64,
    pub releases: Vec<Release>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: Version,
    /// The day it was published, `2027-01-10`.
    #[serde(default)]
    pub date: String,
    /// The Imbrex API it speaks (`pdm_protocol::PROTOCOL`).
    pub api: u32,
    /// The geometry engine it builds parts with
    /// (`cad_features::GEOMETRY_ENGINE`).
    pub engine: u32,
    /// The page saying what is new; its release's own page where none is
    /// given ([`Release::page`]).
    #[serde(default)]
    pub notes: Option<String>,
    /// Found to be bad once it was out: offered to nobody.
    #[serde(default)]
    pub withdrawn: bool,
    /// Its file for each system ([`crate::system`]); a system without one
    /// is not offered it.
    pub files: BTreeMap<String, File>,
}

impl Release {
    /// The page that says what is new, where its files can be downloaded too.
    pub fn page(&self) -> String {
        match &self.notes {
            Some(page) if page.starts_with("https://") => page.clone(),
            _ => page_of(&self.version),
        }
    }
}

/// Where the release of `version` is published.
pub fn page_of(version: &Version) -> String {
    format!("{}/releases/tag/v{version}", cad_brand::SOURCE)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct File {
    pub url: String,
    pub size: u64,
    /// 64 hex digits.
    pub sha256: String,
}

/// What the signature signs: what the bytes are, then the bytes. The same
/// key may sign Imbrex Link's builds (`pdm_client::link`), whose
/// message begins otherwise, so neither ever passes for the other.
pub fn signed_message(list: &[u8]) -> Vec<u8> {
    let mut m = format!("{} releases\n", cad_brand::APP_ID).into_bytes();
    m.extend_from_slice(list);
    m
}

impl List {
    /// The list in `bytes`, when it is no older than the list numbered
    /// `seen` and, where there are `keys`, one of them signed it. Nothing in
    /// it is read before its signature checks.
    pub fn read(
        bytes: &[u8],
        signature: Option<&[u8]>,
        keys: &[[u8; 32]],
        seen: u64,
    ) -> Result<List> {
        let signed = |signature: &[u8]| {
            let message = signed_message(bytes);
            keys.iter().any(|k| {
                UnparsedPublicKey::new(&ED25519, k)
                    .verify(&message, signature)
                    .is_ok()
            })
        };
        if !keys.is_empty() && !signature.is_some_and(signed) {
            return Err(Why::NotOurs("the list of releases"));
        }
        // the format alone first: a later one's other fields may not read
        #[derive(Deserialize)]
        struct Format {
            format: u32,
        }
        let bad = |e: serde_json::Error| Why::BadList(e.to_string());
        let Format { format } = serde_json::from_slice(bytes).map_err(bad)?;
        if format > FORMAT {
            return Err(Why::NewerFormat(format));
        }
        let list: List = serde_json::from_slice(bytes).map_err(bad)?;
        if list.serial < seen {
            return Err(Why::OldList {
                serial: list.serial,
                seen,
            });
        }
        Ok(list)
    }
}

/// 32 bytes from 64 hex digits: a key, or a file's hash.
pub(crate) fn unhex(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}
