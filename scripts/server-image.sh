#!/bin/sh
# The server's image: the server built for Linux in
# Docker, from a workspace of only the crates it needs (so nothing of the
# app, gpui-ce among it, is fetched), on an empty base. Its crates come
# from this computer's cargo cache: the build fetches only its base images.
#
#   scripts/server-image.sh                      this machine's architecture, into Docker here
#   PLATFORMS=linux/amd64 scripts/server-image.sh   a Droplet's (emulated on Apple silicon: slow)
#   PLATFORMS=linux/amd64,linux/arm64 PUSH=1 scripts/server-image.sh
#                                                both, published (docker login ghcr.io first)
#
# CONTEXT=1 makes the build's workspace in target/server-image and stops.
# IMAGE defaults to the server's program name, a local image, and VERSION to the
# commit. With PUSH=1 they are the name and version the app fetches
# (cad_brand::server_image), and the tree must be committed: whoever has the image
# can ask for its source. The image is tagged IMAGE:VERSION, and the server
# inside knows it, for the .env `init` writes.
set -eu
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
eval "$(scripts/brand.sh)"
program="$PDM_ID-server"
# the commit, marked -dirty where the tree has changes not committed
if [ -n "${PUSH:-}" ]; then
  [ -z "$(git status --porcelain --untracked-files=no)" ] ||
    { echo "server-image: uncommitted changes; commit them before publishing" >&2; exit 1; }
  version="${VERSION:-$SERVER_VERSION}"
  image="${IMAGE:-$REGISTRY/$program}"
else
  version="${VERSION:-$(git describe --always --dirty --abbrev=8 --exclude '*')}"
  image="${IMAGE:-$program}"
fi
platforms="${PLATFORMS:-linux/$(uname -m | sed 's/x86_64/amd64/; s/aarch64/arm64/')}"
ctx="$root/target/server-image"

# the crates the server needs, and a workspace of them alone: the root's
# package settings, dependency table and release profile, its lockfile
# pared to them as cargo builds
crates="crates/cad-brand crates/pdm-protocol imbrex/server imbrex/testing"
rm -rf "$ctx"
mkdir -p "$ctx/crates" "$ctx/imbrex"
for c in $crates; do
  rsync -a --exclude target "$c" "$ctx/${c%/*}/"
done
{
  printf '[workspace]\nresolver = "3"\nmembers = [\n'
  for c in $crates; do
    printf '  "%s",\n' "$c"
  done
  printf ']\n\n'
  awk '
    /^\[/ { keep = ($0 == "[workspace.package]" || $0 == "[workspace.dependencies]" || $0 == "[profile.release]") }
    keep
  ' Cargo.toml
} > "$ctx/Cargo.toml"
cp Cargo.lock "$ctx/Cargo.lock"
cp scripts/server-image/Dockerfile "$ctx/Dockerfile"
# its crates copied from this computer's cargo cache, so the build fetches
# nothing but its base images (cargo vendor --offline also pares the
# lockfile to these crates)
(cd "$ctx" && cargo vendor --offline --quiet vendor >/dev/null)
# dated now: cargo dates every vendored file alike, and Docker sends again only
# a file whose size or date changed, so it kept 1.2.2's manifest for 1.2.3's
find "$ctx/vendor" -type f -exec touch {} +
mkdir -p "$ctx/.cargo"
printf '[source.crates-io]\nreplace-with = "vendored-sources"\n\n[source.vendored-sources]\ndirectory = "vendor"\n' \
  > "$ctx/.cargo/config.toml"
# the open-source software in the server and its licences, in the image too
python3 -I scripts/release/notices.py --server "$ctx" "$ctx/NOTICES.txt" "$version" >/dev/null
# CONTEXT=1: the workspace alone, to look at, no image
[ -z "${CONTEXT:-}" ] || { echo "$ctx"; exit 0; }

case "$platforms" in
  *,*) out="${PUSH:+--push}"
       [ -n "$out" ] || { echo "server-image: several platforms go to a registry: PUSH=1" >&2; exit 1; } ;;
  *)   if [ -n "${PUSH:-}" ]; then out=--push; else out=--load; fi ;;
esac
# GitHub links a package to its repository by the index's annotation; the labels
# in the Dockerfile are each platform's
link=""
case "$platforms" in *,*) link="--annotation index:org.opencontainers.image.source=$SOURCE" ;; esac
# no provenance: it would record the builder's own folders and remotes
docker buildx build "$ctx" \
  --provenance=false \
  --platform "$platforms" \
  --build-arg PROGRAM="$program" \
  --build-arg IMAGE="$image:$version" \
  --build-arg VERSION="$version" \
  --build-arg SOURCE="$SOURCE" \
  --tag "$image:$version" \
  $link $out
echo "$image:$version"
