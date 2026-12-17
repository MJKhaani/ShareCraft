# Development progress

## 2026-12-17 — milestone 0: independent foundation
- Static main-process protocol audit; corrected nonce, SAS hash, key derivation, discovery, ACK and license assumptions.
- Implemented independent Rust discovery packet/probe, signed X25519 handshake, libsodium-compatible key derivation, encrypted record framing, application envelopes, peer pinning, one-shot CLI text send/receive, local doctor and bounded redacted event logs.
- Added independent reference vectors, record boundary tests, signature tamper test and TCP roundtrip test.
- Added push/PR/tag CI with native Linux, macOS, Windows and BSD VM jobs; tag release publishes only after successful jobs. Builds are CLI previews, not complete GUI installers.
- No local Rust compiler or network available; initial CI passed Linux, Windows, macOS ARM64/x86-64, FreeBSD and OpenBSD; NetBSD failed before compilation because pkgin was absent. No runtime test against LANDrop. No claim of completed BSD support.
- Preserved all seven supplied documents with audit amendments, plus evidence, REA progress and README under docs/detailed/. All ten uploaded blob hashes matched independently calculated local Git object hashes. Reference bundle excluded. The detailed historical import contains its pre-upload progress snapshot; this root file records current progress.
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
