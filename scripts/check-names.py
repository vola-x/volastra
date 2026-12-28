#!/usr/bin/env python3
"""No other CAD or design product, and no earlier name of our own, in what is
in git.

    python3 -I scripts/check-names.py [folder]

The names are kept as the start of their SHA-256, so that this file does not
name them either: a word is compared by its own. To add one:

    python3 -c "import hashlib; print(hashlib.sha256(b'name').hexdigest()[:12])"

It also refuses a person's home folder in a path. Standard library only.
"""

import functools
import hashlib
import re
import subprocess
import sys
import zipfile

NAMES = {
    "00b8f867ccfb", "063de0773639", "0ad84a2678a1", "18fefc248539", "1c0b78f54095",
    "1ec201e53077", "258f9307382c", "318932c9b585", "320d597682ed", "32e977c2eb48",
    "404b45c8ba44", "498fec94ccd2", "50f08e64c5a6", "5103ab0c8da5", "53417abe85d2",
    "5971b0dc0625", "5a80e4ba8e6d", "5b79d0d574ee", "6417fa851536", "674fc540d49f",
    "716276d5d882", "7d212a337f4f", "8d1a62f07ef3", "8de6e95aa62a", "91d35d5f6192",
    "9ab1d4ab64a7", "9dd80b1c24e8", "b9d80abb69a9", "bb984a9dc880", "bf4bf68699de",
    "cb77670a1341", "cfee5c852f59", "d085f643b17a", "d9dda6b4cb6f", "d9ff740e8a9c",
    "e03f03ca8be9", "e342f3f3eeb5", "e55cf961e69f", "f291d578e61e", "fafe72fdd813",
    "fb2c5119dc2c",
}

# Where a name may stand, and why
ALLOWED = {
    # Settings' key and navigation presets keep their products' names
    "crates/cad-ui/src/key_presets.rs",
    "crates/cad-ui/src/navigation.rs",
    "crates/cad-ui/src/app_ops.rs",
    "crates/cad-ui/src/app_transform.rs",
    "crates/cad-commands/src/builtin.rs",
    "crates/cad-words/locales/en-GB/ui/navigation.ftl",
    "crates/cad-words/locales/de/ui/navigation.ftl",
    "crates/cad-words/locales/fr/ui/navigation.ftl",
    "crates/cad-words/locales/it/ui/navigation.ftl",
    "scripts/words-typed.tsv",
    # the DXF version's name
    "crates/cad-drawing/src/export/dxf.rs",
    # what files, settings and databases saved under the earlier names say
    "crates/cad-brand/src/lib.rs",
    "crates/cad-drawing/src/format/file.rs",
    "crates/cad-drawing/src/template.rs",
    # what the tables of Python's output call the app
    "crates/cad-baselines/src/mesh.rs",
}

# Not the published tree's
PRIVATE = (".beads/", ".claude/", ".codex/", ".cursor/", ".agents/")

WORD = re.compile(r"[A-Za-z0-9]+")
PART = re.compile(r"[A-Z][a-z]+")
# Names in code that only look like one
CODE = {"onShape"}
HOME = re.compile(r"/(?:Users|home)/(?!me/|you/|user/|name/|runner/|someone/|ada/|tmp/|matz/)[a-z][\w.-]*/")


def words(text: str) -> set[str]:
    """Its words, and those joined by capitals in a longer one."""
    out = {w.lower() for w in WORD.findall(text) if w not in CODE}
    return out | {w.lower() for w in PART.findall(text)}


@functools.cache
def named(word: str) -> bool:
    return hashlib.sha256(word.encode()).hexdigest()[:12] in NAMES


def text_of(path: str) -> str:
    """What a file says: a text's own, or a saved document's JSON and names."""
    try:
        with open(path, encoding="utf-8") as f:
            return f.read()
    except (FileNotFoundError, IsADirectoryError):
        return ""
    except UnicodeDecodeError:
        pass
    if not zipfile.is_zipfile(path):
        return ""
    with zipfile.ZipFile(path) as z:
        texts = [z.read(n).decode(errors="replace") for n in z.namelist() if n.endswith((".json", ".xml"))]
        return "\n".join([*z.namelist(), *texts])


def main() -> int:
    root = sys.argv[1] if len(sys.argv) > 1 else "."
    listed = subprocess.run(["git", "-C", root, "ls-files", "-z"], capture_output=True, check=True)
    bad = 0
    for path in listed.stdout.decode().split("\0"):
        if not path or path.startswith(PRIVATE):
            continue
        text = text_of(f"{root}/{path}")
        found = {w for w in words(path + "\n" + text) if named(w)} if path not in ALLOWED else set()
        if not found and not HOME.search(text):
            continue
        for number, line in enumerate([path, *text.split("\n")]):
            for w in found & words(line):
                print(f"check-names: {path}:{number}: {w}")
                bad += 1
            if at := HOME.search(line):
                print(f"check-names: {path}:{number}: a home folder, {at[0]}")
                bad += 1
    if bad:
        print("Say what a thing does, never whose product does it too.")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
