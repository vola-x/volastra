# Keeps the folder of whoever builds a release out of what it ships. Read by
# macos.sh, linux.sh and windows.sh (`. scripts/release/paths.sh`), before they build.
#
# A compiler writes the path of a source file into a program wherever that
# file can fail: Cargo's and Rust's are under the home folder, whose name is the
# builder's. They are written from ~ here instead, so a log still says which file.
#
# Two are not reached so: the checkout's own path, which Cargo gives as text, and
# Open CASCADE's, which is built before. So a release is built outside the
# home folder, with an Open CASCADE beside it (README.md), and refuse_home stops one
# that has the folder in it all the same.

builder_home="$HOME"
if command -v cygpath >/dev/null; then
  builder_home="$(cygpath -w "$HOME")"
  # MSVC cannot write a path as another: what it compiles from crates is kept
  # beside the checkout for a release, not in the home folder
  export CARGO_HOME="$(cygpath -m "$(dirname "$PWD")")/cargo"
else
  # what cc compiles: mruby and the Open CASCADE bridge (MSVC has no such switch)
  export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=~"
  export CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=$HOME=~"
fi
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$builder_home=~"

# refuse_home <folder>: stops where a file in it names the builder's home folder,
# written a byte or two to a letter (MSVC's asserts)
refuse_home() {
  "${PYTHON:-python3}" -I - "$1" "$(basename "$HOME")" <<'PYTHON_END' || exit 1
import os, sys
folder, name = sys.argv[1], sys.argv[2].lower()
seps = ("/", "\\", "\\\\")
marks = [f"{top}{a}{name}{a}".encode(code) for top in ("users", "home") for a in seps for code in ("utf-8", "utf-16-le")]
found = []
for at, _, files in os.walk(folder):
    for f in files:
        path = os.path.join(at, f)
        if os.path.islink(path):
            continue
        with open(path, "rb") as opened:
            held = opened.read().lower()
        if any(m in held for m in marks):
            found.append(path)
if found:
    print("release: the home folder of whoever builds is written in these files. Build outside it, Open CASCADE too (scripts/release/README.md):", *found, sep="\n", file=sys.stderr)
    sys.exit(1)
PYTHON_END
}
