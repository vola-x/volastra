//! Windows: the app's icon in the executable. Explorer, the
//! taskbar and the Start menu show an executable's first icon resource, and
//! gpui-ce loads resource 1 for its windows' title bars and Alt-Tab; the
//! icon goes in as resource 1 so both find it. Other targets: nothing.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let rc = "resources/windows/cad.rc";
    println!("cargo:rerun-if-changed={rc}");
    println!("cargo:rerun-if-changed=resources/windows/cad.ico");
    // a build script's failure is the build's: no icon is not worth a
    // binary that looks finished but is not
    embed_resource::compile(rc, embed_resource::NONE)
        .manifest_optional()
        .expect("embed the app's icon in the Windows executable");
}
