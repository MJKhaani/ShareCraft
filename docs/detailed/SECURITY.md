# LanDrop Security Analysis

> **ShareCraft audit amendment — 2026-12-17:** The original application is not a verified security product. The observed implementation accepts trusted senders automatically for files and acknowledges text without an independent prompt. Signature proves control of the advertised key, not the human identity without a pin or out-of-band SAS. Discovery is unauthenticated. The source does not establish replay resistance across sessions, length hiding, mandatory code comparison, or secure OS key storage in every case. Incoming paths and chunk sizes are not adequately validated. Treat the original threat model as analysis, not certification. ShareCraft must default to explicit consent and protect storage, paths, metadata and logs. See AUDIT.md.


## Executive Summary

LanDrop implements a well-designed security architecture for local network file transfer with:
- **Strong identity**: secp256k1 keypairs with encrypted storage
- **Forward secrecy**: X25519 ECDHE per-session keys
- **Authenticated encryption**: ChaCha20-Poly1305 AEAD
- **User verification**: 6-digit codes from session key commitment
- **Trust-on-first-use**: Explicit user approval for new devices

**Overall Assessment:** Cryptographic primitives are strong, but the implementation is not independently audited; unsafe file receiving, unauthenticated discovery, optional verification and plaintext fallback require remediation.

---

## Threat Model

### Assets Protected
1. **File confidentiality** - Content of transferred files
2. **File integrity** - No modification in transit
3. **Device identity** - Impersonation resistance
4. **User consent** - No silent acceptance of transfers
5. **Long-term keys** - Identity key compromise resistance

### Adversaries
| Adversary | Capabilities | Mitigated? |
|-----------|-------------|------------|
| Passive LAN sniffer | Read all LAN traffic | ✅ Encryption |
| Active LAN MITM | Modify/inject LAN traffic | ✅ Auth + verification |
| Compromised signaling server | Read/modify WebRTC signaling | ✅ E2E encryption |
| Malicious peer | Send malicious files | ⚠️ User consent required |
| Local malware | Read config/keys | ⚠️ OS keychain helps |
| Stolen device | Access saved keys | ✅ OS keychain encryption |

### Out of Scope
- Supply chain attacks ( Electron/node_modules )
- OS-level compromise (root/admin)
- Side-channel attacks (timing, power)
- Quantum computer attacks (secp256k1, X25519 vulnerable)

---

## Cryptographic Design

### 1. Long-term Identity Keys

**Algorithm:** secp256k1 (ECDSA over secp256k1 curve)  
**Key Size:** 256-bit private, 33-byte compressed public  
**Usage:** Signing handshake ephemeral keys, device identification

```
Generation:
  sk ←$ {0,1}^256  (repeat until valid)
  pk ← secp256k1_pubkey_create(sk, compressed=true)
  
Storage:
  encrypted_sk ← OS_Keychain_Encrypt(sk)
  config["idsk"] = Base64(encrypted_sk)
```

**Security Properties:**
- Private key never in plaintext on disk
- OS keychain provides hardware-backed protection where available
- Compressed public keys (33 bytes) used as device identifiers

### 2. Ephemeral Session Keys

**Algorithm:** X25519 (RFC 7748) via libsodium `crypto_kx`  
**Key Size:** 32-byte public/private  
**Usage:** Per-connection key agreement

```
Client (Initiator):
  client_kp ← X25519_keypair()
  {sharedRx, sharedTx} ← crypto_kx_client_session_keys(client_kp, server_pk)
  kSc ← sharedRx  // Server→Client
  kCs ← sharedTx  // Client→Server

Server (Listener):
  server_kp ← X25519_keypair()
  {sharedRx, sharedTx} ← crypto_kx_server_session_keys(server_kp, client_pk)
  kSc ← sharedTx  // Server→Client (matches client)
  kCs ← sharedRx  // Client→Server (matches client)
```

**Forward Secrecy:** ✅ Each connection uses fresh X25519 keypairs

### 3. Authentication

**Mechanism:** Mutual secp256k1 signatures over ephemeral public keys

```
ClientHello.ecdhe.sig = Sign(sk_identity, Blake2b256(ClientHello.ecdhe.pk))
ServerHello.ecdhe.sig = Sign(sk_identity, Blake2b256(ServerHello.ecdhe.pk))

Verification:
  Verify(pk_identity, Blake2b256(ecdhe.pk), ecdhe.sig)
```

**Binding:** Identity key signs ephemeral key; MITM protection requires authenticating the identity via pinning or out-of-band verification

### 4. Data Encryption

**Algorithm:** ChaCha20-Poly1305 (RFC 8439) via libsodium `crypto_aead_chacha20poly1305_ietf`  
**Key:** kSc (rx) / kCs (tx) - 256-bit each  
**Nonce:** 96-bit, incrementing per frame (little-endian)  
**AD:** None (empty)  
**Max Frame:** 65,518 bytes plaintext

```
Frame = [push_bit:1] || chunk
Ciphertext = ChaCha20-Poly1305_Encrypt(key, nonce, Frame, "")
Nonce ← Nonce + 1
```

**Security Properties:**
- IND-CCA2 secure (AEAD)
- Nonce reuse prevented by strict increment
- Push bit marks logical message end; outer record lengths remain visible

### 5. Verification Code

**Derivation:** Blake2b-128(kSc || kCs) → 6-digit code

```
digest ← Blake2b-128(kSc || kCs)  // 16 bytes
t ← LE64(digest[0:8])
s ← LE64(digest[8:16])
code ← (t ⊕ s) mod 1,000,000
display ← ZeroPad(code, 6)
```

**Purpose:** Human-verifiable confirmation of identical session keys  
**Collision Probability:** Approximately 1/1,000,000 for one independent pair of uniformly distributed codes; not a substitute for authentication

---

## Protocol Security Analysis

### 1. Discovery Protocol

**Threats:**
- Device enumeration (passive)
- Spoofed announcements (active)
- Denial of service (flood)

**Mitigations:**
- Public keys in announcements → can verify identity later
- No sensitive data in discovery packets
- Rate limiting not implemented (DoS possible)

**Risk:** LOW - Discovery is public by design

### 2. TCP Handshake

**Flow:**
```
Client → Server: ClientHello {pk_id, pk_eph, sig(pk_eph)}
Server → Client: ServerHello {pk_id, pk_eph, sig(pk_eph)}
Both: Verify sigs, derive keys, compute verification code
```

**Security Properties:**
- Mutual authentication via identity keys
- Key confirmation via verification codes
- Replay prevented by ephemeral keys
- Downgrade prevented by version in signed data

**Potential Issues:**
- No explicit key confirmation message (verification code is out-of-band)
- Signature covers only ephemeral PK, not full transcript

### 3. Application Protocol

**Message Authentication:** Provided by AEAD (each frame authenticated)  
**Replay Protection:** Nonce increment prevents replay within session  
**Message Integrity:** AEAD tag covers entire frame  
**Ordering:** TCP/WebRTC provides ordered delivery

**Message Type Validation:** Receiver checks `supported_message_types` before processing

### 4. WebRTC Path

**Signaling Security:**
- WSS (TLS 1.2+) to api.landrop.app
- Challenge-response auth with identity key
- Signaling server cannot decrypt DataChannel traffic

**DataChannel Security:**
- DTLS 1.2+ for transport encryption
- **Additional** application-layer encryption (same as TCP)
- Double encryption (DTLS + ChaCha20-Poly1305)

**ICE/STUN:**
- STUN server: `stun.landrop.app:3478`
- No TURN relay (direct or STUN only)
- ICE candidates exchanged via signaling (authenticated)

---

## Trust Model

### 1. Trust-on-First-Use (TOFU)

```
First connection to device:
  1. Show verification code to user
  2. User verifies code matches on both devices
  3. User explicitly accepts file transfer
  4. Optionally: "Trust this device" → auto-accept future transfers

Subsequent connections to trusted device:
  1. Auto-accept file_send_request
  2. No verification code prompt (but still computed)
```

### 2. Trusted Device Storage

```json
{
  "devices": [
    { "name": "Device Name", "publicKey": "BASE64_PK" }
  ],
  "askTimes": { "BASE64_PK": 3 }
}
```

**Security Notes:**
- Trusted list stored in plaintext config (electron-store)
- No expiration on trust
- `askTimes` tracks prompting frequency (UI hint only)

### 3. Verification Code Enforcement

**Current Implementation:**
- Code computed for ALL connections (TCP + WebRTC)
- Displayed in UI for user comparison
- **NOT enforced programmatically** - user must manually verify
- No "verified" flag stored

**Recommendation:** Add optional "require verification" mode

---

## Platform-Specific Security

### Windows
- **Key Storage:** DPAPI (CryptProtectData)
- **Firewall:** Auto-rule via PowerShell (admin prompt)
- **Single Instance:** Mutex-based
- **Auto-start:** Registry Run key

### macOS
- **Key Storage:** Keychain Services (SecItemAdd)
- **Sandbox:** Not sandboxed (Electron limitation)
- **Dock:** Hidden when window hidden
- **Auto-start:** LaunchAgent

### Linux
- **Key Storage:** Secret Service (libsecret) or plaintext fallback
- **Firewall:** No auto-config
- **Desktop Entry:** Standard .desktop file
- **Auto-start:** XDG Autostart

---

## Vulnerability Assessment

### High Severity - None Found

### Medium Severity

| Issue | Description | Impact | Mitigation |
|-------|-------------|--------|------------|
| **No programmatic verification enforcement** | User can ignore verification codes | MITM if user negligent | Add "strict mode" option |
| **Trusted devices in plaintext** | Config file readable by user | Local attacker can add trusted devices | Encrypt config or use OS keychain |
| **No rate limiting on discovery** | UDP flood possible | DoS on discovery | Implement token bucket |
| **Signaling server trusted for routing** | Server knows who talks to whom | Metadata leakage | Acceptable for this use case |

### Low Severity

| Issue | Description |
|-------|-------------|
| **X25519 keypair reuse** | Not reused (fresh per connection) ✅ |
| **Nonce management** | Strict increment, no reuse ✅ |
| **Push bit leakage** | Last block revealed (minor) |
| **No padding** | Frame sizes leak file structure |
| **Timing attacks** | Not constant-time (JS/Rust) |

---

## Crypto Library Security

### libsodium (via libsodium-wrappers)
- **Version:** Bundled in prebuilds
- **Algorithms:** crypto_kx, crypto_aead_chacha20poly1305, crypto_generichash, crypto_sign
- **Audit:** Well-audited, widely used
- **Risk:** LOW

### secp256k1 (native Node.js addon)
- **Source:** bitcoin-core/secp256k1
- **Build:** Prebuilt binaries per platform
- **Audit:** Bitcoin Core dependency, heavily reviewed
- **Risk:** LOW (but native code = higher exploit surface)

### @ca9io/electron-webrtc-relay
- **Purpose:** Native WebRTC bindings for Electron
- **Source:** Third-party (ca9io)
- **Risk:** MEDIUM - Less audited, native code
- **Note:** Patched via `pnpm patchedDependencies`

---

## Side-Channel Considerations

### Timing Attacks
- **secp256k1 signing:** Native (likely constant-time)
- **X25519:** libsodium (constant-time)
- **ChaCha20-Poly1305:** libsodium (constant-time)
- **Blake2b:** libsodium (constant-time)
- **String comparison:** Not constant-time (Base64 pk comparison)

### Memory Safety
- **Electron/Node.js:** Memory-safe (V8)
- **Native addons:** C/C++ (secp256k1, webrtc-relay) - potential buffer overflows
- **Rust rewrite:** Would eliminate native addon risk

---

## Recommendations for Rust+GPUI Implementation

### Must-Have Security Features

1. **Use audited Rust crypto crates:**
   ```toml
   # Identity
   k256 = "0.13"          # secp256k1 (pure Rust, const-time)
   # or
   secp256k1 = "0.29"     # Bindings to bitcoin-core/secp256k1
   
   # Session keys
   x25519-dalek = "2.0"   # Pure Rust X25519
   
   # Encryption
   chacha20poly1305 = "0.10"  # Pure Rust AEAD
   
   # Hashing
   blake2 = "0.10"        # Blake2b
   
   # Key storage
   keyring = "0.10"       # Cross-platform OS keychain
   ```

2. **Implement constant-time operations:**
   - Public key comparison: `subtle::ConstantTimeEq`
   - Verification code comparison: constant-time

3. **Secure key storage:**
   - Use `keyring` crate for OS keychain integration
   - Never write plaintext keys to disk
   - Encrypt config with user-derived key (Argon2)

4. **Verification code enforcement:**
   ```rust
   struct SecurityPolicy {
       require_verification: bool,  // User configurable
       trusted_devices: HashSet<PublicKey>,
   }
   
   fn accept_connection(&self, peer_pk: PublicKey, verif_code: String) -> Result<()> {
       if self.require_verification && !self.trusted_devices.contains(&peer_pk) {
           // Block until user confirms code
           ui.prompt_verification(verif_code).await?;
       }
       Ok(())
   }
   ```

5. **Memory protection:**
   - Zeroize keys on drop: `zeroize` crate
   - Use `secrecy` crate for secret types
   - Disable core dumps in production

6. **Network hardening:**
   - Set TCP_NODELAY, SO_REUSEADDR
   - Limit concurrent connections
   - Validate all parsed JSON (serde with deny_unknown_fields)

### Security Testing Checklist

- [ ] Unit tests for all crypto operations
- [ ] Property-based tests (proptest) for protocol state machine
- [ ] Fuzzing for message parsing (cargo-fuzz)
- [ ] Interop tests with Electron LanDrop
- [ ] Verification code collision testing
- [ ] Key storage encryption verification
- [ ] Memory leak detection (valgrind/miri)

---

## Compliance Notes

### GDPR
- No personal data transmitted except device name (user-chosen)
- Analytics opt-in (dev mode logs to console only)
- Local storage only (config, keys)

### SOC2 / ISO 27001
- Encryption at rest (OS keychain)
- Encryption in transit (ChaCha20-Poly1305 + DTLS)
- Access control (user verification)
- Audit logging (analytics events)

### FIPS 140-2
- **Not compliant**: ChaCha20-Poly1305, secp256k1, Blake2b not FIPS-approved
- **Alternative**: Use AES-GCM + P-256 + SHA-256 if required

---

## Incident Response

### Key Compromise
1. User generates new identity (delete config, restart)
2. Old public key becomes invalid
3. Trusted devices must re-verify

### Signaling Server Compromise
1. Server learns: who is online, connection metadata
2. Cannot decrypt file content (E2E encrypted)
3. Rotate signaling domain if needed

### Vulnerability Disclosure
- Report to: security@landrop.app (assumed)
- Coordinated disclosure recommended

---

## Security Checklist for Release

- [ ] All crypto uses constant-time operations
- [ ] Keys zeroized on drop
- [ ] Config encrypted at rest
- [ ] Verification codes mandatory for untrusted devices
- [ ] Rate limiting on discovery/signaling
- [ ] Input validation on all network messages
- [ ] No debug logs with sensitive data in production
- [ ] Dependency audit (cargo-audit / npm audit)
- [ ] Binary hardening (PIE, RELRO, stack canaries)
- [ ] Code signing certificates for distribution

---

*Security Analysis v1.0 - Based on LanDrop v2.7.2 reverse engineering*