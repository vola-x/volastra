//! The command line as a console program: what
//! `cad --cli` is, for Windows. The app is a windowed program there
//! (`main.rs`), and a console shows nothing such a program writes, nor waits
//! for it, so the Terminal's PATH has a copy of this one under the command's
//! name instead (`cad-ui`'s `terminals`). A release carries it beside the
//! app as `<app id>-cli.exe` (`scripts/release/windows.sh`). Elsewhere it is
//! built and unused: the app's own executable is the command line there.

fn main() {
    std::process::exit(cad_script::cli::main(std::env::args().skip(1)));
}
