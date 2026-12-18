# Desktop enhancements
Custom name already exists in original config and IPC; provide profile editing, avatar and optional OS account image. Avatar is an extension and must be bounded/validated and exchanged only after bilateral capability negotiation and authenticated consent. Do not assume unknown message types are safe to send: legacy replies ack(false). Keep discovery backwards-compatible and small. Native share targets (macOS Share Extension, Windows Send To/context menu, Linux/BSD XDG/GNOME/KDE integration), queue, transfer history, tray, settings, clipboard text, doctor, privacy controls. Doctor must distinguish local socket checks from peer reachability. Mobile/UniFFI explicitly deferred; no mobile CI. Desktop core first, then UI and integration, native installers, interoperability matrix and signed releases.

## Desktop acceptance criteria for remaining enhancements
- Profile: customizable name, generated or explicitly selected local avatar; system-account image only with permission. No implicit email-derived avatar service. Proposed maximum encoded image payload 256 KiB before wire encoding; additionally cap decoded dimensions, validate MIME and image data, and require bilateral capability negotiation. Legacy peers must receive no unnegotiated avatar requests.
- Native sharing: macOS share extension, Windows Send To/context menu, Linux and BSD XDG file-manager integration (including GNOME/KDE where available). Pass selected paths to a local instance without shell interpolation, preserve approval and identity checks, and test installation/uninstallation.
- Health checks: report discovery, TCP listener/port, firewall, local permissions, graphics/file-picker dependencies, credential access, configuration, single-instance behavior and launch-at-login separately. Distinguish local checks from a remote reachability test. Provide redacted diagnostics and actionable instructions; no automatic firewall or system changes.
- Remaining delivery: tray, notifications, drag/drop, optional WebRTC, signed native packages, and desktop interoperability tests. No Android/iOS or UniFFI implementation in the current scope.

## Windows 11 modern context menu — required, implementation preview
- Provide a branded Send with ShareCraft command in the primary Windows 11 File Explorer context menu for arbitrary filesystem files, folders and multiple selections, without requiring Show more options. Shell-controlled grouping/placement is respected. Folder-background registration is optional, not required for selected-folder sharing.
- Implement a minimal native COM DLL exposing IExplorerCommand, register its CLSID in the package COM server extension and register the file/directory verbs through windows.fileExplorerContextMenus. Use signed MSIX packaging or a signed sparse identity package for externally installed Win32 binaries; do not rely on classic registry verbs alone. Match the shell architecture (x64 for the current target, ARM64 when supported).
- Keep menu title/icon/state lookups fast, with no network, keychain or receiver startup in Explorer's menu construction path. Invoke validates filesystem selections and hands off native paths to the existing desktop launch/IPC staging workflow. Do not interpolate a shell command, auto-send, bypass identity unlocking or receiver approval, or change file associations. Handle unsupported virtual items, path/selection bounds, Unicode and spaces; leave existing shell behavior intact.
- Ship opt-in installation, update and removal using supported Windows package registration and trust/signing policy. Preserve the portable legacy Send To option. Never disable the Windows 11 modern menu or modify global Explorer settings to obtain compatibility.
- Acceptance: test the primary menu on supported Windows 11 builds, single/multiple files, folders, mixed selections, running/stopped/locked app, Unicode paths, oversize selection rejection, icon, performance, package upgrade/uninstall and no stale shell registration. Native compile and manifest/package checks belong in Windows CI; a real Explorer session is required to certify menu visibility and behavior.

Microsoft references: https://learn.microsoft.com/en-us/windows/apps/desktop/modernize/integrate-packaged-app-with-file-explorer and https://learn.microsoft.com/en-us/windows/win32/api/shobjidl_core/nn-shobjidl_core-iexplorercommand .

Milestone 11 adds the C++ handler and full MSIX packaging path under windows/shell/. The Windows x64 build runs native command-line/COM contract tests and MakeAppx validation. The command is registered for files and directories, with explicit length/count limits. Signed installation and actual Windows 11 Explorer acceptance remain mandatory and pending. No production publisher certificate is configured.

### Native notifications and macOS document-open status
Milestone 13 implements opt-in generic native notifications, rate-limited worker submission and local document-open events via GPUI with alternate macOS file/folder handler declarations. Actual OS delivery/permissions and Finder behavior remain acceptance tests. macOS Share Extension and GNOME-specific share integration remain outstanding.

Milestone 14 adds the optional GNOME Files Scripts action and opt-in XDG/Windows portable login launch. Native session acceptance remains pending; macOS Share Extension, macOS login items, and MSIX StartupTask remain open.

Milestone 15 replaces user-facing Python and portable PowerShell registration helpers with native Rust Settings controls and headless status/enable/disable commands. Existing registration ownership markers remain compatible. MSIX package tools and macOS bundle behavior remain distinct; MSIX StartupTask, macOS Login Items and Share Extension still pending.

Milestone 16 adds macOS 13+ ServiceManagement login registration and packaged Windows StartupTask, disabled by default. Signed application installation and native session tests remain required; macOS Share Extension is still pending.

Milestone 17 improves non-secret keyboard editing; complete IME, mouse caret/selection, undo/redo and accessibility remain open. The compact progress graphic is generated from resources/development-progress.json; update the estimates and regenerate the SVG in the same change, without adding a duplicate README text table.

Milestone 18 adds grapheme-aware keyboard editing, logical multiline navigation, bounded undo/redo and paginated per-item file selection review. Full IME, mouse selection and accessibility remain open. Native runtime and compilation acceptance remain pending.

Milestone 19 adds optional local source preflight, human-readable byte progress, live estimated payload speed/ETA, transfer filters and review-first ordering. No WebRTC, final delivery receipt, or pause/resume capability is implied. Native validation remains pending.

Milestone 20 adds an eight-job session-only FIFO outgoing queue with recipient pinning, pause/resume of dispatch, removal, cancel-all and generic tray counts. Four shared active slots remain. Persistent scheduling, byte-offset resume and automatic network-transfer retries remain outstanding.

Milestone 21 adds complete paginated incoming file review, per-file size and receive-root display, live approval countdown and deadline enforcement in the core, plus managed CLI `review ID`. This does not introduce new wire capabilities, automatic acceptance, or final file-delivery receipts. WebRTC remains deferred pending authorized signaling and interoperability testing.

Milestone 22 adds native reveal of completed receive directories, background-scanned and paginated read-only batch inventory, explicit truncation indication, and CLI `batch-list DIR`. Partial-file resume and automated cleanup are not implemented.

Milestone 23 implements direct numeric address/key entry, local remembered-device label editing, and persistent explicitly selected endpoints for remembered keys. Generated/local avatars and authenticated capability negotiation remain pending; saved endpoints do not change the wire protocol.
