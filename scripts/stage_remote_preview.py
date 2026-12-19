#!/usr/bin/env python3
"""Make a commit-scoped test artifact, separate from tagged release archives."""
import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess
import zipfile

TARGETS = {"linux-x86_64", "macos-x86_64", "macos-aarch64", "windows-x86_64"}


def main():
    target = os.environ["PREVIEW_TARGET"]
    commit = os.environ["GITHUB_SHA"]
    if target not in TARGETS or not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("unsupported preview target or invalid Git commit")
    if subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip() != commit:
        raise ValueError("working tree commit does not match preview commit")

    suffix = ".exe" if target.startswith("windows-") else ""
    desktop = "sharecraft-desktop" + suffix
    signaling = "sharecraft-signaling" + suffix
    cli = "sharecraft" + suffix
    files = {
        desktop: Path("desktop/target/release") / desktop,
        signaling: Path("target/release") / signaling,
        cli: Path("target/release") / cli,
        "desktop.Cargo.lock": Path("desktop/Cargo.lock"),
        "signaling.Cargo.lock": Path("Cargo.lock"),
    }
    for path in files.values():
        if not path.is_file() or path.stat().st_size == 0:
            raise ValueError(f"missing or empty preview input: {path}")
    result = subprocess.run(
        [str(files[desktop].resolve()), "--version"],
        check=True, capture_output=True, text=True, timeout=15,
    )
    if not result.stdout.startswith("sharecraft-desktop "):
        raise ValueError("desktop version probe did not identify ShareCraft")
    toolchain = subprocess.check_output(["rustc", "-Vv"], text=True)
    manifest = (
        f"ShareCraft experimental remote-connectivity preview\nCommit: {commit}\n"
        f"Target: {target}\nDesktop: {result.stdout.strip()} (remote-connectivity)\n"
        f"Signaling executable: {signaling} (signaling-tls)\nCLI: {cli} (test identity setup)\n\n{toolchain}\n"
        "For private testing only. Not a tagged release or signed installer.\n"
        "See docs/DESKTOP.md at this commit for the two-desktop test procedure.\n"
    )
    output = Path("remote-preview-dist")
    output.mkdir(exist_ok=True)
    archive_path = output / f"sharecraft-remote-preview-{target}-{commit}.zip"
    sums = []
    with zipfile.ZipFile(archive_path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for name, path in files.items():
            with path.open("rb") as source:
                digest = hashlib.file_digest(source, "sha256").hexdigest()
            sums.append(f"{digest}  {name}\n")
            # ZIP includes POSIX execute bits for both tools on Unix.
            mode = 0o755 if name in {desktop, signaling, cli} else 0o644
            info = zipfile.ZipInfo(name)
            info.create_system = 3
            info.external_attr = (stat.S_IFREG | mode) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            with path.open("rb") as source, archive.open(info, "w", force_zip64=True) as dest:
                while chunk := source.read(1024 * 1024):
                    dest.write(chunk)
        archive.writestr("BUILD.txt", manifest)
        archive.writestr("SHA256SUMS", "".join(sums))
    with zipfile.ZipFile(archive_path) as archive:
        if archive.testzip() or set(archive.namelist()) != {*files, "BUILD.txt", "SHA256SUMS"}:
            raise ValueError("preview archive integrity check failed")
    print(f"Staged {archive_path}")


if __name__ == "__main__":
    main()
