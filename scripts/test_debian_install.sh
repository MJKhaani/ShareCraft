#!/bin/sh
# CI only: exercise the actual package manager on a disposable Ubuntu runner.
set -eu
if [ "$#" -ne 1 ] || [ ! -f "$1" ]; then
    echo "Usage: test_debian_install.sh PACKAGE.deb" >&2
    exit 2
fi
package=$(realpath "$1")
name=sharecraft-desktop
if dpkg-query -W -f='${Status}' "$name" 2>/dev/null | grep -q 'install ok installed'; then
    echo "Refusing to modify a pre-existing installation" >&2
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
printf 'preserve user data\n' > "$profile/config/sentinel"
sudo apt-get install -y --no-install-recommends "$package"
test "$(dpkg-query -W -f='${Status}' "$name")" = 'install ok installed'
test "$(dpkg-query -W -f='${Version}' "$name")" = "$(dpkg-deb -f "$package" Version)"
test -x /usr/bin/sharecraft-desktop
test -f /usr/share/pixmaps/sharecraft.png
desktop-file-validate /usr/share/applications/sharecraft.desktop
cmp /usr/bin/sharecraft-desktop desktop/target/release/sharecraft-desktop
env HOME="$profile" XDG_CONFIG_HOME="$profile/config" XDG_DATA_HOME="$profile/data" XDG_CACHE_HOME="$profile/cache" \
    /usr/bin/sharecraft-desktop --version
sudo apt-get remove -y "$name"
test ! -e /usr/bin/sharecraft-desktop
test ! -e /usr/share/applications/sharecraft.desktop
test ! -e /usr/share/pixmaps/sharecraft.png
test "$(cat "$profile/config/sentinel")" = 'preserve user data'
echo 'Debian installation, native version command and removal passed.'
