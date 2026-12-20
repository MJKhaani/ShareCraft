#!/usr/bin/env python3
"""Generate explicit-team macOS Share Extension metadata; does not sign/install."""
import argparse
from pathlib import Path
import plistlib
import re


def metadata(team, version):
    if not re.fullmatch(r"[A-Z0-9]{10}", team):
        raise ValueError("an explicit ten-character Apple Developer Team ID is required")
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+){0,2}", version):
        raise ValueError("invalid bundle version")
    group = team + ".com.sharecraft.desktop.share"
    app_group = {"com.apple.security.application-groups": [group]}
    extension = {
        "CFBundleIdentifier": "com.sharecraft.desktop.share",
        "CFBundleName": "ShareCraftShare",
        "CFBundleDisplayName": "Share with ShareCraft",
        "CFBundleExecutable": "ShareCraftShare",
        "CFBundlePackageType": "XPC!",
        "CFBundleSupportedPlatforms": ["MacOSX"],
        "LSMinimumSystemVersion": "13.0",
        "CFBundleVersion": version,
        "CFBundleShortVersionString": version,
        "ShareCraftAppGroup": group,
        "NSExtension": {
            "NSExtensionPointIdentifier": "com.apple.share-services",
            "NSExtensionPrincipalClass": "ShareCraftShareViewController",
            "NSExtensionAttributes": {
                "NSExtensionActivationRule": {
                    "NSExtensionActivationSupportsFileWithMaxCount": 32
                }
            },
        },
    }
    extension_entitlements = {
        **app_group,
        "com.apple.security.app-sandbox": True,
        "com.apple.security.files.user-selected.read-only": True,
    }
    return {
        "ShareExtension-Info.plist": extension,
        "ShareExtension.entitlements": extension_entitlements,
        "Host-AppGroup.entitlements": app_group,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--team-id", required=True)
    parser.add_argument("--version", default="0.1.0")
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    files = metadata(args.team_id, args.version)
    args.output.mkdir(parents=True, exist_ok=True)
    for name, content in files.items():
        (args.output / name).write_bytes(plistlib.dumps(content))


if __name__ == "__main__":
    main()
