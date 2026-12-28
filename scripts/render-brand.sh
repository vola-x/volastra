#!/bin/sh
# Renders the brand SVGs (brand/svg, from scripts/brand-svg.py) to the
# files that use them:
#   brand/png/                     512 px previews
#   crates/cad-ui/assets/app/      the app's macOS icon, 1024 px (app_icon.rs)
#   crates/cad-app/resources/macos/Cad.icns    the app bundle's icon (scripts/release)
#   crates/cad-app/resources/linux/icons/hicolor/   the Linux icon theme
#   crates/cad-app/resources/windows/cad.ico   the Windows icon (build.rs)
# The small cut is used at 32 px and below. Uses headless Google Chrome,
# which draws the SVG filters (drop shadow, the stone grain) as a browser
# does (ImageMagick's own SVG renderer drops them), and ImageMagick to
# scale and to write the .ico (iconutil, macOS's own, writes the .icns).
# CHROME= points at another Chrome.
set -eu
cd "$(dirname "$0")/.."
chrome=${CHROME:-"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"}
[ -x "$chrome" ] || { echo "render-brand: needs Google Chrome (set CHROME=)" >&2; exit 1; }
command -v magick >/dev/null || { echo "render-brand: needs ImageMagick (magick)" >&2; exit 1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

scale() { # scale <src.png> <px> <out.png>
    magick "$1" -filter Lanczos -resize "$2x$2" -strip "$3"
}

mkdir -p brand/png crates/cad-ui/assets/app
for svg in brand/svg/*.svg; do
    name=$(basename "$svg" .svg)
    # Chrome can exit non-zero after writing the picture: the picture is
    # what counts
    "$chrome" --headless=new --disable-gpu --hide-scrollbars \
        --default-background-color=00000000 --window-size=1024,1024 \
        --user-data-dir="$tmp/profile" --screenshot="$tmp/$name.png" \
        "file://$PWD/$svg" >/dev/null 2>&1 || true
    [ -s "$tmp/$name.png" ] || { echo "render-brand: Chrome drew nothing for $svg" >&2; exit 1; }
    scale "$tmp/$name.png" 512 "brand/png/$name.png"
done
cp "$tmp/cad-icon-macos.png" crates/cad-ui/assets/app/cad-icon.png

# macOS: the app bundle's icon, every size Finder and the Dock ask for, on
# Apple's grid as the running app's image is
icon=crates/cad-ui/assets/app/cad-icon.png
mkdir -p "$tmp/Cad.iconset" crates/cad-app/resources/macos
for px in 16 32 128 256 512; do
    scale "$icon" "$px" "$tmp/Cad.iconset/icon_${px}x${px}.png"
    scale "$icon" "$((px * 2))" "$tmp/Cad.iconset/icon_${px}x${px}@2x.png"
done
iconutil -c icns -o crates/cad-app/resources/macos/Cad.icns "$tmp/Cad.iconset"

# Linux: the hicolor theme the desktop file names (Icon=cad).
theme=crates/cad-app/resources/linux/icons/hicolor
for px in 16 24 32 48 64 128 256 512; do
    src="$tmp/cad-icon-desktop.png"
    [ "$px" -le 32 ] && src="$tmp/cad-icon-desktop-small.png"
    mkdir -p "$theme/${px}x${px}/apps"
    scale "$src" "$px" "$theme/${px}x${px}/apps/cad.png"
done
mkdir -p "$theme/scalable/apps"
cp brand/svg/cad-icon-desktop.svg "$theme/scalable/apps/cad.svg"

# Windows: every size the shell asks for, so it never scales one itself.
mkdir -p crates/cad-app/resources/windows
ico=""
for px in 16 20 24 32 40 48 64 256; do
    src="$tmp/cad-icon-desktop.png"
    [ "$px" -le 32 ] && src="$tmp/cad-icon-desktop-small.png"
    scale "$src" "$px" "$tmp/ico-$px.png"
    ico="$ico $tmp/ico-$px.png"
done
# shellcheck disable=SC2086 # the list is our own paths, no spaces
magick $ico crates/cad-app/resources/windows/cad.ico

echo "render-brand: brand/png, the macOS icons, the Linux theme and the Windows icon"
