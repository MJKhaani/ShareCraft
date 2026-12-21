#!/bin/bash
# Build on a native RPM-based x86_64 host, never from an Ubuntu binary.
set -euo pipefail
if [[ $# -lt 2 || $# -gt 3 || ! -f "$1" || ( $# == 3 && "$3" != "--upgrade-fixture" ) ]]; then
    echo "Usage: package_rpm.sh NATIVE_BINARY OUTPUT_DIRECTORY [--upgrade-fixture]" >&2
    exit 2
fi
test "$(uname -m)" = x86_64
test "$(rpm --eval '%{_arch}')" = x86_64
repo="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$2"
output="$(cd "$2" && pwd)"
work="$(mktemp -d "$output/.sharecraft-rpm.XXXXXXXX")"
trap 'rm -rf -- "$work"' EXIT
mkdir -p "$work"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
install -m 0755 "$1" "$work/SOURCES/sharecraft-desktop"
install -m 0644 "$repo/resources/logo.png" "$work/SOURCES/sharecraft.png"
PYTHONPATH="$repo/scripts" python3 -c 'from package_desktop import DESKTOP_ENTRY; print(DESKTOP_ENTRY, end="")' > "$work/SOURCES/sharecraft.desktop"
desktop-file-validate "$work/SOURCES/sharecraft.desktop"
build_options=(--define "_topdir $work")
if [[ $# == 3 ]]; then
    build_options+=(--define "sharecraft_upgrade_fixture 1")
elif [[ "${GITHUB_REF:-}" == refs/tags/v* ]]; then
    version="$(python3 "$repo/scripts/release_version.py" bundle "$GITHUB_REF_NAME")"
    release="$(python3 "$repo/scripts/release_version.py" rpm-release "$GITHUB_REF_NAME")"
    build_options+=(--define "sharecraft_version $version" --define "sharecraft_release $release")
fi
rpmbuild -bb "${build_options[@]}" "$repo/packaging/rpm/sharecraft.spec"
shopt -s nullglob
packages=("$work"/RPMS/x86_64/*.rpm)
test "${#packages[@]}" = 1
candidate="${packages[0]}"
test "$(rpm -qp --qf '%{NAME} %{ARCH}' "$candidate")" = "sharecraft-desktop x86_64"
if [[ $# == 3 ]]; then
    test "$(rpm -qp --qf '%{VERSION}' "$candidate")" = "0.0.0"
elif [[ "${GITHUB_REF:-}" == refs/tags/v* ]]; then
    test "$(rpm -qp --qf '%{VERSION}' "$candidate")" = "$version"
    actual_release="$(rpm -qp --qf '%{RELEASE}' "$candidate")"
    [[ "$actual_release" == "$release" || "$actual_release" == "$release".* ]]
fi
rpm -qp --requires "$candidate"
rpm -qpl "$candidate"
mkdir "$work/extracted"
(cd "$work/extracted" && rpm2cpio "$candidate" | cpio -id --quiet)
cmp "$1" "$work/extracted/usr/bin/sharecraft-desktop"
test -x "$work/extracted/usr/bin/sharecraft-desktop"
cmp "$work/SOURCES/sharecraft.desktop" "$work/extracted/usr/share/applications/sharecraft.desktop"
cmp "$work/SOURCES/sharecraft.png" "$work/extracted/usr/share/pixmaps/sharecraft.png"
mv -f "$candidate" "$output/$(basename "$candidate")"
