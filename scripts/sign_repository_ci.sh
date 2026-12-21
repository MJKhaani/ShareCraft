#!/bin/bash
# Private key material is only used on the isolated release runner.
set -euo pipefail
umask 077
: "${SHARECRAFT_REPOSITORY_KEY_BASE64:?Missing repository signing key}"
: "${SHARECRAFT_REPOSITORY_KEY_FINGERPRINT:?Missing pinned signing key fingerprint}"
[[ $# == 3 ]]
export GNUPGHOME="$(mktemp -d)"
cleanup() {
    gpgconf --kill gpg-agent >/dev/null 2>&1 || true
    rm -rf -- "$GNUPGHOME"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
printf '%s' "$SHARECRAFT_REPOSITORY_KEY_BASE64" | base64 -d |
    gpg --batch --import >/dev/null
unset SHARECRAFT_REPOSITORY_KEY_BASE64
repo="$(cd "$(dirname "$0")/.." && pwd)"
bash "$repo/scripts/package_repository.sh" "$1" "$2" "$3" "$SHARECRAFT_REPOSITORY_KEY_FINGERPRINT"
