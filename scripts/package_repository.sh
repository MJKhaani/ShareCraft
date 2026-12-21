#!/bin/bash
# Produce a signed, deployable single-version repository snapshot. Does not
# publish to a host or modify system package configuration.
set -euo pipefail
umask 077
if [[ $# != 4 ]]; then
    echo "Usage: package_repository.sh apt|rpm PACKAGE OUTPUT.tar.gz KEY_FINGERPRINT" >&2
    exit 2
fi
kind="$1"
package="$(realpath "$2")"
output="$3"
fingerprint="${4^^}"
[[ "$fingerprint" =~ ^[A-F0-9]{40}$ ]] || { echo "Expected full OpenPGP v4 fingerprint" >&2; exit 2; }
: "${GNUPGHOME:?Use an isolated GnuPG home containing the signing key}"
[[ -d "$GNUPGHOME" && -f "$package" ]]
# All signatures must use the explicitly pinned primary key or its signing subkey.
actual="$(gpg --batch --with-colons --list-secret-keys "$fingerprint" | awk -F: '$1=="fpr"{print $10; exit}')"
[[ "$actual" == "$fingerprint" ]]
mkdir -p "$(dirname "$output")"
output="$(realpath "$(dirname "$output")")/$(basename "$output")"
work="$(mktemp -d "$(dirname "$output")/.sharecraft-repo.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
trap 'exit 1' HUP INT TERM
root="$work/repository"
mkdir "$root"
sign() {
    # Passphrase remains on stdin, not on argv or in a repository artifact.
    printf '%s\n' "${SHARECRAFT_REPOSITORY_KEY_PASSWORD:-}" |
        gpg --batch --yes --pinentry-mode loopback --passphrase-fd 0 --local-user "$fingerprint" "$@"
}
verify() {
    local status
    status="$(gpg --batch --status-fd 1 --verify "$@" 2>/dev/null)"
    awk -v wanted="$fingerprint" '$2=="VALIDSIG" && ($3==wanted || $NF==wanted){ok=1} END{exit !ok}' <<<"$status"
}
case "$kind" in
    apt)
        [[ "$(dpkg-deb -f "$package" Package)" == sharecraft-desktop ]]
        [[ "$(dpkg-deb -f "$package" Architecture)" == amd64 ]]
        version="$(dpkg-deb -f "$package" Version)"
        [[ "$version" =~ ^[0-9][A-Za-z0-9.+~_-]*$ ]]
        pool="$root/pool/main/s/sharecraft-desktop"
        dist="$root/dists/preview"
        index="$dist/main/binary-amd64"
        mkdir -p "$pool" "$index"
        cp "$package" "$pool/sharecraft-desktop_${version}_amd64.deb"
        (cd "$root" && dpkg-scanpackages --arch amd64 pool /dev/null) > "$index/Packages"
        gzip -n -9 -c "$index/Packages" > "$index/Packages.gz"
        # apt-ftparchive creates the signed manifest of indexes.
        apt-ftparchive -o APT::FTPArchive::Release::Origin=ShareCraft \
            -o APT::FTPArchive::Release::Label=ShareCraft \
            -o APT::FTPArchive::Release::Suite=preview \
            -o APT::FTPArchive::Release::Codename=preview \
            -o APT::FTPArchive::Release::Architectures=amd64 \
            -o APT::FTPArchive::Release::Components=main \
            release "$dist" > "$work/Release"
        mv "$work/Release" "$dist/Release"
        sign --output "$dist/InRelease" --clearsign "$dist/Release"
        sign --output "$dist/Release.gpg" --armor --detach-sign "$dist/Release"
        verify "$dist/InRelease"
        verify "$dist/Release.gpg" "$dist/Release"
        gpg --batch --export "$fingerprint" > "$root/sharecraft-archive-keyring.gpg"
        ;;
    rpm)
        [[ "$(rpm -qp --qf '%{NAME} %{ARCH}' "$package")" == "sharecraft-desktop x86_64" ]]
        version="$(rpm -qp --qf '%{VERSION}-%{RELEASE}' "$package")"
        [[ "$version" =~ ^[A-Za-z0-9.+_~^-]+$ ]]
        mkdir -p "$root/Packages" "$work/rpmdb"
        candidate="$root/Packages/sharecraft-desktop-${version}.x86_64.rpm"
        cp "$package" "$candidate"
        # Warm isolated gpg-agent for the native rpm signing subprocess.
        printf 'ShareCraft signing check\n' > "$work/check"
        sign --output "$work/check.sig" --detach-sign "$work/check"
        rpmsign --define '_openpgp_sign gpg' --key-id "$fingerprint" --resign "$candidate"
        gpg --batch --armor --export "$fingerprint" > "$root/RPM-GPG-KEY-ShareCraft"
        rpmkeys --dbpath "$work/rpmdb" --import "$root/RPM-GPG-KEY-ShareCraft"
        rpmkeys --dbpath "$work/rpmdb" --checksig --verbose "$candidate" > "$work/rpm-check"
        grep -Ei 'signature.*: OK' "$work/rpm-check" >/dev/null
        createrepo_c "$root"
        sign --output "$root/repodata/repomd.xml.asc" --armor --detach-sign "$root/repodata/repomd.xml"
        verify "$root/repodata/repomd.xml.asc" "$root/repodata/repomd.xml"
        ;;
    *) echo "Unsupported repository: $kind" >&2; exit 2 ;;
esac
printf '%s\n' "$fingerprint" > "$root/KEY-FINGERPRINT"
# Public metadata and payload only. Nothing from GNUPGHOME is archived.
chmod -R a+rX "$root"
tar -czf "$work/repository.tar.gz" -C "$root" .
mv -f "$work/repository.tar.gz" "$output"
printf '%s\n' "$output"
