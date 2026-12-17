#!/usr/bin/env python3
"""Opt-in per-user XDG desktop entry, icon and KDE service menu registration."""
import argparse
from pathlib import Path
import os
import stat
import tempfile

MARKER = "X-ShareCraft-Managed=1"
DESKTOP_NAME = "com.sharecraft.desktop.desktop"
SERVICE_NAME = "com.sharecraft.desktop-send.desktop"

def data_root():
    value = os.environ.get("XDG_DATA_HOME")
    return Path(value) if value and Path(value).is_absolute() else Path.home() / ".local/share"

def exec_arg(path):
    # Desktop Entry string escaping occurs before Exec quoting. Restrict control
    # characters and percent codes rather than allowing field-code injection.
    raw = str(path)
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in raw) or "%" in raw:
        raise ValueError("executable path contains unsupported control or percent characters")
    quoted = '"' + "".join("\\" + c if c in '\\"$\x60' else c for c in raw) + '"'
    return quoted.replace("\\", "\\\\")

def entries(executable):
    cmd = exec_arg(executable) + " -- %F"
    desktop = (
        "[Desktop Entry]\nType=Application\nName=ShareCraft\n"
        "Comment=Private local file and text sharing\n"
        f"Exec={cmd}\nIcon=com.sharecraft.desktop\nTerminal=false\n"
        "Categories=Network;Utility;\n" + MARKER + "\n"
    )
    service = (
        "[Desktop Entry]\nType=Service\nMimeType=application/octet-stream;inode/directory;all/allfiles;\n"
        "Actions=ShareCraftSend;\n" + MARKER + "\n\n"
        "[Desktop Action ShareCraftSend]\nName=Send with ShareCraft\n"
        f"Icon=com.sharecraft.desktop\nExec={cmd}\n"
    )
    return desktop.encode("utf-8"), service.encode("utf-8")

def managed_regular(path):
    try:
        info = path.lstat()
    except FileNotFoundError:
        return False
    if not stat.S_ISREG(info.st_mode):
        raise ValueError(f"refusing nonregular integration path: {path}")
    if info.st_size > 65536:
        raise ValueError(f"refusing unexpected integration file: {path}")
    if MARKER.encode() not in path.read_bytes().splitlines():
        raise ValueError(f"refusing to overwrite or remove unmanaged file: {path}")
    return True

def atomic_write(path, data, mode=0o644):
    path.parent.mkdir(parents=True, exist_ok=True)
    fd, name = tempfile.mkstemp(prefix=".sharecraft-", dir=path.parent)
    tmp = Path(name)
    try:
        with os.fdopen(fd, "wb") as file:
            file.write(data)
            file.flush()
            os.fsync(file.fileno())
        tmp.chmod(mode)
        tmp.replace(path)
    finally:
        if tmp.exists():
            tmp.unlink()

def configure(root, action, executable, kde=False):
    desktop_path = root / "applications" / DESKTOP_NAME
    service_path = root / "kio" / "servicemenus" / SERVICE_NAME
    # No icon-file deletion/replacement of user-owned data: use the packaged
    # logo path directly in the desktop entry (with standard string escaping).
    targets = [(desktop_path, False)]
    if kde or action == "uninstall":
        targets.append((service_path, True))
    found = {path: managed_regular(path) for path, _ in targets}
    if action == "uninstall":
        for path, _ in targets:
            if found[path]:
                path.unlink()
        return
    executable = executable.resolve(strict=True)
    if not executable.is_file() or executable.name != "sharecraft-desktop" or not os.access(executable, os.X_OK):
        raise ValueError("choose an executable sharecraft-desktop file")
    logo = executable.with_name("sharecraft.png")
    icon = str(logo) if logo.is_file() else "application-x-executable"
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in icon):
        raise ValueError("invalid icon path")
    icon = icon.replace("\\", "\\\\")
    desktop, service = entries(executable)
    for path, is_service in targets:
        content = service if is_service else desktop
        content = content.replace(b"Icon=com.sharecraft.desktop\n", ("Icon=" + icon + "\n").encode("utf-8"))
        atomic_write(path, content, 0o755 if is_service else 0o644)

def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=("install", "uninstall"))
    p.add_argument("--executable", type=Path, default=Path(__file__).resolve().with_name("sharecraft-desktop"))
    p.add_argument("--kde", action="store_true", help="also add a KDE KIO service menu")
    args = p.parse_args()
    if os.name != "posix":
        p.error("this installer is for Linux and BSD")
    configure(data_root(), args.action, args.executable, args.kde)
    print("ShareCraft user integration updated. No file associations changed.")

if __name__ == "__main__":
    main()
