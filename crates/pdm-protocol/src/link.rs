//! Imbrex Link's versions and the API each speaks. Here, not in Imbrex
//! Link's own crate (`pdm-client`), so the server says which Imbrex
//! Link it needs without depending on it.

/// Each Imbrex Link version and the Imbrex API ([`crate::PROTOCOL`])
/// it speaks, oldest first. The two are different
/// numbers: the API is what Imbrex Link and the server compare, and a person
/// never sees it; Imbrex Link's version is the program's, which a person reads
/// and by which a server names the Imbrex Link it needs (`Hello::link_version`,
/// `pdm_client::link::needed`). Imbrex Link speaks one API, so every raise of the API is
/// a new Imbrex Link: add a row with a newer version and raise
/// pdm-client's version in its `Cargo.toml` to it. A change to Imbrex Link alone, the API
/// the same, adds a row too. Never change a row. Otherwise two programs that
/// speak different APIs have one version: a device holding one is never told
/// it needs the other, and the release uploads only the first
/// (`link-v<version>` is made once, `scripts/release/publish.py`).
///
/// 0.0.1 spoke every API from 10 to 14, as it was built, its version never
/// raised; so the table starts at 0.0.2.
pub const LINK_SPEAKS: &[(&str, u32)] = &[
    ("0.0.2", 14),
    ("0.0.3", 15),
    ("0.0.4", 16),
    ("0.0.5", 17),
    ("0.0.6", 18),
    ("0.0.7", 19),
    ("0.0.8", 20),
    ("0.0.9", 21),
    ("0.0.10", 21),
    ("0.0.11", 22),
    ("0.0.12", 23),
    ("0.0.13", 24),
    ("0.0.14", 25),
    ("0.0.15", 25),
];

/// Imbrex Link's version (`cad_brand::LINK`), x.y.z: the last row of [`LINK_SPEAKS`], and `pdm-client`'s own.
/// Volastra, Imbrex Link and Imbrex each have a version of their own and
/// need not match. [`crate::PROTOCOL`] stays the
/// number the two sides compare; a person reads this one.
pub const LINK_VERSION: &str = LINK_SPEAKS[LINK_SPEAKS.len() - 1].0;

// The last row speaks this API, and no version is in two rows: a raise of
// the API with no new Imbrex Link version does not compile.
const _: () = {
    let rows = LINK_SPEAKS;
    assert!(
        rows[rows.len() - 1].1 == crate::PROTOCOL,
        "Imbrex's API (pdm_protocol::PROTOCOL) changed: add a row to LINK_SPEAKS with a newer Imbrex Link version, and raise crates/pdm-client/Cargo.toml's version to it"
    );
    let mut i = 0;
    while i < rows.len() {
        let mut j = i + 1;
        while j < rows.len() {
            assert!(
                !same(rows[i].0, rows[j].0),
                "an Imbrex Link version is in two rows of LINK_SPEAKS: each row needs a newer version"
            );
            j += 1;
        }
        i += 1;
    }
};

/// Whether two texts are the same, for the checks as this compiles (`==`
/// on `str` is not `const`).
pub const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}
