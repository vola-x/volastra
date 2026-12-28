#!/bin/sh
# Linux: gives a build from source the app's name and icon in the launcher, the
# dock and the window switcher, its links and its files (a part, an assembly, a
# drawing, ...: scripts/release/file-types.sh), for this user. A desktop shows a
# window's icon by finding the desktop file its app id names (Wayland's app_id,
# X11's WM_CLASS; the app's id, cad-ui's app_icon), so this installs that
# file, pointing at the binary given, and the icon theme it names, under the
# app's id (scripts/brand.sh), with the files' types (shared-mime-info), and
# makes it the app <app id>:// links and those files open. A
# release installs itself (its install.sh, scripts/release/linux.sh); the two
# share these names, so the one installed last is the one that runs.
#
#   scripts/install-linux-desktop.sh [path/to/cad]   (default target/release/cad)
#   scripts/install-linux-desktop.sh --uninstall
set -eu
cd "$(dirname "$0")/.."
[ "$(uname -s)" = Linux ] || { echo "install-linux-desktop: for Linux only" >&2; exit 1; }
eval "$(scripts/brand.sh)"
data=${XDG_DATA_HOME:-$HOME/.local/share}
config=${XDG_CONFIG_HOME:-$HOME/.config}
apps="$data/applications"
icons="$data/icons/hicolor"
mime="$data/mime"
theme=crates/cad-app/resources/linux/icons/hicolor
scheme="x-scheme-handler/$APP_ID"
# the files' types begin so (file-types.sh)
types="application/x-$APP_ID-"

refresh() {
    # what the desktop's own tools would do; neither is required
    if command -v gtk-update-icon-cache >/dev/null; then
        gtk-update-icon-cache -f -t "$icons" >/dev/null 2>&1 || true
    fi
    if command -v update-desktop-database >/dev/null; then
        update-desktop-database "$apps" >/dev/null 2>&1 || true
    fi
    if command -v update-mime-database >/dev/null && [ -d "$mime/packages" ]; then
        update-mime-database "$mime" >/dev/null 2>&1 || true
    fi
}

# what this script installed before the app's id was the brand's
rm -f "$apps/cad.desktop" "$icons"/*/apps/cad.png "$icons"/*/apps/cad.svg

if [ "${1:-}" = --uninstall ]; then
    rm -f "$apps/$APP_ID.desktop" "$icons"/*/apps/"$APP_ID".png "$icons"/*/apps/"$APP_ID".svg
    rm -f "$mime/packages/$APP_ID.xml"
    if [ -f "$config/mimeapps.list" ]; then
        sed -i -e "\\|^$scheme=|d" -e "\\|^$types|d" "$config/mimeapps.list"
    fi
    refresh
    echo "install-linux-desktop: removed"
    exit 0
fi

bin=${1:-target/release/cad}
[ -x "$bin" ] || { echo "install-linux-desktop: no executable at $bin (cargo build --release -p cad-app)" >&2; exit 1; }
bin=$(cd "$(dirname "$bin")" && pwd)/$(basename "$bin")
# the path bare where it needs no quotes: xdg-open on a desktop it does not
# know (Hyprland's) runs Exec's first word as written, quotes and all
case $bin in
    # what the desktop file would need escaped, and what sed below reads
    *[\"\`\$\\%\|\&]*) echo "install-linux-desktop: the path has a character this script does not quote: $bin" >&2; exit 1 ;;
    *[[:space:]\'\<\>~\;\*\?\#\(\)]*) exec="\"$bin\"" ;;
    *) exec="$bin" ;;
esac

for dir in "$theme"/*/apps; do
    size=$(basename "$(dirname "$dir")")
    mkdir -p "$icons/$size/apps"
    for f in "$dir"/cad.*; do
        cp "$f" "$icons/$size/apps/$APP_ID.${f##*.}"
    done
done
mkdir -p "$apps"
mime_types=$(scripts/release/file-types.sh linux-types)
sed -e '/^#/d' -e "s|@EXEC@|$exec|" -e "s|@APP_NAME@|$APP_NAME|g" -e "s|@APP_ID@|$APP_ID|g" \
    -e "s|@MIME_TYPES@|$mime_types|" \
    crates/cad-app/resources/linux/cad.desktop >"$apps/$APP_ID.desktop"
mkdir -p "$mime/packages"
scripts/release/file-types.sh linux-xml >"$mime/packages/$APP_ID.xml"
refresh
if command -v xdg-mime >/dev/null; then
    # xdg-mime writes nothing where ~/.config is not there yet
    mkdir -p "$config"
    # shellcheck disable=SC2046 # one word a type: the links' scheme and the files'
    xdg-mime default "$APP_ID.desktop" $(printf '%s' "$mime_types" | tr ';' ' ')
fi
echo "install-linux-desktop: $apps/$APP_ID.desktop runs $bin"
