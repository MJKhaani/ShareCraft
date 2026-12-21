#!/bin/sh
# Disposable native FreeBSD CI VM, not a developer's installed system.
set -eu
test "$#" -eq 2
current="$(realpath "$1")"
older="$(realpath "$2")"
name=sharecraft-desktop
binary=/usr/local/bin/sharecraft-desktop
launcher=/usr/local/share/applications/sharecraft.desktop
icon=/usr/local/share/pixmaps/sharecraft.png
if pkg info -e "$name"; then
    echo "Refusing to replace an existing installation" >&2
    exit 1
fi
for path in "$binary" "$launcher" "$icon"; do
    test ! -e "$path" && test ! -L "$path"
done
tmp="$(mktemp -d)"
cleanup() {
    if pkg info -e "$name"; then pkg delete -y "$name"; fi
    rm -rf "$tmp"
}
trap cleanup EXIT
export HOME="$tmp" XDG_DATA_HOME="$tmp/data" XDG_CONFIG_HOME="$tmp/config"
pkg add "$older"
old_version="$(pkg query '%v' "$name")"
pkg add "$current"
new_version="$(pkg query '%v' "$name")"
test "$(pkg version -t "$old_version" "$new_version")" = '<'
test -x "$binary"
test -f "$launcher"
test -f "$icon"
cmp "$binary" desktop/target/release/sharecraft-desktop
cmp "$icon" resources/logo.png
"$binary" --integration status | grep -F 'launcher: Installed by native package'
if "$binary" --integration disable launcher; then
    echo "Unexpected package-owned launcher change" >&2
    exit 1
fi
test -f "$launcher"
pkg check -d "$name"
pkg delete -y "$name"
for path in "$binary" "$launcher" "$icon"; do test ! -e "$path"; done
test ! -e "$XDG_DATA_HOME/applications/com.sharecraft.desktop.desktop"
