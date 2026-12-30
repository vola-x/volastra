#!/bin/sh
# The products' names where a user reads them, for the scripts: read from their one place, crates/cad-brand/src/lib.rs,
# whose macros `app!`, `pdm!`, `app_id!` and `pdm_id!` hold them. The app and
# the PDM stay the code names (the executables cargo builds, ids in code).
#
#   eval "$(scripts/brand.sh)"    sets APP_NAME and PDM_NAME (the CAD's and the
#                                 PDM's), APP_ID and PDM_ID (the same, lower case),
#                                 LINK_NAME (the part of the CAD that connects to
#                                 a PDM server), MOTTO, SOURCE (where the source
#                                 is published), REGISTRY and SERVER_VERSION
#                                 (the PDM's server's image), APP_VERSION (the
#                                 app's version: the root Cargo.toml's
#                                 [workspace.package] version),
#                                 the documents' extensions PART_EXT,
#                                 ASSEMBLY_EXT, DRAWING_EXT and ALGO_EXT, and the
#                                 other files' it opens: STORE_EXT (Imbrex's store's,
#                                 and every document's before), ENTITY_TEMPLATE_EXT
#                                 and TEMPLATE_EXT (a sheet template's) (no dot)
set -eu
lib="$(cd "$(dirname "$0")/.." && pwd)/crates/cad-brand/src/lib.rs"
name() {
  awk -v m="macro_rules! $1 {" 'index($0, m) { f = 1 } f && /"/ { sub(/^[^"]*"/, ""); sub(/".*$/, ""); print; exit }' "$lib"
}
app="$(name app)"
pdm="$(name pdm)"
app_id="$(name app_id)"
pdm_id="$(name pdm_id)"
link="$(name link)"
text() {
  awk -v c="pub const $1: &str = \"" 'index($0, c) { sub(/^[^"]*"/, ""); sub(/";.*$/, ""); print; exit }' "$lib"
}
motto="$(text MOTTO)"
source="$(text SOURCE)"
registry="$(text REGISTRY)"
server_version="$(text SERVER_VERSION)"
part_ext="$(name part_ext)"
assembly_ext="$(name assembly_ext)"
drawing_ext="$(name drawing_ext)"
algo_ext="$(name algo_ext)"
store_ext="$(name store_ext)"
entity_template_ext="$(name entity_template_ext)"
# concat!(store_ext!(), "-template"): the store's, then the quoted part
template_ext="$store_ext$(name template_ext)"
[ -n "$source" ] && [ -n "$registry" ] && [ -n "$server_version" ] &&
  [ -n "$app" ] && [ -n "$pdm" ] && [ -n "$app_id" ] && [ -n "$pdm_id" ] && [ -n "$link" ] &&
  [ -n "$part_ext" ] && [ -n "$assembly_ext" ] && [ -n "$drawing_ext" ] && [ -n "$algo_ext" ] &&
  [ -n "$store_ext" ] && [ -n "$entity_template_ext" ] && [ "$template_ext" != "$store_ext" ] ||
  { echo "brand.sh: no names in $lib" >&2; exit 1; }
cargo_toml="$(cd "$(dirname "$0")/.." && pwd)/Cargo.toml"
version="$(awk '/^\[/ { s = ($0 == "[workspace.package]") } s && /^version *=/ { sub(/^[^"]*"/, ""); sub(/".*$/, ""); print; exit }' "$cargo_toml")"
[ -n "$version" ] || { echo "brand.sh: no [workspace.package] version in $cargo_toml" >&2; exit 1; }
# single-quoted for eval, a quote inside closed, escaped and reopened
q() { printf "%s" "$1" | sed "s/'/'\\\\''/g"; }
printf "APP_NAME='%s'\nPDM_NAME='%s'\nAPP_ID='%s'\nPDM_ID='%s'\nLINK_NAME='%s'\nMOTTO='%s'\nAPP_VERSION='%s'\n" \
  "$(q "$app")" "$(q "$pdm")" "$(q "$app_id")" "$(q "$pdm_id")" "$(q "$link")" "$(q "$motto")" "$(q "$version")"
printf "SOURCE='%s'\nREGISTRY='%s'\nSERVER_VERSION='%s'\n" \
  "$(q "$source")" "$(q "$registry")" "$(q "$server_version")"
printf "PART_EXT='%s'\nASSEMBLY_EXT='%s'\nDRAWING_EXT='%s'\nALGO_EXT='%s'\n" \
  "$part_ext" "$assembly_ext" "$drawing_ext" "$algo_ext"
printf "STORE_EXT='%s'\nENTITY_TEMPLATE_EXT='%s'\nTEMPLATE_EXT='%s'\n" \
  "$store_ext" "$entity_template_ext" "$template_ext"
