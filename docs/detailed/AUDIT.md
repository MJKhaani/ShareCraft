# ShareCraft source evidence and corrections

Date: 2026-12-17. Input: LanDrop.zip, nested landrop-extracted.zip. Inspected main bundle (1,895 lines), preload bundle, package manifest and selected protocol snippets. Main-process source audit only; runtime/server behavior and exhaustive renderer review remain open.

| Evidence in out/main/index.js | Status | Finding |
|---|---|---|
| 95–207, 939–1015 | CONFIRMED | Conditional two-second IPv4 discovery probes, unicast answers, hidden profile fields blank, 20-second expiry and one-second cleanup. Source does not enforce JSON schema. |
| 325–405, 670–716 | CONFIRMED | Signed raw ephemeral key with compact secp256k1 ECDSA over BLAKE2b-256; normalize signature on verify; libsodium crypto_kx. |
| 351–372 | CONFIRMED | BLAKE2b-128 of kSc concatenated with kCs; LE64 XOR, modulo one million. |
| 734–842 | CONFIRMED | Big-endian 16-bit record length; 12-byte IETF AEAD nonce; 65518 chunk max, one push byte, 16-byte tag; empty logical data still framed. |
| 1407–1640 | CONFIRMED | Negotiation responds with matching type; text ACK; unknown ACK false; accepted file raw binary chunks, no final ACK or resume. Trusted keys skip file consent. |
| 1110–1195, 1570–1600 | CONFIRMED | Unsafe destination joins, direct write, top-level collision remap, no observed bounds on received chunk relative to file size, metadata restore; no explicit cleanup. |
| 1021–1150 | CONFIRMED | Editable device name, stored trust and ask counts, Linux plaintext encryption fallback; only macOS, Windows, Linux device types. |
| 423–669 | CONFIRMED | WSS signaling, STUN server, challenge response, offer/answer/ICE, landrop_main data channel and same transport; vendor behavior UNKNOWN. |
| 43–81, 1288–1406 | CONFIRMED | GET /devices/{id}, POST /analytics; default telemetry in non-development build. |
| 1684–1895 | CONFIRMED | IPC, window/tray lifecycle, config, platform behavior; changing configured TCP port does not rebind live socket. |

## Independent reference vectors (VERIFIED)
Python hashlib: input bytes 0..63, digest_size=16: 59059895958b8a56277edb046df67166; verification code 395838. System libsodium crypto_kx_seed_keypair with seeds bytes 0..31 and 32..63 gives client rx 59f8af2a2061b2e35fd1cbfb708efd27a85c9924e6b83932e8a67c901a9998cb and tx 17821f6861b0f9ac897981c01cca46b711a0afd09010d3694895333903865af2. These are independent oracle vectors, not evidence the Rust tests pass.

## Licensing and attribution
Bundle package.json identifies SkyArc LLC, v2.7.2, no license field. The older public LANDrop repository (https://github.com/LANDrop/LANDrop) lists BSD-3-Clause and states the project was temporarily closed-source. Do not claim the extracted Electron release is MIT or redistribute any code/assets from it. New implementation is independent; ShareCraft license is not selected here.

## Verification plan
Differential test with actual v2.7.2 peers: two-way discovery (including hidden and multi-interface), manual IP, pinned and unpinned identity, signed hellos, matching codes, text, zero-byte and multi-file send, Unicode filenames, malformed records, rejection, disconnect, exact sizes, collisions, traversal/symlink safety, unsupported extension, WebRTC only if authorized. Native tests on each desktop OS; GPUI and installer verification remain separate from core test success. No mobile tests this phase.
