//! Prints the script's functions for the tools as the reference says them,
//! and the Ruby that defines them.
//!
//!     cargo run -p cad-algo --example reference [ruby]

fn main() {
    if std::env::args().any(|a| a == "ruby") {
        print!("{}", cad_algo::functions::ruby());
    } else {
        print!("{}", cad_algo::functions::reference());
    }
}
