#!/bin/sh
# The release's version: the root Cargo.toml's
# [workspace.package] version, the one the app says in every build
# (cad_brand::VERSION), so the installer's name and what the app says
# never differ. Prints it. A version given must be it: to release another,
# raise it in Cargo.toml first.
#
#   version="$(scripts/release/version.sh "${1:-}")"
set -eu
here="$(cd "$(dirname "$0")/../.." && pwd)"
eval "$("$here/scripts/brand.sh")"
given="${1:-}"
if [ -n "$given" ] && [ "$given" != "$APP_VERSION" ]; then
  echo "release: Cargo.toml says $APP_VERSION, not $given. Set version = \"$given\" under [workspace.package] in Cargo.toml and commit it, so $APP_NAME says the version it is released as." >&2
  exit 1
fi
printf '%s\n' "$APP_VERSION"
