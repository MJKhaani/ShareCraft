#!/bin/bash
# Build a read-only drag-to-Applications image from our own validated app ZIP.
set -euo pipefail
if [[ $# != 2 || ! -f "$1" ]]; then
    echo "Usage: package_macos_dmg.sh APP.zip OUTPUT.dmg" >&2
    exit 2
fi
archive="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
mkdir -p "$(dirname "$2")"
output="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
work="$(mktemp -d "$(dirname "$output")/.sharecraft-dmg.XXXXXXXX")"
mount="$work/mount"
mounted=0
cleanup() {
    if [[ "$mounted" == 1 ]]; then
        if ! hdiutil detach "$mount" >/dev/null; then
            echo "Cannot detach test image; preserving temporary directory: $work" >&2
            return
        fi
    fi
    rm -rf -- "$work"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
mkdir "$work/layout" "$mount"
ditto -x -k "$archive" "$work/layout"
app="$work/layout/ShareCraft.app"
binary="$app/Contents/MacOS/sharecraft-desktop"
test -x "$binary"
test "$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$app/Contents/Info.plist")" = com.sharecraft.desktop
ln -s /Applications "$work/layout/Applications"
candidate="$work/ShareCraft.dmg"
hdiutil create -quiet -volname ShareCraft -srcfolder "$work/layout" -fs HFS+ -format UDZO "$candidate"
hdiutil verify "$candidate"
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$mount" "$candidate"
mounted=1
test "$(readlink "$mount/Applications")" = /Applications
test -x "$mount/ShareCraft.app/Contents/MacOS/sharecraft-desktop"
cmp "$binary" "$mount/ShareCraft.app/Contents/MacOS/sharecraft-desktop"
cmp "$app/Contents/Info.plist" "$mount/ShareCraft.app/Contents/Info.plist"
cmp "$app/Contents/Resources/logo.png" "$mount/ShareCraft.app/Contents/Resources/logo.png"
if [[ -f "$app/Contents/Resources/ShareCraft.icns" ]]; then
    cmp "$app/Contents/Resources/ShareCraft.icns" "$mount/ShareCraft.app/Contents/Resources/ShareCraft.icns"
fi
mkdir "$work/profile"
# Exercise the mounted executable without opening a window or changing host identity.
HOME="$work/profile" "$mount/ShareCraft.app/Contents/MacOS/sharecraft-desktop" --version
hdiutil detach "$mount"
mounted=0
mv -f "$candidate" "$output"
printf '%s\n' "$output"
