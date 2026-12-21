#!/bin/sh
# Native FreeBSD pkg repository snapshot; do not publish private key material.
set -eu
umask 077
if [ "$#" -ne 4 ]; then
    echo "Usage: package_freebsd_repository.sh PACKAGE.pkg OUTPUT.tar.gz RSA_KEY PUBLIC_KEY_SHA256" >&2
    exit 2
fi
test "$(uname -s)" = FreeBSD
package="$(realpath "$1")"
output="$2"
key="$(realpath "$3")"
fingerprint="$(printf '%s' "$4" | tr 'A-F' 'a-f')"
test "${#fingerprint}" -eq 64
case "$fingerprint" in *[!0-9a-f]*) exit 2;; esac
test "$(pkg query -F "$package" '%n')" = sharecraft-desktop
version="$(pkg query -F "$package" '%v')"
case "$version" in ''|*[!a-zA-Z0-9._,+-]*) exit 2;; esac
mkdir -p "$(dirname "$output")"
output="$(realpath "$(dirname "$output")")/$(basename "$output")"
work="$(mktemp -d)"
archive="$(mktemp "$(dirname "$output")/.sharecraft-repo.XXXXXXXX")"
cleanup() { rm -rf "$work"; rm -f "$archive"; }
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
mkdir -p "$work/repository/All" "$work/config" "$work/db" "$work/cache"
root="$work/repository"
# pkg's RSA signer expects a PEM key; derive and pin the exact public PEM.
openssl rsa -in "$key" -pubout -out "$root/sharecraft-repo.pub"
test "$(sha256 -q "$root/sharecraft-repo.pub")" = "$fingerprint"
cp "$package" "$root/All/sharecraft-desktop-$version.pkg"
pkg repo "$root" "$key"
# Verify signed metadata using a separate temporary pkg database and no default
# remote repository configuration. This does not install or remove packages.
cat > "$work/config/ShareCraft.conf" <<EOF
ShareCraft: {
  url: "file://$root",
  enabled: yes,
  signature_type: "PUBKEY",
  pubkey: "$root/sharecraft-repo.pub"
}
EOF
cat > "$work/pkg.conf" <<EOF
REPOS_DIR: ["$work/config"]
PKG_DBDIR: "$work/db"
PKG_CACHEDIR: "$work/cache"
REPO_AUTOUPDATE: false
EOF
pkg -C "$work/pkg.conf" update -f -r ShareCraft
test "$(pkg -C "$work/pkg.conf" rquery -r ShareCraft '%n %v' sharecraft-desktop)" = "sharecraft-desktop $version"
printf '%s\n' "$fingerprint" > "$root/KEY-FINGERPRINT"
chmod -R a+rX "$root"
tar -czf "$archive" -C "$root" .
mv -f "$archive" "$output"
printf '%s\n' "$output"
