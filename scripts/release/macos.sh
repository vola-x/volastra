#!/usr/bin/env bash
# Builds the macOS release: the app, named as the user
# reads it (scripts/brand.sh: Volastra.app, its executable and icon too), for Apple
# Silicon with its engine and extensions inside, ad-hoc signed and zipped, in
# target/release-dist/. Usage: scripts/release/macos.sh [VERSION]: the version is
# Cargo.toml's, and one given must be it (scripts/release/version.sh)
#
#   $APP_NAME.app/Contents/
#     MacOS/$APP_NAME           the app (cargo build --release's cad)
#     MacOS/$APP_ID-engine      the app's engine (cargo's cad-engine),
#                               which the app finds beside itself
#                               (cad_kernel::EngineLocator::RELEASED)
#     MacOS/$PDM_ID-link        Imbrex Link's program (cargo's pdm-link, its
#                               name pdm_client::link::program()), which
#                               the app finds beside itself (pdm_link::program)
#     Frameworks/libTK*.dylib   the app's OCCT (occt/README.md), the libraries the
#                               engine links, found through its rpath
#     Resources/$APP_NAME.icns  brand/svg, by scripts/render-brand.sh
#     Resources/extensions/     extensions/, without their tests
#     Resources/NOTICES.txt     the open-source software in it, and its licences
#                               (notices.py; Settings › About › Show Licences)
#     Info.plist                its links' scheme ($APP_ID://), and the files it
#                               opens, each a type of its own (file-types.sh):
#                               the Finder opens a part, an assembly, a drawing,
#                               an algorithmic part, a template or an older .vola
#                               with it, as a file:// URL the app takes
#                               (cad-ui's pdm_join::opened)
#
# Imbrex Link's builds are signed with the release key:
# with CAD_LINK_SIGNING_KEY naming the key's secret half (made once with
# `pdm-link-sign keygen`, never kept in the repository),
# its public half is compiled into the app (CAD_LINK_KEY), and the link
# goes beside the zip as the build devices fetch: $PDM_ID-link-<its version>-
# macos-arm64.tar.gz and its .sig (pdm_client::link::url). Without it,
# nothing is signed and the app runs only its own Imbrex Link.
#
# The app finds the extensions there before the source tree
# (cad_extension::host::packaged_dir: Resources with extensions/ and
# NOTICES.txt). OCCT's libraries are copied from the OCCT the engine was
# linked against (`make occt`), the engine's rpath pointed at Frameworks.
# The extensions run on the computer's Python 3 (Flow says so when there
# is none).
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$here"
# Cargo.toml's, the version the app says (cad_brand::VERSION); one
# given must be it
version="$(scripts/release/version.sh "${1:-}")"
eval "$(scripts/brand.sh)"
. scripts/release/paths.sh
[ "$(uname -sm)" = "Darwin arm64" ] || { echo "macos.sh: builds on an Apple Silicon Mac" >&2; exit 1; }

out=target/release-dist
app="$out/$APP_NAME.app"
macos="$app/Contents/MacOS"
frameworks="$app/Contents/Frameworks"
res="$app/Contents/Resources"
zip="$out/$APP_NAME-$version-macos-arm64.zip"
engine="$macos/$APP_ID-engine"
link="$macos/$PDM_ID-link"

signing="${CAD_LINK_SIGNING_KEY:-}"
if [ -n "$signing" ]; then
  [ -f "$signing" ] || { echo "macos.sh: CAD_LINK_SIGNING_KEY ($signing) is not a file" >&2; exit 1; }
  cargo build --release -p pdm-link --bin pdm-link-sign
  CAD_LINK_KEY="$(target/release/pdm-link-sign public "$signing")"
  export CAD_LINK_KEY
else
  unset CAD_LINK_KEY
  echo "macos.sh: no CAD_LINK_SIGNING_KEY: $LINK_NAME is not signed, and this app runs only its own" >&2
fi
cargo build --release -p cad-app -p cad-engine -p pdm-link
rm -rf "$app" "$zip"
mkdir -p "$macos" "$frameworks" "$res"
# the executable, the icon and the identifier are the app's name too
# (cad-brand); cargo's binary keeps the code name
cp target/release/cad "$macos/$APP_NAME"
cp target/release/cad-engine "$engine"
cp "target/release/$PDM_ID-link" "$link"
# without the linker's table for debuggers, which names the builder's object files
# and Rust's own; the symbols stay, so a backtrace in the log still names its
# functions. Before they are signed, as it changes their bytes
strip -S "$macos/$APP_NAME" "$engine" "$link" 2>/dev/null
cp crates/cad-app/resources/macos/Cad.icns "$res/$APP_NAME.icns"
# the files it opens (file-types.sh): each a type the app declares and owns,
# so the Finder opens them with it
file_types="$(scripts/release/file-types.sh macos)"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$APP_NAME</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleLocalizations</key>
  <array><string>en</string><string>de</string><string>fr</string><string>it</string></array>
  <key>CFBundleDisplayName</key><string>$APP_NAME</string>
  <key>CFBundleIdentifier</key><string>org.$APP_ID.$APP_NAME</string>
  <key>CFBundleExecutable</key><string>$APP_NAME</string>
  <key>CFBundleIconFile</key><string>$APP_NAME</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSLocalNetworkUsageDescription</key><string>$APP_NAME syncs your files with $PDM_NAME servers on your network.</string>
  <key>CFBundleURLTypes</key>
  <array>
    <dict>
      <key>CFBundleURLName</key><string>org.$APP_ID.$APP_NAME</string>
      <key>CFBundleURLSchemes</key><array><string>$APP_ID</string></array>
    </dict>
  </array>
$file_types
</dict>
</plist>
PLIST
plutil -lint -s "$app/Contents/Info.plist" || { echo "macos.sh: the Info.plist written is not a property list" >&2; exit 1; }

# OCCT: every @rpath library the engine needs, and each one's own, from the
# folder the engine's rpath names (the OCCT it was linked against)
occt_lib="$(otool -l "$engine" | awk '/LC_RPATH/ { f = 1 } f && $1 == "path" { print $2; exit }')"
[ -d "$occt_lib" ] || { echo "macos.sh: the engine's OCCT ($occt_lib) is not there: make occt" >&2; exit 1; }
needs() { otool -L "$1" | tail -n +2 | awk '$1 ~ /^@rpath\// { sub(/^@rpath\//, "", $1); print $1 }'; }
todo=("$engine")
while [ ${#todo[@]} -gt 0 ]; do
  f="${todo[0]}"
  todo=("${todo[@]:1}")
  for lib in $(needs "$f"); do
    [ -e "$frameworks/$lib" ] && continue
    [ -e "$occt_lib/$lib" ] || { echo "macos.sh: $lib, which $f needs, is not in $occt_lib" >&2; exit 1; }
    cp -L "$occt_lib/$lib" "$frameworks/$lib"
    chmod u+w "$frameworks/$lib"
    todo+=("$frameworks/$lib")
  done
done
# the engine finds them in Frameworks, never in the folder it was built against
install_name_tool -delete_rpath "$occt_lib" "$engine"
install_name_tool -add_rpath "@executable_path/../Frameworks" "$engine"
for lib in "$frameworks"/*.dylib; do
  codesign --force --sign - "$lib"
done
codesign --force --sign - "$engine"
codesign --force --sign - "$link"
# signed as it runs: after codesign, which changes its bytes
if [ -n "$signing" ]; then
  link_version="$(target/release/pdm-link-sign version)"
  build="$out/$PDM_ID-link-$link_version-macos-arm64"
  rm -rf "$build.tar.gz" "$build.sig" "$out/link-build"
  mkdir -p "$out/link-build"
  cp "$link" "$out/link-build/$PDM_ID-link"
  target/release/pdm-link-sign sign "$signing" "$link_version" "$out/link-build/$PDM_ID-link" >/dev/null
  target/release/pdm-link-sign check "$CAD_LINK_KEY" "$link_version" "$out/link-build/$PDM_ID-link" >/dev/null
  mv "$out/link-build/$PDM_ID-link.sig" "$build.sig"
  tar -C "$out/link-build" -czf "$build.tar.gz" "$PDM_ID-link"
  rm -rf "$out/link-build"
  echo "macos.sh: $build.tar.gz and $build.sig ($LINK_NAME v$link_version, signed)" >&2
fi
# the engine starts and answers from where it is: its ready line, then gone
# as its input closes
# (how it exits, SIGPIPE included, does not matter under pipefail)
ready="$( ("$engine" < /dev/null 2>/dev/null || true) | head -1 )"
[ -n "$ready" ] || { echo "macos.sh: the engine does not start from the bundle" >&2; exit 1; }
echo "macos.sh: $ready" >&2

rsync -a --exclude __pycache__ --exclude tests --exclude visual extensions/ "$res/extensions/"
# what open-source software it carries, under which licences, with their
# texts: Settings › About › Show Licences opens it
python3 -I scripts/release/notices.py "$res/NOTICES.txt" "$version" "$frameworks" >/dev/null

refuse_home "$app"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
ditto -c -k --keepParent "$app" "$zip"
echo "$zip"
