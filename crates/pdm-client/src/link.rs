//! Imbrex Link's builds on this computer (step 2): which one a server
//! needs, whether one may run, where they are kept, where they come
//! from, and the check of each build's signature.
//!
//! Volastra, Imbrex Link and Imbrex each have a version of their own; the
//! server says which Imbrex Link it needs (`Hello::link_version`); a
//! device fetches that one by itself, from the public GitHub Releases once
//! the repository is public. Until then the fetch is held ([`FETCH`]):
//! everything round it is here, nothing is downloaded.
//!
//! Trust: a server that hands out programs could run code on every device
//! that joins it, so a build runs only when its Ed25519 signature checks
//! against the release key compiled into Volastra ([`release_key`]), and
//! never one older than the Imbrex Link Volastra was released with
//! ([`may_run`]). Without a release key nothing checks: the key is the
//! developer's, and a build without one runs only its own Imbrex Link.
//!
//! A build is its program (`imbrex-link`, crate `pdm-link`) and that
//! program's signature: what is signed is the version and the program's
//! bytes as they run ([`signed_message`]), made by the release
//! (`pdm-link-sign`, `scripts/release/macos.sh`). The app runs a kept
//! build in place of its own when a server needs that newer one and it
//! checks ([`runnable`]). No GPUI.

use cad_words::pdm_client::link as words;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// The Imbrex Link this Volastra was released with: it never runs an
/// older one.
pub const RELEASED_WITH: &str = crate::LINK_VERSION;

/// Whether a device fetches the Imbrex Link a server needs. Held until the
/// repository's releases are public.
pub const FETCH: bool = false;

/// Where builds come from: the repository's releases, one per Imbrex Link
/// version. The account and repository are named once the repository is
/// public.
pub const RELEASES: &str = "https://github.com/<account>/<repository>/releases/download";

/// `0.3.1` as numbers to compare; none when it is not one.
fn parts(v: &str) -> Option<Vec<u64>> {
    let v = v.trim().trim_start_matches('v');
    // a pre-release or build mark is not compared
    let v = v.split(['-', '+']).next()?;
    v.split('.').map(|p| p.parse().ok()).collect()
}

/// `a` against `b` as versions; none when either is not one.
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    let (mut a, mut b) = (parts(a)?, parts(b)?);
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    Some(a.cmp(&b))
}

/// What this device does about the Imbrex Link a server needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Needed {
    /// The one it has (or the server does not say).
    Same,
    /// A newer one: fetched, checked and switched to ("Imbrex Link must be
    /// updated." until then).
    Newer(String),
    /// One older than Volastra was released with, which it never runs:
    /// "The Imbrex server is out of date."
    TooOld(String),
}

/// What a server needing `wanted` means for a device running `have`.
pub fn needed(have: &str, wanted: Option<&str>) -> Needed {
    let Some(w) = wanted.filter(|w| parts(w).is_some()) else {
        return Needed::Same;
    };
    if !may_run(w) {
        return Needed::TooOld(w.to_owned());
    }
    match compare(w, have) {
        Some(Ordering::Greater) => Needed::Newer(w.to_owned()),
        _ => Needed::Same,
    }
}

/// Whether a build of `version` may run here: never one older than
/// Volastra was released with, which a hostile server could hand out for a
/// fault it knows.
pub fn may_run(version: &str) -> bool {
    matches!(
        compare(version, RELEASED_WITH),
        Some(Ordering::Equal | Ordering::Greater)
    )
}

/// The system a build is for, as the releases name their files.
pub fn system() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "macos-arm64",
        ("macos", _) => "macos-x86_64",
        ("windows", _) => "windows-x86_64",
        ("linux", "aarch64") => "linux-arm64",
        _ => "linux-x86_64",
    }
}

/// The program's file name in a build, from the products' names.
pub fn program() -> String {
    let name = format!("{}-link", cad_brand::PDM_ID);
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name
    }
}

/// A program's signature file, kept beside it.
pub fn signature_of(program: &Path) -> PathBuf {
    let mut name = program.as_os_str().to_owned();
    name.push(".sig");
    PathBuf::from(name)
}

/// Where the build of `version` for this system is downloaded from: the
/// program in an archive, and the program's signature beside it.
pub fn url(version: &str) -> (String, String) {
    let file = format!("{}-link-{version}-{}", cad_brand::PDM_ID, system());
    let at = format!("{RELEASES}/link-v{version}/{file}");
    (format!("{at}.tar.gz"), format!("{at}.sig"))
}

/// The folder each build is kept in, one folder per version, under
/// `root` (the app's own data folder).
pub fn folder(root: &Path, version: &str) -> PathBuf {
    root.join("link").join(version)
}

/// The versions kept under `root`, each with its program and signature
/// beside it, newest first. What is kept was checked as it was fetched and
/// is checked again before it runs.
pub fn kept(root: &Path) -> Vec<String> {
    let Ok(dir) = std::fs::read_dir(root.join("link")) else {
        return Vec::new();
    };
    let mut out: Vec<String> = dir
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join(program()).is_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|v| parts(v).is_some())
        .collect();
    out.sort_by(|a, b| compare(b, a).unwrap_or(Ordering::Equal));
    out
}

/// The release key's public half, compiled in from `CAD_LINK_KEY`
/// (64 hex digits) as a release is built; none in a build without it, in
/// which no fetched build runs.
pub fn release_key() -> Option<[u8; 32]> {
    let hex = option_env!("CAD_LINK_KEY")?.trim();
    let mut key = [0u8; 32];
    if hex.len() != 64 {
        return None;
    }
    for (i, b) in key.iter_mut().enumerate() {
        *b = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(key)
}

/// Whether `signature` is `key`'s Ed25519 signature of `build`.
pub fn signed(build: &[u8], signature: &[u8], key: &[u8; 32]) -> bool {
    use ring::signature::{ED25519, UnparsedPublicKey};
    UnparsedPublicKey::new(&ED25519, key)
        .verify(build, signature)
        .is_ok()
}

/// What a build's signature signs: its version, then the build. The
/// version is inside what is signed, so an older build kept or served under
/// a newer version's name fails (else the downgrade rule could be got round
/// by renaming a folder). The release signs the same bytes.
pub fn signed_message(version: &str, build: &[u8]) -> Vec<u8> {
    let mut m = format!("{}-link v{version}\n", cad_brand::PDM_ID).into_bytes();
    m.extend_from_slice(build);
    m
}

/// Whether a build of `version` may run here: its version allowed and its
/// signature the release key's, of that version and that build. Without a
/// release key, none may.
pub fn checked(version: &str, build: &[u8], signature: &[u8]) -> bool {
    may_run(version)
        && release_key().is_some_and(|k| signed(&signed_message(version, build), signature, &k))
}

/// The kept build of `version` under `root`, when it may run here: its
/// program, whose signature beside it is checked as it is read; else why
/// not.
pub fn runnable(root: &Path, version: &str) -> Result<PathBuf, String> {
    // the server's words, joined into a path and signed: a version alone,
    // one kept here, never a path or a second line
    let plain = !version.is_empty()
        && !version.contains("..")
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'));
    if !plain || !kept(root).iter().any(|v| v == version) {
        return Err(words::v_version_is_not_kept_on(version).to_string());
    }
    let exe = folder(root, version).join(program());
    let build = std::fs::read(&exe).map_err(|e| format!("{}: {e}", exe.display()))?;
    let sig =
        std::fs::read(signature_of(&exe)).map_err(|e| words::its_signature_e(&e).to_string())?;
    if !may_run(version) {
        return Err(words::v_version_is_older_than_the(RELEASED_WITH, version).to_string());
    }
    if !checked(version, &build, &sig) {
        return Err(words::v_version_is_not_signed_by(
            if release_key().is_none() {
                words::NONE_IN_THIS_BUILD.text()
            } else {
                ""
            },
            version,
        )
        .to_string());
    }
    Ok(exe)
}

/// Why a device does not fetch `version` now, while it does not.
pub fn fetch_waits(version: &str) -> Option<String> {
    if !FETCH {
        return Some(words::imbrex_link_v_version_is_downloaded(version).to_string());
    }
    if release_key().is_none() {
        return Some(words::THIS_BUILD_OF_VOLASTRA_CANNOT_CHECK.text().to_owned());
    }
    None
}
