#!/usr/bin/env python3
"""Build portable desktop distributions from the already-built native executable."""
import argparse
import os
import re
import stat
import subprocess
import sys
import plistlib
from pathlib import Path
import shutil
import tarfile
import tempfile
import zipfile
import xml.etree.ElementTree as ET

TARGETS = ("windows-x86_64", "macos-aarch64", "macos-x86_64", "linux-x86_64", "freebsd-x86_64")
DESKTOP_ENTRY = """[Desktop Entry]
Type=Application
Name=ShareCraft
Comment=Private local file and text sharing
Exec=sharecraft-desktop -- %F
Icon=sharecraft
Terminal=false
Categories=Network;Utility;
"""

def archive_mode(path, executable):
    return 0o755 if path == executable or path.is_dir() else 0o644

def validate_msix(msix, binary):
    """Check build consistency. Windows verifies signature and trust on install."""
    ns = {"p": "http://schemas.microsoft.com/appx/manifest/foundation/windows10",
          "com": "http://schemas.microsoft.com/appx/manifest/com/windows10",
          "d4": "http://schemas.microsoft.com/appx/manifest/desktop/windows10/4",
          "d5": "http://schemas.microsoft.com/appx/manifest/desktop/windows10/5"}
    clsid = "7B7DF747-6F6B-4F7C-AB37-AC9AC56BB7A1"
    with zipfile.ZipFile(msix) as package:
        names = [n.casefold() for n in package.namelist()]
        if len(set(names)) != len(names) or package.testzip() is not None:
            raise ValueError("invalid or duplicate MSIX members")
        if package.getinfo("AppxManifest.xml").file_size > 65536:
            raise ValueError("oversized MSIX manifest")
        root = ET.fromstring(package.read("AppxManifest.xml"))
        family = root.find("p:Dependencies/p:TargetDeviceFamily[@Name='Windows.Desktop']", ns)
        if family is None or family.get("MinVersion") != "10.0.19041.0":
            raise ValueError("MSIX must target Windows 10 build 19041")
        identity = root.find("p:Identity", ns)
        app = root.find("p:Applications/p:Application", ns)
        if (identity is None or identity.get("Name") != "ShareCraft.Desktop"
                or identity.get("ProcessorArchitecture") != "x64" or app is None
                or app.get("Executable") != "sharecraft-desktop.exe"):
            raise ValueError("unexpected MSIX application")
        server = app.find(f".//com:Class[@Id='{clsid}']", ns)
        if (server is None or server.get("Path") != "ShareCraftCommand.dll"
                or not package.getinfo("ShareCraftCommand.dll").file_size):
            raise ValueError("missing Explorer COM server")
        menu = app.find(".//d4:Extension[@Category='windows.fileExplorerContextMenus']/d4:FileExplorerContextMenus", ns)
        for kind in ("*", "Directory"):
            if menu is None or menu.find(f"d5:ItemType[@Type='{kind}']/d5:Verb[@Clsid='{clsid}']", ns) is None:
                raise ValueError(f"missing Explorer registration for {kind}")
        with package.open("sharecraft-desktop.exe") as wrapped, binary.open("rb") as source:
            while True:
                block = source.read(1024 * 1024)
                if block != wrapped.read(1024 * 1024):
                    raise ValueError("MSIX and portable desktop executables differ")
                if not block:
                    break


def package(target, binary, logo, output, version, icon=None, msix=None):
    if target not in TARGETS or not binary.is_file() or not logo.is_file():
        raise ValueError("missing native binary/logo or unsupported target")
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+){0,2}", version):
        raise ValueError("bundle version must have one to three numeric components")
    if msix is not None and (target != "windows-x86_64" or not msix.is_file()):
        raise ValueError("MSIX requires a Windows target and an existing file")
    if icon is not None and (not target.startswith("macos-") or not icon.is_file()):
        raise ValueError("ICNS requires a macOS target and an existing file")
    output.mkdir(parents=True, exist_ok=True)
    name = "sharecraft-desktop-" + target
    with tempfile.TemporaryDirectory() as tmp, tempfile.TemporaryDirectory(prefix=".sharecraft-package-", dir=output) as staging:
        root = Path(tmp)
        staged = Path(staging)
        if target.startswith("macos-"):
            contents = root / "ShareCraft.app" / "Contents"
            executable = contents / "MacOS" / "sharecraft-desktop"
            resources = contents / "Resources"
            resources.mkdir(parents=True)
            info = {
                "CFBundleIdentifier": "com.sharecraft.desktop",
                "CFBundleName": "ShareCraft",
                "CFBundleDisplayName": "ShareCraft",
                "CFBundleExecutable": "sharecraft-desktop",
                "CFBundlePackageType": "APPL",
                "CFBundleVersion": version,
                "CFBundleShortVersionString": version,
                "NSHighResolutionCapable": True,
                "CFBundleDocumentTypes": [{
                    "CFBundleTypeName": "Files and folders for sharing",
                    "CFBundleTypeRole": "Viewer",
                    "LSHandlerRank": "Alternate",
                    "LSItemContentTypes": ["public.data", "public.folder"],
                }],
                "NSLocalNetworkUsageDescription": "ShareCraft discovers nearby devices and transfers files on your local network.",
            }
            shutil.copyfile(logo, resources / "logo.png")
            # Ship the native Quick Action source with every macOS bundle.
            # It is a resource, not an automatically installed service.
            quick_action = Path(__file__).resolve().parent.parent / "macos/finder-quick-action.sh"
            shutil.copyfile(quick_action, resources / "finder-quick-action.sh")
            (resources / "Finder-Quick-Action.txt").write_text(
                "Install ShareCraft.app before configuring the Finder Quick Action.\n"
                "In Automator create a Quick Action receiving files or folders in Finder.\n"
                "Add Run Shell Script, choose /bin/sh and Pass input as arguments.\n"
                "Paste the contents of the accompanying finder-quick-action.sh.\n"
                "Save as Share with ShareCraft and enable it in Finder settings if needed.\n"
                "The action stages selections for review; it never sends files automatically.\n",
                encoding="utf-8",
            )
            if icon is not None:
                shutil.copyfile(icon, resources / "ShareCraft.icns")
                info["CFBundleIconFile"] = "ShareCraft.icns"
            (contents / "Info.plist").write_bytes(plistlib.dumps(info))
        else:
            folder = root / "ShareCraft"
            folder.mkdir()
            executable = folder / ("sharecraft-desktop.exe" if target.startswith("windows-") else "sharecraft-desktop")
            shutil.copyfile(logo, folder / "sharecraft.png")
            scripts = Path(__file__).resolve().parent
            if target.startswith("windows-"):
                if msix is not None:
                    shutil.copyfile(msix, folder / "ShareCraft-x64.msix")
                    validate_msix(folder / "ShareCraft-x64.msix", binary)
                    shutil.copyfile(scripts.parent / "windows/shell/install-msix.ps1", folder / "install-msix.ps1")
            else:
                (folder / "sharecraft.desktop").write_text(DESKTOP_ENTRY, encoding="utf-8")
            (folder / "README.txt").write_text(
                "ShareCraft development preview\n"
                "Run the included native executable. Choose a private receive directory and unlock or create an identity.\n"
                "File paths passed to the executable are staged for explicit review; no automatic transfer.\n"
                "Windows portable: use Settings > System integration for Show more options, Send To, launcher and login registration.\n"
                "For the Windows 11 primary menu, use the signed development bundle after verifying its certificate. The unsigned MSIX is for validation only.\n"
                "Linux/BSD: use Settings > System integration for launcher, GNOME, KDE and login registration.\n"
                "Disable managed integrations before moving the portable folder. No Python or PowerShell required.\n"
                "Native graphics and credential services may be required. No installer, signing or runtime certification.\n"
                "Documentation: https://github.com/MJKhaani/ShareCraft/tree/main/docs\n",
                encoding="utf-8",
            )
        executable.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(binary, executable)
        executable.chmod(0o755)
        # The notification center requires a signed application bundle. Sign
        # real native builds after copying every resource, before ZIP creation.
        if target.startswith("macos-") and sys.platform == "darwin":
            with executable.open("rb") as stream:
                magic = stream.read(4)
            if magic in (bytes.fromhex("cffaedfe"), bytes.fromhex("cafebabe"), bytes.fromhex("cafebabf")):
                app = root / "ShareCraft.app"
                subprocess.run(["/usr/bin/codesign", "--force", "--sign", "-", "--timestamp=none", str(app)], check=True)
                subprocess.run(["/usr/bin/codesign", "--verify", "--strict", "--deep", str(app)], check=True)
        if target.startswith(("windows-", "macos-")):
            result = output / (name + ".zip")
            candidate = staged / result.name
            with zipfile.ZipFile(candidate, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
                for path in sorted(root.rglob("*")):
                    if path.is_file():
                        # Explicit Unix metadata even when testing on a Windows filesystem.
                        # Stream large binaries rather than loading them into memory.
                        info = zipfile.ZipInfo(path.relative_to(root).as_posix())
                        info.create_system = 3
                        info.external_attr = (stat.S_IFREG | archive_mode(path, executable)) << 16
                        info.compress_type = zipfile.ZIP_DEFLATED
                        with path.open("rb") as source, archive.open(info, "w", force_zip64=True) as dest:
                            shutil.copyfileobj(source, dest)
            with zipfile.ZipFile(candidate) as archive:
                if archive.testzip() is not None or executable.relative_to(root).as_posix() not in archive.namelist():
                    raise RuntimeError("invalid ZIP package")
        else:
            result = output / (name + ".tar.gz")
            candidate = staged / result.name
            with tarfile.open(candidate, "w:gz") as archive:
                def normalize_mode(info):
                    info.mode = 0o755 if info.isdir() or info.name == "ShareCraft/sharecraft-desktop" else 0o644
                    return info
                archive.add(root / "ShareCraft", arcname="ShareCraft", filter=normalize_mode)
            with tarfile.open(candidate) as archive:
                member = archive.getmember("ShareCraft/sharecraft-desktop")
                if not member.isfile() or not member.mode & 0o111:
                    raise RuntimeError("native executable missing or not executable")
                # Read each regular file fully so a truncated compressed archive
                # cannot pass validation just because its headers are readable.
                for member in archive:
                    if member.isfile():
                        with archive.extractfile(member) as source:
                            while source.read(1024 * 1024):
                                pass
        os.replace(candidate, result)
        return result

def main():
    p = argparse.ArgumentParser()
    p.add_argument("--target", choices=TARGETS, required=True)
    p.add_argument("--binary", type=Path, required=True)
    p.add_argument("--logo", type=Path, default=Path("resources/logo.png"))
    p.add_argument("--output", type=Path, default=Path("desktop-dist"))
    p.add_argument("--version", default="0.1.0")
    p.add_argument("--icon", type=Path)
    p.add_argument("--msix", type=Path, help="optional Windows x64 MSIX build")
    a = p.parse_args()
    print(package(a.target, a.binary, a.logo, a.output, a.version, a.icon, a.msix))

if __name__ == "__main__":
    main()
