import plistlib
import sys
from pathlib import Path
import tarfile
import tempfile
import unittest
from unittest.mock import patch
import zipfile
import xml.etree.ElementTree as ET
from finder_workflow import build as build_workflow
from package_desktop import package, TARGETS

def write_msix(path, executable=b"fixture", omit_folder=False, newer_os=False):
    template = Path(__file__).resolve().parents[1] / "windows/shell/Package.appxmanifest.in"
    manifest = template.read_bytes()
    if newer_os:
        manifest = manifest.replace(b"10.0.19041.0", b"10.0.20348.0")
    if omit_folder:
        manifest = manifest.replace(b'Type="Directory"', b'Type="Other"')
    with zipfile.ZipFile(path, "w") as archive:
        archive.writestr("AppxManifest.xml", manifest)
        archive.writestr("ShareCraftCommand.dll", b"command")
        archive.writestr("sharecraft-desktop.exe", executable)


class PackageTests(unittest.TestCase):
    def test_windows_10_manifest(self):
        template = Path(__file__).resolve().parents[1] / "windows/shell/Package.appxmanifest.in"
        family = ET.parse(template).find("./{*}Dependencies/{*}TargetDeviceFamily")
        self.assertEqual(family.get("Name"), "Windows.Desktop")
        self.assertEqual(family.get("MinVersion"), "10.0.19041.0")

    def test_finder_workflow(self):
        script = Path(__file__).resolve().parents[1] / "macos/finder-quick-action.sh"
        with tempfile.TemporaryDirectory() as folder:
            bundle = Path(folder) / "Share with ShareCraft.workflow"
            build_workflow(script, bundle)
            info = plistlib.loads((bundle / "Contents/Info.plist").read_bytes())
            service, = info["NSServices"]
            self.assertEqual(service["NSMenuItem"]["default"], "Share with ShareCraft")
            self.assertEqual(service["NSRequiredContext"]["NSApplicationIdentifier"], "com.apple.finder")
            doc = plistlib.loads((bundle / "Contents/document.wflow").read_bytes())
            step, = doc["actions"]
            params = step["action"]["ActionParameters"]
            self.assertEqual(params["COMMAND_STRING"], script.read_text(encoding="utf-8"))
            self.assertEqual(params["inputMethod"], 1)
            self.assertEqual(params["shell"], "/bin/sh")

    def test_windows_gui_subsystem(self):
        binary = Path(__file__).resolve().parents[1] / "desktop/target/release/sharecraft-desktop.exe"
        if not binary.exists():
            self.skipTest("Build the Windows desktop executable first")
        with binary.open("rb") as exe:
            exe.seek(0x3C)
            header = int.from_bytes(exe.read(4), "little")
            exe.seek(header)
            self.assertEqual(exe.read(4), b"PE\0\0")
            # Subsystem is at byte 68 of the optional header in both PE formats.
            exe.seek(header + 4 + 20 + 68)
            self.assertEqual(int.from_bytes(exe.read(2), "little"), 2,
                             "Desktop must use IMAGE_SUBSYSTEM_WINDOWS_GUI")


    @unittest.skipUnless(sys.platform == "win32", "Windows executable resources")
    def test_window_icon(self):
        # Match GPUI's LoadImageW call on the actual executable, before packaging.
        from ctypes import WinDLL, c_void_p, c_uint, c_int, c_wchar_p, get_last_error
        binary = Path(__file__).resolve().parents[1] / "desktop/target/release/sharecraft-desktop.exe"
        if not binary.exists():
            self.skipTest("Build the Windows release executable first")
        kernel = WinDLL("kernel32", use_last_error=True)
        user = WinDLL("user32", use_last_error=True)
        kernel.LoadLibraryExW.argtypes = [c_wchar_p, c_void_p, c_uint]
        kernel.LoadLibraryExW.restype = c_void_p
        kernel.FreeLibrary.argtypes = [c_void_p]
        user.LoadImageW.argtypes = [c_void_p, c_void_p, c_uint, c_int, c_int, c_uint]
        user.LoadImageW.restype = c_void_p
        user.DestroyIcon.argtypes = [c_void_p]
        module = kernel.LoadLibraryExW(str(binary), None, 0x02)  # LOAD_LIBRARY_AS_DATAFILE
        self.assertTrue(module, get_last_error())
        try:
            for side in (16, 20, 24, 32, 48, 64, 96, 256):
                icon = user.LoadImageW(module, 1, 1, side, side, 0)  # resource 1, IMAGE_ICON
                self.assertTrue(icon, (side, get_last_error()))
                user.DestroyIcon(icon)
        finally:
            kernel.FreeLibrary(module)

    def test_native_mac_zip_signs_and_verifies_before_publish(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "binary"
            binary.write_bytes(bytes.fromhex("cffaedfe"))
            logo = root / "logo.png"
            logo.write_bytes(b"fixture")
            with patch("package_desktop.sys.platform", "darwin"), patch("package_desktop.subprocess.run") as run:
                result = package("macos-aarch64", binary, logo, root / "dist", "0.1.0")
                self.assertTrue(result.exists())
                self.assertEqual(run.call_count, 2)
                self.assertIn("--sign", run.call_args_list[0].args[0])
                self.assertIn("--verify", run.call_args_list[1].args[0])
                self.assertTrue(all(c.kwargs["check"] for c in run.call_args_list))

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
                            prefix = "ShareCraft.app/Contents/Resources/"
                            source = Path(__file__).resolve().parent.parent / "macos/finder-quick-action.sh"
                            self.assertEqual(archive.read(prefix + "finder-quick-action.sh"), source.read_bytes())
                            instructions = archive.read(prefix + "Finder-Quick-Action.txt")
                            self.assertIn(b"Pass input as arguments", instructions)
                            self.assertIn(b"never sends files automatically", instructions)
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
                            self.assertNotIn("ShareCraft/sharecraft-sendto.ps1", archive.namelist())
                    else:
                        with tarfile.open(out) as archive:
                            self.assertIn(b"Exec=sharecraft-desktop -- %F", archive.extractfile("ShareCraft/sharecraft.desktop").read())
                            self.assertEqual(archive.getmember("ShareCraft/sharecraft-desktop").mode, 0o755)
                            self.assertEqual(archive.getmember("ShareCraft/sharecraft.desktop").mode, 0o644)
                            self.assertNotIn("ShareCraft/sharecraft-filemanager.py", archive.getnames())
    def test_windows_msix_included(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "binary"
            binary.write_bytes(b"fixture")
            logo = root / "logo.png"
            logo.write_bytes(b"logo")
            msix = root / "test.msix"
            write_msix(msix)
            out = package("windows-x86_64", binary, logo, root / "dist", "0.1.0", msix=msix)
            with zipfile.ZipFile(out) as archive:
                self.assertEqual(archive.read("ShareCraft/ShareCraft-x64.msix"), msix.read_bytes())
                self.assertIn("ShareCraft/install-msix.ps1", archive.namelist())
            previous = out.read_bytes()
            for options in ({"newer_os": True}, {"omit_folder": True}, {"executable": b"another build"}):
                with self.subTest(options=options):
                    write_msix(msix, **options)
                    with self.assertRaises(ValueError):
                        package("windows-x86_64", binary, logo, root / "dist", "0.1.0", msix=msix)
                    self.assertEqual(out.read_bytes(), previous)

    def test_msix_startup_disabled_by_default(self):
        manifest = Path(__file__).resolve().parent.parent / "windows/shell/Package.appxmanifest.in"
        root = ET.parse(manifest).getroot()
        ns = {"desktop": "http://schemas.microsoft.com/appx/manifest/desktop/windows10"}
        tasks = root.findall(".//desktop:StartupTask", ns)
        self.assertEqual(len(tasks), 1)
        self.assertEqual(tasks[0].attrib["TaskId"], "ShareCraftLogin")
        self.assertEqual(tasks[0].attrib["Enabled"], "false")
    def test_msix_notification_protocol_is_fixed(self):
        manifest = Path(__file__).resolve().parent.parent / "windows/shell/Package.appxmanifest.in"
        root = ET.parse(manifest).getroot()
        ns = {"uap3": "http://schemas.microsoft.com/appx/manifest/uap/windows10/3"}
        extensions = root.findall(".//uap3:Extension", ns)
        matches = [e for e in extensions if e.attrib.get("Category") == "windows.protocol"]
        self.assertEqual(len(matches), 1)
        protocols = matches[0].findall("uap3:Protocol", ns)
        self.assertEqual(len(protocols), 1)
        self.assertEqual(protocols[0].attrib, {"Name": "sharecraft-notification", "Parameters": '--notification-activate "%1"'})

    def test_failed_archive_validation_preserves_previous_package(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "binary"
            binary.write_bytes(b"original")
            logo = root / "logo.png"
            logo.write_bytes(b"logo")
            dist = root / "dist"
            out = package("windows-x86_64", binary, logo, dist, "0.1.0")
            previous = out.read_bytes()
            binary.write_bytes(b"replacement")
            with patch.object(zipfile.ZipFile, "testzip", return_value="bad-entry"):
                with self.assertRaises(RuntimeError):
                    package("windows-x86_64", binary, logo, dist, "0.1.1")
            self.assertEqual(out.read_bytes(), previous)
            self.assertEqual(list(dist.iterdir()), [out])
            package("windows-x86_64", binary, logo, dist, "0.1.1")
            with zipfile.ZipFile(out) as archive:
                self.assertEqual(archive.read("ShareCraft/sharecraft-desktop.exe"), b"replacement")

    def test_invalid_package_inputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "binary"
            binary.write_bytes(b"fixture")
            for version in ("", ".", "1..2", "1.2.3.4", "1-alpha"):
                with self.subTest(version=version), self.assertRaises(ValueError):
                    package("linux-x86_64", binary, binary, root / "dist", version)
            with self.assertRaises(ValueError):
                package("linux-x86_64", binary, binary, root / "dist", "1.0", msix=binary)
            with self.assertRaises(ValueError):
                package("windows-x86_64", binary, binary, root / "dist", "1.0", icon=binary)

    def test_missing_binary_fails(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(ValueError):
                package("linux-x86_64", root / "absent", root / "absent", root, "0.1.0")

if __name__ == "__main__":
    unittest.main()
