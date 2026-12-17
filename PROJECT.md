# ShareCraft project scope

Preserve v2 interoperability where verified, never copy the extracted application into Git, and do not replicate insecure behavior. Desktop: Windows, macOS, Linux, BSD. Mobile bindings and apps deferred.

Architecture: UI-independent Rust library, CLI for development and doctor, eventual GPUI desktop, separate platform adapters, explicit peer authentication and consent, encrypted streams, safe file staging, discovery, optional WebRTC only after service authorization and interoperability testing. Do not advertise unimplemented capabilities. Maintain PROGRESS.md and diagnostics with every milestone.

The v2.7.2 bundle has no established MIT license. No upstream source redistribution. ShareCraft's own license remains a maintainer decision.

## Project requirements
Deliver an independently implemented desktop file/text sharing application for macOS, Windows, Linux, FreeBSD, OpenBSD and NetBSD. Preserve the portable CLI on every tracked platform; graphical support must be tested separately. Maintain one progress record and one canonical specification per subject in docs/. Keep implementation and diagnostics current with every milestone. No mobile work. CI checks on pushes and pull requests; tagged release artifacts require successful mandatory native builds. No vendor source/assets, implicit vendor telemetry or unauthorized signaling integrations. Actual LANDrop interoperability requires differential tests.

### Windows 11 shell integration (required)
Modern Windows 11 File Explorer right-click integration is a release acceptance requirement, not an optional legacy shortcut. Implement the native IExplorerCommand interface with package identity and manifest registration for selected files and directories. Keep legacy Send To as a compatibility fallback. See docs/EXTRA_FEATURES.md and docs/DESKTOP.md for the implementation and validation requirements.
