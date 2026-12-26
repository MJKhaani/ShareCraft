"""Build an optional Finder service for DMGs without the native Share Extension."""
from pathlib import Path
import plistlib
import sys


def build(script: Path, destination: Path):
    contents = destination / "Contents"
    contents.mkdir(parents=True)
    service = {
        "NSMenuItem": {"default": destination.stem},
        "NSMessage": "runWorkflowAsService",
        "NSRequiredContext": {"NSApplicationIdentifier": "com.apple.finder"},
        "NSSendFileTypes": ["public.item"],
    }
    action = {
        "ActionBundlePath": "/System/Library/Automator/Run Shell Script.action",
        "ActionName": "Run Shell Script",
        "BundleIdentifier": "com.apple.RunShellScript",
        "Class Name": "RunShellScriptAction",
        "AMAccepts": {"Container": "List", "Optional": True,
                      "Types": ["com.apple.cocoa.string"]},
        "AMProvides": {"Container": "List", "Types": ["com.apple.cocoa.string"]},
        "ActionParameters": {
            "COMMAND_STRING": script.read_text(encoding="utf-8"),
            "inputMethod": 1,  # Pass paths as separate arguments, including spaces.
            "shell": "/bin/sh",
            "CheckedForUserDefaultShell": True,
        },
        "UUID": "DF66F869-F30E-463F-9220-54ECE17D34A4",
        "isViewVisible": True,
    }
    workflow = {
        "AMDocumentVersion": "2",
        "actions": [{"action": action, "isViewVisible": True}],
        "connectors": {},
        "workflowMetaData": {
            "workflowTypeIdentifier": "com.apple.Automator.servicesMenu",
            "applicationBundleID": "com.apple.finder",
            "applicationBundleIDsByPath": {"/System/Library/CoreServices/Finder.app": "com.apple.finder"},
            "serviceInputTypeIdentifier": "com.apple.Automator.fileSystemObject",
            "serviceOutputTypeIdentifier": "com.apple.Automator.nothing",
            "serviceProcessesInput": 0,
            "presentationMode": 15,
        },
    }
    (contents / "Info.plist").write_bytes(plistlib.dumps({"NSServices": [service]}))
    (contents / "document.wflow").write_bytes(plistlib.dumps(workflow))


if __name__ == "__main__":
    build(Path(sys.argv[1]), Path(sys.argv[2]))
