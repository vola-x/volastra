#!/usr/bin/env bash
# Builds the app's release on this Mac into target/release-dist/
# (scripts/release/README.md).
#
# The version is Cargo.toml's [workspace.package] version, the one the app says
# (cad_brand::VERSION): raise it there and commit to
# release another. A version given (scripts/release.sh 0.0.6) must
# be it (scripts/release/version.sh).
#
# macOS (Apple Silicon) alone: Linux's and Windows' are built on their own
# systems, by linux.sh and windows.sh, and publish.py puts the three on GitHub.
#
# With CAD_LINK_SIGNING_KEY (scripts/release/macos.sh), Imbrex Link's
# signed build is made too.
set -euo pipefail
cd "$(dirname "$0")/.."
version="$(scripts/release/version.sh "${1:-}")"
eval "$(scripts/brand.sh)"
ls -lh "$(scripts/release/macos.sh "$version" | tail -1)"
if [ -n "${CAD_LINK_SIGNING_KEY:-}" ]; then
  link="target/release-dist/$PDM_ID-link-$(target/release/pdm-link-sign version)-macos-arm64"
  ls -lh "$link.tar.gz" "$link.sig"
fi
