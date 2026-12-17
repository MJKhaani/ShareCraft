import plistlib
from pathlib import Path
import tarfile
import tempfile
import unittest
import zipfile
from package_desktop import package, TARGETS

class PackageTests(unittest.TestCase):
    def test_all_archive_layouts(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "binary"
            binary.write_bytes(b"test executable fixture")
            logo = root / "logo.png"
            logo.write_bytes(b"test logo fixture")
            for target in TARGETS:
                with self.subTest(target=target):
                    out = package(target, binary, logo, root / "dist", "0.1.0")
                    if target.startswith("macos"):
                        with zipfile.ZipFile(out) as archive:
                            info = plistlib.loads(archive.read("ShareCraft.app/Contents/Info.plist"))
                            self.assertEqual(info["CFBundleExecutable"], "sharecraft-desktop")
                            doc_type = info["CFBundleDocumentTypes"][0]
                            self.assertEqual(doc_type["LSHandlerRank"], "Alternate")
                            self.assertEqual(doc_type["LSItemContentTypes"], ["public.data", "public.folder"])
                            exe = archive.getinfo("ShareCraft.app/Contents/MacOS/sharecraft-desktop")
                            self.assertEqual(archive.read(exe), binary.read_bytes())
                            self.assertEqual(exe.create_system, 3)
                            self.assertEqual((exe.external_attr >> 16) & 0o777, 0o755)
                    elif target.startswith("windows"):
                        with zipfile.ZipFile(out) as archive:
                            self.assertEqual(archive.read("ShareCraft/sharecraft-desktop.exe"), binary.read_bytes())
                            self.assertIn("ShareCraft/sharecraft-sendto.ps1", archive.namelist())
                    else:
                        with tarfile.open(out) as archive:
                            self.assertIn(b"Exec=sharecraft-desktop -- %F", archive.extractfile("ShareCraft/sharecraft.desktop").read())
                            self.assertEqual(archive.getmember("ShareCraft/sharecraft-desktop").mode, 0o755)
                            self.assertEqual(archive.getmember("ShareCraft/sharecraft.desktop").mode, 0o644)
                            self.assertTrue(archive.getmember("ShareCraft/sharecraft-filemanager.py").isfile())
    def test_windows_msix_included(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "binary"
            binary.write_bytes(b"fixture")
            logo = root / "logo.png"
            logo.write_bytes(b"logo")
            msix = root / "test.msix"
            msix.write_bytes(b"msix fixture")
            out = package("windows-x86_64", binary, logo, root / "dist", "0.1.0", msix=msix)
            with zipfile.ZipFile(out) as archive:
                self.assertEqual(archive.read("ShareCraft/ShareCraft-x64.msix"), msix.read_bytes())
                self.assertIn("ShareCraft/install-msix.ps1", archive.namelist())
    def test_missing_binary_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(ValueError):
                package("linux-x86_64", root / "absent", root / "absent", root, "0.1.0")

if __name__ == "__main__":
    unittest.main()
