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
notary_keychain="${SHARECRAFT_MACOS_NOTARY_KEYCHAIN:-}"
share_team="${SHARECRAFT_MACOS_SHARE_TEAM_ID:-}"
adhoc="${SHARECRAFT_MACOS_ADHOC:-0}"
if [[ "$adhoc" != 0 && "$adhoc" != 1 ]] || { [[ "$adhoc" == 1 ]] && [[ -n "$identity$notary$share_team" ]]; }; then
    echo "Ad-hoc signing cannot be combined with Developer ID, notarization or App Group" >&2
    exit 2
fi
if [[ -n "$share_team" ]] && { [[ ! "$share_team" =~ ^[A-Z0-9]{10}$ ]] || [[ -z "$identity" || -z "$notary" ]]; }; then
    echo "Share Extension requires an explicit Team ID, Developer ID signing identity and notarization profile" >&2
    exit 2
fi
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
    # Refuse unexpected nested code rather than applying blanket --deep signing.
    if [[ -d "$app/Contents/Frameworks" || -d "$app/Contents/PlugIns" || -d "$app/Contents/XPCServices" ]]; then
        echo "Nested code requires an explicit signing order" >&2
        exit 1
    fi
    if [[ -n "$share_team" ]]; then
        repo="$(cd "$(dirname "$0")/.." && pwd)"
        version="$(/usr/libexec/PlistBuddy -c 'Print CFBundleVersion' "$app/Contents/Info.plist")"
        bash "$repo/scripts/build_macos_share_extension.sh" "$binary" "$share_team" "$version" "$work/share-build"
        mkdir "$app/Contents/PlugIns"
        appex="$app/Contents/PlugIns/ShareCraftShare.appex"
        metadata="$work/share-build/metadata"
        mv "$work/share-build/ShareCraftShare.appex" "$appex"
        # Explicit inside-out signing: each executable has only its own entitlements.
        codesign --force --options runtime --timestamp --sign "$identity" --entitlements "$metadata/ShareExtension.entitlements" "$appex"
        codesign --verify --strict --verbose=2 "$appex"
        codesign --force --options runtime --timestamp --sign "$identity" --entitlements "$metadata/Host-AppGroup.entitlements" "$app"
        for bundle in "$appex" "$app"; do
            details="$(codesign -d --verbose=4 "$bundle" 2>&1)"
            grep -Fx "TeamIdentifier=$share_team" <<<"$details" >/dev/null
            grep '^Authority=Developer ID Application:' <<<"$details" >/dev/null
        done
        codesign -d --entitlements - "$appex" > "$work/extension-entitlements.plist"
        codesign -d --entitlements - "$app" > "$work/host-entitlements.plist"
        python3 - "$metadata" "$work/extension-entitlements.plist" "$work/host-entitlements.plist" <<'PY'
import plistlib, sys
from pathlib import Path
metadata = Path(sys.argv[1])
for expected, actual in (("ShareExtension.entitlements", sys.argv[2]), ("Host-AppGroup.entitlements", sys.argv[3])):
    if plistlib.loads((metadata / expected).read_bytes()) != plistlib.loads(Path(actual).read_bytes()):
        raise SystemExit("Signed entitlement mismatch: " + expected)
PY
    else
        codesign --force --options runtime --timestamp --sign "$identity" "$app"
    fi
    codesign --verify --strict --deep --verbose=2 "$app"
elif [[ "$adhoc" == 1 ]]; then
    codesign --force --sign - --timestamp=none "$app"
    codesign --verify --strict --deep --verbose=2 "$app"
fi
action="Share with ShareCraft.workflow"
if [[ -z "$share_team" ]]; then
    python3 "$(dirname "$0")/finder_workflow.py" "$app/Contents/Resources/finder-quick-action.sh" "$work/layout/$action"
    plutil -lint "$work/layout/$action/Contents/Info.plist" "$work/layout/$action/Contents/document.wflow"
fi
ln -s /Applications "$work/layout/Applications"
candidate="$work/ShareCraft.dmg"
hdiutil create -quiet -volname ShareCraft -srcfolder "$work/layout" -fs HFS+ -format UDZO "$candidate"
if [[ -n "$identity" ]]; then
    codesign --force --timestamp --sign "$identity" "$candidate"
    codesign --verify --verbose=2 "$candidate"
fi
if [[ -n "$notary" ]]; then
    notary_args=(--keychain-profile "$notary")
    if [[ -n "$notary_keychain" ]]; then notary_args+=(--keychain "$notary_keychain"); fi
    xcrun notarytool submit "$candidate" "${notary_args[@]}" --wait --timeout 30m --output-format json > "$work/notary.json"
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
if [[ -n "$identity" || "$adhoc" == 1 ]]; then
    codesign --verify --strict --deep --verbose=2 "$mount/ShareCraft.app"
fi
if [[ -n "$share_team" ]]; then
    mounted_appex="$mount/ShareCraft.app/Contents/PlugIns/ShareCraftShare.appex"
    test -x "$mounted_appex/Contents/MacOS/ShareCraftShare"
    cmp "$appex/Contents/MacOS/ShareCraftShare" "$mounted_appex/Contents/MacOS/ShareCraftShare"
    cmp "$appex/Contents/Info.plist" "$mounted_appex/Contents/Info.plist"
else
    test ! -e "$mount/ShareCraft.app/Contents/PlugIns"
    for file in Info.plist document.wflow; do
        cmp "$work/layout/$action/Contents/$file" "$mount/$action/Contents/$file"
    done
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
if [[ -n "$share_team" ]]; then
    HOME="$work/profile" "$mount/ShareCraft.app/Contents/MacOS/sharecraft-desktop" --integration status | grep -F "native-share: Supplied by installation"
fi
hdiutil detach "$mount"
mounted=0
mv -f "$candidate" "$output"
printf '%s\n' "$output"
