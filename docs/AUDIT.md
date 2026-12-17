# Source evidence and corrections — 2026-12-17

Reference: extracted LANDrop v2.7.2 Electron package, out/main/index.js (1895 lines), out/preload/index.mjs, renderer bundle, package.json. Source-only review, not a runtime test. CONFIRMED = inspected bundle; VERIFIED = independent executable test; UNKNOWN = not established. Original source is excluded from Git.

| Evidence (main bundle lines) | Confirmed correction |
|---|---|
| 95–207, 939–1015 | UDP JSON IPv4 group 239.192.52.63:52637, TTL32, per-interface multicast AND broadcast; 2s probes only in detect mode; any request answered unicast even when hidden; hidden packets contain blank name/type, port 0 and public key; fixed-port conflict falls back to ephemeral; self IP filtering; expiry 20s, 1s cleanup. No strict input schema enforced. |
| 325–405, 670–716 | Compressed secp256k1 identity, compact 64-byte ECDSA over BLAKE2b-256(ephemeral raw bytes); normalize signature before verify. X25519 libsodium crypto_kx, not HKDF or independent hashes of shared secret. |
| 351–372 | Verification digest BLAKE2b-128(server-to-client key concatenated with client-to-server key); XOR two LE64 values, mod 1000000. BLAKE2b-256 truncation is NOT equivalent. |
| 734–842 | Both hello and encrypted records have 2-byte BE length; IETF ChaCha20-Poly1305 uses 12-byte nonce, initially zero, increment little-endian per direction. Data chunk <=65518, one push byte plus 16-byte tag. Empty logical data sends one record. |
| 1407–1640 | Initiator sends supported types then device info; receiver responds with same message type, not ACK. Text receives ack(true) with no separate approval; unknown type ack(false). File request reply has accept and compression none; then raw encrypted chunks, no per-chunk ack or final receive ack. Empty files have no chunks. |
| 1110–1195, 1570–1600 | Receiver joins incoming slash-delimited filenames to download root, top-level collision rename, writes directly and restores modes/mtime; traversal, symlinks, oversized chunks, partial files need protection. |
| 1021–1150 | Config includes editable device_name, trusted keys, askTimes; trusted senders auto-accepted for files. Linux safeStorage explicitly enables plaintext fallback. Original throws unsupported platform on BSD. |
| 423–669 | STUN stun.landrop.app:3478, WSS api.landrop.app/v1/signaling; offer, answer, ice; ordered data channel landrop_main, same record protocol; auth signs base64-decoded challenge; 30s ping, 5s reconnect after caught errors. Server behavior unavailable. |
| 43–81, 1288–1406 | External GET /devices/{encoded key} and POST /analytics; original emits analytics by default outside development. ShareCraft must not send telemetry or use vendor signaling implicitly. |
| 1684–1895 | IPC/config/tray entrypoints; detection follows window show/hide. Settings port is persisted, not dynamically rebound. |

Reference package identifies SkyArc LLC and version 2.7.2, without license field. Public older source https://github.com/LANDrop/LANDrop lists BSD-3-Clause and temporary source closure; no basis to assert the extracted v2 bundle is MIT. No runtime proof of public server availability, interop, third-party license coverage or complete renderer behavior. GPUI and desktop adapters need native CI; BSD is a requirement, not a claim of support.

Independent vectors: system libsodium crypto_kx client vector in src/lib.rs; Python hashlib BLAKE2b digest_size=16 on bytes 0..63 gives 59059895958b8a56277edb046df67166, SAS 395838. Rust tests remain unexecuted locally until CI.

## Independent reference vectors and interoperability plan
The system libsodium oracle used crypto_kx_seed_keypair with seeds bytes 0..31 and 32..63. Client receive key: 59f8af2a2061b2e35fd1cbfb708efd27a85c9924e6b83932e8a67c901a9998cb; client transmit key: 17821f6861b0f9ac897981c01cca46b711a0afd09010d3694895333903865af2. The independent BLAKE2b-128 vector and code are above. Vectors verify calculations, not original-client interoperability.

Test two-way discovery, hidden mode, multiple interfaces, direct IP, pinned and unpinned keys, signed hellos, matching codes, text, zero-byte files, multiple files, Unicode names, malformed records, refusal, disconnect, exact sizes, collisions, traversal and symlink safety, and unsupported extensions against actual LANDrop v2.7.2 peers. Test WebRTC only when authorized. Native CLI, graphical runtime and installation tests are separate gates. Mobile is excluded.
