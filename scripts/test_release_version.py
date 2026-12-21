#!/usr/bin/env python3
import unittest

from release_version import msix_version, versions


class ReleaseVersions(unittest.TestCase):
    def test_msix_order_and_identity(self):
        tags = ["v1.2.3-alpha", "v1.2.3-alpha.0", "v1.2.3-alpha.16382",
                "v1.2.3-beta", "v1.2.3-beta.0", "v1.2.3-beta.16382",
                "v1.2.3-rc", "v1.2.3-rc.0", "v1.2.3-rc.16382",
                "v1.2.3", "v1.2.4-alpha"]
        values = [tuple(map(int, msix_version(tag).split("."))) for tag in tags]
        self.assertEqual(values, sorted(set(values)))
        self.assertTrue(all(0 <= value <= 65535 for version in values for value in version))

    def test_invalid_msix(self):
        for tag in ("v1.2.3-preview", "v1.2.3-alpha.16383", "v65536.1.1",
                    "v1.2.3-alpha.01", "v1.2.3-alpha-1", "v01.2.3"):
            with self.subTest(tag=tag):
                with self.assertRaises(ValueError):
                    msix_version(tag)

    def test_other_packages(self):
        self.assertEqual(versions("v1.2.3-alpha.4"),
                         ("1.2.3", "1.2.3~alpha.4", "0.alpha.4", "1.2.3.aalpha.4"))
        self.assertEqual(versions("v1.2.3"), ("1.2.3", "1.2.3", "1", "1.2.3"))


if __name__ == "__main__":
    unittest.main()
