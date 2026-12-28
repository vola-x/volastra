#!/bin/sh
# @APP_NAME@'s installer on Linux: the release's install.sh,
# made from this file by scripts/release/linux.sh (@APP_NAME@ and @APP_ID@ the
# app's name and id, scripts/brand.sh). It installs the folder it is in for
# this person's account alone, with no administrator, or removes it:
#
#   ./install.sh               install, or update an older version
#   ./install.sh --uninstall   remove it (the person's files and settings are kept)
#
# What it puts where (XDG_DATA_HOME's folders when it is set):
#
#   ~/.local/lib/@APP_ID@/                        the app, its engine, OCCT's
#                                                 libraries, extensions, this script
#   ~/.local/bin/@APP_ID@                         a link to the app, to start it from
#                                                 a terminal
#   ~/.local/share/applications/@APP_ID@.desktop  the app in the launcher, taking
#                                                 @APP_ID@:// links and its files
#   ~/.local/share/icons/hicolor/*/apps/@APP_ID@.* its icon
#   ~/.local/share/mime/packages/@APP_ID@.xml     its files' types, by their
#                                                 extensions (file-types.sh)
#
# and makes the app the one that opens @APP_ID@:// links (an invitation's Open
# button) and its files (a part, an assembly, a drawing, an algorithmic part, a
# template, an older .vola), in ~/.config/mimeapps.list by xdg-mime. The app
# keeps its own files in ~/.local/share/@APP_ID@ and ~/.config/@APP_ID@, which
# this never touches.
set -eu
id='@APP_ID@'
name='@APP_NAME@'
here=$(cd "$(dirname "$0")" && pwd)
dest="$HOME/.local/lib/$id"
bin="$HOME/.local/bin"
data=${XDG_DATA_HOME:-$HOME/.local/share}
apps="$data/applications"
icons="$data/icons/hicolor"
mime="$data/mime"
config=${XDG_CONFIG_HOME:-$HOME/.config}
scheme="x-scheme-handler/$id"
# the files' types begin so (file-types.sh)
types="application/x-$id-"

fail() { echo "$name: $*" >&2; exit 1; }
[ "$(uname -s)" = Linux ] || fail "this installer is for Linux"

refresh() {
    # what a desktop's own tools would do; neither is needed to start the app
    if command -v gtk-update-icon-cache >/dev/null; then
        gtk-update-icon-cache -f -t "$icons" >/dev/null 2>&1 || true
    fi
    if command -v update-desktop-database >/dev/null; then
        update-desktop-database "$apps" >/dev/null 2>&1 || true
    fi
    # without it a file manager knows the files only once the person's
    # desktop runs it
    if command -v update-mime-database >/dev/null && [ -d "$mime/packages" ]; then
        update-mime-database "$mime" >/dev/null 2>&1 || true
    fi
}

if [ "${1:-}" = --uninstall ]; then
    # only a folder this installed: the app and its notices in it
    if [ -d "$dest" ]; then
        [ -x "$dest/$id" ] && [ -f "$dest/NOTICES.txt" ] ||
            fail "$dest is not $name's folder; nothing was removed"
        rm -rf "$dest"
    fi
    if [ -L "$bin/$id" ] && [ "$(readlink "$bin/$id")" = "$dest/$id" ]; then
        rm -f "$bin/$id"
    fi
    rm -f "$apps/$id.desktop"
    rm -f "$icons"/*/apps/"$id".png "$icons"/*/apps/"$id".svg
    rm -f "$mime/packages/$id.xml"
    # the link and the files no longer open the app; mimeapps.list's other
    # lines stay
    for list in "$config/mimeapps.list" "$apps/mimeapps.list"; do
        if [ -f "$list" ] && grep -q -e "^$scheme=" -e "^$types" "$list"; then
            sed -i -e "\\|^$scheme=|d" -e "\\|^$types|d" "$list"
        fi
    done
    refresh
    echo "$name is removed. Your files and settings are kept."
    exit 0
fi
[ -z "${1:-}" ] || fail "usage: $0 [--uninstall]"
[ -x "$here/$id" ] && [ -f "$here/$id.desktop" ] || fail "run the install.sh in $name's folder"
# the desktop file's Exec: the path as it is where it needs no quotes, as
# xdg-open takes it (xdg-utils, on a desktop it does not know, Hyprland's
# among them, runs Exec's first word as written, quotes and all, and opens a
# browser when there is no such program); quoted, as the desktop entry spec
# has it, where it holds a space or another character the spec reserves
case $dest in
    *[\"\`\$\\%]*) fail "your home folder's path has a character the launcher cannot take: $dest" ;;
    *[[:space:]\'\<\>~\|\&\;\*\?\#\(\)]*) exec="\"$dest/$id\"" ;;
    *) exec="$dest/$id" ;;
esac

# the new version beside the old, then in its place: an app open from the old
# one keeps running until it is closed
if [ "$here" != "$dest" ]; then
    mkdir -p "$(dirname "$dest")"
    rm -rf "$dest.new"
    cp -R "$here" "$dest.new"
    rm -rf "$dest"
    mv "$dest.new" "$dest"
fi

for dir in "$dest"/icons/hicolor/*/apps; do
    size=$(basename "$(dirname "$dir")")
    mkdir -p "$icons/$size/apps"
    cp "$dir"/"$id".* "$icons/$size/apps/"
done
mkdir -p "$apps"
sed -e "s|@EXEC@|$exec|" "$dest/$id.desktop" >"$apps/$id.desktop"
mkdir -p "$mime/packages"
cp "$dest/mime/packages/$id.xml" "$mime/packages/$id.xml"
if [ ! -e "$bin/$id" ] || [ -L "$bin/$id" ]; then
    mkdir -p "$bin"
    ln -sfn "$dest/$id" "$bin/$id"
fi
refresh
if command -v xdg-mime >/dev/null; then
    # xdg-mime writes nothing where ~/.config is not there yet, and says so
    # but succeeds
    mkdir -p "$config"
    # every type the desktop file takes: the links' scheme and the files'
    # shellcheck disable=SC2046 # one word a type
    xdg-mime default "$id.desktop" $(sed -n 's/^MimeType=//p' "$apps/$id.desktop" | tr ';' ' ')
else
    echo "$name: xdg-mime was not found (xdg-utils), so invitation links and $name's files will not open $name" >&2
fi
echo "$name is installed. Start it from your app launcher, or run $id in a terminal."
echo "To remove it: $dest/install.sh --uninstall"
