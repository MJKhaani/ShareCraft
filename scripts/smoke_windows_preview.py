"""Check visible, separately owned setup windows from the staged Windows ZIP.

Run in an interactive Windows session. This does not unlock identities or
validate transfers, packaged Explorer registration, or signing.
"""
import ctypes as C
from ctypes import wintypes as W
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import zipfile


def setup_windows(pids):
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


def smoke(archive):
    with tempfile.TemporaryDirectory(prefix="sharecraft-windows-preview-") as directory:
        root = Path(directory)
        unpacked = root / "preview"
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(unpacked)
        binary = (unpacked / "sharecraft-desktop.exe").resolve(strict=True)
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
                log = profile / "startup.log"
                logs.append(log)
                with log.open("wb") as output:
                    children.append(subprocess.Popen([str(binary)], cwd=profile, env=env,
                                                     stdout=output, stderr=subprocess.STDOUT))
            pids = {child.pid for child in children}
            deadline = time.monotonic() + 45
            while time.monotonic() < deadline:
                if any(child.poll() is not None for child in children):
                    raise RuntimeError(f"Desktop exited before both windows opened: "
                                       f"{[child.returncode for child in children]}")
                if setup_windows(pids) == pids:
                    print("Two isolated Windows ShareCraft startup windows are visible.")
                    return
                time.sleep(0.25)
            raise RuntimeError("Expected a visible ShareCraft setup window for each of the two PIDs")
        except Exception:
            for log in logs:
                with log.open("rb") as output:
                    print(output.read(16384).decode(errors="replace"), file=sys.stderr)
            raise
        finally:
            for child in children:
                if child.poll() is None:
                    child.terminate()
                child.wait(timeout=10)


if __name__ == "__main__":
    if sys.platform != "win32" or len(sys.argv) != 2:
        sys.exit("Usage on Windows: smoke_windows_preview.py PATH_TO_PREVIEW_ZIP")
    smoke(Path(sys.argv[1]).resolve(strict=True))
