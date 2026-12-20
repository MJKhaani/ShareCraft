#!/usr/bin/env python3
"""Build an amd64 Debian/Ubuntu package from the native desktop binary."""
import argparse
import filecmp
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from package_desktop import DESKTOP_ENTRY


def build(binary, logo, output, version):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:~[a-z0-9]+(?:[.+-][a-z0-9]+)*)?", version):
        raise ValueError("invalid Debian package version")
    if not binary.is_file() or not logo.is_file():
        raise ValueError("native executable and logo required")
    if subprocess.check_output(["dpkg", "--print-architecture"], text=True).strip() != "amd64":
        raise RuntimeError("requires amd64 Debian-compatible build host")
    output.mkdir(parents=True, exist_ok=True)
    result = output / f"sharecraft-desktop_{version}_amd64.deb"
    with tempfile.TemporaryDirectory(prefix=".sharecraft-deb-", dir=output) as tmp:
        stage = Path(tmp).resolve()
        root = stage / "root"
        debian = stage / "debian"
        debian.mkdir()
        (debian / "control").write_text(
            "Source: sharecraft-desktop\nSection: net\nPriority: optional\n"
            "Maintainer: ShareCraft contributors\nStandards-Version: 4.6.2\n\n"
            "Package: sharecraft-desktop\nArchitecture: amd64\n"
            "Description: Private local file and text sharing\n", encoding="utf-8")
        executable = root / "usr/bin/sharecraft-desktop"
        executable.parent.mkdir(parents=True)
        shutil.copyfile(binary, executable)
        executable.chmod(0o755)
        dependencies = subprocess.check_output(
            ["dpkg-shlibdeps", "-O", "-e" + str(executable)],
            cwd=stage, text=True)
        lines = [line.removeprefix("shlibs:Depends=") for line in dependencies.splitlines()
                 if line.startswith("shlibs:Depends=")]
        if len(lines) != 1 or not lines[0]:
            raise RuntimeError("missing native dependency metadata")
        for relative, content in (
            ("usr/share/applications/sharecraft.desktop", DESKTOP_ENTRY),
            ("DEBIAN/control", f"Package: sharecraft-desktop\nVersion: {version}\n"
             "Section: net\nPriority: optional\nArchitecture: amd64\n"
             "Maintainer: ShareCraft contributors\n"
             f"Depends: {lines[0]}\n"
             "Description: Private local file and text sharing\n"
             " Native desktop development preview.\n"),
        ):
            destination = root / relative
            destination.parent.mkdir(parents=True, exist_ok=True)
            destination.write_text(content, encoding="utf-8")
            destination.chmod(0o644)
        image = root / "usr/share/pixmaps/sharecraft.png"
        image.parent.mkdir(parents=True)
        shutil.copyfile(logo, image)
        image.chmod(0o644)
        candidate = stage / result.name
        subprocess.run(["dpkg-deb", "--root-owner-group", "--build", str(root), str(candidate)], check=True)
        for field, expected in (("Package", "sharecraft-desktop"), ("Architecture", "amd64"), ("Version", version)):
            actual = subprocess.check_output(["dpkg-deb", "-f", str(candidate), field], text=True).strip()
            if actual != expected:
                raise RuntimeError("unexpected package metadata: " + field)
        extracted = stage / "extracted"
        subprocess.run(["dpkg-deb", "-x", str(candidate), str(extracted)], check=True)
        installed = extracted / "usr/bin/sharecraft-desktop"
        if not filecmp.cmp(binary, installed, shallow=False) or not installed.stat().st_mode & 0o111:
            raise RuntimeError("invalid packaged executable")
        for relative in ("usr/share/applications/sharecraft.desktop", "usr/share/pixmaps/sharecraft.png"):
            if not filecmp.cmp(root / relative, extracted / relative, shallow=False):
                raise RuntimeError("invalid packaged asset: " + relative)
        os.replace(candidate, result)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--logo", type=Path, default=Path("resources/logo.png"))
    parser.add_argument("--output", type=Path, default=Path("debian-dist"))
    parser.add_argument("--version", default="0.1.0~alpha.0")
    args = parser.parse_args()
    print(build(args.binary, args.logo, args.output, args.version))
