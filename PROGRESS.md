# Development progress

## 2026-12-17 — milestone 0: independent foundation
- Static main-process protocol audit; corrected nonce, SAS hash, key derivation, discovery, ACK and license assumptions.
- Implemented independent Rust discovery packet/probe, signed X25519 handshake, libsodium-compatible key derivation, encrypted record framing, application envelopes, peer pinning, one-shot CLI text send/receive, local doctor and bounded redacted event logs.
- Added independent reference vectors, record boundary tests, signature tamper test and TCP roundtrip test.
- Added push/PR/tag CI with native Linux, macOS, Windows and BSD VM jobs; tag release publishes only after successful jobs. Builds are CLI previews, not complete GUI installers.
- No local Rust compiler or network available; initial CI passed Linux, Windows, macOS ARM64/x86-64, FreeBSD and OpenBSD; NetBSD failed before compilation because pkgin was absent. No runtime test against LANDrop. No claim of completed BSD support.
- Imported the corrected project specifications and source evidence; reference bundle excluded. The current canonical documentation consolidates those specifications into docs/.
- Next: confirm corrected NetBSD CI, commit Cargo.lock, persistent key storage, multi-interface discovery responder and peer cache, safe file staging and transfer tests, GPUI desktop and native adapters, avatars, optional WebRTC, release signing/packaging, real device differential tests. No mobile work.

## 2026-12-17 — CI repair
- Run 50083654147: six native build/test jobs succeeded. NetBSD VM booted and source sync completed, but prepare exited 127 (`pkgin: not found`). The earlier rsync version warning was nonfatal.
- Use NetBSD's base `/usr/sbin/pkg_add rust`, explicitly set the pkgsrc executable path, and print Rust/Cargo versions before testing. All seven targets remain mandatory for tagged releases. Verification pending on new push.

## 2026-12-17 — milestone 1: LAN service and file transfer
- Implemented IPv4 interface enumeration and per-interface broadcast/multicast probes, 2s retries, bounded 20s peer cache, unicast discovery responder with global rate limit and opt-out, explicit interface selection. Interfaces are enumerated at start; hotplug refresh remains future work. A single visible receiver per host can bind UDP 52637; direct TCP fallback if occupied.
- Implemented reusable opt-in password-encrypted device identity: versioned fixed-size binary format, Argon2id 64 MiB/3 iterations, random salt/nonce, AEAD header authentication, zeroized secret buffers, exclusive identity creation. No automatic plaintext persistence or keychain fallback; platform-native credential integration remains future.
- Implemented multi-file and nested directory send plan, conservative cross-platform filename checks, count/size/depth limits, exclusive staging under a user-controlled root, no overwrite, exact chunk lengths, empty-file support, progress and receiver approval. Batch directory retained only after expected bytes received; normal errors clean via RAII. No atomic directory publication, crash cleanup, empty-directory transport, metadata restoration or final v2 delivery acknowledgement. Local concurrent mutation of source/destination is outside this preview threat model.
- Added serial receive service, hidden mode, one-shot compatibility commands, explicit text acceptance, configurable device name, structured-by-event redacted diagnostics, tests for identity tamper, path validation, cleanup, discovery expiry and actual encrypted file loopback.
- Updated README, security and diagnostic guidance. New dependencies and tests require native CI; no local build verified. Repaired NetBSD CI was in progress when inspected (Linux, Windows, Intel macOS and FreeBSD passed). No tag created.
- Next: ensure new CI passes on all seven targets, commit Cargo.lock, background cancellable transfer manager and concurrent safe receiver with deadlines, atomic publication/crash recovery, OS keychains, GUI and native integration, LANDrop real-device tests. Mobile excluded.

## 2026-12-17 — milestone 2: managed transfer engine
- Milestone 1 commit 110103c: native tests and builds passed all seven CI targets (run 50090711311).
- Added UI-independent Manager API: bounded four concurrent incoming/outgoing jobs, 32 in-memory snapshots, background workers, per-job verification/consent, 90s approval deadline, socket shutdown cancellation, absolute one-hour network deadline and idle timeouts. Distinguishes remote wait and local approval. No automatic trusted-device approval.
- Added managed interactive CLI, keeping existing one-shot commands. GUI can consume snapshots and invoke verify/approve/cancel without blocking its event thread. Managed text limit 64 KiB; pending job results kept only in process memory.
- Receive payload staged as .partial in unique reserved wrapper and published as files by one same-directory rename after all bytes sync. No collision with earlier batches. Recovery inventory is read-only; never delete an active/possibly valid batch. Power-loss durability and hostile local filesystem races still not guaranteed.
- Tests cover approval roundtrip, cancellation during blocked handshake, active-job limit, and staged publication. No local toolchain run; native CI pending for this commit. Updated README, security, and platform diagnostics.
- Next: native credential integration and trusted-device settings, persistent redacted history, GPUI desktop shell and native packaging, automatic discovery refresh, interoperability tests, Cargo.lock and locked release builds.

## 2026-12-17 — milestone 3: persistent application state and cancellation repair
- Milestone 2 run 50093806066: Windows compiled; 14/15 tests passed, but cancellation_interrupts_blocking_handshake remained at Handshake after 10s. Linux, Intel macOS and all three BSD jobs passed; ARM macOS was still running at inspection. Added explicit blocking mode and bounded read polling (250ms) with cancel/deadline checks, retaining overall 120s idle timeout. Windows verification pending.
- Added versioned bounded settings with atomic file replacement, platform configuration paths, private-by-default saved startup, customizable name/listen address/download directory, visibility and opt-in history. Unknown schema or malformed data fails closed rather than replacing the file.
- Added verified-peer address book: only after manual successful SAS confirmation on a managed job; labels, listing, removal. Trust does not bypass verification or transfer approval. No native keychain yet.
- Added optional persistent redacted history, maximum 256 records; terminal status, timestamp, direction and byte counts only. No peer IDs, filenames, text, codes, or private keys persisted in history. Tests cover redaction, bounded retention, schema handling and unverified peer refusal. Current history/state writes are single-process oriented; no cross-process lock.
- Added settings/history/start CLI, and remember/trusted/forget managed commands. GUI can use Settings, History, Manager snapshots and verified-peer API; graphical implementation still pending. No mobile work. New CI pending.

## 2026-12-17 — milestone 4: native desktop preview
- Milestone 3 commit 9ad123a exists on milestone-3-persistent-state; attempts to update main and create a PR were rejected by the connector, and no CI run was visible. Keep changes as a descendant on a development branch, without force-pushing.
- Added isolated desktop crate using pinned GPUI 0.2.2, real background TCP receiver, scan, job manager, verification/approval/cancel, native file/folder picker, explicit clipboard text send/copy, settings/history/remembered peers, dark/light switch and diagnostics. Launch requires CLI configuration and terminal identity unlock. No fabricated demo devices or simulated transfers.
- Reworked managed sockets to nonblocking read/write with bounded 10ms readiness polling and cancellation checks; avoids Winsock shutdown/timeout behavior. Moved history disk write outside job snapshot lock. Native validation pending.
- Added separate GUI CI builds/artifacts for Linux, Windows, macOS Intel/ARM and FreeBSD; existing seven-target core/tag workflow unchanged. OpenBSD/NetBSD GUI backend not yet supported; CLI remains. GUI CI and manual graphics/interop tests pending. No mobile or GUI release tags.
- Added docs/DESKTOP.md with platform dependencies, run instructions, manual acceptance checklist and known limitations. Next: resolve branch merge/CI access, compile and smoke-test native GUI, improve setup wizard and OS credentials, tray/drag-drop, full settings and history controls, native packaging and real LANDrop transfer tests.

## 2026-12-17 — milestone 5: graphical startup and redacted diagnostics
- Milestone 4 core run 50097168293 passed all seven targets, including Windows cancellation. GUI run 50097168466 passed Windows, Intel/ARM macOS and FreeBSD. Linux failed in xattr 0.2.3 (libc 0.2.191 no longer exports ENOATTR). Added desktop-only local xattr ^0.2 compatibility facade re-exporting maintained xattr 1.6.1, without downgrading libc; new native CI required.
- Added graphical welcome screen for receive directory and privacy, asynchronous receiver startup, errors and retry. Existing encrypted identity still uses terminal unlock; no new secret storage. Startup screen opens even if settings absent. Saved service changes require restart.
- Added opt-in 20s discovery refresh on Devices, clear retained history, shared portable bounded redacted desktop event file with rotation and copyable filtered diagnostic tail. New test checks rotation and rejection of arbitrary log lines. No full audit trail; GUI polling can miss transient states.
- PR #1 exists; preserve development branch until core and desktop CI green. No release tag, no mobile changes, no OpenBSD/NetBSD GUI claim. Manual GUI/interop testing and graphical keychain/setup remain pending.

## 2026-12-17 — milestone 6: graphical identity and keychain
- Milestone 5 Linux dependency facade succeeded in compiling GPUI and dependencies; Linux and Windows then failed at Launch::render E0308 (Div vs Stateful<Div>). Normalize both branches to AnyElement. Six core targets passed at inspection; ARM macOS queued. Native CI for this change pending.
- Graphical first-run persistent identity creation, passphrase confirmation and existing identity unlock; no terminal prompt in desktop. Explicit temporary identity option only if no default identity exists. Refuse bypass or overwrite of existing/explicit identity. KDF and TCP startup remain on worker.
- Optional GPUI OS credential read/write/delete integration stores unlock passphrase only with user opt-in, in a random per-file salt-derived slot. No plaintext fallback, manual unlock retained. Added credential slot tests. Native keychain runtime behavior, keyboard-only masked input, graphical accessibility and IME remain unverified. No mobile work.

## Documentation consolidation
- Kept one canonical specification per subject, with a single root progress record. Removed obsolete analysis progress and the duplicate historical guide; retained reviewed protocol evidence, security requirements, desktop feature acceptance criteria and current diagnostic instructions. Source code and workflows unchanged.

## Milestone 7 — desktop sharing and settings
- Milestone 6 core CI run 50103421314 passed all seven targets. Desktop run 50103421334 failed in the application at GPUI Window::focus (one argument, not two); fixed the call. New desktop CI remains required.
- Added native ExternalPaths file/folder drop zone and a shared picker/drop review list, with deduplication, bounded selection, visible recipient and explicit Send files action. No transfer starts on drop or picker completion. Existing verification and receiver consent remain mandatory.
- Added keyboard text composer with explicit send and clear, and editable device name/listening address with validation and restart guidance. Persisted light/dark preference using backward-compatible serde default; added settings migration test. Minimal fields do not support IME, caret selection or rich editing.
- Reconciled main's documentation and logo changes into the development branch history; preserved source and CI gates. Native GUI runtime and keychain testing still pending. No mobile development.

## Milestone 8 — native distribution and launch staging
- Milestone 7 core CI 50110416842: six passed, macOS ARM cancelled; desktop CI 50110416862 failed on all five targets at the same ElementId conversion. Replaced dynamic String ID with supported (&str,u32) tuple.
- Added OS-native path arguments and headless --help/--version, staging paths after setup and identity unlock; no implicit transfer. Bounded and deduplicated selection with tests. Existing running-instance forwarding and Finder open-file events are not implemented.
- Added portable packaging script and archive-layout tests: macOS .app ZIP with Info.plist and generated ICNS, Windows executable ZIP, Linux/FreeBSD tar.gz with desktop entry and logo. Packages are unsigned, not installers.
- Desktop workflow is reusable by the seven-target core workflow, with five GUI package jobs and CLI/GUI tests. A v* tag now requires all seven core and five GUI builds and exactly twelve expected nonempty artifacts before publishing checksums and a prerelease. No tag created. Native build and runtime verification remain pending.

## Milestone 9 — single-instance desktop and native launch forwarding
- Milestone 8 unified CI run 50125606868 was still running at initial inspection; Windows and Linux core had passed. No new release tag.
- Added one desktop owner per configuration root using Rust 1.89+ OS file locking. Loopback-only ephemeral TCP endpoint uses a random 256-bit per-process key, mutual HMAC-SHA256 challenge authentication, per-request deadline, bounded 1 MiB path envelope, max 1024 paths and eight queued requests. No transfer or identity operation exposed. Native path encoding preserves non-UTF8 Unix paths and Windows UTF-16.
- Secondary invocations now forward launch paths or activate the existing GUI; setup retains selections until successful unlock. Primary stages for explicit review and never starts a transfer from IPC. Local IPC queue acknowledgment confirms enqueue, not delivery or successful staging. OS window activation is best effort. Lock is automatically released on process exit; stale endpoint overwritten by next primary under lock. CLI is not covered by this desktop lock.
- Added codec, malformed request, wrong-key, single-owner, forwarding and recovery tests. Desktop tests run in release profile to reuse build dependencies. Native runtime, local filesystem permission/ACL review and CI remain pending. System tray, notifications, native OS share extensions and WebRTC remain open.

## Milestone 10 — native file-manager registration and archive permissions
- Milestone 8 CI: all seven core jobs passed, macOS Intel/ARM, Linux and FreeBSD GUI packages passed. Windows GUI compiled and tests passed, but the package fixture generated Unix archives without execute bits on Windows. Milestone 9 Windows also passed all five Rust tests including single-owner/forwarding; same Python fixture failed. Fixed ZIP and TAR target modes independently of host chmod; strengthened archive tests. New CI required.
- Added optional per-user Explorer Send To registration/removal script and Linux/BSD XDG application launcher plus opt-in KDE KIO service menu installer/remover, included in packages. Uses direct executable and path arguments; no shell interpolation, default associations or elevation. Existing unrelated files refused. No automatic sending; primary desktop stages paths. Finder share extension, GNOME-specific context menu, tray and notifications remain pending.
- Added true separate-process IPC forwarding test and removed Windows unused-mut warning. Updated GUI CI with Unix integration fixture tests. Native Explorer/KDE behavior, graphical activation and unsigned package launch still require manual testing.

## Windows 11 integration requirement — 2026-12-17
- User explicitly requires the modern Windows 11 primary context menu in addition to legacy Send To. Added mandatory release acceptance criteria to PROJECT.md and canonical desktop specifications. Microsoft-supported IExplorerCommand + package identity/manifest registration required; native handler, signed package and manual Explorer testing remain pending. No implementation percentage increased for documentation-only work.
