//! OCCT's libraries name themselves @rpath/...: this crate's tests find
//! them where cad-occt linked them (`DEP_OCCT_LIBDIR`).
//! Windows has no rpath: cad-occt's build copies the DLLs beside
//! what the build makes instead.
//!
//! `CAD_OCCT_RPATH` puts another folder in its place: a Linux release
//! (`scripts/release/linux.sh`) builds the engine with `$ORIGIN/lib`, the
//! folder beside it its libraries are copied to, so it never looks in the
//! build machine's OCCT, and a try of it on that machine shows it runs
//! anywhere. macOS's release changes the engine's rpath after the build
//! (`install_name_tool`), which Linux has no standard tool for.
fn main() {
    println!("cargo:rerun-if-env-changed=CAD_OCCT_RPATH");
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() != Ok("unix") {
        return;
    }
    let dir = std::env::var("CAD_OCCT_RPATH")
        .ok()
        .filter(|d| !d.is_empty())
        .or_else(|| std::env::var("DEP_OCCT_LIBDIR").ok());
    if let Some(dir) = dir {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
    }
}
