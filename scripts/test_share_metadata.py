import plistlib
import unittest
from generate_share_metadata import metadata


class MetadataTests(unittest.TestCase):
    def test_explicit_group_and_matching_entitlements(self):
        files = metadata("TESTTEAM01", "0.1.0")
        info = files["ShareExtension-Info.plist"]
        extension = files["ShareExtension.entitlements"]
        host = files["Host-AppGroup.entitlements"]
        group = "TESTTEAM01.com.sharecraft.desktop.share"
        self.assertEqual(info["ShareCraftAppGroup"], group)
        self.assertEqual(info["CFBundleSupportedPlatforms"], ["MacOSX"])
        self.assertEqual(info["LSMinimumSystemVersion"], "13.0")
        self.assertEqual(extension["com.apple.security.application-groups"], [group])
        self.assertEqual(host["com.apple.security.application-groups"], [group])
        self.assertTrue(extension["com.apple.security.app-sandbox"])
        self.assertTrue(extension["com.apple.security.files.user-selected.read-only"])
        self.assertNotIn("com.apple.security.network.client", extension)
        self.assertNotIn("com.apple.security.network.server", extension)
        self.assertEqual(info["NSExtension"]["NSExtensionPrincipalClass"], "ShareCraftShareViewController")
        self.assertEqual(info["NSExtension"]["NSExtensionAttributes"]["NSExtensionActivationRule"],
                         {"NSExtensionActivationSupportsFileWithMaxCount": 32})
        for value in files.values():
            self.assertEqual(plistlib.loads(plistlib.dumps(value)), value)

    def test_rejects_invalid_team_and_version(self):
        for team in ("", "TEAM", "testteam01", "TESTTEAM01/other"):
            with self.assertRaises(ValueError):
                metadata(team, "0.1.0")
        for version in ("", "0.1.0-alpha", "1.2.3.4"):
            with self.assertRaises(ValueError):
                metadata("TESTTEAM01", version)


if __name__ == "__main__":
    unittest.main()
