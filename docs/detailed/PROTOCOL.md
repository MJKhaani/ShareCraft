# LanDrop Protocol Specification

> **ShareCraft audit amendment — 2026-12-17:** Normative corrections from `out/main/index.js` 95–207, 351–405, 670–842, 939–1015, 1407–1640. Both hello records and encrypted records are two-byte big-endian length prefixed. `crypto_kx` computes BLAKE2b-512(X25519 shared secret || client public key || server public key); first 32 bytes are server-to-client, second 32 client-to-server. Reject all-zero shared secret. Signature uses compact ECDSA over the variable-output 32-byte BLAKE2b digest of raw ephemeral public key, with normalization on verify. The SAS uses a variable-output 16-byte digest, not truncation of a 32-byte digest. Raw binary logical messages follow file acceptance. No last-file receipt ACK or resume exists. Original uses permissive JSON parsing and defaults, not the JSON Schema validation described below; the schema is a proposed contract. No explicit transport handshake/auth-challenge deadline found in the original. ShareCraft must introduce bounded timeouts, message limits, strict validation, consent, and safe filesystem staging; these are deliberate deviations.


## Version
**Protocol Version:** v2  
**Document Version:** 1.0  
**Based on:** LanDrop v2.7.2 (Electron build)

---

## 1. Overview

LanDrop uses a multi-layered protocol stack for peer-to-peer file transfer:

```
┌─────────────────────────────────────────────────────────────────┐
│                    Application Layer                             │
│  File Transfer Protocol (JSON messages over encrypted stream)   │
├─────────────────────────────────────────────────────────────────┤
│                    Transport Layer                               │
│  ┌─────────────────────┐  ┌─────────────────────┐               │
│  │    Direct TCP       │  │      WebRTC         │               │
│  │  (Encrypted Stream) │  │  (DataChannel)      │               │
│  └─────────────────────┘  └─────────────────────┘               │
├─────────────────────────────────────────────────────────────────┤
│                    Security Layer                                │
│  X25519 ECDHE + secp256k1 auth + ChaCha20-Poly1305 AEAD        │
├─────────────────────────────────────────────────────────────────┤
│                    Discovery Layer                               │
│  UDP Multicast/Broadcast (Port 52637, Group 239.192.52.63)      │
├─────────────────────────────────────────────────────────────────┤
│                    Signaling Layer (WebRTC only)                │
│  WSS://api.landrop.app/v1/signaling (WebSocket)                 │
└─────────────────────────────────────────────────────────────────┘
```

---

## 2. Discovery Protocol (Layer 1)

### 2.1 UDP Discovery

**Parameters:**
- Multicast Group: `239.192.52.63`
- Port: `52637`
- TTL: `32` (multicast), Broadcast enabled
- Loopback: Disabled
- Interval: `2 seconds`

### 2.2 Packet Format

```
UDP Payload = UTF-8 JSON (DiscoveryMessage)
Recommended small packets; no source-enforced application limit observed
```

### 2.3 DiscoveryMessage Schema

```json
{
  "$schema": "http://json-schema.org/draft-07/schema#",
  "type": "object",
  "required": ["request", "supported_versions", "public_key", "port", "device_info", "discoverable"],
  "properties": {
    "request": { "type": "boolean" },
    "supported_versions": { 
      "type": "array", 
      "items": { "type": "string" },
      "minItems": 1
    },
    "public_key": { 
      "type": "string", 
      "format": "base64",
      "pattern": "^[A-Za-z0-9+/=]{44}$"
    },
    "port": { "type": "integer", "minimum": 0, "maximum": 65535 },
    "device_info": {
      "type": "object",
      "required": ["name", "type"],
      "properties": {
        "name": { "type": "string", "maxLength": 256 },
        "type": { "enum": ["windows", "macos", "linux"] }
      }
    },
    "discoverable": { "type": "boolean" }
  }
}
```

### 2.4 Message Types

| request | Purpose | Sent By |
|---------|---------|---------|
| `false` | Probe reply or change-triggered announcement | Visible or hidden devices (hidden metadata blank) |
| `true` | Probe (detect mode) | Devices with UI open |

### 2.5 Processing Rules

1. **Self-filtering**: Drop packets from own IPv4 addresses (including 127.0.0.1)
2. **Interface binding**: Join multicast group on all IPv4 interfaces
3. **Dual transmit**: Send to multicast group AND broadcast address per interface
4. **Device tracking**: Maintain device table with 20-second expiration
5. **Non-discoverable**: Devices with `discoverable: false` removed from table
6. **Update emission**: Emit `update` event on table changes

### 2.6 Network Interface Handling

```pseudo
function getInterfaces(includeLoopback = false):
  for each network interface:
    for each IPv4 address:
      if includeLoopback or address != "127.0.0.1":
        yield {
          address: ip,
          broadcastAddress: ip | (~netmask)
        }

function broadcastAddress(ip, netmask):
  return ip | (~netmask)  // bitwise OR with inverted netmask
```

---

## 3. TCP Transport Protocol (Layer 2 - Direct)

### 3.1 Connection Establishment

```
Initiator (Client)                    Listener (Server)
     │                                     │
     ├──── TCP SYN ──────────────────────►│
     │                                     │
     ├──── ClientHello ──────────────────►│
     │                                     │
     │◄──── ServerHello ──────────────────┤
     │                                     │
     │  Both verify signatures             │
     │  Both derive session keys           │
     │                                     │
     ├──── Encrypted App Messages ───────►│
     │◄──── Encrypted App Messages ───────┤
```

### 3.2 Handshake Messages

#### ClientHello (Initiator → Listener)
```json
{
  "supported_versions": ["v2"],
  "public_key": "BASE64_COMPRESSED_SECP256K1_PK_33_BYTES",
  "ecdhe": {
    "public_key": "BASE64_X25519_PK_32_BYTES",
    "sig": "BASE64_SECP256K1_SIGNATURE_64_BYTES"
  }
}
```

#### ServerHello (Listener → Initiator)
```json
{
  "version": "v2",
  "public_key": "BASE64_COMPRESSED_SECP256K1_PK_33_BYTES",
  "ecdhe": {
    "public_key": "BASE64_X25519_PK_32_BYTES",
    "sig": "BASE64_SECP256K1_SIGNATURE_64_BYTES"
  }
}
```

### 3.3 Signature Algorithm

```
Data to sign: Blake2b-256(ecdhe_public_key)
Algorithm: secp256k1 ECDSA (RFC 6979 deterministic)
Signature: 64 bytes (r || s, both 32 bytes, big-endian)
Verification: secp256k1_ecdsa_verify(sig, hash, identity_pk)
```

### 3.4 Session Key Derivation (libsodium crypto_kx)

```
Client (Initiator) Keys:
  client_kp = X25519_keypair()
  server_pk = decoded ServerHello.ecdhe.public_key

  { sharedRx, sharedTx } = crypto_kx_client_session_keys(client_kp, server_pk)
  kSc = sharedRx   // Server → Client
  kCs = sharedTx   // Client → Server

Server (Listener) Keys:
  server_kp = X25519_keypair()
  client_pk = decoded ClientHello.ecdhe.public_key

  { sharedRx, sharedTx } = crypto_kx_server_session_keys(server_kp, client_pk)
  kSc = sharedTx   // Server → Client (same as client's kSc)
  kCs = sharedRx   // Client → Server (same as client's kCs)
```

### 3.5 Verification Code

```
digest = Blake2b-128(kSc || kCs)  // 16 bytes
t = le_u64(digest[0..7])
s = le_u64(digest[8..15])
code = (t ^ s) % 1,000,000
formatted = zero_pad(code, 6)  // "000000" to "999999"
```

ShareCraft requires verification for new peers; the original computes the code but does not enforce comparison programmatically.

### 3.6 Encrypted Frame Format

```
┌──────────────┬─────────────────────────────────────────────┐
│ Length (2B)  │ Ciphertext                                  │
│ Big-endian   │ ChaCha20-Poly1305(k, nonce, plaintext, "")  │
└──────────────┴─────────────────────────────────────────────┘

Constraints:
- Max plaintext per frame: 65,518 bytes (65535 minus 1 push byte and 16-byte tag)
- Nonce: 12 bytes (libsodium NPUBBYTES)
- Nonce initialization: All zeros
- Nonce increment: Little-endian integer increment per frame
- AD (Additional Data): Empty
```

### 3.7 Frame Processing

```pseudo
// Sender
function encryptAndSend(plaintext):
  offset = 0
  do:  // even empty plaintext emits one final record
    chunk = plaintext[offset:min(offset+MAX_BLOCK, plaintext.length)]
    isLast = (offset + chunk.length == plaintext.length)
    
    // Push bit: 1 = last block, 0 = more blocks
    pushBit = isLast ? 0x01 : 0x00
    block = concat([pushBit], chunk)
    
    ciphertext = chacha20poly1305_encrypt(kTx, nonce, block, "")
    sendFrame(ciphertext)
    
    incrementNonce(nonce)
    offset += chunk.length
  while offset < plaintext.length

// Receiver
function recvAndDecrypt():
  buffer = empty
  loop:
    ciphertext = recvFrame()
    if ciphertext == null: return null  // Connection closed
    
    plaintext = chacha20poly1305_decrypt(kRx, nonce, ciphertext, "")
    incrementNonce(nonce)
    
    pushBit = plaintext[0]
    data = plaintext[1:]
    buffer = concat(buffer, data)
    
    if pushBit == 0x01:
      return buffer
```

### 3.8 Application Message Format (Over Encrypted Stream)

All messages are JSON-encoded UTF-8:

```json
{
  "type": "message_type",
  "data": { ... }
}
```

---

## 4. Application Protocol (Layer 3)

### 4.1 Message Flow

```
1. Connection established (encrypted stream ready)
2. Exchange supported_message_types (both directions)
3. Exchange device_info (both directions)
4. Application-specific messages:
   - file_send_request / file_send_request_reply
   - text_send
```

### 4.2 Message Definitions

#### 4.2.1 ACK
```json
{ "type": "ack", "data": { "ack": true } }
```
Sent with `ack:true` for text; `ack:false` for unknown message types. Supported-types/device-info exchanges return their own type; file requests receive a file reply.

#### 4.2.2 Supported Message Types
```json
{ 
  "type": "supported_message_types", 
  "data": { 
    "types": [
      "ack",
      "supported_message_types",
      "device_info",
      "file_send_request",
      "file_send_request_reply",
      "text_send"
    ] 
  } 
}
```
Sent immediately after handshake. Both sides send. Receiver echoes back.

#### 4.2.3 Device Info
```json
{ 
  "type": "device_info", 
  "data": { 
    "name": "My Laptop",
    "type": "windows"
  } 
}
```
Sent after message types. Both sides send. Receiver echoes back.

#### 4.2.4 File Send Request (Sender → Receiver)
```json
{
  "type": "file_send_request",
  "data": {
    "files": [
      {
        "filename": "Documents/report.pdf",
        "size": 2048576,
        "last_modified": 1703000000,
        "permissions": "644"
      }
    ],
    "supported_compressions": ["none"],
    "ios_live_photos": []
  }
}
```

**Fields:**
- `filename`: Relative path, UTF-8, forward slashes
- `size`: Exact byte count (uint64)
- `last_modified`: Unix timestamp (seconds since epoch)
- `permissions`: Octal string (e.g., "644", "755")
- `supported_compressions`: Currently only `["none"]`
- `ios_live_photos`: Array of Live Photo identifiers (iOS only)

#### 4.2.5 File Send Request Reply (Receiver → Sender)
```json
{
  "type": "file_send_request_reply",
  "data": {
    "accept": true,
    "compression": "none"
  }
}
```

**Fields:**
- `accept`: `true` = proceed, `false` = abort
- `compression`: Must be from sender's `supported_compressions`

#### 4.2.6 Text Send (Sender → Receiver)
```json
{
  "type": "text_send",
  "data": {
    "text": "Clipboard content or message"
  }
}
```

**Response:** `ack` only (no text reply message)

### 4.3 State Machine

```
         ┌─────────────┐
         │   IDLE      │
         └──────┬──────┘
                │
    ┌───────────┴───────────┐
    │                       │
    ▼                       ▼
┌─────────┐           ┌─────────────┐
│ SENDER  │           │  RECEIVER   │
└────┬────┘           └──────┬──────┘
     │                        │
     │ file_send_request      │
     ├───────────────────────►│
     │                        │
     │                        │ file_send_request_reply
     │◄───────────────────────┤
     │                        │
     │  (if accept=true)      │
     ▼                        ▼
┌──────────────┐       ┌────────────────┐
│ SENDING_FILES│       │ RECEIVING_FILES│
└──────┬───────┘       └───────┬────────┘
       │                       │
       │  Encrypted file data  │
       ├──────────────────────►│
       │   (streaming chunks)  │
       │                       │
       │                       │  (writing to disk)
       ▼                       ▼
┌──────────────────┐  ┌──────────────────────┐
│ FILE_TRANSFER_   │  │ FILE_TRANSFER_       │
│     DONE         │  │     DONE             │
└──────────────────┘  └──────────────────────┘
       │                       │
       └───────────┬───────────┘
                   ▼
            ┌─────────────┐
            │    IDLE     │
            └─────────────┘

ERROR at any state → FILE_TRANSFER_ERROR → IDLE
```

### 4.4 Transfer Progress

Progress reported as permille (0-1000):
```
progress = floor(transferred_bytes / total_bytes * 1000)
```

Updated after each chunk written/read.

### 4.5 File Reconstruction (Receiver)

```pseudo
for each file in fileSendRequest.files:
  destPath = resolveDownloadPath(file.filename)  // Handle duplicates
  createParentDirs(destPath)
  
  fileHandle = open(destPath, WRITE)
  remaining = file.size
  
  while remaining > 0:
    chunk = recvAndDecrypt()  // Returns one complete logical message (possibly multiple records)
    write(fileHandle, chunk)
    remaining -= chunk.length
    updateProgress()
  
  close(fileHandle)
  setMtime(destPath, file.last_modified)
  setPermissions(destPath, file.permissions)
```

**Original duplicate handling:** Rename the top-level component on collision, inserting ` (n)` before its first dot, with mapping reused for all files in that top-level folder. This is not safe against races or nested duplicates; ShareCraft must stage and commit without overwrite.

---

## 5. WebRTC Protocol (Layer 2 - Alternative)

### 5.1 Signaling Connection

**Endpoint:** `wss://api.landrop.app/v1/signaling`  
**Protocol:** WebSocket over TLS 1.2+  
**Reconnect:** Exponential backoff (5s base)

### 5.2 Signaling Authentication

```
1. Client connects to WSS
2. Server → Client: auth_challenge { challenge: base64(32 random bytes) }
3. Client → Server: auth_response { 
     public_key: base64(identity_pk),
     device_info: { name, type },
     challenge_response: base64(secp256k1_sign(challenge, identity_sk))
   }
4. Server → Client: auth_result { result: true/false }
```

### 5.3 WebRTC Signaling Messages

All routed through signaling server:

```json
// Client → Server → Peer
{
  "type": "message_send",
  "data": {
    "to": "BASE64_PEER_PK",
    "message": {
      "type": "webrtc_signaling",
      "data": {
        "session_id": "UUIDv4",
        "type": "offer|answer|ice",
        "message": { /* RTCSessionDescriptionInit or RTCIceCandidateInit */ }
      }
    }
  }
}

// Server → Client
{
  "type": "message_receive",
  "data": {
    "from": "BASE64_PEER_PK",
    "message": { /* same webrtc_signaling structure */ }
  }
}
```

### 5.4 Data Channel Protocol

Once WebRTC connection established:
- **Label:** `"landrop_main"`
- **Ordered:** true
- **Protocol:** Identical to TCP transport (Section 3)
- **Encryption:** Same ChaCha20-Poly1305 + X25519 handshake
- **Verification:** Same 6-digit code

---

## 6. Cryptographic Specifications

### 6.1 Identity Keys (Long-term)

| Algorithm | Purpose | Storage |
|-----------|---------|---------|
| secp256k1 | Signing/Verification | Encrypted in config (OS keychain) |
| Compressed PK | Peer identification | 33 bytes (0x02/0x03 + 32-byte X) |

**Key Generation:**
```pseudo
repeat:
  sk = random_32_bytes()
until secp256k1_private_key_verify(sk)
pk = secp256k1_public_key_create(sk, compressed=true)
```

**Storage Encryption:**
- Windows: DPAPI (CryptProtectData)
- macOS: Keychain (SecItemAdd)
- Linux: Secret Service (libsecret) or plaintext if unavailable

### 6.2 Session Keys (Ephemeral)

| Algorithm | Purpose | Parameters |
|-----------|---------|------------|
| X25519 | Key Agreement | RFC 7748 |
| ChaCha20-Poly1305 | AEAD Encryption | RFC 8439, 256-bit key, 96-bit nonce |
| Blake2b-256 | Key Derivation/Hashing | RFC 7693 |

### 6.3 Verification Code

```
digest = Blake2b-128(kSc || kCs)  // 16 bytes
t = le64(digest[0:8])
s = le64(digest[8:16])
code = (t XOR s) mod 1,000,000
display = zero_pad_6(code)
```

---

## 7. Configuration Protocol

### 7.1 Persistent Storage

**Backend:** `electron-store` (JSON file in userData directory)

**Schema:**
```json
{
  "device_name": "string",
  "download_path": "string",
  "discoverable": "boolean",
  "auto_open_download_folder": "boolean",
  "listening_port": "integer",
  "trusted_devices": {
    "devices": [
      { "name": "string", "publicKey": "base64" }
    ],
    "askTimes": { "base64_pk": "integer" }
  },
  "language": "string",
  "landrop_secp256k1_idsk": { 
    "data": "base64_encrypted_sk" 
  }
}
```

### 7.2 Trusted Device Protocol

**Auto-accept logic:**
```
on file_send_request:
  if peer_pk in trusted_devices.devices:
    auto_reply(accept=true)
  else:
    emit file-send-request-recved event
    wait for user reply via replyFileSendRequest()
```

**Ask tracking:**
```
askTimes[pk] = number of times user was prompted
// Used for UI decisions (e.g., "Remember this device")
```

---

## 8. Error Handling Protocol

### 8.1 Connection Errors

| Error | Action |
|-------|--------|
| Handshake signature verify fail | Close, log error |
| Handshake EOF (no ServerHello) | Close, throw error; explicit timeout not observed |
| Decryption failure (AEAD tag) | Close, log error |
| Unexpected frame format | Close, log error |
| Peer closed during transfer | Transition to ERROR state |

### 8.2 Application Errors

| Error | Message Type | Handler |
|-------|--------------|---------|
| Unsupported message type | ack {ack:false} | Ignore/close |
| File rejected | file_send_request_reply {accept:false} | Abort, ERROR state |
| Connection lost during transfer | (TCP close) | ERROR state; partial file may remain |
| Disk full / permission denied | (write error) | ERROR state; partial file may remain |

### 8.3 Signaling Errors

| Error | Action |
|-------|--------|
| Auth challenge timeout | No explicit timeout observed; caught errors trigger reconnect |
| Auth failed (result:false) | Reconnect (new challenge) |
| Signaling WS close | Reconnect with backoff |
| Message routing failed (peer offline) | message_error to sender |

---

## 9. Constants Reference

```typescript
// Discovery
const DISCOVERY_MULTICAST_GROUP = "239.192.52.63";
const DISCOVERY_PORT = 52637;
const DISCOVERY_INTERVAL_MS = 2000;
const DISCOVERY_TTL = 32;
const DEVICE_EXPIRATION_MS = 20000;

// Transport
const MAX_BLOCK_SIZE = 65518;  // bytes
// Proposed ShareCraft timeout: original has no explicit handshake deadline
const TCP_HANDSHAKE_TIMEOUT_MS = 10000;

// Crypto
const SECP256K1_PK_LENGTH = 33;  // compressed
const SECP256K1_SK_LENGTH = 32;
const X25519_PK_LENGTH = 32;
const CHACHA20POLY1305_KEY_LENGTH = 32;
const CHACHA20POLY1305_NONCE_LENGTH = 12;
const CHACHA20POLY1305_TAG_LENGTH = 16;
const BLAKE2B_256_LENGTH = 32;
const VERIFICATION_CODE_DIGITS = 6;

// Signaling
const SIGNALING_URL = "wss://api.landrop.app/v1/signaling";
const SIGNALING_RECONNECT_BASE_MS = 5000;
const SIGNALING_PING_INTERVAL_MS = 30000;

// Protocol
const PROTOCOL_VERSION = "v2";
const SUPPORTED_MESSAGE_TYPES = [
  "ack",
  "supported_message_types", 
  "device_info",
  "file_send_request",
  "file_send_request_reply",
  "text_send"
];

// Connection States
enum ConnectionState {
  IDLE = 0,
  FILE_SEND_REQUEST_SENT = 1,
  FILE_SEND_REQUEST_RECVD = 2,
  SENDING_FILES = 3,
  RECEIVING_FILES = 4,
  FILE_TRANSFER_DONE = 5,
  FILE_TRANSFER_ERROR = 6
}
```

---

## 10. Compatibility Matrix

| Feature | v2 (Current) | Notes |
|---------|--------------|-------|
| Direct TCP | ✅ | Primary transport |
| WebRTC | ✅ | Fallback for NAT |
| File transfer | ✅ | Multi-file, metadata |
| Text transfer | ✅ | Clipboard sharing |
| Verification codes | ✅ | Mandatory |
| Trusted devices | ✅ | Auto-accept |
| Discovery | ✅ | UDP multicast/broadcast |
| Signaling | ✅ | WSS with auth |
| Compression | ❌ | Only "none" supported |
| Resume | ❌ | Full restart on error |
| Encryption | ✅ | ChaCha20-Poly1305 |
| Identity | ✅ | secp256k1 |

---

## 11. Implementation Checklist

For a compatible implementation:

- [ ] UDP Discovery (multicast + broadcast, 2s interval)
- [ ] TCP Listener (auto-port, encrypted)
- [ ] TCP Connector (encrypted, handshake)
- [ ] X25519 + secp256k1 handshake
- [ ] ChaCha20-Poly1305 framing
- [ ] Verification code generation/display
- [ ] Application protocol (6 message types)
- [ ] File transfer state machine
- [ ] File metadata preservation (mtime, perms)
- [ ] WebRTC DataChannel (same encryption)
- [ ] Signaling client (WSS, auth, routing)
- [ ] Device identity (secp256k1, encrypted storage)
- [ ] Trusted device management
- [ ] Configuration persistence

---

*Protocol Specification v1.0 - Derived from LanDrop v2.7.2*