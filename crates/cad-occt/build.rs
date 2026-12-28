//! Builds the app's C++ over OCCT (`cpp/`) through cxx, and links OCCT.
//!
//! OCCT is the app's own build of it (occt/README.md): `make occt` installs it into
//! `<OCCT>/build/install` (`../OCCT`, or `CAD_OCCT_SRC`), its headers
//! in `include/opencascade` and its libraries in `lib`, and only a prefix
//! carrying that build's stamp is linked. `CAD_OCCT` names another
//! prefix laid out the same way, unchecked.
//!
//! OCCT's libraries are named `@rpath/libTK*.dylib` (`libTK*.so` on
//! Linux), built by this system's compiler against its libc++, which the
//! bridge links too; dependents add the library folder to their rpath from
//! `DEP_OCCT_LIBDIR` (`links = "occt"`). Windows has no rpath: an
//! executable finds a DLL in its own folder, so OCCT's DLLs (the prefix's
//! `bin`) are copied beside what cargo builds (`copy_dlls`), and linked
//! through their import libraries in `lib`.

use std::path::{Path, PathBuf};

/// OCCT's toolkits the bridge calls into, each with what it needs.
const TOOLKITS: &[&str] = &[
    "TKernel",
    "TKMath",
    "TKG2d",
    "TKG3d",
    "TKGeomBase",
    "TKBRep",
    "TKGeomAlgo",
    "TKTopAlgo",
    "TKPrim",
    "TKShHealing",
    "TKBO",
    "TKBool",
    "TKFillet",
    "TKOffset",
    "TKMesh",
    // Drawings: hidden-line removal
    "TKHLR",
    // STEP: the reader and writer, XCAF's documents and names
    "TKDE",
    "TKXSBase",
    "TKDESTEP",
    "TKCDF",
    "TKLCAF",
    "TKCAF",
    "TKXCAF",
];

/// Patches that change no projection: left out of the stamp a
/// drawing's kept projections are known by (`hlr::PROJECTOR`), so building them
/// in does not make every drawing project again as it opens. Each was checked:
/// drawings' views and sections projected with and without it, the same to the
/// bit; or it changes OCCT's tests alone (0030); or nothing that hides or
/// sections a view reaches what it changes (0039: the corrected Frenet frame,
/// which only pipes and sweeps use). A patch not named here makes every drawing
/// project again once, as it must where it could change a view.
const PROJECTS_ALIKE: &[&str] = &[
    "0027-", "0028-", "0029-", "0030-", "0031-", "0032-", "0033-", "0034-", "0036-", "0039-",
    "0041-", "0042-", "0044-", "0045-", "0046-", "0047-", "0048-", "0049-", "0050-", "0051-",
    "0052-", "0053-", "0057-", "0058-", "0059-", "0060-", "0061-", "0062-", "0063-", "0064-",
    "0065-", "0066-", "0067-", "0070-", "0071-", "0072-", "0073-", "0074-", "0075-", "0076-",
    "0077-", "0078-", "0079-", "0080-", "0081-", "0082-", "0083-", "0100-", "0101-", "0102-",
];

/// `occt/REF` and the patches, in the order `scripts/build-occt.sh` sums them.
fn occt_sources() -> Option<Vec<PathBuf>> {
    let occt = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../occt");
    let patches = occt.join("patches");
    println!("cargo:rerun-if-changed={}", occt.join("REF").display());
    println!("cargo:rerun-if-changed={}", patches.display());
    let mut files = std::fs::read_dir(&patches)
        .map(|d| {
            d.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "patch"))
                .collect::<Vec<_>>()
        })
        .ok()?;
    files.sort();
    files.insert(0, occt.join("REF"));
    Some(files)
}

/// The script's `shasum` of `files`, in that order: its first 12 digits.
fn sum_of(files: &[PathBuf]) -> Option<String> {
    let mut all = Vec::new();
    for f in files {
        all.extend(std::fs::read(f).ok()?);
    }
    let text = sha1_smol::Sha1::from(&all).digest().to_string();
    text.get(..12).map(str::to_owned)
}

/// Whether the OCCT built is what `occt/REF` and `occt/patches` make now
/// (`make occt`'s stamp, the same sum as `scripts/build-occt.sh`'s); says so
/// when it is not: it links all the same, and a patch's fix is silently not in
/// the engine, which has cost a test run. A warning, not a failure: the rebuild
/// replaces libraries other running sessions have loaded, so it is theirs to
/// time. None where it cannot tell.
fn up_to_date(stamp: &Path) -> Option<bool> {
    let want = sum_of(&occt_sources()?)?;
    let have = std::fs::read_to_string(stamp).unwrap_or_default();
    let current = have.contains(&want);
    if !current {
        println!(
            "cargo:warning=OCCT here is out of date (patches changed): run `make occt`, with nothing running on it, or this build lacks them"
        );
    }
    Some(current)
}

/// Which OCCT this is, as far as a drawing's projections go (what they are
/// kept by in its file): the stamp, its patches but those that
/// change no projection ([`PROJECTS_ALIKE`]) where the OCCT built is the one the
/// patches make now; else the stamp as it is.
fn projects_as(stamp: &Path) -> String {
    let have = std::fs::read_to_string(stamp).unwrap_or_default();
    let have = have.trim().to_owned();
    if up_to_date(stamp) != Some(true) {
        return have;
    }
    let Some(files) = occt_sources() else {
        return have;
    };
    let kept: Vec<PathBuf> = files
        .into_iter()
        .filter(|f| {
            let name = f.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            !PROJECTS_ALIKE.iter().any(|p| name.starts_with(p))
        })
        .collect();
    let tag = std::fs::read_to_string(&kept[0]).unwrap_or_default();
    let tag: String = tag.chars().filter(|c| !c.is_whitespace()).collect();
    match sum_of(&kept) {
        Some(sum) => format!("{tag} {sum}"),
        None => have,
    }
}

/// A path made absolute, without Windows' `\\?\` prefix that
/// `canonicalize` puts on (link.exe and an rpath take the plain form).
fn canonical(path: PathBuf) -> PathBuf {
    let Ok(full) = path.canonicalize() else {
        return path;
    };
    match full.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => full,
    }
}

/// Windows: OCCT's DLLs into the build's profile folder (`target/<profile>`,
/// the engine's and the tools' folder), its `deps` (tests) and `examples`,
/// where an executable finds them at run time as rpath does elsewhere. Only a
/// DLL changed is copied again; one an engine running holds is left with a
/// warning, as it is the same build until OCCT is rebuilt.
fn copy_dlls(bin: &Path) {
    println!("cargo:rerun-if-changed={}", bin.display());
    let Some(out) = std::env::var_os("OUT_DIR").map(PathBuf::from) else {
        return;
    };
    // OUT_DIR is target/<profile>/build/cad-occt-<hash>/out, or in
    // cargo's newer layout target/<profile>/build/cad-occt/<hash>/out:
    // the profile's folder holds the nearest `build`
    let Some(profile) = out
        .ancestors()
        .find(|a| a.file_name().is_some_and(|n| n == "build"))
        .and_then(Path::parent)
    else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(bin) else {
        println!(
            "cargo:warning=OCCT's DLLs are not at {}: what links it will not start",
            bin.display()
        );
        return;
    };
    let dlls: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("dll")))
        .collect();
    for dir in [
        profile.to_path_buf(),
        profile.join("deps"),
        profile.join("examples"),
    ] {
        let _ = std::fs::create_dir_all(&dir);
        for dll in &dlls {
            let Some(name) = dll.file_name() else {
                continue;
            };
            let to = dir.join(name);
            let same = |a: &Path, b: &Path| {
                let (Ok(a), Ok(b)) = (a.metadata(), b.metadata()) else {
                    return false;
                };
                a.len() == b.len() && a.modified().ok() <= b.modified().ok()
            };
            if same(dll, &to) {
                continue;
            }
            if let Err(e) = std::fs::copy(dll, &to) {
                println!(
                    "cargo:warning=could not copy {} to {}: {e}",
                    dll.display(),
                    to.display()
                );
            }
        }
    }
}

/// The prefix linked, and the stamp it must carry (none for `CAD_OCCT`'s).
fn prefix() -> (PathBuf, Option<PathBuf>) {
    if let Some(p) = std::env::var_os("CAD_OCCT") {
        return (PathBuf::from(p), None);
    }
    let checkout = std::env::var_os("CAD_OCCT_SRC")
        .map(PathBuf::from)
        .unwrap_or_else(default_checkout);
    let prefix = checkout.join("build/install");
    let stamp = prefix.join("cad-occt");
    (prefix, Some(stamp))
}

/// OCCT next to this repository (`../OCCT`), else next to the main checkout
/// a worktree belongs to: a worktree links the one OCCT `make occt` built
/// there, not a clone of its own.
fn default_checkout() -> PathBuf {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let beside = here.join("../../../OCCT");
    let built = |c: &std::path::Path| c.join("build/install/cad-occt").is_file();
    if built(&beside) {
        return beside;
    }
    // the main checkout's `.git`, from a worktree as from the main one
    let common = std::process::Command::new("git")
        .arg("-C")
        .arg(&here)
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()));
    match common.as_deref().and_then(|g| g.parent()?.parent()) {
        Some(src) if built(&src.join("OCCT")) => src.join("OCCT"),
        _ => beside,
    }
}

fn main() {
    let (prefix, stamp) = prefix();
    let include = prefix.join("include/opencascade");
    let lib = prefix.join("lib");
    if let Some(stamp) = &stamp {
        if !stamp.is_file() {
            panic!(
                "The app's OCCT is not built at {}: make occt (occt/README.md), \
                 or set CAD_OCCT to an OCCT 8 prefix",
                prefix.display()
            );
        }
        // a rebuilt OCCT (new patches) links again
        println!("cargo:rerun-if-changed={}", stamp.display());
    }
    // which OCCT this is, for what its answers are kept by (a drawing's
    // projections in its file): the stamp, else the prefix
    let which = match &stamp {
        Some(s) => projects_as(s),
        None => format!("CAD_OCCT {}", prefix.display()),
    };
    println!("cargo:rustc-env=CAD_OCCT_STAMP={}", which.trim());
    if !include.join("Standard_Version.hxx").is_file() {
        panic!(
            "OCCT's headers are not at {}: make occt (occt/README.md), \
             or set CAD_OCCT to an OCCT 8 prefix",
            include.display()
        );
    }
    let lib = canonical(lib);
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");

    let sources = [
        "cpp/shape.cpp",
        "cpp/binary.cpp",
        "cpp/build.cpp",
        "cpp/mesh.cpp",
        "cpp/kept_faces.cpp",
        "cpp/ops.cpp",
        "cpp/blend.cpp",
        "cpp/geom.cpp",
        "cpp/sketch.cpp",
        "cpp/solids.cpp",
        "cpp/step.cpp",
        "cpp/rematch.cpp",
        "cpp/attach.cpp",
        "cpp/surfaces.cpp",
        "cpp/skin.cpp",
        "cpp/coincident.cpp",
        "cpp/sweeps.cpp",
        "cpp/fills.cpp",
        "cpp/hlr.cpp",
        "cpp/occlude.cpp",
        "cpp/meet.cpp",
        "cpp/sections.cpp",
        "cpp/props.cpp",
        "cpp/sound.cpp",
    ];
    let bridges = [
        "src/ffi.rs",
        "src/ops_ffi.rs",
        "src/sketch_ffi.rs",
        "src/solids_ffi.rs",
        "src/step_ffi.rs",
        "src/rematch_ffi.rs",
        "src/attach_ffi.rs",
        "src/surfaces_ffi.rs",
        "src/sweeps_ffi.rs",
        "src/fills_ffi.rs",
        "src/hlr_ffi.rs",
        "src/sections_ffi.rs",
    ];
    let mut build = cxx_build::bridges(bridges);
    build
        .files(sources)
        .include(&include)
        .include("cpp")
        .std("c++17")
        .flag_if_supported("-Wno-deprecated-declarations")
        .flag_if_supported("-Wno-unused-parameter")
        // clang takes a later standard's C++ with a warning nobody sees, and
        // MSVC stops at it: refused here, not only on Windows
        .flag_if_supported("-Werror=c++20-extensions")
        .opt_level(2);
    if build.get_compiler().is_like_msvc() {
        // C++ exceptions (the bridge catches Standard_Failure), sources
        // past 65k sections (OCCT's templates), the source's own UTF-8,
        // and `__cplusplus` as the standard says rather than 199711L,
        // which OCCT's headers read
        build
            .flag("/EHsc")
            .flag("/bigobj")
            .flag("/utf-8")
            .flag("/Zc:__cplusplus")
            // <windows.h> first, its `near` and `far` macros undone
            // (cpp/windows_first.h)
            .flag("/FIwindows_first.h")
            // OCCT's headers' size_t narrowings, by the hundred
            .flag("/wd4244")
            .flag("/wd4267");
    }
    build.compile("cad_occt_bridge");

    println!("cargo:rustc-link-search=native={}", lib.display());
    for tk in TOOLKITS {
        println!("cargo:rustc-link-lib=dylib={tk}");
    }
    if windows {
        // the DLLs, beside this crate's tests and examples and every
        // executable of the build that links them (the engine, the tools)
        copy_dlls(&prefix.join("bin"));
    } else {
        // this crate's own tests and examples find OCCT at run time
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", lib.display());
    }
    // for dependents' build scripts: DEP_OCCT_LIBDIR
    println!("cargo:libdir={}", lib.display());
    println!("cargo:include={}", include.display());

    for f in sources.iter().chain(bridges.iter()).chain(
        [
            "cpp/bridge.h",
            "cpp/ops.h",
            "cpp/blend.h",
            "cpp/booleans.h",
            "cpp/geom.h",
            "cpp/wires.h",
            "cpp/sketch.h",
            "cpp/solids.h",
            "cpp/step.h",
            "cpp/rematch.h",
            "cpp/attach.h",
            "cpp/surfaces.h",
            "cpp/skin.h",
            "cpp/sweeps.h",
            "cpp/fills.h",
            "cpp/hlr.h",
            "cpp/occlude.h",
            "cpp/sections.h",
            "cpp/props.h",
            "cpp/sound.h",
            "cpp/said.h",
            "cpp/apart.h",
            "cpp/windows_first.h",
            "cpp/kept_faces.h",
        ]
        .iter(),
    ) {
        println!("cargo:rerun-if-changed={f}");
    }
    println!("cargo:rerun-if-env-changed=CAD_OCCT");
    println!("cargo:rerun-if-env-changed=CAD_OCCT_SRC");
}
