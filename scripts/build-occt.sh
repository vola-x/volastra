#!/usr/bin/env bash
# Builds the app's OCCT (occt/README.md): Open CASCADE
# Technology at the tag in occt/REF with occt/patches applied, the modules
# the app's engine uses, installed into the prefix its bridge links
# (crates/cad-occt/build.rs). Prints that prefix.
#
# The checkout is $CAD_OCCT_SRC, else OCCT next to this repo (../OCCT),
# cloned on first use; in a worktree, next to the main checkout it belongs to,
# so every worktree builds and links the one OCCT. Its branch `cad` is the tag plus the patches,
# made again whenever either changes. The build goes to build/release and
# installs into build/install, or into CAD_OCCT_BUILD's release and
# install (a folder in the checkout): the releases build theirs apart
# (scripts/release), so an engine running on a dev build keeps its OCCT.
# CAD_OCCT_WORK puts CMake's intermediate files (the release folder, many
# gigabytes) under a folder of its own instead, on another disk say:
# <CAD_OCCT_WORK>/<build>/release; what is installed stays in the
# checkout, where the bridge links it. CMake records its folder's path, so a
# build moved there starts afresh.
# CAD_OCCT_TESTS=1 builds OCCT's own tests too (GoogleTest, fetched
# by OCCT's CMake): OpenCascadeGTest in the build's bin.
#
# On Windows it runs in Git Bash and builds with MSVC through CMake's
# Visual Studio generator (the newest installed, its C++ workload), unless
# CMAKE_GENERATOR names another; the DLLs go in the prefix's bin, their
# import libraries in lib.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
# the main checkout (this one, or the one a worktree belongs to)
common="$(git -C "$here" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)"
main="$here"
[ -n "$common" ] && main="$(dirname "$common")"
src="${CAD_OCCT_SRC:-$(dirname "$main")/OCCT}"
build="${CAD_OCCT_BUILD:-build}"
ref="$(tr -d '[:space:]' < "$here/occt/REF")"
patches=("$here"/occt/patches/*.patch)

windows=
case "$(uname -s)" in
  Darwin | Linux) ;;
  MINGW* | MSYS* | CYGWIN*) windows=1 ;;
  *) echo "build-occt.sh: macOS, Linux and Windows (Git Bash) only" >&2; exit 1 ;;
esac
if ! command -v cmake >/dev/null; then
  case "$(uname -s)" in
    Darwin) echo "Building OCCT needs cmake: brew install cmake" >&2 ;;
    Linux) echo "Building OCCT needs cmake: your package manager's cmake" >&2 ;;
    *) echo "Building OCCT needs cmake: winget install Kitware.CMake (or scoop install cmake),"       "and Visual Studio's Desktop development with C++" >&2 ;;
  esac
  exit 1
fi

# OCCT's sources exactly as committed: Git for Windows' autocrlf would
# check them out with CRLF, and the patches would not apply
if [ ! -d "$src/.git" ]; then
  git clone -c core.autocrlf=false --depth 1 --branch "$ref" https://github.com/Open-Cascade-SAS/OCCT.git "$src"
fi
cd "$src"
[ -n "$windows" ] && git config core.autocrlf false
if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
  echo "$src has uncommitted changes: commit or stash them first" >&2; exit 1
fi
git fetch -q --depth 1 origin tag "$ref"

# The tag plus the patches, as branch `cad`, unless it is that already
# (the branch's own count checked too: a branch
# moved by hand would build the wrong sources under the right stamp).
# SHA-1 by Perl's shasum (macOS, Git for Windows), else coreutils' sha1sum
# (Arch has no shasum): the same sum, which cad-occt's build.rs checks
sha1() { if command -v shasum >/dev/null; then shasum; else sha1sum; fi; }
want="$(cat "$here/occt/REF" "${patches[@]}" | sha1 | cut -c1-12)"
have="$(git rev-list --count "$(git config --get cad.base || echo none)"..cad 2>/dev/null || echo none)"
if [ "$(git config --get cad.patched || true)" != "$want" ] \
  || [ "$(git rev-parse --abbrev-ref HEAD)" != cad ] \
  || [ "$have" != "${#patches[@]}" ]; then
  if git rev-parse -q --verify cad >/dev/null \
    && [ "$(git config --get cad.patched || true)" != "" ] \
    && [ "$(git rev-list --count "$(git config --get cad.base)"..cad)" -gt "${#patches[@]}" ]; then
    echo "Branch cad in $src has commits that are not in occt/patches:" >&2
    echo "export them (git format-patch) into $here/occt/patches first." >&2
    exit 1
  fi
  git checkout -q -B cad "$ref"
  # `git am` commits, and a machine with no git identity (a fresh Windows,
  # a build box) refuses: the patches keep their authors, the committer is
  # this checkout's own. Expanded so because to macOS's bash 3.2 an empty
  # array is unbound
  who=()
  git config user.email >/dev/null || who=(-c user.name="CAD OCCT build" -c user.email=occt-build@localhost)
  git ${who[@]+"${who[@]}"} am -q --keep-cr --3way "${patches[@]}"
  git config cad.patched "$want"
  git config cad.base "$(git rev-parse "$ref^{commit}")"
  git config cad.count "${#patches[@]}"
fi

prefix="$src/$build/install"
# CMake's intermediate files: in the checkout, or under CAD_OCCT_WORK
work="$build/release"
if [ -n "${CAD_OCCT_WORK:-}" ]; then
  work_root="$CAD_OCCT_WORK"
  [ -n "$windows" ] && work_root="$(cygpath -u "$work_root")"
  work="$work_root/$build/release"
  mkdir -p "$work"
fi
# CMake is a Windows program there: it takes C:/... paths, not /c/...
cmake_prefix="$prefix"
cmake_work="$work"
if [ -n "$windows" ]; then
  cmake_prefix="$(cygpath -m "$prefix")"
  [ -n "${CAD_OCCT_WORK:-}" ] && cmake_work="$(cygpath -m "$work")"
fi
# As conda-forge builds the OCCT the engine linked before (its feedstock's
# build.sh): Release, link-time optimised, exceptions kept in Release (the
# bridge catches Standard_Failure), no TBB, no Draw. Without what only
# drawing on screen needs: no FreeType, OpenGL, FreeImage, FFmpeg, VTK,
# Tcl/Tk or RapidJSON. Visualization stays: XCAF (STEP's names) needs
# TKService and TKV3d.
args=(-S . -B "$cmake_work" -DCMAKE_BUILD_TYPE=Release -DBUILD_LIBRARY_TYPE=Shared
  "-DINSTALL_DIR=$cmake_prefix" -DINSTALL_DIR_LAYOUT=Unix -DCMAKE_INTERPROCEDURAL_OPTIMIZATION=ON
  -DBUILD_RELEASE_DISABLE_EXCEPTIONS=OFF -DBUILD_MODULE_Draw=OFF -DBUILD_DOC_Overview=OFF
  -DUSE_TBB=OFF -DUSE_TK=OFF -DUSE_FREETYPE=OFF -DUSE_OPENGL=OFF -DUSE_GLES2=OFF
  -DUSE_FREEIMAGE=OFF -DUSE_FFMPEG=OFF -DUSE_OPENVR=OFF -DUSE_VTK=OFF -DUSE_RAPIDJSON=OFF
  -DUSE_DRACO=OFF -DUSE_EIGEN=OFF
  # OCC_CATCH_SIGNALS empty (0014): the engine installs no signal handlers
  # (OSD::SetSignal), so nothing jumps to them, and each was a setjmp, on
  # macOS two system calls
  -DBUILD_CONVERT_SIGNALS=OFF)
[ "${CAD_OCCT_TESTS:-}" = 1 ] && args+=(-DBUILD_GTEST=ON)
# The macOS a release starts on, as the engine's other parts
[ "$(uname -s)" = Darwin ] && args+=(-DCMAKE_OSX_DEPLOYMENT_TARGET=11.0)
# Linux: each library finds its siblings beside it, as @rpath does on macOS.
# The engine carries a RUNPATH to this lib folder, but a RUNPATH covers only
# the program's own direct dependencies, not a library's (TKDESTEP's TKDE):
# without this, those load only with LD_LIBRARY_PATH set, and a release's
# libraries, copied beside each other, would not find each other at all
[ "$(uname -s)" = Linux ] && args+=('-DCMAKE_INSTALL_RPATH=$ORIGIN')
# Windows: the newest Visual Studio CMake finds, 64-bit
[ -n "$windows" ] && [ -z "${CMAKE_GENERATOR:-}" ] && args+=(-A x64)
cmake "${args[@]}" >/dev/null
# --config: a Visual Studio build holds every configuration, built by name
cmake --build "$cmake_work" --config Release --parallel "$(getconf _NPROCESSORS_ONLN)" --target install >/dev/null
# The stamp that makes this app's OCCT: the bridge links no other
# without CAD_OCCT naming it
echo "$ref $want" > "$prefix/cad-occt"
echo "$prefix"
