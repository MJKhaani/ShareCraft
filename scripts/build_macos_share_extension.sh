#!/bin/bash
# Build a native app-extension executable and metadata without signing/installing.
set -euo pipefail
if [[ $# != 4 || ! -f "$1" || ! "$2" =~ ^[A-Z0-9]{10}$ || ! "$3" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]]; then
    echo "Usage: build_macos_share_extension.sh HOST_BINARY TEAM_ID VERSION OUTPUT_DIRECTORY" >&2
    exit 2
fi
test "$(uname -s)" = Darwin
host="$1"
team="$2"
version="$3"
arch="$(uname -m)"
case "$arch" in arm64|x86_64) ;; *) echo "Unsupported macOS architecture" >&2; exit 1;; esac
# Current ShareCraft bundles are native single-architecture builds.
test "$(lipo -archs "$host")" = "$arch"
repo="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$(dirname "$4")"
output="$(cd "$(dirname "$4")" && pwd)/$(basename "$4")"
if [[ -e "$output" || -L "$output" ]]; then
    echo "Refusing to replace existing Share Extension output" >&2
    exit 1
fi
work="$(mktemp -d "$(dirname "$output")/.sharecraft-appex.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
stage="$work/payload"
appex="$stage/ShareCraftShare.appex"
metadata="$stage/metadata"
mkdir -p "$appex/Contents/MacOS"
python3 "$repo/scripts/generate_share_metadata.py" --team-id "$team" --version "$version" --output "$metadata"
cp "$metadata/ShareExtension-Info.plist" "$appex/Contents/Info.plist"
exe="$appex/Contents/MacOS/ShareCraftShare"
# Extension processes enter through Foundation's extension entry point, not a
# command-line main function. Keep extension-safe API restrictions enabled.
xcrun swiftc -swift-version 5 -parse-as-library -emit-executable -application-extension \
    -module-name ShareCraftShare -target "$arch-apple-macos13.0" \
    -framework Foundation -framework AppKit -framework Security \
    -Xlinker -e -Xlinker _NSExtensionMain \
    "$repo/macos/share-extension/ShareStaging.swift" \
    "$repo/macos/share-extension/ShareViewController.swift" -o "$exe"
chmod 0755 "$exe"
test "$(lipo -archs "$exe")" = "$arch"
xcrun nm -u "$exe" | grep -F '_NSExtensionMain' >/dev/null
plutil -lint "$appex/Contents/Info.plist" "$metadata/ShareExtension.entitlements" "$metadata/Host-AppGroup.entitlements"
python3 - "$appex/Contents/Info.plist" "$team" "$version" <<'PY'
import plistlib, sys
from pathlib import Path
data = plistlib.loads(Path(sys.argv[1]).read_bytes())
assert data["CFBundleIdentifier"] == "com.sharecraft.desktop.share"
assert data["CFBundleExecutable"] == "ShareCraftShare"
assert data["CFBundleVersion"] == sys.argv[3]
assert data["ShareCraftAppGroup"] == sys.argv[2] + ".com.sharecraft.desktop.share"
assert data["NSExtension"]["NSExtensionPointIdentifier"] == "com.apple.share-services"
assert data["NSExtension"]["NSExtensionPrincipalClass"] == "ShareCraftShareViewController"
PY
mv "$stage" "$output"
printf '%s\n' "$output"
