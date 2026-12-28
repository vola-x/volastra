#!/bin/sh
# The files the app opens, as each installer tells its system to open them
# with the app: a double-click, Open With or a file dropped
# on its icon. The extensions are cad-brand's (scripts/brand.sh), each
# file a type of the app's own, named as the Save panel names it
# (cad-ui's path_pick::save_kind). The app reads a file by what it
# holds, never by its extension, so each one opens whatever it is named.
#
#   scripts/release/file-types.sh            one line a type:
#                                            <extension> <id> <format> <name>
#   scripts/release/file-types.sh macos      Info.plist's UTExportedTypeDeclarations
#                                            and CFBundleDocumentTypes (macos.sh)
#   scripts/release/file-types.sh windows    Inno Setup's [Registry] lines, a ProgID
#                                            each (windows.sh, windows.iss)
#   scripts/release/file-types.sh linux-xml  the shared-mime-info package
#                                            (linux.sh, install-linux-desktop.sh)
#   scripts/release/file-types.sh linux-types  the desktop file's MimeType=
#                                            list, the app's link scheme first
#
# <format> is what the file is underneath, so a system that looks inside a
# file agrees with its name: zip (a package: a part, an assembly, a drawing, a
# sketch entity template, an older .vola), ruby (an algorithmic part, its
# script alone) or json (a sheet template). A type's id
# names it to each system: org.<app id>.<id> on macOS, <App>.<id> on Windows,
# application/x-<app id>-<id> on Linux; a letter or digit alone, as a
# Windows ProgID allows.
set -eu
here="$(cd "$(dirname "$0")/../.." && pwd)"
eval "$("$here/scripts/brand.sh")"

list() {
  cat <<TYPES
$PART_EXT part zip $APP_NAME Part
$ASSEMBLY_EXT assembly zip $APP_NAME Assembly
$DRAWING_EXT drawing zip $APP_NAME Drawing
$ALGO_EXT algorithmic ruby $APP_NAME Algorithmic Part
$ENTITY_TEMPLATE_EXT sketchtemplate zip $APP_NAME Sketch Entity Template
$TEMPLATE_EXT sheettemplate json $APP_NAME Sheet Template
$STORE_EXT document zip $APP_NAME Document
TYPES
}

# the type a file of <format> is too, to each system
macos_base() {
  case $1 in
    zip) echo "<string>public.data</string><string>public.content</string>" ;;
    ruby) echo "<string>public.ruby-script</string>" ;;
    json) echo "<string>public.json</string>" ;;
  esac
}
linux_base() {
  case $1 in
    zip) echo application/zip ;;
    ruby) echo application/x-ruby ;;
    json) echo application/json ;;
  esac
}

case "${1:-list}" in
  list) list ;;
  macos)
    # the app owns each type (Owner) and edits it (Editor): the Finder opens
    # the file with it, and sends it to the app as a file:// URL
    # (cad-ui's pdm_join::opened)
    echo "  <key>UTExportedTypeDeclarations</key>"
    echo "  <array>"
    list | while read -r ext id format name; do
      cat <<TYPE
    <dict>
      <key>UTTypeIdentifier</key><string>org.$APP_ID.$id</string>
      <key>UTTypeDescription</key><string>$name</string>
      <key>UTTypeConformsTo</key><array>$(macos_base "$format")</array>
      <key>UTTypeTagSpecification</key>
      <dict><key>public.filename-extension</key><array><string>$ext</string></array></dict>
    </dict>
TYPE
    done
    echo "  </array>"
    echo "  <key>CFBundleDocumentTypes</key>"
    echo "  <array>"
    list | while read -r ext id format name; do
      cat <<TYPE
    <dict>
      <key>CFBundleTypeName</key><string>$name</string>
      <key>CFBundleTypeRole</key><string>Editor</string>
      <key>LSHandlerRank</key><string>Owner</string>
      <key>LSItemContentTypes</key><array><string>org.$APP_ID.$id</string></array>
    </dict>
TYPE
    done
    echo "  </array>"
    ;;
  windows)
    # for this account alone, as its links are: the extension's default
    # ProgID, the app among those it opens with, and the ProgID opening the
    # file with the app ("%1": its whole path). The uninstall takes each
    # value, then each key left empty: another app's ProgID stays
    list | while read -r ext id format name; do
      prog="$APP_NAME.$id"
      cat <<TYPE
Root: HKCU; Subkey: "Software\\Classes\\.$ext"; ValueType: string; ValueName: ""; ValueData: "$prog"; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\\Classes\\.$ext\\OpenWithProgids"; ValueType: string; ValueName: "$prog"; ValueData: ""; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKCU; Subkey: "Software\\Classes\\$prog"; ValueType: string; ValueName: ""; ValueData: "$name"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\\Classes\\$prog\\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: """{app}\\{#AppExe}"",0"
Root: HKCU; Subkey: "Software\\Classes\\$prog\\shell\\open\\command"; ValueType: string; ValueName: ""; ValueData: """{app}\\{#AppExe}"" ""%1"""
TYPE
    done
    ;;
  linux-xml)
    # each type a kind of its format, so a file manager that looks inside
    # (a zip's magic) still takes the name's type; shown with the app's icon
    echo '<?xml version="1.0" encoding="UTF-8"?>'
    echo '<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">'
    list | while read -r ext id format name; do
      cat <<TYPE
  <mime-type type="application/x-$APP_ID-$id">
    <comment>$name</comment>
    <sub-class-of type="$(linux_base "$format")"/>
    <icon name="$APP_ID"/>
    <glob pattern="*.$ext"/>
  </mime-type>
TYPE
    done
    echo '</mime-info>'
    ;;
  linux-types)
    printf 'x-scheme-handler/%s;' "$APP_ID"
    list | while read -r ext id format name; do
      printf 'application/x-%s-%s;' "$APP_ID" "$id"
    done
    echo
    ;;
  *)
    echo "usage: $0 [list|macos|windows|linux-xml|linux-types]" >&2
    exit 2
    ;;
esac
