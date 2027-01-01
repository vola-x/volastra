//! The products' names where a user reads them (the ids a user
//! sees too).
//!
//! The code says `cad` for the app and `pdm` for its PDM: crates, command
//! ids, file formats, environment variables, the executables cargo builds
//! and the protocols. Whatever a user reads or sees says
//! the product's name instead, and that name comes from here alone: a
//! window or tab title, a menu, a command, a panel, a message, an error, a
//! log line, what an export writes into its file as the program that made
//! it, the app bundle and its identifier, a release, and the folders,
//! keychain item and service the app leaves on a computer (`app_id!`,
//! `pdm_id!` where an id is lower case). Renaming a product is its lines
//! here; `scripts/brand.sh` reads the same lines for the release scripts.
//! A rename leaves what the app left under the old names behind: its
//! settings, its keychain item and its service start afresh.
//!
//! Each name is a macro and a constant. The macro expands to a string
//! literal, so `concat!` builds a `&'static str` with it (a command's
//! title, a label: `concat!("Sign In to ", pdm!())`); `format!` and its
//! kin take the constant (`format!("{APP} could not read {name}")`), and a
//! `thiserror` message names it as an argument
//! (`#[error("… {APP} …", APP = cad_brand::APP)]`). Log lines and
//! developers' tools say `cad` and `pdm`.

/// The CAD's name: what the app is called where a user reads it.
#[macro_export]
macro_rules! app {
    () => {
        "Volastra"
    };
}

/// The PDM's name: what the PDM is called where a user reads it.
#[macro_export]
macro_rules! pdm {
    () => {
        "Imbrex"
    };
}

/// The CAD's name as an id: lower case, for folders on Linux, a service's
/// label, the bundle's identifier. The name's lower case (a test holds it).
#[macro_export]
macro_rules! app_id {
    () => {
        "volastra"
    };
}

/// The PDM's name as an id, lower case (`app_id!`).
#[macro_export]
macro_rules! pdm_id {
    () => {
        "imbrex"
    };
}

/// The extension of the CAD's parts, without its dot: one per kind of document, so a part and its
/// drawing sit side by side as `Bracket.volapart` and `Bracket.voladraw` (one `.vola` for every
/// kind before). The app saves each kind with its own, but reads what a file is from what it holds,
/// never from its extension: a part named `.voladraw` opens as the part it is.
#[macro_export]
macro_rules! part_ext {
    () => {
        "volapart"
    };
}

/// The extension of the CAD's assemblies (`part_ext!`).
#[macro_export]
macro_rules! assembly_ext {
    () => {
        "volaasm"
    };
}

/// The extension of the CAD's drawings (`part_ext!`).
#[macro_export]
macro_rules! drawing_ext {
    () => {
        "voladraw"
    };
}

/// The extension of the CAD's algorithmic parts, a part written as a script
/// (`part_ext!`). The file is the script alone, plain
/// Ruby, so any code editor edits it.
#[macro_export]
macro_rules! algo_ext {
    () => {
        "volascript"
    };
}

/// The extension Imbrex's store gives a version's file whatever its kind
/// (`item.vola`) and a configuration's baked geometry (`baked-<id>.vola`),
/// and every document had before each kind had its own. The store's links
/// name that file (`../../<item>/<version>/item.vola`), so it never moves
/// with the documents' names; nobody sees it. A file named so opens, read
/// by what it holds.
#[macro_export]
macro_rules! store_ext {
    () => {
        "vola"
    };
}

/// A sheet template's extension, `vola-template` (unchanged when the
/// documents took one per kind).
#[macro_export]
macro_rules! template_ext {
    () => {
        concat!($crate::store_ext!(), "-template")
    };
}

/// A sketch entity template's extension, `volaset`: a sketch saved to be put into others.
#[macro_export]
macro_rules! entity_template_ext {
    () => {
        "volaset"
    };
}

/// The part of the CAD that connects to a PDM server: a name of its
/// own, with a version of its own, since it is to become a program the
/// server gives each device.
#[macro_export]
macro_rules! link {
    () => {
        "Imbrex Link"
    };
}

/// Several copies of the CAD at once ("Quit Other …"): its name's plural.
#[macro_export]
macro_rules! apps {
    () => {
        concat!($crate::app!(), "s")
    };
}

/// The CAD's name (`app!`).
pub const APP: &str = app!();

/// The app's version: the workspace's in the root `Cargo.toml`, the one
/// place it is written, which the release scripts also name the installers
/// with (`scripts/release/version.sh`). Every build says the same, a
/// developer's too, so Settings › About, the engine's label, the log and
/// what the engine writes into a file never disagree with what was
/// installed (a variable set by the release scripts alone
/// left every other build at 0.0.1). Imbrex Link's is its own
/// (`pdm_client::LINK_VERSION`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// The PDM's name (`pdm!`).
pub const PDM: &str = pdm!();
/// The CAD's name's plural (`apps!`).
pub const APPS: &str = apps!();
/// The name of the part that connects to a PDM server (`link!`).
pub const LINK: &str = link!();
/// The CAD's name as an id (`app_id!`).
pub const APP_ID: &str = app_id!();
/// The PDM's name as an id (`pdm_id!`).
pub const PDM_ID: &str = pdm_id!();
/// A part's extension (`part_ext!`).
pub const PART_EXT: &str = part_ext!();
/// An assembly's extension (`assembly_ext!`).
pub const ASSEMBLY_EXT: &str = assembly_ext!();
/// A drawing's extension (`drawing_ext!`).
pub const DRAWING_EXT: &str = drawing_ext!();
/// An algorithmic part's extension (`algo_ext!`).
pub const ALGO_EXT: &str = algo_ext!();
/// The documents' extensions, a part's, an assembly's, a drawing's and an
/// algorithmic part's.
pub const DOC_EXTS: [&str; 4] = [PART_EXT, ASSEMBLY_EXT, DRAWING_EXT, ALGO_EXT];
/// Imbrex's store's extension, and every document's before (`store_ext!`).
pub const STORE_EXT: &str = store_ext!();
/// The extension a document of `kind` saves with: `part`, `assembly`,
/// `drawing` or `algorithmic`, as a file's manifest and the app's `file`
/// section name them; a part's for any other.
pub fn ext_of(kind: &str) -> &'static str {
    match kind {
        "assembly" => ASSEMBLY_EXT,
        "drawing" => DRAWING_EXT,
        "algorithmic" => ALGO_EXT,
        _ => PART_EXT,
    }
}

/// Whether `ext` (no dot, any case) is one a document of the CAD's may
/// have: a kind's own, or the store's ([`STORE_EXT`]).
pub fn is_doc_ext(ext: &str) -> bool {
    DOC_EXTS
        .iter()
        .chain([&STORE_EXT, &ENTITY_TEMPLATE_EXT])
        .any(|e| ext.eq_ignore_ascii_case(e))
}

/// A sketch entity template's extension (`entity_template_ext!`).
pub const ENTITY_TEMPLATE_EXT: &str = entity_template_ext!();

/// A sheet template's extension (`template_ext!`).
pub const TEMPLATE_EXT: &str = template_ext!();

/// The names the CAD's program runs as, in lower case: the product's (a
/// release's bundle names it so, `Volastra`) and cargo's (`cad`, a
/// build from source), so a copy of either is known as the app.
pub const APP_PROGRAMS: [&str; 2] = [app_id!(), "cad"];
/// The PDM's server program (`imbrex-server`, pdm-server's binary).
pub const SERVER_PROGRAM: &str = concat!(pdm_id!(), "-server");
/// Where the source of the app and of the PDM's server is published.
pub const SOURCE: &str = "https://github.com/vola-x/volastra";
/// The list of the app's releases, which every installed app reads to find a
/// newer one (`cad-update`): `releases.json` in the repository. An installed app
/// asks this one address for as long as it is installed, so the file never moves.
/// Not GitHub's "latest release", which passes over pre-releases.
pub const RELEASES: &str =
    "https://raw.githubusercontent.com/vola-x/volastra/main/releases.json";
/// The registry account the PDM's server is published under
/// (`make server-image PUSH=1`).
pub const REGISTRY: &str = "ghcr.io/vola-x";
/// The version of the PDM's server that this app sets up and updates to. It is
/// the server's own (`imbrex/server/Cargo.toml`), which does not compile while
/// the two differ, and its image must be published before the app is released.
pub const SERVER_VERSION: &str = "0.1.2-beta";

/// The published image of the PDM's server that goes with this app.
pub fn server_image() -> String {
    format!("{REGISTRY}/{SERVER_PROGRAM}:{SERVER_VERSION}")
}

/// The engine's program as a release names it (`volastra-engine`; cargo's
/// is `cad-engine`).
pub const ENGINE_PROGRAM: &str = concat!(app_id!(), "-engine");
/// Vitruvius's three virtues of a building:
/// strength, usefulness, beauty. Under the name
/// in Settings' About, the README and a release's notes; the tagline once
/// over it is gone.
pub const MOTTO: &str = "Firmitas, utilitas, venustas";

/// What files, settings and an Imbrex database of an earlier version have
/// in place of "cad" and "pdm", read as those and never written. The one
/// place they are typed: once nothing that old is left to read, this goes,
/// and what uses it with it.
pub mod older {
    /// "cad"
    pub const CAD: &str = "palladio";
    /// "pdm"
    pub const PDM: &str = "pantheon";
    /// A document's manifest.
    pub const MANIFEST: &str = "palladio.json";

    /// An id as it is now, an older name anywhere in it replaced: `pdm`,
    /// `pdm.commit`, `window.pdm_list_width`. None when it has none.
    pub fn id(id: &str) -> Option<String> {
        (id.contains(CAD) || id.contains(PDM)).then(|| id.replace(CAD, "cad").replace(PDM, "pdm"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macros_and_constants_agree() {
        assert_eq!(app!(), APP);
        assert_eq!(pdm!(), PDM);
        assert_eq!(apps!(), APPS);
        assert_eq!(link!(), LINK);
        assert_eq!(concat!("Sign In to ", pdm!()), format!("Sign In to {PDM}"));
        assert_eq!(app_id!(), APP_ID);
        assert_eq!(pdm_id!(), PDM_ID);
        assert_eq!(
            [part_ext!(), assembly_ext!(), drawing_ext!()],
            [PART_EXT, ASSEMBLY_EXT, DRAWING_EXT]
        );
        assert_eq!(store_ext!(), STORE_EXT);
        assert_eq!(template_ext!(), TEMPLATE_EXT);
        assert_eq!(TEMPLATE_EXT, "vola-template");
    }

    #[test]
    fn ids_are_the_names_in_lower_case() {
        assert_eq!(APP_ID, APP.to_lowercase());
        assert_eq!(PDM_ID, PDM.to_lowercase());
        assert!(APP_ID.chars().all(|c| c.is_ascii_lowercase()));
        assert!(PDM_ID.chars().all(|c| c.is_ascii_lowercase()));
    }
}
