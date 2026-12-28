#!/usr/bin/env bash
# Builds the app's releases on this Mac and, with --upload, publishes them
# as a pre-release of the GitHub repository CAD_RELEASE_REPO names
# (scripts/release/README.md).
#
#   scripts/release.sh            build into target/release-dist/
#   scripts/release.sh --upload   build, then gh release create vVERSION
#
# VERSION is Cargo.toml's [workspace.package] version, the one the app says
# (cad_brand::VERSION): raise it there and commit to
# release another. A version given (scripts/release.sh 0.0.6 [--upload]) must
# be it (scripts/release/version.sh).
#
# Built now: macOS (Apple Silicon). Windows' installer is built on a Windows PC
# by scripts/release/windows.sh and is not uploaded from here
# yet; Linux joins when its build is made here.
#
# With CAD_LINK_SIGNING_KEY (scripts/release/macos.sh), Imbrex Link's
# signed build goes up too, as a release of its own per Imbrex Link version
# (link-vVERSION), which devices fetch from (pdm_client::link::url).
# One already there is left as it is: devices may keep it.
set -euo pipefail
given="" upload=""
for a in "$@"; do
  case "$a" in
    --upload) upload=--upload ;;
    -*) echo "usage: scripts/release.sh [VERSION] [--upload]" >&2; exit 1 ;;
    *) given="$a" ;;
  esac
done
here="$(cd "$(dirname "$0")/.." && pwd)"
cd "$here"
version="$(scripts/release/version.sh "$given")"
eval "$(scripts/brand.sh)"
repo="${CAD_RELEASE_REPO:-}"

if [ "$upload" = --upload ]; then
  [ -n "$repo" ] || { echo "release: say where to: CAD_RELEASE_REPO=<owner>/<repository>" >&2; exit 1; }
  # the release names the commit it was built from, so that commit must be
  # what is built and must be on GitHub
  if [ -n "$(git status --porcelain --untracked-files=no)" ]; then
    echo "release: uncommitted changes; commit them first" >&2; exit 1
  fi
  git fetch -q origin
  if [ -z "$(git branch -r --contains HEAD)" ]; then
    echo "release: $(git rev-parse --short HEAD) is not pushed; push it first" >&2; exit 1
  fi
  if gh release view "v$version" --repo "$repo" >/dev/null 2>&1; then
    echo "release: v$version is on $repo already" >&2; exit 1
  fi
fi

out=target/release-dist
files=("$(scripts/release/macos.sh "$version" | tail -1)")
(cd "$out" && shasum -a 256 "${files[@]##*/}" > "$APP_NAME-$version-SHA256SUMS.txt")
files+=("$out/$APP_NAME-$version-SHA256SUMS.txt")
ls -lh "${files[@]}"
link=()
if [ -n "${CAD_LINK_SIGNING_KEY:-}" ]; then
  link_version="$(target/release/pdm-link-sign version)"
  link=("$out/$PDM_ID-link-$link_version-macos-arm64.tar.gz" "$out/$PDM_ID-link-$link_version-macos-arm64.sig")
  ls -lh "${link[@]}"
fi

[ "$upload" = --upload ] || exit 0
notes="$(mktemp)"
trap 'rm -f "$notes"' EXIT
cat > "$notes" <<NOTES
*$MOTTO*

$APP_NAME $version, built from $(git rev-parse --short HEAD). A preview for friends: not signed yet.

**macOS** (Apple Silicon, macOS 11 or later): unzip, move $APP_NAME to Applications, open it. macOS refuses the first time; open System Settings › Privacy & Security, scroll to "$APP_NAME was blocked", click Open Anyway, and confirm. It opens normally after that.

Everything $APP_NAME needs to model is inside the app. $PDM_NAME's Set Up on This Computer needs Docker Desktop or Rancher Desktop, and Flow needs Python 3 and OpenFOAM, for now.

$APP_NAME is built on open-source software, each piece used under its licence: Open CASCADE Technology under the LGPL with Open CASCADE's exception, code ported from FreeCAD under the LGPL, and the others Settings › About › Show Licences lists ($APP_NAME.app/Contents/Resources/NOTICES.txt), with their texts and where their source is.
NOTES
gh release create "v$version" "${files[@]}" --repo "$repo" --prerelease \
  --target "$(git rev-parse HEAD)" --title "$APP_NAME $version" --notes-file "$notes"
if [ ${#link[@]} -gt 0 ]; then
  if gh release view "link-v$link_version" --repo "$repo" >/dev/null 2>&1; then
    echo "release: link-v$link_version is on $repo already: left as it is" >&2
  else
    gh release create "link-v$link_version" "${link[@]}" --repo "$repo" --prerelease \
      --target "$(git rev-parse HEAD)" --title "$LINK_NAME $link_version" \
      --notes "$LINK_NAME $link_version for $APP_NAME on macOS (Apple Silicon), signed with the release key."
  fi
fi
