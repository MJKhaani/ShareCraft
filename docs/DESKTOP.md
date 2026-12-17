# GPUI desktop preview

## Scope
Separate desktop/Cargo.toml pins GPUI 0.2.2, depends on the parent sharecraft core; no GUI dependency in the portable core. Uses actual Manager snapshots and approval/cancel methods, Settings, History, discovery scan and responder. Native file dialogs are asynchronous; network scan/listen and transfer execution run on workers. A 200 ms UI timer polls job snapshots. Four active jobs are allowed.

## Build and run
Use current stable Rust. On Linux install clang, libclang-dev, pkg-config, fontconfig and FreeType development headers, Wayland, X11/XCB, xkbcommon, Vulkan and OpenSSL development dependencies (see desktop workflow). Windows needs Visual Studio MSVC tools and SDK. macOS needs full Xcode with Metal toolchain. FreeBSD needs pkgconf, LLVM, fontconfig/freetype2, Wayland/X11/XCB/xkbcommon, Vulkan loader and OpenSSL. Published GPUI 0.2.2 API and backend documentation: https://docs.rs/gpui/0.2.2/gpui/ and https://gpui.rs/docs/platforms/linux/ . Actual GPUI FreeBSD build is not yet verified.

Prepare a private existing receive directory with the core CLI settings download command; launch cargo run --manifest-path desktop/Cargo.toml from a terminal. Persistent identities require terminal passphrase input. An absent default identity uses an ephemeral key, never a plaintext saved identity. Missing explicit identity override fails closed.

## Functional acceptance checklist (manual, not yet executed)
1. Launch two peers with distinct config roots/listen ports or on separate hosts. Set one visible; confirm discovery refresh finds it. Hidden mode should not answer discovery; paste its numeric address and key to connect directly.
2. Select peer, choose regular files and folders via OS picker; compare codes, confirm both; approve incoming files. Watch progress and verify the receiver's files subdirectory and hashes. Reject a transfer and ensure no published batch.
3. Copy text to clipboard, send using explicit action, approve receiver and copy received text explicitly. No automatic clipboard monitor.
4. Cancel a stalled handshake/transfer; confirm the worker exits and .partial staging is cleaned on normal failure.
5. Toggle theme and saved visibility/history settings, restart, inspect history and remembered verified keys. Forget a peer. No remembered key bypasses verification.
6. Close the window during a transfer; confirm no new jobs are accepted. Inspect recover-list for any abandoned batch. No automatic destructive cleanup.
7. Check Diagnostics and run core doctor for LAN and platform checks; inspect console for picker/graphics failures.

## Current limitations
No GUI setup wizard, native credential vault, tray, drag/drop, typed text composer, graphical edit of device name/port, auto-discovery refresh, durable theme setting, history clearing in GUI, accessibility or keyboard navigation audit, installation packages or GUI tag publishing. Closing requests cancellation but does not guarantee waiting for filesystem operations. Some settings/history disk operations still occur on UI thread. No graphical backend for OpenBSD or NetBSD is claimed. CLI remains available on all seven existing targets. GUI compile/runtime and original LANDrop interoperability are unverified.
