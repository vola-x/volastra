//! The app's engine, the program: the launcher starts it
//! and talks to it over its stdin and stdout.
//! `CAD_DOC_BASE`: where its document ids start.

fn main() {
    let base = std::env::var("CAD_DOC_BASE")
        .ok()
        .and_then(|b| b.trim().parse().ok())
        .unwrap_or(0);
    let code = match cad_engine::serve(base) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("kernel ERROR the engine stopped: {e}");
            1
        }
    };
    cad_engine::leave(code)
}
