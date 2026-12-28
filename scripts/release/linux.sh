#!/usr/bin/env bash
# Builds the Linux release: ${APP_NAME}_<VERSION>_Linux_x86-64.tar.gz
# in target/release-dist/, named as Windows' installer is. It holds one folder,
# $APP_NAME/, with the app, its engine and extensions and the installer a
# person runs: `tar xf` it, then `$APP_NAME/install.sh`, which installs it for
# that person's account alone, no administrator (linux-install.sh: the app in
# the launcher, its icon, volastra:// links opening it; --uninstall removes it).
# Built on an x86_64 Linux box with what `make occt` needs (cmake, a C++
# compiler) and OCCT built. Usage: scripts/release/linux.sh [VERSION]: the
# version is Cargo.toml's, and one given must be it (scripts/release/version.sh)
#
#     $APP_ID                   the app (cargo build --release's cad)
#     $APP_ID-engine            the app's engine (cargo's cad-engine),
#                               which the app finds beside itself
#                               (cad_kernel::EngineLocator::RELEASED)
#     $PDM_ID-link              Imbrex Link's program (cargo's pdm-link), which
#                               the app finds beside itself (pdm_link::program)
#     lib/libTK*.so.*           The app's OCCT (occt/README.md), the libraries the
#                               engine needs, which it finds there alone: it is
#                               built with the RUNPATH $ORIGIN/lib
#                               (CAD_OCCT_RPATH, cad-engine's build.rs),
#                               and each library finds its siblings beside it
#                               (build-occt.sh's $ORIGIN)
#     extensions/               extensions/, without their tests
#     NOTICES.txt               the open-source software in it, and its licences
#                               (notices.py; Settings › About › Show Licences)
#     $APP_ID.desktop           its desktop file (resources/linux), the program's
#                               path left for install.sh, taking its links and
#                               the files it opens (file-types.sh)
#     mime/packages/$APP_ID.xml those files' types (shared-mime-info), by their
#                               extensions, for install.sh to add
#     icons/hicolor/            its icon at each size, named by the app's id
#     install.sh                linux-install.sh, with the app's name and id
#
# The app takes the folder as packaged (cad_kernel::packaged_dir:
# extensions/ and NOTICES.txt beside its program, which the system gives as
# the installed file's own path, ~/.local/bin's link followed): it runs only the
# engine beside it, and one app at a time (cad-ui's single_instance). The
# engine needs nothing else but the C and C++ runtimes every desktop Linux
# has; the app the desktop's own libraries (Wayland or X11, Vulkan, fontconfig).
#
# The release is then tried as a person gets it: unpacked and installed into
# a scratch home folder, and run from there with nothing on PATH but the
# system's, the engine's libraries all found in its folder, the engine says it
# is ready, Imbrex Link starts and ends, the app answers --help, and links and
# the files it opens are set to open it (a file manager reads a part as its
# type, not as the zip it is: gio, where there is one); then uninstalled, and
# nothing of it left. No window opens:
# install it on a desktop and look at the app before sending it.
#
# Imbrex Link's builds are signed as macos.sh signs them: with
# CAD_LINK_SIGNING_KEY naming the release key's secret half, its public
# half is compiled into the app (CAD_LINK_KEY), and the link goes beside
# the tarball as the build devices fetch: $PDM_ID-link-<its version>-linux-
# x86_64.tar.gz and its .sig (pdm_client::link::url). Without it, nothing is
# signed and the app runs only its own Imbrex Link.
#
# PYTHON names the Python 3 the notices are written with (python3 unless set).
# The extensions run on the computer's Python 3 (Flow says so when there is none).
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$here"
# Cargo.toml's, the version the app says (cad_brand::VERSION); one
# given must be it
version="$(scripts/release/version.sh "${1:-}")"
eval "$(scripts/brand.sh)"
. scripts/release/paths.sh
fail() { echo "linux.sh: $*" >&2; exit 1; }
[ "$(uname -s)" = Linux ] || fail "builds on Linux"
case "$(uname -m)" in
  x86_64) arch=x86-64 ;;
  *) fail "builds on an x86_64 computer (an Arm64 build is not made yet)" ;;
esac
python="${PYTHON:-python3}"
out=target/release-dist
dir="$out/$APP_NAME"
tarball="$out/${APP_NAME}_${version}_Linux_${arch}.tar.gz"
engine="$dir/$APP_ID-engine"
link="$dir/$PDM_ID-link"

# OCCT as the engine's build links it (cad-occt's build.rs): CAD_OCCT,
# else the checkout beside this one or beside the main checkout
common="$(git rev-parse --path-format=absolute --git-common-dir)"
occt_built() { [ -f "$1/build/install/cad-occt" ]; }
if [ -n "${CAD_OCCT:-}" ]; then
  occt_lib="$CAD_OCCT/lib"
elif [ -n "${CAD_OCCT_SRC:-}" ]; then
  occt_lib="$CAD_OCCT_SRC/build/install/lib"
elif occt_built "$(dirname "$here")/OCCT"; then
  occt_lib="$(dirname "$here")/OCCT/build/install/lib"
else
  occt_lib="$(dirname "$(dirname "$common")")/OCCT/build/install/lib"
fi
[ -d "$occt_lib" ] || fail "no OCCT at $occt_lib: make occt"

signing="${CAD_LINK_SIGNING_KEY:-}"
if [ -n "$signing" ]; then
  [ -f "$signing" ] || fail "CAD_LINK_SIGNING_KEY ($signing) is not a file"
  cargo build --release -p pdm-link --bin pdm-link-sign
  CAD_LINK_KEY="$(target/release/pdm-link-sign public "$signing")"
  export CAD_LINK_KEY
else
  unset CAD_LINK_KEY
  echo "linux.sh: no CAD_LINK_SIGNING_KEY: $LINK_NAME is not signed, and this app runs only its own" >&2
fi
# the engine looks for OCCT in lib/ beside it alone, never in this computer's
# shellcheck disable=SC2016
CAD_OCCT_RPATH='$ORIGIN/lib' cargo build --release -p cad-app -p cad-engine -p pdm-link
rm -rf "$dir" "$tarball"
mkdir -p "$dir/lib"
# the executables are the app's id (cad-brand); cargo's keep the code name
cp target/release/cad "$dir/$APP_ID"
cp target/release/cad-engine "$engine"
cp "target/release/$PDM_ID-link" "$link"
# without the line tables the release profile keeps (debug = "line-tables-only",
# which on Linux sit in the program: the app was 576 MB with them, 140 without);
# the symbols stay, so a backtrace in the log still names its functions. Before
# Imbrex Link is signed, which signs its bytes
strip --strip-debug "$dir/$APP_ID" "$engine" "$link"

# OCCT: every library the engine needs that is OCCT's, and each one's own, from
# the OCCT it was linked against; the rest must be the system's
needs() { readelf -d "$1" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'; }
todo=("$engine")
while [ ${#todo[@]} -gt 0 ]; do
  f="${todo[0]}"
  todo=("${todo[@]:1}")
  for lib in $(needs "$f"); do
    [ -e "$dir/lib/$lib" ] && continue
    case $lib in
      libTK*)
        [ -e "$occt_lib/$lib" ] || fail "$lib, which $f needs, is not in $occt_lib"
        cp -L "$occt_lib/$lib" "$dir/lib/$lib"
        todo+=("$dir/lib/$lib")
        ;;
    esac
  done
done
[ "$(readelf -d "$engine" | sed -n 's/.*(RUNPATH).*\[\(.*\)\]/\1/p')" = '$ORIGIN/lib' ] ||
  fail "the engine's RUNPATH is not \$ORIGIN/lib (CAD_OCCT_RPATH)"
for lib in "$dir"/lib/*; do
  [ "$(readelf -d "$lib" | sed -n 's/.*(RUNPATH).*\[\(.*\)\]/\1/p')" = '$ORIGIN' ] ||
    fail "$(basename "$lib") does not find its siblings beside it: build OCCT again (make occt)"
done

# signed as it ships
if [ -n "$signing" ]; then
  link_version="$(target/release/pdm-link-sign version)"
  build="$out/$PDM_ID-link-$link_version-linux-x86_64"
  rm -rf "$build.tar.gz" "$build.sig" "$out/link-build"
  mkdir -p "$out/link-build"
  cp "$link" "$out/link-build/$PDM_ID-link"
  target/release/pdm-link-sign sign "$signing" "$link_version" "$out/link-build/$PDM_ID-link" >/dev/null
  target/release/pdm-link-sign check "$CAD_LINK_KEY" "$link_version" "$out/link-build/$PDM_ID-link" >/dev/null
  mv "$out/link-build/$PDM_ID-link.sig" "$build.sig"
  tar -C "$out/link-build" -czf "$build.tar.gz" "$PDM_ID-link"
  rm -rf "$out/link-build"
  echo "linux.sh: $build.tar.gz and $build.sig ($LINK_NAME v$link_version, signed)" >&2
fi

rsync -a --exclude __pycache__ --exclude tests --exclude visual extensions/ "$dir/extensions/"
# what open-source software it carries, under which licences, with their
# texts: Settings › About › Show Licences opens it
"$python" -I scripts/release/notices.py "$dir/NOTICES.txt" "$version" "$dir/lib" >/dev/null

# the launcher's entry and icon, under the app's id (the window's app id,
# cad-ui's app_icon), and the installer
res=crates/cad-app/resources/linux
sed -e '/^#/d' -e "s|@APP_NAME@|$APP_NAME|g" -e "s|@APP_ID@|$APP_ID|g" \
  -e "s|@MIME_TYPES@|$(scripts/release/file-types.sh linux-types)|" "$res/cad.desktop" >"$dir/$APP_ID.desktop"
# the files it opens, a type each, for install.sh to add to the person's own
mkdir -p "$dir/mime/packages"
scripts/release/file-types.sh linux-xml >"$dir/mime/packages/$APP_ID.xml"
for src in "$res"/icons/hicolor/*/apps; do
  size=$(basename "$(dirname "$src")")
  mkdir -p "$dir/icons/hicolor/$size/apps"
  for f in "$src"/cad.*; do
    cp "$f" "$dir/icons/hicolor/$size/apps/$APP_ID.${f##*.}"
  done
done
sed -e "s|@APP_NAME@|$APP_NAME|g" -e "s|@APP_ID@|$APP_ID|g" scripts/release/linux-install.sh >"$dir/install.sh"
chmod +x "$dir/install.sh"
grep -q -e '@APP_' -e '@MIME_' "$dir/install.sh" "$dir/$APP_ID.desktop" && fail "a name was left unfilled"

# owned by no one in particular: a tarball records the builder's account by name
refuse_home "$dir"
tar -C "$out" --owner=0 --group=0 --numeric-owner -czf "$tarball" "$APP_NAME"

# tried as a person gets it: unpacked and installed into a scratch home, run
# from there with the system's PATH alone, then removed
try="$out/linux-try"
rm -rf "$try"
mkdir -p "$try/home" "$try/unpacked"
tar -C "$try/unpacked" -xzf "$tarball"
as_person() {
  env -i HOME="$(cd "$try/home" && pwd)" PATH=/usr/local/bin:/usr/bin:/bin LANG="${LANG:-C.UTF-8}" "$@"
}
as_person "$try/unpacked/$APP_NAME/install.sh" >/dev/null
installed="$try/home/.local/lib/$APP_ID"
[ -x "$installed/$APP_ID" ] || fail "install.sh did not install the app"
[ -f "$try/home/.local/share/applications/$APP_ID.desktop" ] || fail "install.sh made no desktop file"
grep -q "^Exec=$(cd "$installed" && pwd)/$APP_ID %u$" "$try/home/.local/share/applications/$APP_ID.desktop" ||
  fail "the desktop file does not start the installed app"
# the person's own choice, which wins over what any other app's desktop file
# says it opens (the desktop database's cache alone answers xdg-mime's query too)
if command -v xdg-mime >/dev/null; then
  grep -q "^x-scheme-handler/$APP_ID=$APP_ID.desktop" "$try/home/.config/mimeapps.list" 2>/dev/null ||
    fail "$APP_ID:// links are not set to open the app (mimeapps.list)"
  [ "$(as_person xdg-mime query default "x-scheme-handler/$APP_ID")" = "$APP_ID.desktop" ] ||
    fail "$APP_ID:// links are not set to open the app"
  # and each file it opens, by its type
  types=0
  while read -r ext id format name; do
    [ "$(as_person xdg-mime query default "application/x-$APP_ID-$id")" = "$APP_ID.desktop" ] ||
      fail ".$ext files are not set to open the app"
    types=$((types + 1))
  done < <(scripts/release/file-types.sh)
  echo "linux.sh: $types file types open with the installed app" >&2
fi
[ -f "$try/home/.local/share/mime/packages/$APP_ID.xml" ] || fail "install.sh did not add the files' types"
# a part is a zip inside: a file manager (gio, as GNOME's and GTK's ask) reads
# it as a part by its name, as the types installed say
if command -v gio >/dev/null && command -v "$python" >/dev/null; then
  sample="$try/home/a part.$PART_EXT"
  "$python" -I -c 'import sys, zipfile; zipfile.ZipFile(sys.argv[1], "w").writestr("manifest.json", "{}")' "$sample"
  seen="$(as_person gio info -a standard::content-type "$sample" | sed -n 's/^ *standard::content-type: //p')"
  [ "$seen" = "application/x-$APP_ID-part" ] || fail "a .$PART_EXT file reads as $seen, not as a part"
  rm -f "$sample"
fi
# every OCCT library from the installed folder, nothing missing
missing="$(as_person ldd "$installed/$APP_ID-engine" | grep -E 'not found|libTK' | grep -v "$(cd "$installed" && pwd)/lib/" || true)"
[ -z "$missing" ] || fail "the engine finds these elsewhere or not at all: $missing"
ready="$( (as_person "$installed/$APP_ID-engine" </dev/null 2>/dev/null || true) | head -1)"
[ -n "$ready" ] || fail "the installed engine does not start"
echo "linux.sh: $ready" >&2
# Imbrex Link starts, and ends as its input closes
as_person "$installed/$PDM_ID-link" </dev/null >/dev/null 2>&1 || fail "the installed $LINK_NAME does not start"
as_person "$installed/$APP_ID" --help 2>&1 | grep -q '^usage:' || fail "the installed app does not answer --help"
as_person "$installed/install.sh" --uninstall >/dev/null
left="$(find "$try/home" -name "*$APP_ID*" | head -5)"
[ -z "$left" ] || fail "--uninstall left: $left"
if [ -f "$try/home/.config/mimeapps.list" ] && grep -q "$APP_ID" "$try/home/.config/mimeapps.list"; then
  fail "--uninstall left the link or a file type set to open the app"
fi
rm -rf "$try"
echo "$tarball"
