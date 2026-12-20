#!/bin/bash
# CI only: run inside a disposable Fedora container as root.
set -euo pipefail
if [[ $# != 2 || ! -f "$1" || ! -f "$2" || $EUID != 0 ]]; then
    echo "Usage (disposable root container): test_rpm_upgrade.sh CURRENT.rpm PRIOR_FIXTURE.rpm" >&2
    exit 2
fi
package="$(realpath "$1")"
prior="$(realpath "$2")"
name=sharecraft-desktop
for candidate in "$package" "$prior"; do
    test "$(rpm -qp --qf '%{NAME} %{ARCH}' "$candidate")" = "$name x86_64"
done
test "$(rpm -qp --qf '%{VERSION}' "$prior")" = "0.0.0"
test "$(rpm -qp --qf '%{VERSION}' "$package")" != "0.0.0"
format='%{EPOCHNUM}:%{VERSION}-%{RELEASE}'
version="$(rpm -qp --qf "$format" "$package")"
prior_version="$(rpm -qp --qf "$format" "$prior")"
test "$version" != "$prior_version"
if rpm -q "$name" >/dev/null 2>&1; then
    echo "Refusing to modify a pre-existing installation" >&2
    exit 1
fi
for path in /usr/bin/sharecraft-desktop /usr/share/applications/sharecraft.desktop /usr/share/pixmaps/sharecraft.png; do
    test ! -e "$path" && test ! -L "$path" || { echo "Refusing pre-existing package path: $path" >&2; exit 1; }
done
profile="$(mktemp -d)"
cleanup() {
    if rpm -q "$name" >/dev/null 2>&1; then
        dnf remove -y --noautoremove "$name" >/dev/null 2>&1 || true
    fi
    rm -rf -- "$profile"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
mkdir -p "$profile"/{config,data,cache}
for directory in config data cache; do
    printf 'preserve user data\n' > "$profile/$directory/sentinel"
done
check_profile() {
    for directory in config data cache; do
        test "$(cat "$profile/$directory/sentinel")" = "preserve user data"
    done
}
check_installed() {
    test "$(rpm -q --qf "$format" "$name")" = "$1"
    test -x /usr/bin/sharecraft-desktop
    cmp /usr/bin/sharecraft-desktop desktop/target/release/sharecraft-desktop
    cmp /usr/share/pixmaps/sharecraft.png resources/logo.png
    desktop-file-validate /usr/share/applications/sharecraft.desktop
    rpm -V "$name"
    env HOME="$profile" XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data" XDG_CACHE_HOME="$profile/cache" \
        /usr/bin/sharecraft-desktop --version
    check_profile
}

# Both packages use the same native binary. DNF must perform a version upgrade,
# not a reinstall or downgrade; check the actual installed EVR after each step.
dnf install -y "$prior"
check_installed "$prior_version"
rm -- /usr/share/pixmaps/sharecraft.png
dnf upgrade -y "$package"
check_installed "$version"
dnf remove -y --noautoremove "$name"
if rpm -q "$name" >/dev/null 2>&1; then
    echo "Package still installed after removal" >&2
    exit 1
fi
for path in /usr/bin/sharecraft-desktop /usr/share/applications/sharecraft.desktop /usr/share/pixmaps/sharecraft.png; do
    test ! -e "$path" && test ! -L "$path" || exit 1
done
check_profile
echo "Fedora RPM installation, upgrade, asset repair, native version command and removal passed."
