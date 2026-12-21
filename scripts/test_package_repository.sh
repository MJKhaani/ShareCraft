#!/bin/bash
# CI-only ephemeral key, never used for release distributions.
set -euo pipefail
[[ $# == 2 || $# == 3 ]]
export SHARECRAFT_REPOSITORY_KEY_PASSWORD=""
kind="$1"
package="$(realpath "$2")"
work="$(mktemp -d)"
export GNUPGHOME="$work/gnupg"
mkdir -m 700 "$GNUPGHOME"
cleanup() {
    gpgconf --kill gpg-agent >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key 'ShareCraft Development Repository (ephemeral)' rsa2048 sign 90d
fingerprint="$(gpg --batch --with-colons --list-secret-keys | awk -F: '$1=="fpr"{print $10; exit}')"
bash scripts/package_repository.sh "$kind" "$package" "$work/snapshot.tar.gz" "$fingerprint"
mkdir "$work/repo"
tar -xzf "$work/snapshot.tar.gz" -C "$work/repo"
test "$(cat "$work/repo/KEY-FINGERPRINT")" = "$fingerprint"
before="$(sha256sum "$work/snapshot.tar.gz")"
if bash scripts/package_repository.sh "$kind" "$package" "$work/snapshot.tar.gz" 0000000000000000000000000000000000000000; then
    echo "Unexpected signing with wrong fingerprint" >&2
    exit 1
fi
test "$(sha256sum "$work/snapshot.tar.gz")" = "$before"
case "$kind" in
    apt)
        chmod a+rx "$work"
        mkdir -p "$work/lists/partial" "$work/cache/archives/partial"
        printf 'deb [signed-by=%s] file:%s preview main\n' "$work/repo/sharecraft-archive-keyring.gpg" "$work/repo" > "$work/sources.list"
        opts=(-o "Dir::Etc::sourcelist=$work/sources.list" -o Dir::Etc::sourceparts=- -o "Dir::State::lists=$work/lists" -o "Dir::Cache=$work/cache" -o Debug::NoLocking=true -o "APT::Sandbox::User=$(id -un)")
        apt-get "${opts[@]}" update
        apt-cache "${opts[@]}" show sharecraft-desktop | grep -Fx "Version: $(dpkg-deb -f "$package" Version)"
        printf '\nmodified\n' >> "$work/repo/dists/preview/Release"
        if gpg --batch --verify "$work/repo/dists/preview/Release.gpg" "$work/repo/dists/preview/Release"; then exit 1; fi
        ;;
    rpm)
        test -s "$work/repo/repodata/repomd.xml.asc"
        printf '\nmodified\n' >> "$work/repo/repodata/repomd.xml"
        if gpg --batch --verify "$work/repo/repodata/repomd.xml.asc" "$work/repo/repodata/repomd.xml"; then exit 1; fi
        ;;
esac

# Optional output is a development snapshot with an ephemeral signing key.
# The verified original archive was not modified by the negative tests above.
if [[ $# == 3 ]]; then
    mkdir -p "$(dirname "$3")"
    staged="$(mktemp "$(dirname "$3")/.sharecraft-dev-repo.XXXXXXXX")"
    cp "$work/snapshot.tar.gz" "$staged"
    mv -f "$staged" "$3"
fi
