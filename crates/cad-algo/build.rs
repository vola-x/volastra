//! Builds mruby and the host the engine reaches it through.
//!
//! mruby is compiled from its amalgamation (`amalgam/`: `mruby.h`, `mruby.c`,
//! `mruby_compiler.c`), which `scripts/mruby-amalgam.sh` makes once from the
//! source kept in `mruby/`, so no Ruby is needed here. `src/c/host.c` is
//! the app's: every call into mruby is made there, and Rust sees only plain
//! numbers and strings (mruby raises by `longjmp`, which must never cross a
//! Rust frame).
//!
//! The defines are read from `mruby-config.rb`, the config the amalgamation
//! was made with, so the C compiled here and the amalgamation's generated
//! tables agree on them.

use std::path::Path;

fn main() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let amalgam = here.join("amalgam");
    let csrc = here.join("src/c");
    let config = here.join("mruby-config.rb");
    for p in [&amalgam, &csrc, &config] {
        println!("cargo:rerun-if-changed={}", p.display());
    }

    let text = std::fs::read_to_string(&config).expect("mruby-config.rb is beside build.rs");
    let defines: Vec<String> = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("conf.cc.defines << '"))
        .filter_map(|l| l.strip_suffix('\''))
        .map(str::to_owned)
        .collect();

    let mut build = cc::Build::new();
    build
        .include(&amalgam)
        .include(&csrc)
        .file(csrc.join("mruby_unit.c"))
        .file(csrc.join("compiler_unit.c"))
        .file(csrc.join("host.c"))
        // Prism, inside the compiler: libc's allocator, which our budget
        // counts all the same (budget.h), rather than a global mrb_state
        // that two scripts compiled at once on two threads would share.
        .define("MRC_ALLOC_LIBC", None)
        .warnings(false);
    for d in &defines {
        build.define(d, None);
    }
    if build.get_compiler().is_like_msvc() {
        build.flag("/utf-8");
    }
    build.compile("cad_mruby");
}
