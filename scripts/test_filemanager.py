import importlib.util
from pathlib import Path
import tempfile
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

if __name__ == "__main__":
    unittest.main()
