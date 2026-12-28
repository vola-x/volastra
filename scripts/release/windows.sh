#!/usr/bin/env bash
# Builds the Windows release: one installer a person runs,
# ${APP_NAME}_<VERSION>_Win_x86-64.exe (an Arm64 build would be _Win_Arm64), in target/release-dist/. It installs the
# app, named as the user reads it (scripts/brand.sh), with its engine and
# extensions beside it, for that person's account alone: no administrator, a
# Start menu and a desktop shortcut, uninstalled from Settings › Apps
# (windows.iss). Built on a Windows PC in Git Bash, with what `make occt` needs
# there (occt/README.md: Visual Studio's C++ tools), OCCT built, and Inno Setup 6
# (`winget install JRSoftware.InnoSetup`). Usage: scripts/release/windows.sh
# [VERSION]: the version is Cargo.toml's, and one given must be it
# (scripts/release/version.sh)
#
# What it installs, laid out first in target/release-dist/$APP_NAME/:
#
#     $APP_NAME.exe             the app (cargo build --release's cad), its
#                               icon inside (cad-app's build.rs)
#     $APP_ID-engine.exe        the app's engine (cargo's cad-engine),
#                               which the app finds beside
#                               itself (cad_kernel::EngineLocator::RELEASED)
#     $APP_ID-cli.exe           the command line as a console program (cargo's
#                               cad-cli), which the Terminal copies onto
#                               its PATH as $APP_ID.exe
#     $PDM_ID-link.exe          Imbrex Link's program (cargo's pdm-link, its
#                               name pdm_client::link::program()), which
#                               the app finds beside itself (pdm_link::program)
#     TK*.dll                   the app's OCCT (occt/README.md), the DLLs the
#                               engine needs: Windows has no rpath, and a program
#                               finds a DLL in its own folder first
#     VCRUNTIME140.dll, ...     the Visual C++ runtime the programs and OCCT link,
#                               from Visual Studio's redistributable files, so a
#                               PC without Microsoft's Visual C++ Redistributable
#                               runs it
#     extensions/               extensions/, without their tests
#     NOTICES.txt               the open-source software in it, and its licences
#                               (notices.py; Settings › About › Show Licences)
#
# The app takes the folder as packaged (cad_kernel::packaged_dir:
# extensions/ and NOTICES.txt beside its program) and runs only the engine
# beside it. Which DLLs go in is read from what each program imports (dumpbin),
# and each DLL brought in is read in turn, as macos.sh reads otool's: the Visual
# C++ runtime's from Visual Studio's redistributable folder, OCCT's from beside
# what cargo built (cad-occt's build copies them there from the OCCT it
# links), any other Windows' own. Never "is it in System32": with Visual Studio
# installed the Visual C++ runtime is there too, and on a tester's PC it may not
# be.
#
# The installer is then tried as a person gets it: installed silently into a
# scratch folder (no shortcuts), and run from there with nothing on PATH but
# Windows, the engine says it is ready, Imbrex Link starts and ends, the app
# starts and answers --help, and its links and the files it opens
# (file-types.sh) open it as Windows reads them (HKEY_CLASSES_ROOT); then
# uninstalled, none of them left. Where the app is installed
# on this PC already, trying the installer would take that install's place in
# Settings › Apps, so the folder laid out is tried that way instead, and the
# script says so.
#
# Imbrex Link's builds are signed as macos.sh signs them: with
# CAD_LINK_SIGNING_KEY naming the release key's secret half, its public
# half is compiled into the app (CAD_LINK_KEY), and the link goes beside
# the installer as the build devices fetch: $PDM_ID-link-<its version>-windows-
# x86_64.tar.gz and its .sig (pdm_client::link::url). Without it, nothing is
# signed and the app runs only its own Imbrex Link.
#
# PYTHON names the Python 3 the notices are written with (python3 unless set),
# ISCC Inno Setup's compiler (else where winget or its own installer puts it).
# The extensions run on the PC's Python 3 (Flow says so when there is none).
# Nothing is signed for Windows (no Authenticode certificate yet): SmartScreen
# asks on the first run.
set -euo pipefail
here="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$here"
# Cargo.toml's, the version the app says (cad_brand::VERSION); one
# given must be it
version="$(scripts/release/version.sh "${1:-}")"
eval "$(scripts/brand.sh)"
. scripts/release/paths.sh
fail() { echo "windows.sh: $*" >&2; exit 1; }
case "$(uname -s)" in
  MINGW64_NT* | MSYS_NT*) ;;
  *) fail "builds on a Windows PC, in Git Bash" ;;
esac
# the installer's name for the PC's kind, and Inno Setup's
case "$(uname -m)" in
  x86_64) arch=x86-64 inno=x64compatible ;;
  *) fail "builds on an x86_64 PC (an Arm64 build is not made yet)" ;;
esac
python="${PYTHON:-python3}"
windows="$(cygpath -u "${SYSTEMROOT:-C:\\Windows}")"
system32="$windows/System32"
programs86="$(cygpath -u "$(printenv 'ProgramFiles(x86)' || echo 'C:\Program Files (x86)')")"

out=target/release-dist
name="${APP_NAME}_${version}_Win_$arch"
setup="$out/$name.exe"
dir="$out/$APP_NAME"
app="$dir/$APP_NAME.exe"
engine="$dir/$APP_ID-engine.exe"
link="$dir/$PDM_ID-link.exe"
cli="$dir/$APP_ID-cli.exe"
# the installer's file version: the version's numbers alone, as Windows wants
file_version="$(printf '%s' "$version" | grep -oE '^[0-9]+(\.[0-9]+){0,3}' || true)"
[ -n "$file_version" ] || fail "VERSION ($version) does not start with numbers, as 0.1.0-alpha.1 does"
# Windows' key for an install by windows.iss's AppId, and for its links
installed_key='HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{6A690693-C51C-49A6-AB56-C308167DBBC7}_is1'
links_key='HKCU\Software\Classes\'"$APP_ID"'\shell\open\command'

# Inno Setup's compiler: winget's install is the user's, its own installer's
# Program Files'
iscc="${ISCC:-}"
if [ -z "$iscc" ]; then
  for c in "$(cygpath -u "${LOCALAPPDATA:-}")/Programs/Inno Setup 6/ISCC.exe" "$programs86/Inno Setup 6/ISCC.exe"; do
    [ -f "$c" ] && { iscc="$c"; break; }
  done
fi
[ -n "$iscc" ] && [ -f "$iscc" ] || fail "no Inno Setup 6: winget install JRSoftware.InnoSetup"

# Visual Studio's C++ tools: dumpbin, and the Visual C++ runtime's
# redistributable DLLs (the newest version folder: its number is the
# redistributable's, not the compiler's). vswhere answers with CRLF.
vswhere="$programs86/Microsoft Visual Studio/Installer/vswhere.exe"
[ -f "$vswhere" ] || fail "no Visual Studio here ($vswhere): occt/README.md"
vs="$("$vswhere" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 \
  -property installationPath | tr -d '\r')"
[ -n "$vs" ] || fail "no Visual Studio with its C++ tools: occt/README.md"
vs="$(cygpath -u "$vs")"
dumpbin="$("$vswhere" -latest -products '*' -find 'VC/Tools/MSVC/**/bin/Hostx64/x64/dumpbin.exe' |
  tr -d '\r' | sort -V | tail -1)"
[ -n "$dumpbin" ] || fail "no dumpbin in $vs's C++ tools"
dumpbin="$(cygpath -u "$dumpbin")"
crt="$(ls -d "$vs"/VC/Redist/MSVC/[0-9]*/x64/Microsoft.VC*.CRT 2>/dev/null | sort -V | tail -1)"
[ -n "$crt" ] || fail "no Visual C++ runtime in $vs/VC/Redist/MSVC: Visual Studio's C++ tools install it"

signing="${CAD_LINK_SIGNING_KEY:-}"
if [ -n "$signing" ]; then
  [ -f "$signing" ] || fail "CAD_LINK_SIGNING_KEY ($signing) is not a file"
  cargo build --release -p pdm-link --bin pdm-link-sign
  CAD_LINK_KEY="$(target/release/pdm-link-sign.exe public "$signing")"
  export CAD_LINK_KEY
else
  unset CAD_LINK_KEY
  echo "windows.sh: no CAD_LINK_SIGNING_KEY: $LINK_NAME is not signed, and this app runs only its own" >&2
fi
cargo build --release -p cad-app -p cad-engine -p pdm-link
rm -rf "$dir" "$setup"
mkdir -p "$dir"
# the executables are the app's name too (cad-brand); cargo's keep the
# code name
cp target/release/cad.exe "$app"
cp target/release/cad-engine.exe "$engine"
cp "target/release/$PDM_ID-link.exe" "$link"
cp target/release/cad-cli.exe "$cli"

# The DLLs a program or DLL imports, delay-loaded ones too, as dumpbin names
# them. `-dependents`, not `/dependents`: Git Bash takes an argument starting
# with / for a path and rewrites it.
imports() {
  "$dumpbin" -nologo -dependents "$(cygpath -w "$1")" | tr -d '\r' |
    awk '/following (delay load )?dependencies/ { f = 1; next }
         f && /^ +[^ ]+\.[dD][lL][lL]$/ { print $1 }
         /Summary/ { exit }'
}
shopt -s nocasematch
todo=("$app" "$engine" "$link" "$cli")
while [ ${#todo[@]} -gt 0 ]; do
  f="${todo[0]}"
  todo=("${todo[@]:1}")
  for lib in $(imports "$f"); do
    case "$lib" in
      *140d.dll | *140d_*.dll | ucrtbased.dll) fail "${f##*/} links a debug runtime, $lib: build in release" ;;
      api-ms-* | ext-ms-*) continue ;; # Windows' API sets, never files
    esac
    [ -e "$dir/$lib" ] && continue # Windows' files are found whatever their case
    if [ -e "$crt/$lib" ]; then
      cp "$crt/$lib" "$dir/$lib"
    elif [ -e "target/release/$lib" ]; then
      cp "target/release/$lib" "$dir/$lib"
    elif [ -e "$system32/$lib" ]; then
      continue # Windows' own
    else
      fail "$lib, which ${f##*/} needs, is neither OCCT's (target/release), the Visual C++ runtime's ($crt) nor Windows'"
    fi
    todo+=("$dir/$lib")
  done
done
shopt -u nocasematch

# signed as it ships
if [ -n "$signing" ]; then
  link_version="$(target/release/pdm-link-sign.exe version)"
  build="$out/$PDM_ID-link-$link_version-windows-x86_64"
  rm -rf "$build.tar.gz" "$build.sig" "$out/link-build"
  mkdir -p "$out/link-build"
  cp "$link" "$out/link-build/$PDM_ID-link.exe"
  target/release/pdm-link-sign.exe sign "$signing" "$link_version" "$out/link-build/$PDM_ID-link.exe" >/dev/null
  target/release/pdm-link-sign.exe check "$CAD_LINK_KEY" "$link_version" "$out/link-build/$PDM_ID-link.exe" >/dev/null
  mv "$out/link-build/$PDM_ID-link.exe.sig" "$build.sig"
  tar -C "$out/link-build" -czf "$build.tar.gz" "$PDM_ID-link.exe"
  rm -rf "$out/link-build"
  echo "windows.sh: $build.tar.gz and $build.sig ($LINK_NAME v$link_version, signed)" >&2
fi

# extensions/ without what only their tests use (Git Bash has no rsync)
mkdir -p "$dir/extensions"
tar -C extensions --exclude __pycache__ --exclude tests --exclude visual -cf - . |
  tar -C "$dir/extensions" -xf -
# what open-source software it carries, under which licences, with their
# texts: Settings › About › Show Licences opens it
"$python" -I scripts/release/notices.py "$dir/NOTICES.txt" "$version" "$dir" >/dev/null
refuse_home "$dir"

# the installer (windows.iss), with the files it opens as its [Registry]
# lines (file-types.sh). ISCC's switches start with /, which Git Bash
# would rewrite as paths: none is rewritten, and the paths go as Windows'.
w() { cygpath -w "$here/$1"; }
file_types="$out/$name-file-types.iss"
scripts/release/file-types.sh windows >"$file_types"
MSYS2_ARG_CONV_EXCL='*' "$iscc" /Q \
  "/DAppName=$APP_NAME" "/DAppExe=$APP_NAME.exe" "/DScheme=$APP_ID" "/DAppVersion=$version" \
  "/DFileVersion=$file_version" "/DArch=$inno" "/DSource=$(w "$dir")" \
  "/DIcon=$(w crates/cad-app/resources/windows/cad.ico)" \
  "/DFileTypes=$(w "$file_types")" \
  "/DOutputDir=$(w "$out")" "/DOutputBase=$name" \
  "$(w scripts/release/windows.iss)" >&2
rm -f "$file_types"
[ -f "$setup" ] || fail "Inno Setup made no $setup"

# What a person gets, tried from another folder with nothing on PATH but
# Windows, so each DLL is found beside the programs or in Windows: the engine's
# ready line, then gone as its input closes; Imbrex Link ends as its input
# closes; the app answers --help without opening a window, and the command
# line its help. (How the engine
# exits does not matter under pipefail.)
tried() {
  local at="$1" bare="$system32:$windows" ready
  ready="$( (cd "$check" && PATH="$bare" "$at/$APP_ID-engine.exe" </dev/null 2>/dev/null || true) | head -1)"
  [ -n "$ready" ] || fail "the engine does not start from $2"
  echo "windows.sh: $ready, from $2" >&2
  (cd "$check" && PATH="$bare" "$at/$PDM_ID-link.exe" </dev/null >/dev/null 2>&1) ||
    fail "$LINK_NAME does not start from $2"
  (cd "$check" && PATH="$bare" "$at/$APP_NAME.exe" --help >/dev/null 2>&1) ||
    fail "$APP_NAME.exe does not start from $2"
  (cd "$check" && PATH="$bare" "$at/$APP_ID-cli.exe" help >/dev/null 2>&1) ||
    fail "$APP_ID-cli.exe does not start from $2"
}
check="$(mktemp -d)"
trap 'rm -rf "$check"' EXIT
if reg query "$installed_key" >/dev/null 2>&1; then
  echo "windows.sh: $APP_NAME is installed on this PC: the installer is not tried (it would take that install's place); the folder it installs is" >&2
  cp -r "$dir" "$check/copy"
  tried "$check/copy" "a copy of the folder it installs"
else
  # Inno's uninstaller runs again from a copy of itself and returns at once:
  # done once Windows no longer lists the install
  uninstall() {
    [ -f "$check/installed/unins000.exe" ] || return 0
    MSYS2_ARG_CONV_EXCL='*' "$check/installed/unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART || true
    for _ in $(seq 60); do
      reg query "$installed_key" >/dev/null 2>&1 || return 0
      sleep 1
    done
    echo "windows.sh: the trial install's uninstaller did not finish: uninstall $APP_NAME from Settings › Apps" >&2
  }
  trap 'uninstall; rm -rf "$check"' EXIT
  MSYS2_ARG_CONV_EXCL='*' "$setup" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SHORTCUTS=no \
    "/DIR=$(cygpath -w "$check/installed")" || fail "the installer failed"
  [ -f "$check/installed/$APP_NAME.exe" ] || fail "the installer put no $APP_NAME.exe where it was told"
  tried "$check/installed" "the installed folder"
  # its links start the app installed, with the link
  opens="$(cygpath -w "$check/installed/$APP_NAME.exe")\" \"%1\""
  reg query "$links_key" //ve 2>/dev/null | tr -d '\r' | grep -q -i -F "$opens" ||
    fail "the installer did not register $APP_ID:// links to $APP_NAME.exe"
  # each file it opens starts it too, with the file's path, as Windows reads
  # the extension (HKEY_CLASSES_ROOT: this account's classes over the PC's)
  types="$(scripts/release/file-types.sh | cut -d' ' -f1,2)"
  while read -r ext id; do
    reg query 'HKCR\.'"$ext" //ve 2>/dev/null | tr -d '\r' | grep -q -F "$APP_NAME.$id" ||
      fail "the installer did not make $APP_NAME.$id .$ext files' type"
    reg query 'HKCR\'"$APP_NAME.$id"'\shell\open\command' //ve 2>/dev/null | tr -d '\r' | grep -q -i -F "$opens" ||
      fail "the installer did not register .$ext files to open with $APP_NAME.exe"
  done <<<"$types"
  echo "windows.sh: $(wc -l <<<"$types") file types open with the installed $APP_NAME.exe" >&2
  uninstall
  ! reg query "$links_key" >/dev/null 2>&1 || fail "the uninstall left $APP_ID:// links registered"
  while read -r ext id; do
    ! reg query 'HKCU\Software\Classes\.'"$ext" >/dev/null 2>&1 || fail "the uninstall left .$ext registered"
    ! reg query 'HKCU\Software\Classes\'"$APP_NAME.$id" >/dev/null 2>&1 || fail "the uninstall left $APP_NAME.$id registered"
  done <<<"$types"
  trap 'rm -rf "$check"' EXIT
fi
echo "windows.sh: $(ls "$dir" | grep -c -i '\.dll$') DLLs beside the programs" >&2
echo "$setup"
