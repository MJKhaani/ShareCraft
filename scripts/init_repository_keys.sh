#!/bin/bash
# Run on a trusted maintainer workstation, not CI. No network or secret upload.
set -euo pipefail
umask 077
if [[ $# != 1 ]]; then
    echo "Usage: init_repository_keys.sh NEW_PRIVATE_DIRECTORY" >&2
    exit 2
fi
command -v gpg >/dev/null
command -v openssl >/dev/null
command -v gpgconf >/dev/null
[[ -t 0 ]] || { echo "An interactive terminal is required" >&2; exit 2; }
target="$1"
if [[ -e "$target" || -L "$target" ]]; then
    echo "Refusing an existing key directory" >&2
    exit 2
fi
mkdir -m 700 "$target"
target="$(cd "$target" && pwd)"
export GNUPGHOME="$target/gnupg"
mkdir -m 700 "$GNUPGHOME"
complete=0
cleanup() {
    gpgconf --kill gpg-agent >/dev/null 2>&1 || true
    if [[ "$complete" == 0 ]]; then rm -rf -- "$target"; fi
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
read -r -s -p "OpenPGP signing-key passphrase: " password
printf '\n'
read -r -s -p "Confirm passphrase: " again
printf '\n'
[[ -n "$password" && "$password" == "$again" ]] || { echo "Passphrases must be nonempty and match" >&2; exit 2; }
unset again
printf '%s\n' "$password" | gpg --batch --pinentry-mode loopback --passphrase-fd 0 --quick-generate-key 'ShareCraft Repository Signing' rsa3072 sign 2y
unset password
fingerprint="$(gpg --batch --with-colons --list-secret-keys | awk -F: '$1=="fpr"{print $10; exit}')"
[[ "$fingerprint" =~ ^[A-F0-9]{40}$ ]]
gpg --batch --export "$fingerprint" > "$target/sharecraft-archive-keyring.gpg"
gpg --batch --armor --export "$fingerprint" > "$target/RPM-GPG-KEY-ShareCraft"
printf '%s\n' "$fingerprint" > "$target/OPENPGP-FINGERPRINT"
# pkg repo uses a PEM key; keep it in this private directory with mode 0400.
openssl genrsa -out "$target/freebsd-repo-private.pem" 3072
chmod 400 "$target/freebsd-repo-private.pem"
openssl rsa -in "$target/freebsd-repo-private.pem" -pubout -out "$target/sharecraft-repo.pub"
openssl dgst -sha256 -r "$target/sharecraft-repo.pub" | awk '{print $1}' > "$target/FREEBSD-PUBLIC-SHA256"
complete=1
printf 'Public OpenPGP fingerprint: %s\n' "$fingerprint"
printf 'Public FreeBSD fingerprint: %s\n' "$(cat "$target/FREEBSD-PUBLIC-SHA256")"
echo "Keys created in $target. Back up securely; do not commit this directory."
echo "Private keys were not uploaded or printed."
