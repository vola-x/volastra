"""Writes the notices of the open-source software a release carries: each piece, the licence the app uses it under, where its
source is, and every licence's text, once.

    python3 -I scripts/release/notices.py <out> [VERSION] [FRAMEWORKS]
    python3 -I scripts/release/notices.py --server <workspace> <out> [VERSION]

FRAMEWORKS is the folder of a release holding OCCT's libraries, which are
listed by name: Contents/Frameworks on macOS, the folder the installer
installs on Windows (windows.sh), its lib folder on Linux (linux.sh); without it (`make notices`, a build from source) OCCT
is listed whole. The other people's work in a release:

- the crates compiled into the app, its engine and Imbrex Link: every
  normal dependency of ROOTS (`cargo metadata`), with
  the licence files each carries, and the app's own crates among them
  that have code ported from FreeCAD and keep its licence (PORTED), with
  our copyright and that of FreeCAD's code in each;
- The app's OCCT (occt/README.md): Open CASCADE Technology at occt/REF
  with occt/patches, under the LGPL 2.1 with Open CASCADE's exception,
  both texts from the OCCT checkout (CAD_OCCT_SRC, else ../OCCT
  beside the main checkout);
- the C a crate of the app's compiles in from its own folder (VENDORED),
  listed when that crate is compiled in;
- Rust's standard library, which every program here has in it;
- what the app compiles in besides code (ASSETS).

--server writes the Imbrex server's image's instead (server-image.sh): the
crates compiled into the server, Rust's standard library and musl, read from
the workspace of only the server's crates that script makes, so it needs
neither OCCT nor the app's crates.

A crate offered under several licences is used under the first of
PREFERRED whose text it carries. A text a piece needs but does not carry
(a crate published without its licence files) is taken from another
piece's copy. Fails when a piece's licence text is found nowhere, so no
release goes out with one unaccounted for. FreeCAD itself is not in a
release: it is credited for the code ported from it.
"""

import json
import os
import re
import subprocess
import sys
import textwrap
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path

HERE = Path(__file__).resolve().parents[2]


def app_name(macro: str = "app") -> str:
    """The app's name where a user reads it: crates/cad-brand's
    `app!`, its one place (`pdm`: the PDM's, `pdm!`); the app stays the code name (the executable, folders)."""
    path = HERE / "crates/cad-brand/src/lib.rs"
    m = re.search(r'macro_rules! ' + macro + r' \{\s*\(\) => \{\s*"([^"]+)"', path.read_text())
    if not m:
        raise SystemExit(f"no app name in {path}")
    return m.group(1)


def occt_checkout() -> Path:
    """The OCCT checkout the engine is built from (crates/cad-occt/build.rs's
    rule): CAD_OCCT_SRC, else OCCT beside this checkout, else beside the
    main checkout a worktree belongs to."""
    if os.environ.get("CAD_OCCT_SRC"):
        return Path(os.environ["CAD_OCCT_SRC"])
    beside = HERE.parent / "OCCT"
    if (beside / "LICENSE_LGPL_21.txt").is_file():
        return beside
    common = subprocess.run(["git", "-C", str(HERE), "rev-parse", "--path-format=absolute",
                             "--git-common-dir"], capture_output=True, text=True).stdout.strip()
    if common:
        main = Path(common).parent
        if (main.parent / "OCCT" / "LICENSE_LGPL_21.txt").is_file():
            return main.parent / "OCCT"
    raise SystemExit("no OCCT checkout with its licence files: make occt (occt/README.md) "
                     "or set CAD_OCCT_SRC")


APP = app_name()

# Where a release keeps what the notices name, as they say it: in the app
# bundle on macOS (macos.sh), in the one folder the installer puts the app in
# on Windows (windows.sh) and on Linux (linux.sh, its libraries in lib/ there).
# OCCT_LIBRARIES names its libraries there.
if sys.platform == "win32":
    OCCT_LIBRARIES = re.compile(r"TK.*\.dll", re.IGNORECASE)
    LIBRARIES_AT = f"the TK*.dll files in the folder {APP} is installed in"
    PROGRAMS_AT = f"in the folder {APP} is installed in"
    PORTED_AT = PROGRAMS_AT
    NOTICES_AT = f"NOTICES.txt in the folder {APP} is installed in"
elif sys.platform.startswith("linux"):
    OCCT_LIBRARIES = re.compile(r"libTK.*\.so(\.[0-9]+)*")
    LIBRARIES_AT = f"the libTK*.so files in the lib folder of the folder {APP} is installed in"
    PROGRAMS_AT = f"in the folder {APP} is installed in"
    PORTED_AT = PROGRAMS_AT
    NOTICES_AT = f"NOTICES.txt in the folder {APP} is installed in"
else:
    OCCT_LIBRARIES = re.compile(r"libTK.*\.dylib")
    LIBRARIES_AT = f"in {APP}.app/Contents/Frameworks"
    PROGRAMS_AT = f"in {APP}.app/Contents/MacOS"
    PORTED_AT = "in Contents/MacOS"
    NOTICES_AT = f"in {APP}.app/Contents/Resources/NOTICES.txt"


RULE = "=" * 78


def para(text: str) -> list[str]:
    """A paragraph as the notices' lines: at most 78 characters each."""
    return textwrap.wrap(text, 78, break_on_hyphens=False)

# What cargo builds for a release (macos.sh, windows.sh): the app, its engine
# and Imbrex Link's program
ROOTS = ("cad-app", "cad-engine", "pdm-link")

# What server-image.sh builds, and for what: its crates are the same on Arm
SERVER_ROOTS = ("pdm-server",)
SERVER_TARGET = "x86_64-unknown-linux-musl"

# What is compiled into a program besides its crates, both under the MIT
# licence: name, source, copyright
RUST_STD = ("Rust's standard library", "https://github.com/rust-lang/rust/tree/main/library",
            "Copyright (c) The Rust Project Developers (see https://thanks.rust-lang.org)")
MUSL = ("musl, the server's C library", "https://musl.libc.org",
        "Copyright (c) 2005-2020 Rich Felker, et al.")

# The FreeCAD tag the ported code was read from (freecad/REF while FreeCAD's
# engine ran beside the app's)
FREECAD_REF = "26.3rc1"
# The copyright holders of the files the ported code cites
FREECAD_AUTHORS = ("Copyright (c) Juergen Riegel, Werner Mayer, Victor Titov (DeepSOIC), "
                   "Nathan Miller, Jan Rheinländer, Zheng Lei (realthunder), Uwe Stöhr, "
                   "Eivind Kvedalen, the FreeCAD Project Association and FreeCAD's other authors")

# Of a crate's licences, the one it is used under: the first here whose text
# it carries
PREFERRED = [
    "MIT", "Apache-2.0", "Zlib", "ISC", "BSD-2-Clause", "BSD-3-Clause",
    "Unicode-3.0", "BSL-1.0", "0BSD", "Unlicense", "CC0-1.0", "MPL-2.0",
]

# Licences that ask for no notice: a piece under one needs no text
NO_NOTICE = {"CC0-1.0", "Unlicense", "blessing"}

# How each licence's text is told from the others: a phrase only it has.
# A file can hold several (a crate's MIT and Apache in one).
KINDS = [
    ("LGPL-2.1", r"GNU LESSER GENERAL PUBLIC LICENSE\s+Version 2\.1"),
    ("LGPL-3.0", r"GNU LESSER GENERAL PUBLIC LICENSE\s+Version 3"),
    ("LGPL-2.0", r"GNU LIBRARY GENERAL PUBLIC LICENSE\s+Version 2"),
    ("AGPL-3.0", r"GNU AFFERO GENERAL PUBLIC LICENSE\s+Version 3"),
    ("GPL-3.0", r"GNU GENERAL PUBLIC LICENSE\s+Version 3"),
    ("GPL-2.0", r"GNU GENERAL PUBLIC LICENSE\s+Version 2"),
    ("GCC-exception-3.1", r"GCC RUNTIME LIBRARY EXCEPTION"),
    ("Apache-2.0", r"Apache License[\s_*=#]+Version 2\.0"),
    ("MIT", r"Permission is hereby granted, free of charge"),
    ("Zlib", r"provided ['‘\"]as-is['’\"], without any express or implied\s+warranty"),
    ("BSD-3-Clause", r"Neither the name"),
    ("BSD-2-Clause", r"Redistribution and use in source and binary forms"),
    ("ISC", r"for any purpose with or without fee is hereby granted,\s+provided that"),
    ("0BSD", r"for any purpose with or without fee is hereby granted\."),
    ("Unlicense", r"This is free and unencumbered software released into the public domain"),
    ("BSL-1.0", r"Boost Software License"),
    ("Unicode-3.0", r"UNICODE LICENSE V3|UNICODE, INC\. LICENSE AGREEMENT"),
    ("MPL-2.0", r"Mozilla Public License,? [Vv]ersion 2\.0"),
    ("OFL-1.1", r"SIL OPEN FONT LICENSE Version 1\.1"),
    ("Python-2.0", r"PYTHON SOFTWARE FOUNDATION LICENSE VERSION 2"),
    ("FreeImage", r"FreeImage Public License"),
    ("CC0-1.0", r"CC0 1\.0 Universal|Creative Commons Legal Code\s+CC0"),
    ("OCCT-exception-1.0", r"Open CASCADE exception \(version 1\.0\)"),
]

# A crate's licence files: what their names start with
LICENCE_FILE = re.compile(r"^(licen[cs]e|copying|unlicense|notice)", re.I)

# The app's own licences, and the text of each here: the app's,
# and its server's. Every crate of the app's declares one of them, or
# FreeCAD's (PORTED).
APP_LICENCE = ("GPL-3.0-or-later", "LICENSE")
SERVER_LICENCE = ("AGPL-3.0-or-later", "imbrex/LICENSE")
COPYRIGHT = f"Copyright (C) 2026 The {APP} authors"

# The app's own crates under FreeCAD's licence that the app or the engine
# compile in: code ported from FreeCAD keeps its licence. Each says what it is,
# which of FreeCAD's code it ports, and that
# code's copyright lines. A crate of the app's that declares a licence
# neither its own nor here stops the run, as one that declares none does.
PORTED = {
    "cad-gcs": (f"{APP}'s sketch solver, its equations FreeCAD's planegcs's",
                     "src/Mod/Sketcher/App/planegcs",
                     ["Copyright (c) 2011 Konstantinos Poulios",
                      "Copyright (c) 2014 Victor Titov (DeepSOIC)"]),
    "cad-engine": (f"{APP}'s engine, its requests as FreeCAD's answered them",
                        "src/App", [FREECAD_AUTHORS]),
    "cad-features": (f"{APP}'s engine's features, built as FreeCAD's Part, PartDesign, "
                          "Surface and Sketcher build them", "src/Mod", [FREECAD_AUTHORS]),
    "cad-model": (f"{APP}'s engine's document model, after FreeCAD's App", "src/App",
                       [FREECAD_AUTHORS]),
    "cad-occt": (f"{APP}'s engine's bridge to OCCT, its shapes as FreeCAD's Part makes them",
                      "src/Mod/Part", [FREECAD_AUTHORS]),
    "cad-topo": (f"{APP}'s engine's element names, after FreeCAD's TopoShape",
                      "src/Mod/Part/App", [FREECAD_AUTHORS]),
    "cad-files": (f"{APP}'s engine's files, after FreeCAD's documents", "src/App",
                       [FREECAD_AUTHORS]),
}

# The C a crate of the app's compiles in from its own folder, by that crate:
# each piece's name, licence, source, its licence's texts in this repository
# and notes. Listed when the crate is compiled in.
MRUBY = "crates/cad-algo/mruby"
VENDORED = {
    "cad-algo": [
        ("mruby 4.1.0, the language of algorithmic parts' scripts, with "
         f"{APP}'s patches", "BSD-2-Clause AND MIT",
         "https://github.com/mruby/mruby/tree/4.1.0",
         [f"{MRUBY}/LICENSE", f"{MRUBY}/LEGAL"],
         [f"with the patches in crates/cad-algo/mruby-patches of {APP}'s repository"]),
        ("Prism 1.9.0, mruby's parser of Ruby", "MIT",
         "https://github.com/ruby/prism/tree/c0e37816e97e23e92524a4070e1b99a4025bc63f",
         [f"{MRUBY}/mrbgems/mruby-compiler/lib/prism/LICENSE.md"], []),
    ],
}

# What the app compiles in besides code: name, licence, source, its
# licence's text in this repository (None: it asks for none)
ASSETS = [
    ("IBM Plex Sans and IBM Plex Mono, the app's fonts", "OFL-1.1",
     "https://github.com/IBM/plex", "crates/cad-ui/assets/fonts/OFL.txt"),
    ("Cinzel, the brand's names on the start page", "OFL-1.1",
     "https://github.com/NDISCOVER/Cinzel", "crates/cad-ui/assets/fonts/Cinzel-OFL.txt"),
    ("Poly Haven's environment images: Open Sky, Loft, White Studio, Warm Studio, "
     "Warehouse (crates/cad-render/assets/environments)", "CC0-1.0",
     "https://polyhaven.com", None),
    ("Tinted Theming's Base16 colour schemes: Everforest (Sainnhe Park), Monokai (Wimer "
     "Hazenberg), Tokyo Night Dark (Michaël Ball), Zenburn (elnawe)", "MIT",
     "https://github.com/tinted-theming/schemes", "themes/TINTED-THEMING-LICENSE"),
]


@dataclass
class Piece:
    name: str
    licence: str
    source: str
    texts: list[str] = field(default_factory=list)
    # lines listed under it: what it was ported from and that code's
    # copyright, which its licence's text does not name
    notes: list[str] = field(default_factory=list)


def run(*args: str, cwd: Path = HERE) -> str:
    return subprocess.run(args, check=True, capture_output=True, text=True, cwd=cwd).stdout


def read(path: Path) -> str:
    return path.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()


def kinds(text: str) -> set[str]:
    # read as one line: a phrase is wrapped wherever its file wraps it (ring's
    # ISC breaks "for any / purpose")
    flat = same(text)
    found = {k for k, phrase in KINDS if re.search(phrase, flat)}
    if "BSD-3-Clause" in found:
        found.discard("BSD-2-Clause")
    if "ISC" in found:
        found.discard("0BSD")
    return found


def same(text: str) -> str:
    """What two copies of one licence text share, however wrapped."""
    return re.sub(r"\s+", " ", text).strip()


def options(expr: str) -> list[frozenset[str]]:
    """The ways an SPDX expression lets a piece be used, each the licences
    all needed: "MIT OR Apache-2.0" is {MIT} or {Apache-2.0}, "(MIT OR
    Apache-2.0) AND Unicode-3.0" {MIT, Unicode-3.0} or {Apache-2.0,
    Unicode-3.0}. "MIT/Apache-2.0", crates' old form, is an OR."""
    tokens = re.findall(r"\(|\)|[^\s()]+", expr.replace("/", " OR "))
    at = 0

    def take() -> str:
        nonlocal at
        at += 1
        return tokens[at - 1]

    def peek() -> str | None:
        return tokens[at] if at < len(tokens) else None

    def one() -> list[frozenset[str]]:
        if peek() == "(":
            take()
            ways = either()
            take()
            return ways
        name = take()
        if peek() == "WITH":
            take()
            name += " WITH " + take()
        return [frozenset([name])]

    def both() -> list[frozenset[str]]:
        ways = one()
        while peek() == "AND":
            take()
            right = one()
            ways = [a | b for a in ways for b in right]
        return ways

    def either() -> list[frozenset[str]]:
        ways = both()
        while peek() == "OR":
            take()
            ways += both()
        return ways

    return either()


def rank(way: frozenset[str]) -> int:
    return max(PREFERRED.index(l) if l in PREFERRED else len(PREFERRED) for l in way)


def licence_files(d: Path) -> list[Path]:
    while True:
        found = sorted(f for f in d.iterdir() if f.is_file() and LICENCE_FILE.match(f.name))
        # a crate of a git checkout's workspace often carries none: its
        # workspace's, up to the checkout's root
        if found or "checkouts" not in d.parts or d.parent.parent.name == "checkouts":
            return found
        d = d.parent


def crates(roots: tuple[str, ...], target: str | None = None,
           workspace: Path = HERE) -> tuple[list[dict], list[dict], set[str]]:
    """The crates compiled into `roots` of `workspace` for `target` (this
    machine's unless named): other people's, the app's own under another
    licence than the app's, and the names of all of the app's own."""
    target = target or re.search(r"host: (\S+)", run("rustc", "-vV"))[1]
    meta = json.loads(run("cargo", "metadata", "--format-version", "1",
                          "--filter-platform", target, cwd=workspace))
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    todo = [p["id"] for p in meta["packages"] if p["name"] in roots]
    seen: set[str] = set()
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        todo += [d["pkg"] for d in nodes[i]["deps"]
                 if any(k["kind"] in (None, "normal") for k in d["dep_kinds"])]
    ours = set(meta["workspace_members"])

    def listed(ids: set[str]) -> list[dict]:
        return sorted((packages[i] for i in ids), key=lambda p: (p["name"], p["version"]))

    bare = sorted(packages[i]["name"] for i in seen & ours if not packages[i].get("license"))
    if bare:
        raise SystemExit("no licence declared in Cargo.toml: " + ", ".join(bare))
    return (listed(seen - ours),
            listed({i for i in seen & ours if packages[i]["license"] != APP_LICENCE[0]}),
            {packages[i]["name"] for i in seen & ours})


def canonical(texts: list[str]) -> dict[str, str]:
    """Each licence's usual text, from the copies found: what a piece that
    needs it but carries none is given. MIT's is its permission alone,
    under the piece's own copyright line."""
    copies: dict[str, Counter] = {}
    for t in texts:
        k = kinds(t)
        if len(k) != 1:
            continue
        (kind,) = k
        if kind == "MIT":
            t = t[t.index("Permission is hereby granted"):]
        copies.setdefault(kind, Counter())[t] += 1
    return {k: c.most_common(1)[0][0] for k, c in copies.items()}


def crate_piece(p: dict, usual: dict[str, str]) -> Piece:
    here = Path(p["manifest_path"]).parent
    files = [here / p["license_file"]] if p.get("license_file") else licence_files(here)
    texts = [(f, read(f)) for f in files]
    expr = p.get("license") or " OR ".join(sorted(set().union(*(kinds(t) for _, t in texts))))
    if not expr:
        raise SystemExit(f"{p['name']} {p['version']}: no licence declared or found")
    carried: dict[str, list[str]] = {}
    for _, t in texts:
        for k in kinds(t):
            carried.setdefault(k, []).append(t)
    ways = sorted(options(expr), key=rank)
    # a crate taken from git is named by where it was taken from, at its
    # revision: for a fork (gpui-ce's) that is the fork, where its
    # manifest's `repository` still names the project it was forked from
    git = (p.get("source") or "").startswith("git+")
    source = (p["source"].removeprefix("git+").split("#")[0] if git
              else p.get("repository")
              or f"https://crates.io/crates/{p['name']}/{p['version']}")
    name = f"{p['name']} {p['version']}"
    for way in ways:
        if all(l in carried or l in NO_NOTICE for l in way):
            got = [t for l in sorted(way) for t in carried.get(l, [])]
            break
    else:
        if len(ways) == 1 and len(ways[0]) == 1 and len(texts) == 1:
            # one licence, one file it does not name in words we know
            way, got = ways[0], [texts[0][1]]
        else:
            # published without its licence files: the licence's usual text,
            # MIT's under the crate's authors
            for way in ways:
                if all(l in usual or l in NO_NOTICE for l in way):
                    break
            else:
                raise SystemExit(f"{name}: no text found for {expr}")
            authors = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in p.get("authors") or [])
            got = []
            for l in sorted(way):
                if l == "MIT":
                    got.append(f"Copyright (c) {authors or 'the ' + p['name'] + ' authors'}"
                               f"\n\n{usual['MIT']}")
                elif l in usual:
                    got.append(usual[l])
    if "Apache-2.0" in way:
        got += [t for f, t in texts if f.name.lower().startswith("notice")]
    return Piece(name, " AND ".join(sorted(way)), source, got)


def mit_piece(piece: tuple[str, str, str], usual: dict[str, str]) -> Piece:
    """RUST_STD or MUSL, with the MIT licence under its copyright."""
    name, source, held = piece
    return Piece(name, "MIT", source, [f"{held}\n\n{usual['MIT']}"])


def ported_piece(p: dict, lgpl21: str) -> Piece:
    """A crate of the app's own under FreeCAD's licence (PORTED), with the
    copyright lines of the FreeCAD code it ports."""
    if p["name"] not in PORTED:
        raise SystemExit(f"{p['name']}: the app's own, compiled in under {p['license']}, "
                         "and not in PORTED")
    what, ported, held = PORTED[p["name"]]
    return Piece(f"{p['name']}, {what}", p["license"],
                 f"crates/{p['name']} of {APP}'s repository", [lgpl21],
                 [COPYRIGHT,
                  "parts are ported from FreeCAD and changed since "
                  f"(https://github.com/FreeCAD/FreeCAD/tree/{FREECAD_REF}/{ported}); "
                  "FreeCAD's code in them:",
                  *held])


def occt_piece(frameworks: Path | None) -> Piece:
    """The app's OCCT, under the LGPL 2.1 and Open CASCADE's exception."""
    src = occt_checkout()
    ref = (HERE / "occt/REF").read_text().strip()
    notes = [f"with the patches in occt/patches of {APP}'s repository"]
    if frameworks:
        libs = sorted(f.name for f in frameworks.iterdir() if OCCT_LIBRARIES.fullmatch(f.name))
        if not libs:
            raise SystemExit(f"{frameworks}: no OCCT library in it")
        notes.append("its libraries here: " + ", ".join(libs))
    return Piece(f"Open CASCADE Technology {ref}, with {APP}'s patches",
                 "LGPL-2.1-only WITH OCCT-exception-1.0",
                 f"https://github.com/Open-Cascade-SAS/OCCT/tree/{ref}",
                 [read(src / "LICENSE_LGPL_21.txt"), read(src / "OCCT_LGPL_EXCEPTION.txt")],
                 notes)


def write(out: Path, version: str, groups: list[tuple[str, list[Piece]]],
          ported: list[Piece], occt: Piece) -> None:
    lines = [
        f"{APP} {version}, and the open-source software in it",
        "",
        *terms(APP, APP_LICENCE),
        *para(f"{APP} is built on the open-source software listed here, each piece used "
              "under its licence. This list is made from what a release carries "
              "(scripts/release/notices.py); Settings › About › Show Licences opens it, and "
              f"it is {NOTICES_AT}."),
        "",
        RULE,
        "THE LGPL PIECES",
        RULE,
        "",
        *para(f"{APP}'s engine uses Open CASCADE Technology, which is covered by the GNU "
              "Lesser General Public License, version 2.1, with Open CASCADE's exception; "
              f"both texts are below. It is a set of shared libraries, {LIBRARIES_AT}, "
              f"which {APP} changes with the patches in occt/patches of {APP}'s repository. "
              "You may replace them with an interface-compatible version of your own, and "
              f"change {APP} to work with it."),
        f"Its source: {occt.source}, with those patches.",
        "",
    ]
    if ported:
        lines += [
            *para(f"These pieces of the app and its engine, {PORTED_AT}, are under the "
                  "GNU Lesser General Public License, version 2.1 or later, as the code of "
                  "FreeCAD's they port is (https://www.freecad.org):"),
            "",
            *(f"  {p.name}" for p in ported),
            "",
            f"They are {APP}'s own code, and their source is {APP}'s repository, from",
            "which the app and its engine can be built again with changed versions of",
            "them.",
            "",
        ]
    write_pieces(out, lines, [own_group(APP, [APP_LICENCE]), *groups])


def terms(name: str, licence: tuple[str, str]) -> list[str]:
    """What `name` itself may be used under, as its licence asks to say."""
    full = {"GPL-3.0-or-later": "GNU General Public License",
            "AGPL-3.0-or-later": "GNU Affero General Public License"}[licence[0]]
    return [
        COPYRIGHT,
        "",
        *para(f"{name} is free software: you can redistribute it and/or modify it under the "
              f"terms of the {full} as published by the Free Software Foundation, either "
              "version 3 of the License, or (at your option) any later version."),
        "",
        *para(f"{name} is distributed in the hope that it will be useful, but WITHOUT ANY "
              "WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS "
              "FOR A PARTICULAR PURPOSE. The full text is under LICENCE TEXTS below."),
        "",
    ]


def own_group(name: str, licences: list[tuple[str, str]]) -> tuple[str, list[Piece]]:
    """`name`'s own code, for its licences' texts."""
    spdx = " AND ".join(l for l, _ in licences)
    return (f"{name} itself", [Piece(name, spdx, "", [read(HERE / t) for _, t in licences])])


def write_server(workspace: Path, out: Path, version: str) -> None:
    """The Imbrex server's image's notices, `workspace` its build's."""
    cargo, own, _ = crates(SERVER_ROOTS, SERVER_TARGET, workspace)
    other = [p["name"] for p in own if p["license"] != SERVER_LICENCE[0]]
    if other:
        raise SystemExit("compiled into the server under another licence than its own or "
                         "the app's: " + ", ".join(other))
    usual = usual_texts(cargo)
    pieces = [mit_piece(RUST_STD, usual), mit_piece(MUSL, usual),
              *(crate_piece(p, usual) for p in cargo)]
    refuse_bare(pieces)
    name = f"{app_name('pdm')}'s server"
    write_pieces(out, [
        f"{name} {version}, and the open-source software in it",
        "",
        *terms(name, SERVER_LICENCE),
        *para(f"{name} is built on the open-source software listed here, each piece used "
              "under its licence (scripts/release/notices.py --server)."),
        "",
    ], [own_group(name, [SERVER_LICENCE, APP_LICENCE]), ("The server", pieces)])


def write_pieces(out: Path, lines: list[str], groups: list[tuple[str, list[Piece]]]) -> None:
    """`lines`, then each group's pieces and every licence's text, once."""
    for title, pieces in groups:
        lines += [RULE, title, RULE, ""]
        for p in pieces:
            lines.append(f"  {p.name} ({p.licence})")
            if p.source:
                lines.append(f"      {p.source}")
            lines += [f"      {n}" for n in p.notes]
        lines.append("")

    # each text once, under what uses it
    users: dict[str, list[str]] = {}
    first: dict[str, str] = {}
    for _, pieces in groups:
        for p in pieces:
            for t in p.texts:
                k = same(t)
                first.setdefault(k, t)
                if p.name not in users.setdefault(k, []):
                    users[k].append(p.name)
    lines += [RULE, "LICENCE TEXTS", RULE, ""]
    for k, t in sorted(first.items(), key=lambda kt: (sorted(kinds(kt[1])) or ["~"], kt[0])):
        named = ", ".join(sorted(kinds(t))) or "Licence"
        lines += ["-" * 78, f"{named}, for: {', '.join(users[k])}", "-" * 78, "", t, ""]
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text("\n".join(lines) + "\n")


def usual_texts(cargo: list[dict]) -> dict[str, str]:
    """Every text found, for the pieces that carry none of their own."""
    return canonical([read(f) for p in cargo
                      for f in licence_files(Path(p["manifest_path"]).parent)])


def refuse_bare(pieces: list[Piece]) -> None:
    bare = [p.name for p in pieces
            if not p.texts and not set(p.licence.split(" AND ")) <= NO_NOTICE]
    if bare:
        raise SystemExit("no licence text for: " + ", ".join(bare))


def main() -> None:
    if sys.argv[1] == "--server":
        out = Path(sys.argv[3]).resolve()
        write_server(Path(sys.argv[2]).resolve(), out,
                     sys.argv[4] if len(sys.argv) > 4 else "(development)")
        print(out)
        return
    out = Path(sys.argv[1]).resolve()
    version = sys.argv[2] if len(sys.argv) > 2 else "(development)"
    frameworks = Path(sys.argv[3]).resolve() if len(sys.argv) > 3 else None

    cargo, own, ours = crates(ROOTS)
    usual = usual_texts(cargo)

    occt = occt_piece(frameworks)
    ported = [ported_piece(p, occt.texts[0]) for p in own]
    vendored = [Piece(name, licence, source, [read(HERE / t) for t in texts], notes)
                for crate in sorted(ours & VENDORED.keys())
                for name, licence, source, texts, notes in VENDORED[crate]]
    app_pieces = [mit_piece(RUST_STD, usual), *(crate_piece(p, usual) for p in cargo),
                  *vendored, *ported]
    asset_pieces = [Piece(name, licence, source, [read(HERE / text)] if text else [])
                    for name, licence, source, text in ASSETS]
    refuse_bare(app_pieces + asset_pieces)
    write(out, version, [
        (f"The engine's library, {LIBRARIES_AT}", [occt]),
        (f"The app and its engine, {PROGRAMS_AT}", app_pieces),
        ("Fonts, images and colours in the app", asset_pieces),
    ], ported, occt)
    print(out)


if __name__ == "__main__":
    main()
