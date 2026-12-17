import importlib.util
from pathlib import Path
import tempfile
import os
import subprocess
import unittest

spec = importlib.util.spec_from_file_location("filemanager", Path(__file__).with_name("sharecraft-filemanager.py"))
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

class IntegrationTests(unittest.TestCase):
    def test_quoting(self):
        self.assertEqual(module.exec_arg(Path("/some path/app")), '"/some path/app"')
        for path in ["/foo%F/app", "/foo\nbar/app"]:
            with self.assertRaises(ValueError):
                module.exec_arg(Path(path))
        self.assertIn(r"\\$", module.exec_arg(Path("/a$b/app")))
    def test_install_remove_and_refuse_foreign(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            data = root / "data"
            binary = root / "app with spaces" / "sharecraft-desktop"
            binary.parent.mkdir()
            binary.write_bytes(b"fixture")
            binary.chmod(0o755)
            # Executable checks are Unix-specific; test only on native Unix CI.
            module.configure(data, "install", binary, True)
            entry = data / "applications" / module.DESKTOP_NAME
            service = data / "kio" / "servicemenus" / module.SERVICE_NAME
            self.assertIn(" -- %F", entry.read_text())
            self.assertTrue(service.is_file())
            self.assertTrue(service.stat().st_mode & 0o111)
            module.configure(data, "install", binary, True)
            module.configure(data, "uninstall", binary)
            self.assertFalse(entry.exists())
            self.assertFalse(service.exists())
            entry.write_text("unmanaged")
            with self.assertRaises(ValueError):
                module.configure(data, "install", binary)
            with self.assertRaises(ValueError):
                module.configure(data, "uninstall", binary)
            self.assertEqual(entry.read_text(), "unmanaged")

    def test_gnome_preserves_native_arguments(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "app's folder" / "sharecraft-desktop"
            binary.parent.mkdir()
            binary.write_text('#!/bin/sh\nprintf "%s\\0" "$@" > "$SHARECRAFT_TEST_OUTPUT"\n')
            binary.chmod(0o755)
            data = root / "data"
            module.configure(data, "install", binary, gnome=True)
            script = data / "nautilus" / "scripts" / module.NAUTILUS_NAME
            self.assertEqual(script.stat().st_mode & 0o777, 0o755)
            capture = root / "capture"
            env = dict(os.environ, SHARECRAFT_TEST_OUTPUT=str(capture), NAUTILUS_SCRIPT_CURRENT_URI="file:///tmp")
            args = ["space file", "line\nbreak", "-option", "quote'and$money", "Ω"]
            subprocess.run([str(script), *args], env=env, check=True)
            self.assertEqual(capture.read_bytes().split(b"\0")[:-1], [b"--", *[os.fsencode(x) for x in args]])
            capture.unlink()
            env["NAUTILUS_SCRIPT_CURRENT_URI"] = "smb://example/share"
            self.assertNotEqual(subprocess.run([str(script), "file"], env=env).returncode, 0)
            self.assertFalse(capture.exists())
            module.configure(data, "uninstall", binary)
            self.assertFalse(script.exists())

    def test_login_registration_is_separate(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "sharecraft-desktop"
            binary.write_bytes(b"fixture")
            binary.chmod(0o755)
            config = root / "config"
            module.configure_login(config, "enable-login", binary)
            entry = config / "autostart" / module.DESKTOP_NAME
            self.assertIn("Exec=" + module.exec_arg(binary), entry.read_text())
            self.assertNotIn("%F", entry.read_text())
            module.configure_login(config, "disable-login", binary)
            self.assertFalse(entry.exists())
            entry.write_text("unmanaged")
            with self.assertRaises(ValueError):
                module.configure_login(config, "enable-login", binary)
            with self.assertRaises(ValueError):
                module.configure_login(config, "disable-login", binary)

if __name__ == "__main__":
    unittest.main()
