#!/bin/bash
# Build a read-only drag-to-Applications image from our own validated app ZIP.
set -euo pipefail
if [[ $# != 2 || ! -f "$1" ]]; then
    echo "Usage: package_macos_dmg.sh APP.zip OUTPUT.dmg" >&2
    exit 2
fi
# Optional explicit Developer ID identity and preconfigured notarytool profile.
# Neither certificates nor passwords are imported by this script.
identity="${SHARECRAFT_MACOS_SIGN_IDENTITY:-}"
notary="${SHARECRAFT_MACOS_NOTARY_PROFILE:-}"
if [[ -n "$notary" && -z "$identity" ]]; then
    echo "Notarization requires an explicit Developer ID signing identity" >&2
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
if [[ -n "$identity" ]]; then
    # The current bundle has a single native executable and no nested code.
    # Refuse unexpected nested code rather than applying blanket --deep signing.
    if [[ -d "$app/Contents/Frameworks" || -d "$app/Contents/PlugIns" || -d "$app/Contents/XPCServices" ]]; then
        echo "Nested code requires an explicit signing order" >&2
        exit 1
    fi
    codesign --force --options runtime --timestamp --sign "$identity" "$app"
    codesign --verify --strict --deep --verbose=2 "$app"
fi
ln -s /Applications "$work/layout/Applications"
candidate="$work/ShareCraft.dmg"
hdiutil create -quiet -volname ShareCraft -srcfolder "$work/layout" -fs HFS+ -format UDZO "$candidate"
if [[ -n "$identity" ]]; then
    codesign --force --timestamp --sign "$identity" "$candidate"
    codesign --verify --verbose=2 "$candidate"
fi
if [[ -n "$notary" ]]; then
    xcrun notarytool submit "$candidate" --keychain-profile "$notary" --wait --timeout 30m --output-format json > "$work/notary.json"
    python3 -c 'import json,sys; result=json.load(open(sys.argv[1])); sys.exit(0 if result.get("status") == "Accepted" else 1)' "$work/notary.json"
    xcrun stapler staple "$candidate"
    xcrun stapler validate "$candidate"
fi
hdiutil verify "$candidate"
hdiutil attach -quiet -readonly -nobrowse -mountpoint "$mount" "$candidate"
mounted=1
test "$(readlink "$mount/Applications")" = /Applications
test -x "$mount/ShareCraft.app/Contents/MacOS/sharecraft-desktop"
cmp "$binary" "$mount/ShareCraft.app/Contents/MacOS/sharecraft-desktop"
if [[ -n "$identity" ]]; then
    codesign --verify --strict --deep --verbose=2 "$mount/ShareCraft.app"
fi
cmp "$app/Contents/Info.plist" "$mount/ShareCraft.app/Contents/Info.plist"
cmp "$app/Contents/Resources/logo.png" "$mount/ShareCraft.app/Contents/Resources/logo.png"
for resource in finder-quick-action.sh Finder-Quick-Action.txt; do
    cmp "$app/Contents/Resources/$resource" "$mount/ShareCraft.app/Contents/Resources/$resource"
done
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
