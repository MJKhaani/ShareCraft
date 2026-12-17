# GPUI desktop preview

## Scope
Separate desktop/Cargo.toml pins GPUI 0.2.2, depends on the parent sharecraft core; no GUI dependency in the portable core. Uses actual Manager snapshots and approval/cancel methods, Settings, History, discovery scan and responder. Native file dialogs are asynchronous; network scan/listen and transfer execution run on workers. A 200 ms UI timer polls job snapshots. Four active jobs are allowed.

## Build and run
Use current stable Rust. On Linux install clang, libclang-dev, pkg-config, fontconfig and FreeType development headers, Wayland, X11/XCB, xkbcommon, Vulkan and OpenSSL development dependencies (see desktop workflow). Windows needs Visual Studio MSVC tools and SDK. macOS needs full Xcode with Metal toolchain. FreeBSD needs pkgconf, LLVM, fontconfig/freetype2, Wayland/X11/XCB/xkbcommon, Vulkan loader and OpenSSL. Published GPUI 0.2.2 API and backend documentation: https://docs.rs/gpui/0.2.2/gpui/ and https://gpui.rs/docs/platforms/linux/ . Milestone 4 built on FreeBSD, macOS Intel/ARM and Windows. Linux failed in legacy xattr; the desktop compatibility facade targets that dependency issue. New CI pending.

Launch cargo run --manifest-path desktop/Cargo.toml from a terminal. The welcome screen can select a private existing receive directory and configure visibility/history before starting the listener. Persistent identities use a masked graphical passphrase control and optional OS keychain unlock. First launch defaults to creating an encrypted key; temporary mode requires explicit selection. Missing explicit identity override fails closed.

## Functional acceptance checklist (manual, not yet executed)
1. Launch two peers with distinct config roots/listen ports or on separate hosts. Set one visible; confirm discovery refresh finds it. Hidden mode should not answer discovery; paste its numeric address and key to connect directly.
2. Select peer, choose regular files and folders via OS picker or native drag/drop; review the staging list and explicitly send; compare codes, confirm both; approve incoming files. Watch progress and verify the receiver's files subdirectory and hashes. Reject a transfer and ensure no published batch.
3. Type a message or copy text to clipboard, send using explicit action, approve receiver and copy received text explicitly. No automatic clipboard monitor.
4. Cancel a stalled handshake/transfer; confirm the worker exits and .partial staging is cleaned on normal failure.
5. Toggle theme and saved visibility/history settings, restart, inspect history and remembered verified keys. Forget a peer. No remembered key bypasses verification.
6. Close the window during a transfer; confirm no new jobs are accepted. Inspect recover-list for any abandoned batch. No automatic destructive cleanup.
7. Check Diagnostics and run core doctor for LAN and platform checks; inspect console for picker/graphics failures.

## Current limitations
The welcome screen is implemented; native keychain runtime certification, tray, accessibility or keyboard navigation audit, installation packages and GUI tag publishing remain pending. Auto-refresh is opt-in and runs only on Devices while open. History clearing is available. Closing requests cancellation but does not guarantee waiting for filesystem operations. Some settings/history disk operations still occur on UI thread. No graphical backend for OpenBSD or NetBSD is claimed. CLI remains available on all seven existing targets. New GUI build, graphical runtime and original LANDrop interoperability remain unverified.

## Graphical identity acceptance checklist
Create a new passphrase-encrypted identity, reject a mismatched confirmation, restart and unlock manually, and verify the same public key. Opt into OS keychain storage only after manual unlock/creation. Restart and choose keychain unlock, then remove the saved unlock credential and verify manual unlock still works. Test wrong passphrase, missing/locked credential service, corrupted file, and listener startup failure after identity creation. Never silently replace the existing encrypted identity. Test on macOS Keychain, Windows Credential Manager, Linux desktop Secret Service and FreeBSD desktop credential backend where available. Native credential backend behavior and the masked keyboard control still require runtime testing. No clipboard paste, IME composition, accessibility audit, biometric enforcement or cross-process state locking yet.

## Staged sharing and editable settings
Drop local paths or select files/folders, review the selection and recipient, then press Send files. No implicit transfer on drop. The core validates the full tree on its worker. The selected path list is bounded to 1024, and the preview shows the first 12 names plus remaining count. Text composition and name/address editing use minimal focused keyboard fields (no IME, caret selection or clipboard editing). Network changes apply on restart; theme preference is saved and applied immediately. Older settings files default to dark without a schema bump. Test drop/picker, clear, change recipient before sending, over-limit rejection, restart and malformed network settings on each backend.
