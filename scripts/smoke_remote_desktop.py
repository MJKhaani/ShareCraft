"""Launch two disposable ShareCraft profiles on an isolated X11 display.

Run under xvfb-run with TCP listening disabled. This verifies processes and
mapped windows, not identity unlock, signaling, or any transfer.
"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def visible_windows():
    result = subprocess.run(
        ["xdotool", "search", "--onlyvisible", "--name", "^ShareCraft$"],
        text=True, capture_output=True, timeout=5, check=False,
    )
    if result.returncode not in (0, 1) or result.stderr.strip():
        raise RuntimeError(f"Could not inspect X11 windows: {result.stderr.strip()}")
    return set(result.stdout.split())


def wait_for_window(children, previous):
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        for child in children:
            if child.poll() is not None:
                raise RuntimeError(f"Desktop exited early ({child.returncode})")
        windows = visible_windows()
        if previous <= windows and len(windows - previous) == 1:
            return windows
        time.sleep(0.2)
    raise RuntimeError("No new visible ShareCraft window after 30 seconds")


def smoke(binary, journey=None):
    if not os.environ.get("DISPLAY", "").startswith(":") or os.environ.get("WAYLAND_DISPLAY"):
        raise RuntimeError("Run with a dedicated local Xvfb display, without Wayland")
    with tempfile.TemporaryDirectory(prefix="sharecraft-desktop-smoke-") as directory:
        root = Path(directory)
        children = []
        logs = []
        by_name = {}
        try:
            windows = visible_windows()
            if windows:
                raise RuntimeError("Use a fresh display without other ShareCraft windows")
            profiles = {}
            for name in ("sender", "receiver"):
                profile = root / name
                paths = {key: profile / folder for key, folder in (
                    ("HOME", "home"), ("XDG_CONFIG_HOME", "config"),
                    ("XDG_DATA_HOME", "data"), ("XDG_CACHE_HOME", "cache"),
                    ("XDG_STATE_HOME", "state"), ("XDG_RUNTIME_DIR", "runtime"),
                    ("SHARECRAFT_CONFIG_DIR", "sharecraft"), ("SHARECRAFT_LOG_DIR", "logs"),
                )}
                for path in paths.values():
                    path.mkdir(mode=0o700, parents=True)
                env = {k: v for k, v in os.environ.items() if not k.startswith("SHARECRAFT_")}
                env.update({k: str(v) for k, v in paths.items()})
                if journey is not None:
                    journey.prepare_profile(name, profile, env)
                profiles[name] = (profile, env)
            for name, (profile, env) in profiles.items():
                args = journey.launch_args(name) if journey is not None else []
                log = profile / "desktop.log"
                with log.open("wb") as output:
                    children.append(subprocess.Popen(
                        [str(binary), *args], env=env, cwd=profile, stdout=output, stderr=subprocess.STDOUT,
                    ))
                logs.append(log)
                current = wait_for_window(children, windows)
                by_name[name] = (current - windows).pop()
                windows = current
            if visible_windows() != windows or any(child.poll() is not None for child in children):
                raise RuntimeError("Both windows were not visible together")
            print("Two isolated Linux ShareCraft startup windows are visible.")
            if journey is not None:
                journey.run(by_name)
        except Exception:
            for log in logs:
                print(f"--- {log.parent.name} desktop log ---", file=sys.stderr)
                with log.open("rb") as output:
                    print(output.read(16384).decode(errors="replace"), file=sys.stderr)
            raise
        finally:
            if journey is not None:
                journey.close()
            for child in children:
                if child.poll() is None:
                    child.terminate()
            for child in children:
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: smoke_remote_desktop.py PATH_TO_DESKTOP")
    smoke(Path(sys.argv[1]).resolve(strict=True))
