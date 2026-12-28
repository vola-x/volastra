//! OCCT's libraries name themselves @rpath/...: this crate's tests find
//! them where cad-occt linked them (`DEP_OCCT_LIBDIR`).
//! Windows has no rpath: cad-occt's build copies the DLLs beside
//! what the build makes instead.
fn main() {
    if std::env::var("CARGO_CFG_TARGET_FAMILY").as_deref() != Ok("unix") {
        return;
    }
    if let Ok(dir) = std::env::var("DEP_OCCT_LIBDIR") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
    }
}
