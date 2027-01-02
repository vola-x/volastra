//! Which release is offered. A function of what it is given, so every case
//! can be tried without a server.

use crate::news::News;
use crate::{File, List, Release, Version};
use serde::{Deserialize, Serialize};

/// A release to offer on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub release: Release,
    /// Its file for this system.
    pub file: File,
    /// Sync with the Imbrex server works now and would stop: the app and
    /// its server must speak the same API. To be said before it is installed.
    pub stops_sync: bool,
    /// What is new in it, and in the releases between it and this version.
    pub news: News,
}

/// The release to offer an app of version `this`, speaking API `api`, on
/// `system`. `server` is the API of the Imbrex server it uses, when it uses
/// one and that is known.
///
/// Never one that is not newer. With a server, the newest that speaks its
/// API, though a newer one may be out: that keeps sync working, or is what
/// brings it back. Where none does, the newest there is.
pub fn choose(
    list: &List,
    this: &Version,
    api: u32,
    system: &str,
    server: Option<u32>,
) -> Option<Offer> {
    let newer = || {
        list.releases
            .iter()
            .filter(|r| !r.withdrawn && r.version > *this)
            .filter_map(|r| Some((r, r.files.get(system)?)))
    };
    let newest = |api: Option<u32>| {
        newer()
            .filter(|(r, _)| api.is_none_or(|n| r.api == n))
            .max_by(|(a, _), (b, _)| a.version.cmp(&b.version))
    };
    let (release, file) = server
        .and_then(|n| newest(Some(n)))
        .or_else(|| newest(None))?;
    Some(Offer {
        release: release.clone(),
        file: file.clone(),
        stops_sync: server.is_some_and(|n| n == api && release.api != n),
        news: News::since(list, this, &release.version),
    })
}
