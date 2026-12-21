#!/bin/bash
# GitHub-hosted macOS runner only. Use an isolated temporary signing keychain.
set -euo pipefail
umask 077
if [[ $# != 2 ]]; then
    echo "Usage: sign_macos_release.sh APP.zip OUTPUT.dmg" >&2
    exit 2
fi
: "${SHARECRAFT_MACOS_P12_BASE64:?Missing Developer ID certificate}"
: "${SHARECRAFT_MACOS_P12_PASSWORD:?Missing Developer ID certificate password}"
: "${SHARECRAFT_MACOS_NOTARY_P8_BASE64:?Missing notarization API key}"
: "${SHARECRAFT_MACOS_NOTARY_KEY_ID:?Missing notarization API key ID}"
: "${SHARECRAFT_MACOS_NOTARY_ISSUER_ID:?Missing notarization API issuer ID}"
: "${SHARECRAFT_MACOS_SHARE_TEAM_ID:?Missing Developer Team ID}"
[[ "$SHARECRAFT_MACOS_SHARE_TEAM_ID" =~ ^[A-Z0-9]{10}$ ]]
[[ "$SHARECRAFT_MACOS_NOTARY_KEY_ID" =~ ^[A-Z0-9]{10}$ ]]
[[ "$SHARECRAFT_MACOS_NOTARY_ISSUER_ID" =~ ^[0-9a-fA-F-]{36}$ ]]
work="$(mktemp -d)"
keychain="$work/signing.keychain-db"
password="$(openssl rand -hex 32)"
original=()
while IFS= read -r line; do
    line="${line#*\"}"
    line="${line%\"*}"
    [[ -z "$line" ]] || original+=("$line")
done < <(security list-keychains -d user)
cleanup() {
    security list-keychains -d user -s "${original[@]}" >/dev/null 2>&1 || true
    security delete-keychain "$keychain" >/dev/null 2>&1 || true
    rm -rf -- "$work"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
printf '%s' "$SHARECRAFT_MACOS_P12_BASE64" | base64 -D > "$work/cert.p12"
printf '%s' "$SHARECRAFT_MACOS_NOTARY_P8_BASE64" | base64 -D > "$work/notary.p8"
unset SHARECRAFT_MACOS_P12_BASE64 SHARECRAFT_MACOS_NOTARY_P8_BASE64
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 7200 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security list-keychains -d user -s "$keychain" "${original[@]}"
security import "$work/cert.p12" -k "$keychain" -P "$SHARECRAFT_MACOS_P12_PASSWORD" -T /usr/bin/codesign >/dev/null
unset SHARECRAFT_MACOS_P12_PASSWORD
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
rm -f "$work/cert.p12"
# Pin the only valid Developer ID Application identity with the expected team.
identity="$(security find-identity -v -p codesigning "$keychain" |
    awk -v team="$SHARECRAFT_MACOS_SHARE_TEAM_ID" '/Developer ID Application:/ && index($0,"(" team ")") {print $2}')"
[[ "$identity" =~ ^[A-Fa-f0-9]{40}$ ]] || { echo "Expected exactly one valid Developer ID signing identity for configured team" >&2; exit 1; }
xcrun notarytool store-credentials sharecraft-ci --key "$work/notary.p8" --key-id "$SHARECRAFT_MACOS_NOTARY_KEY_ID" --issuer "$SHARECRAFT_MACOS_NOTARY_ISSUER_ID" --keychain "$keychain" >/dev/null
rm -f "$work/notary.p8"
export SHARECRAFT_MACOS_SIGN_IDENTITY="$identity"
export SHARECRAFT_MACOS_NOTARY_PROFILE=sharecraft-ci
export SHARECRAFT_MACOS_NOTARY_KEYCHAIN="$keychain"
repo="$(cd "$(dirname "$0")/.." && pwd)"
bash "$repo/scripts/package_macos_dmg.sh" "$1" "$2"
xcrun stapler validate "$2"
