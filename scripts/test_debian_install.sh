#!/bin/sh
# CI only: exercise the actual package manager on a disposable Ubuntu runner.
set -eu
if [ "$#" -ne 2 ] || [ ! -f "$1" ] || [ ! -f "$2" ]; then
    echo "Usage: test_debian_install.sh CURRENT.deb PRIOR_FIXTURE.deb" >&2
    exit 2
fi
package=$(realpath "$1")
prior=$(realpath "$2")
name=sharecraft-desktop
for candidate in "$package" "$prior"; do
    test "$(dpkg-deb -f "$candidate" Package)" = "$name"
    test "$(dpkg-deb -f "$candidate" Architecture)" = "$(dpkg --print-architecture)"
done
version=$(dpkg-deb -f "$package" Version)
prior_version=$(dpkg-deb -f "$prior" Version)
dpkg --compare-versions "$prior_version" lt "$version"
if dpkg-query -W "$name" >/dev/null 2>&1; then
    echo "Refusing to modify a pre-existing package record" >&2
    exit 1
fi
profile=$(mktemp -d)
cleanup() {
    sudo dpkg --remove "$name" >/dev/null 2>&1 || true
    rm -rf -- "$profile"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
mkdir -p "$profile/config" "$profile/data" "$profile/cache"
for directory in config data cache; do
    printf 'preserve user data\n' > "$profile/$directory/sentinel"
done
check_profile() {
    for directory in config data cache; do
        test "$(cat "$profile/$directory/sentinel")" = 'preserve user data'
    done
}
check_installed() {
    test "$(dpkg-query -W -f='${Status}' "$name")" = 'install ok installed'
    test "$(dpkg-query -W -f='${Version}' "$name")" = "$1"
    test -x /usr/bin/sharecraft-desktop
    desktop-file-validate /usr/share/applications/sharecraft.desktop
    cmp /usr/bin/sharecraft-desktop desktop/target/release/sharecraft-desktop
    cmp /usr/share/pixmaps/sharecraft.png resources/logo.png
    env HOME="$profile" XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data" XDG_CACHE_HOME="$profile/cache" \
        /usr/bin/sharecraft-desktop --version
    check_profile
}

# The lower version is a synthetic package built from the same native binary;
# this checks package-manager transitions, not migration from a historical app.
sudo apt-get install -y --no-install-recommends "$prior"
check_installed "$prior_version"
# A normal package upgrade must also restore a missing package-owned asset.
sudo rm -- /usr/share/pixmaps/sharecraft.png
sudo apt-get install -y --no-install-recommends "$package"
check_installed "$version"

sudo apt-get remove -y "$name"
test ! -e /usr/bin/sharecraft-desktop
test ! -e /usr/share/applications/sharecraft.desktop
test ! -e /usr/share/pixmaps/sharecraft.png
check_profile
echo 'Debian installation, version upgrade, asset repair, native version command and removal passed.'
