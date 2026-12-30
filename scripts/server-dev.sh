#!/bin/sh
# The server's install on this computer, for trying it before a
# cloud: the same compose.yaml and .env the image prints for one Droplet,
# the files in Garage beside the server (--local-store), run with an
# override that puts Caddy on this computer's loopback on ports of its own
# and names the project apart, so its volumes and containers never touch
# another install.
#
#   scripts/server-dev.sh up       build the image, write the files, start
#   scripts/server-dev.sh setup    the organisation and its first admin, once
#   scripts/server-dev.sh logs     what the server says
#   scripts/server-dev.sh down     stop, keeping its data
#   scripts/server-dev.sh reset    stop and delete its data and files
#
# The app signs in at http://localhost:8091 (plain http, allowed to this
# computer), through Caddy as on a server. With IMBREX_ADDRESS set to
# https://localhost:8491 in its .env, Caddy serves TLS from its own
# authority, which the app does not trust: try that with curl -k.
#
# IMAGE=<name:tag> uses an image built already instead of building one.
set -eu
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
eval "$(scripts/brand.sh)"
up=$(printf '%s' "$PDM_ID" | tr '[:lower:]' '[:upper:]')
dir="$root/target/server-dev"
project="$PDM_ID-dev"
http_port=8091
https_port=8491

compose() {
  docker compose --project-directory "$dir" -f "$dir/compose.yaml" -f "$dir/compose.dev.yaml" "$@"
}

write_files() {
  image="$1"
  mkdir -p "$dir"
  docker run --rm "$image" compose --local-store > "$dir/compose.yaml"
  # the .env is made once: its passwords and keys are the volumes'
  if [ ! -f "$dir/.env" ]; then
    docker run --rm "$image" init --address "http://localhost:$http_port" --local-store > "$dir/.env"
  elif ! grep -q "^${up}_STORE_ADMIN_TOKEN=" "$dir/.env"; then
    echo "server-dev: its .env was made for the S3 server it had before Garage:" >&2
    echo "  scripts/server-dev.sh reset, then up" >&2
    exit 1
  fi
  # the image to run follows the one just built
  sed -i.bak -e "s|^${up}_IMAGE=.*|${up}_IMAGE=$image|" "$dir/.env"
  rm -f "$dir/.env.bak"
  cat > "$dir/compose.dev.yaml" <<EOF
# This computer's install (scripts/server-dev.sh): over compose.yaml,
# Caddy on the loopback on ports of its own (localhost's certificate its
# own authority's), and a project name of its own.
name: $project
services:
  caddy:
    ports: !override
      - "127.0.0.1:$http_port:$http_port"
      - "127.0.0.1:$https_port:$https_port"
  server:
    environment:
      RUST_LOG: info
EOF
}

case "${1:-up}" in
  up)
    if [ -n "${IMAGE:-}" ]; then
      image="$IMAGE"
    else
      built=$(scripts/server-image.sh) || exit 1
      image=$(printf '%s\n' "$built" | tail -n 1)
    fi
    write_files "$image"
    compose up -d
    echo "$PDM_NAME at http://localhost:$http_port ($image)"
    echo "the first admin, once: scripts/server-dev.sh setup"
    ;;
  setup)
    compose exec server "$PDM_ID-server" setup
    ;;
  logs)
    compose logs -f server
    ;;
  down)
    compose down
    ;;
  reset)
    compose down -v
    rm -rf "$dir"
    ;;
  *)
    echo "server-dev: up, setup, logs, down or reset" >&2
    exit 1
    ;;
esac
