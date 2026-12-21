#!/usr/bin/env python3
"""Build a native FreeBSD desktop pkg from a native release executable."""
import argparse
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile

from package_desktop import DESKTOP_ENTRY

NAME = "sharecraft-desktop"
ROOT = Path(__file__).resolve().parent.parent
PREFIX = "/usr/local"
FILES = ("bin/sharecraft-desktop", "share/applications/sharecraft.desktop",
         "share/pixmaps/sharecraft.png")


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def dependencies(binary):
    """Resolve linked third-party libraries via the installed native pkg database."""
    result = {}
    output = run("ldd", str(binary))
    if "not found" in output:
        raise ValueError("unresolved shared library in native executable")
    for line in output.splitlines():
        match = re.search(r"=>\s+(/\S+)\s+\(", line)
        if not match:
            continue
        library = match.group(1)
        if library.startswith(("/lib/", "/usr/lib/")):
            continue
        owner = run("pkg", "which", "-q", library)
        name, origin, version = run("pkg", "query", "%n %o %v", owner).split()
        result[name] = {"origin": origin, "version": version}
    return result


def package(binary, logo, output, version):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:\.a[a-z0-9]+(?:\.[a-z0-9]+)*)?", version):
        raise ValueError("invalid FreeBSD package version")
    if platform.system() != "FreeBSD" or platform.machine() != "amd64":
        raise ValueError("native FreeBSD amd64 build required")
    binary = binary.resolve(strict=True)
    logo = logo.resolve(strict=True)
    if not binary.is_file() or not logo.is_file():
        raise ValueError("binary and logo must be regular files")
    deps = dependencies(binary)
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".sharecraft-pkg-", dir=output) as tmp:
        work = Path(tmp).resolve()
        stage = work / "stage"
        meta = work / "meta"
        artifacts = work / "artifacts"
        meta.mkdir()
        artifacts.mkdir()
        prefix = stage / PREFIX.lstrip("/")
        for name in FILES:
            (prefix / name).parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(binary, prefix / FILES[0])
        shutil.copyfile(logo, prefix / FILES[2])
        (prefix / FILES[1]).write_text(DESKTOP_ENTRY, encoding="utf-8")
        for name in FILES:
            (prefix / name).chmod(0o755 if name == FILES[0] else 0o644)
        manifest = {
            "name": NAME, "version": version, "origin": "net/sharecraft-desktop",
            "comment": "Private local file and text sharing",
            "desc": "ShareCraft native desktop application",
            "maintainer": "MJKhaani@users.noreply.github.com",
            "www": "https://github.com/MJKhaani/ShareCraft",
            "prefix": PREFIX, "categories": ["net"], "deps": deps,
        }
        (meta / "+MANIFEST").write_text(json.dumps(manifest), encoding="utf-8")
        plist = meta / "plist"
        plist.write_text("\n".join(FILES) + "\n", encoding="utf-8")
        subprocess.run(["pkg", "create", "-m", str(meta), "-p", str(plist),
                        "-r", str(stage), "-o", str(artifacts)], check=True)
        candidate = artifacts / f"{NAME}-{version}.pkg"
        if not candidate.is_file() or not candidate.stat().st_size:
            raise ValueError("expected native pkg archive missing")
        subprocess.run(["pkg", "info", "-F", str(candidate)], check=True)
        destination = output / candidate.name
        os.replace(candidate, destination)
        return destination


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--logo", type=Path, default=ROOT / "resources/logo.png")
    parser.add_argument("--output", type=Path, default=Path("freebsd-dist"))
    parser.add_argument("--version", default="0.1.0.aalpha.0")
    args = parser.parse_args()
    print(package(args.binary, args.logo, args.output, args.version))
