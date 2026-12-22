"""Check visible, separately owned setup windows from the staged desktop ZIP.

Run in an interactive Windows or macOS session. This does not unlock identities or
validate transfers, packaged Explorer registration, or signing.
"""
from contextlib import ExitStack
import ctypes as C
from ctypes import wintypes as W
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import zipfile


def windows_pids(pids):
    user32 = C.WinDLL("user32", use_last_error=True)
    enum_callback = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    user32.EnumWindows.argtypes = (enum_callback, W.LPARAM)
    user32.EnumWindows.restype = W.BOOL
    user32.IsWindowVisible.argtypes = (W.HWND,)
    user32.IsWindowVisible.restype = W.BOOL
    user32.GetWindowThreadProcessId.argtypes = (W.HWND, C.POINTER(W.DWORD))
    user32.GetWindowThreadProcessId.restype = W.DWORD
    user32.GetWindowTextW.argtypes = (W.HWND, W.LPWSTR, C.c_int)
    user32.GetWindowTextW.restype = C.c_int
    user32.GetClientRect.argtypes = (W.HWND, C.POINTER(W.RECT))
    user32.GetClientRect.restype = W.BOOL
    owners = set()

    @enum_callback
    def inspect(hwnd, _):
        pid = W.DWORD()
        user32.GetWindowThreadProcessId(hwnd, C.byref(pid))
        if pid.value in pids and user32.IsWindowVisible(hwnd):
            title, bounds = C.create_unicode_buffer(128), W.RECT()
            user32.GetWindowTextW(hwnd, title, len(title))
            if title.value == "ShareCraft" and user32.GetClientRect(hwnd, C.byref(bounds)):
                if bounds.right - bounds.left > 0 and bounds.bottom - bounds.top > 0:
                    owners.add(pid.value)
        return True

    if not user32.EnumWindows(inspect, 0):
        raise C.WinError(C.get_last_error())
    return owners


MAC_PROBE = r"""
import CoreGraphics
import Foundation

let wanted = Set(CommandLine.arguments.dropFirst().compactMap { Int($0) })
guard let snapshot = CGWindowListCopyWindowInfo([.optionOnScreenOnly,
                                                .excludeDesktopElements],
                                               kCGNullWindowID) as? [[String: Any]] else {
    exit(2)
}
var visible = Set<Int>()
for item in snapshot {
    guard let pid = item[kCGWindowOwnerPID as String] as? Int, wanted.contains(pid),
          let layer = item[kCGWindowLayer as String] as? Int, layer == 0,
          let bounds = item[kCGWindowBounds as String] as? [String: Any],
          let width = bounds["Width"] as? NSNumber, width.intValue >= 320,
          let height = bounds["Height"] as? NSNumber, height.intValue >= 240
    else { continue }
    visible.insert(pid)
}
for pid in visible.sorted() { print(pid) }
"""


def mac_probe(root):
    source = root / "WindowProbe.swift"
    source.write_text(MAC_PROBE, encoding="utf-8")
    executable = root / "window-probe"
    subprocess.run(["xcrun", "swiftc", str(source), "-o", str(executable)],
                   timeout=90, check=True)

    def mac_pids(pids):
        result = subprocess.run([str(executable), *(str(pid) for pid in sorted(pids))],
                                capture_output=True, text=True, timeout=5, check=True)
        return {int(pid) for pid in result.stdout.split()}

    return mac_pids


def smoke(archive):
    with tempfile.TemporaryDirectory(prefix="sharecraft-native-preview-") as directory, ExitStack() as handles:
        root = Path(directory)
        unpacked = root / "preview"
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(unpacked)
        windows = sys.platform == "win32"
        platform = "Windows" if windows else "macOS"
        binary = (unpacked / ("sharecraft-desktop.exe" if windows else "sharecraft-desktop")).resolve(strict=True)
        if not windows:
            binary.chmod(0o700)  # Python ZIP extraction does not restore POSIX mode bits.
        visible_pids = windows_pids if windows else mac_probe(root)
        children = []
        logs = []
        try:
            for name in ("first", "second"):
                profile = root / name
                profile.mkdir()
                env = {key: value for key, value in os.environ.items()
                       if not key.upper().startswith("SHARECRAFT_")}
                env.update(SHARECRAFT_CONFIG_DIR=str(profile / "config"),
                           SHARECRAFT_LOG_DIR=str(profile / "logs"),
                           SHARECRAFT_IDENTITY=str(profile / "identity.sc"))
                # Descendants may retain inherited stdout after the window exits.
                # Keep it outside the profile and let the OS delete it on last close.
                output = handles.enter_context(tempfile.TemporaryFile(mode="w+b"))
                logs.append(output)
                children.append(subprocess.Popen([str(binary)], cwd=profile, env=env,
                                                 stdout=output, stderr=subprocess.STDOUT))
            pids = {child.pid for child in children}
            deadline = time.monotonic() + 45
            while time.monotonic() < deadline:
                if any(child.poll() is not None for child in children):
                    raise RuntimeError(f"Desktop exited before both windows opened: "
                                       f"{[child.returncode for child in children]}")
                if visible_pids(pids) == pids:
                    print(f"Two isolated {platform} ShareCraft startup windows are visible.")
                    return
                time.sleep(0.25)
            raise RuntimeError("Expected a visible ShareCraft setup window for each of the two PIDs")
        except Exception:
            for output in logs:
                output.seek(0)
                print(output.read(16384).decode(errors="replace"), file=sys.stderr)
            raise
        finally:
            for child in children:
                if child.poll() is None:
                    child.terminate()
            for child in children:
                try:
                    child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait(timeout=5)


if __name__ == "__main__":
    if sys.platform not in ("win32", "darwin") or len(sys.argv) != 2:
        sys.exit("Usage on Windows or macOS: smoke_native_preview.py PATH_TO_PREVIEW_ZIP")
    smoke(Path(sys.argv[1]).resolve(strict=True))
