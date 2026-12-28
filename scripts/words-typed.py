#!/usr/bin/env python3
"""Refuses text typed in Rust where a user reads it.

Every word a user reads comes from cad-words' catalogue, so it can be
shown in another language. This lists the string literals of the app's and
the engine's crates that read as words (a sentence, a title, a label, a
thiserror message), by scripts/words-inventory.py's rules, and fails on any
not in scripts/words-typed.tsv. Standard library only.

    python3 -I scripts/words-typed.py .            # the check (make check)
    python3 -I scripts/words-typed.py . --list     # every literal it finds

What it leaves out:
- tests, the Terminal (app_script, cad-script) and the harness, which
  are English by decision; log lines and panics;
- Imbrex's crates (pdm-server, pdm-cloud) and Flow's Python, which are not translated yet (extensions);
- text with no letters, so glue with bare placeholders, format!("{} {}"),
  passes (a named one, "{a} {b}", is refused): what puts two texts together
  is the catalogue's composers' (app.ftl), and review catches the rest;
- ids, keys and names the app reads back (English in every language): a
  literal of one word with no capital is an id. One that reads as a word
  ("Front Plane", a stored name) is in words-typed.tsv with why.

A row of words-typed.tsv is a file under the repository, a text as written in
the code (a tab or a new line as \\t, \\n) and why it stays typed. A text it
names passes anywhere in that file.
"""
import importlib.util
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ALLOWED = os.path.join(HERE, "words-typed.tsv")
# each file's literals as last read, by its size and time: lexing every file
# is about 20 s, a file changed since a fraction of one
CACHE = os.path.join("target", "words-typed-cache.json")
CACHE_VERSION = 1

# who reads it: these are the app's and the engine's (words-inventory's names)
CHECKED = {"app", "engine", "mock"}
# crates whose text nobody reads in the app, or that are the catalogue
OUTSIDE = {"cad-words"}
# what reads as words (a command's title and keywords cannot be typed: they
# are the catalogue's by the command's id)
WORDS = {"text", "error-attr", "label-word"}


def inventory():
    spec = importlib.util.spec_from_file_location(
        "words_inventory", os.path.join(HERE, "words-inventory.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def audience(inv, crate, rel):
    """As words-inventory's main says it."""
    aud = inv.AUDIENCE.get(crate, "other")
    if "/app_script" in rel or rel.endswith("cad-tools/src/script.rs"):
        aud = "terminal"
    if rel.endswith(("conformance.rs", "harness.rs", "cad-ui/src/film.rs", "cad-gcs/src/feel.rs")) or "/harness" in rel or "/debug" in rel:
        aud = "dev"
    if crate == "cad-kernel":
        base = os.path.basename(rel)
        aud = "document names" if base.startswith("showcase") else "mock" if base.startswith("mock") else "app"
    return aud


def literals(repo):
    """(file, line, kind, text) of every literal the check reads."""
    inv = inventory()
    every = sorted(e.name for e in os.scandir(os.path.join(repo, "crates")) if e.is_dir())
    unknown = [c for c in every if c not in inv.AUDIENCE and c not in inv.SKIP_CRATES
               and c not in OUTSIDE]
    if unknown:
        sys.exit("%s: say who reads its text in scripts/words-inventory.py's AUDIENCE"
                 % ", ".join(unknown))
    crates = [c for c in every if c not in inv.SKIP_CRATES and inv.AUDIENCE.get(c) in CHECKED]
    files, test_files, per_file = [], set(), {}
    cache_path = os.path.join(repo, CACHE)
    try:
        with open(cache_path, encoding="utf-8") as f:
            cache = json.load(f)
        if cache.get("version") != CACHE_VERSION or cache.get("inventory") != stamp(inv.__file__):
            cache = {}
    except (OSError, ValueError):
        cache = {}
    seen = cache.get("files", {})
    fresh = {}
    for crate in crates:
        srcdir = os.path.join(repo, "crates", crate, "src")
        for root, dirs, names in os.walk(srcdir):
            dirs[:] = [d for d in dirs if d not in ("tests", "testdata")]
            for nm in names:
                if nm.endswith(".rs"):
                    files.append((crate, os.path.join(root, nm)))
    for crate, p in files:
        rel = os.path.relpath(p, repo)
        st = stamp(p)
        hit = seen.get(rel)
        if hit and hit["stamp"] == st:
            rows, tests = hit["rows"], hit["tests"]
        else:
            rows, found = [], set()
            inv.scan_rust(p, rel, crate, rows, found)
            tests = sorted(os.path.relpath(t, repo) for t in found)
        fresh[rel] = {"stamp": st, "rows": rows, "tests": tests}
        test_files.update(os.path.normpath(os.path.join(repo, t)) for t in tests)
        per_file[p] = rows
    try:
        os.makedirs(os.path.dirname(cache_path), exist_ok=True)
        with open(cache_path, "w", encoding="utf-8") as f:
            json.dump({"version": CACHE_VERSION, "inventory": stamp(inv.__file__),
                       "files": fresh}, f)
    except OSError:
        pass
    out = []
    for crate, p in files:
        base = os.path.basename(p)
        if os.path.normpath(p) in test_files or base == "tests.rs" or base.endswith("_tests.rs"):
            continue
        for crate, rel, line, text, chain in per_file[p]:
            if audience(inv, crate, rel) not in CHECKED:
                continue
            kind = inv.kind_of(text, chain, crate)
            if kind in WORDS:
                out.append((rel, line, kind, text))
    return out


def stamp(path):
    st = os.stat(path)
    return [st.st_size, st.st_mtime_ns]


def escape(text):
    return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")


def allowed():
    keep = set()
    with open(ALLOWED, encoding="utf-8") as f:
        for n, row in enumerate(f, 1):
            if not row.strip() or row.startswith("#"):
                continue
            cols = row.rstrip("\n").split("\t")
            if len(cols) != 3 or not cols[2].strip():
                sys.exit("%s:%d: a row is a file, a text and why, tab-separated" % (ALLOWED, n))
            keep.add((cols[0], cols[1]))
    return keep


def main():
    repo = sys.argv[1] if len(sys.argv) > 1 else "."
    found = literals(repo)
    if "--list" in sys.argv:
        for rel, line, kind, text in found:
            print("%s\t%s\t%s:%d %s" % (rel, escape(text), rel, line, kind))
        return
    keep = allowed()
    new = [(rel, line, kind, text) for rel, line, kind, text in found
           if (rel, escape(text)) not in keep]
    if new:
        print("Text typed where a user reads it: put it in cad-words'")
        print("catalogue (crates/cad-words/locales/en-GB), or, if it is an id, a key or")
        print("a stored name that stays English, add it to scripts/words-typed.tsv with why.")
        for rel, line, kind, text in new:
            print("  %s:%d (%s): %s" % (rel, line, kind, escape(text)))
        sys.exit(1)


if __name__ == "__main__":
    main()
