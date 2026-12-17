# LanDrop API Reference

> **ShareCraft audit amendment — 2026-12-17:** Source audit: `out/main/index.js` 134–207, 351–405, 670–842, 1407–1640, 1684–1895; `out/preload/index.mjs`. External server behavior is not verified. Discovery probes are conditional, replies unicast, packets unauthenticated. File bytes are raw logical encrypted messages after JSON metadata, not JSON or Base64. ACK is specific to text and unknown message types. The receiver writes directly to the destination and no partial-file cleanup is established. `getTrustedDeviceByPublicKey` returns `undefined` when absent in the original main process; bridge serialization was not runtime-tested. IPC descriptions are historical; ShareCraft uses an independent UI boundary.


## Table of Contents
1. [Network Protocols](#network-protocols)
2. [IPC API (Main ↔ Renderer)](#ipc-api-main--renderer)
3. [Data Structures](#data-structures)
4. [Error Codes](#error-codes)
5. [REST API (External)](#rest-api-external)

---

## Network Protocols

### 1. UDP Discovery Protocol

**Endpoint:** Multicast `239.192.52.63:52637` + Broadcast on all interfaces  
**Interval:** Every 2 seconds while detect mode is enabled  
**Encoding:** UTF-8 JSON

#### Discovery Message
```typescript
interface DiscoveryMessage {
  request: boolean;                    // true = probe, false = announcement
  supported_versions: string[];        // ["v2"]
  public_key: string;                  // Base64 compressed secp256k1 (33 bytes)
  port: number;                        // TCP listening port (0 = WebRTC only)
  device_info: DeviceInfo;             // { name, type }
  discoverable: boolean;               // Whether to accept connections
}

interface DeviceInfo {
  name: string;                        // User-configured device name
  type: 'windows' | 'macos' | 'linux'; // Platform
}
```

#### Behavior
- **Announcement** (`request: false`): Sent periodically, contains full info
- **Probe** (`request: true`): Sent in detect mode, elicits announcements from others
- **Self-filtering**: Ignores packets from own IP addresses
- **TTL**: Devices expire after 20 seconds of no announcements

#### Example Announcement
```json
{
  "request": false,
  "supported_versions": ["v2"],
  "public_key": "A1B2C3D4...",  // Base64
  "port": 52638,
  "device_info": {
    "name": "John's Laptop",
    "type": "windows"
  },
  "discoverable": true
}
```

---

### 2. TCP Transport Protocol (Direct Connection)

**Port:** Configurable (default: auto-assigned)  
**Encryption:** ChaCha20-Poly1305 (libsodium)  
**Key Exchange:** X25519 ECDHE + secp256k1 signature verification  
**Framing:** Length-prefixed (2-byte big-endian)

#### Handshake Sequence
```
Client                                          Server
  │                                               │
  ├─ ClientHello ────────────────────────────────►│
  │  { supported_versions, public_key, ecdhe }    │
  │                                               │
  │◄────────────────────────────── ServerHello ───┤
  │  { version, public_key, ecdhe }               │
  │                                               │
  │  Both verify signatures using peer's identity │
  │  pk. Derive session keys via X25519.          │
  │                                               │
  └─ Encrypted Application Protocol ────────────►│
```

#### Hello Messages
```typescript
// ClientHello (sent by initiator)
interface ClientHello {
  supported_versions: string[];   // ["v2"]
  public_key: string;             // Base64 identity pk (33 bytes)
  ecdhe: ECDHEPublic;             // { public_key: base64, sig: base64 }
}

// ServerHello (sent by listener)
interface ServerHello {
  version: string;                // "v2"
  public_key: string;             // Base64 identity pk (33 bytes)
  ecdhe: ECDHEPublic;             // { public_key: base64, sig: base64 }
}

interface ECDHEPublic {
  public_key: string;             // Base64 X25519 public key (32 bytes)
  sig: string;                    // Base64 secp256k1 signature of pk
}
```

#### Signature Verification
```
sig = secp256k1_sign(blake2b256(ecdhe_public_key), identity_sk)
verify(sig, blake2b256(ecdhe_public_key), identity_pk)
```

#### Session Key Derivation
```
Client (initiator):
  shared_rx = crypto_kx_client_session_keys(client_kp, server_pk).sharedRx
  shared_tx = crypto_kx_client_session_keys(client_kp, server_pk).sharedTx

Server (listener):
  shared_rx = crypto_kx_server_session_keys(server_kp, client_pk).sharedRx
  shared_tx = crypto_kx_server_session_keys(server_kp, client_pk).sharedTx

kSc = client ? shared_rx : shared_tx
kCs = client ? shared_tx : shared_rx
```

#### Encrypted Frame Format
```
┌──────────────┬──────────────────────────────────────┐
│ Length (2B)  │ Encrypted Payload                    │
│ Big-endian   │ ChaCha20-Poly1305(k, nonce, data)    │
└──────────────┴──────────────────────────────────────┘

Max payload per frame: 65,518 bytes (64KB - overhead)
Nonce: 12 bytes, incremented per frame (little-endian)
AD (additional data): None
```

#### Application Messages (JSON over encrypted stream)
```typescript
interface AppMessage {
  type: string;
  data: object;
}

// Supported types:
type MessageType =
  | 'ack'
  | 'supported_message_types'
  | 'device_info'
  | 'file_send_request'
  | 'file_send_request_reply'
  | 'text_send';
```

---

### 3. Application Protocol Messages

#### ACK
```typescript
// Receiver → Sender after text (unknown messages receive ack:false)
{ "type": "ack", "data": { "ack": true } }
```

#### Supported Message Types (Negotiation)
```typescript
// Both directions (initial exchange)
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

#### Device Info Exchange
```typescript
// Both directions (after message types)
{ 
  "type": "device_info", 
  "data": { 
    "name": "Device Name",
    "type": "windows"
  } 
}
```

#### File Send Request (Sender → Receiver)
```typescript
{
  "type": "file_send_request",
  "data": {
    "files": [
      {
        "filename": "path/to/file.txt",      // Relative path
        "size": 1024,                        // Bytes
        "last_modified": 1700000000,         // Unix timestamp (seconds)
        "permissions": "644"                 // Octal string
      }
    ],
    "supported_compressions": ["none"],      // Future extensibility
    "ios_live_photos": []                    // iOS Live Photo identifiers
  }
}
```

#### File Send Request Reply (Receiver → Sender)
```typescript
{
  "type": "file_send_request_reply",
  "data": {
    "accept": true,              // false = reject
    "compression": "none"        // Selected compression
  }
}
```

#### Text Send (Sender → Receiver)
```typescript
{
  "type": "text_send",
  "data": {
    "text": "Clipboard content or message"
  }
}
```

#### Receiver Response to Text
```typescript
{ "type": "ack", "data": { "ack": true } }
```

---

### 4. WebRTC Signaling Protocol

**Endpoint:** `wss://api.landrop.app/v1/signaling`  
**Transport:** WebSocket (WSS)  
**Auth:** secp256k1 challenge-response

#### Connection Flow
```
Client                              Signaling Server
  │                                       │
  ├─ CONNECT ────────────────────────────►│
  │                                       │
  │◄───── auth_challenge { challenge } ───┤
  │                                       │
  ├─ auth_response { challenge_response }►│
  │  challenge_response = sign(challenge) │
  │                                       │
  │◄───── auth_result { result: true } ───┤
  │                                       │
  ├─ message_send { to, message } ───────►│ (offer/answer/ICE)
  │                                       │
  │◄───── message_receive { from, msg } ──┤ (offer/answer/ICE)
  │                                       │
  ├─ ping ───────────────────────────────►│ (every 30s)
  │◄───── pong ───────────────────────────┤
```

#### Signaling Message Types

**Auth Challenge (Server → Client)**
```typescript
{
  "type": "auth_challenge",
  "data": {
    "challenge": "base64_random_bytes"  // 32 bytes
  }
}
```

**Auth Response (Client → Server)**
```typescript
{
  "type": "auth_response",
  "data": {
    "public_key": "base64_identity_pk",
    "device_info": { "name": "...", "type": "..." },
    "challenge_response": "base64_secp256k1_signature"
  }
}
```

**Auth Result (Server → Client)**
```typescript
{
  "type": "auth_result",
  "data": { "result": true }
}
```

**WebRTC Signaling (Client ↔ Server ↔ Client)**
```typescript
// Sender → Server → Receiver
{
  "type": "message_send",
  "data": {
    "to": "base64_receiver_pk",
    "message": {
      "type": "webrtc_signaling",
      "data": {
        "session_id": "uuid",
        "type": "offer" | "answer" | "ice",
        "message": { /* RTCSessionDescription / RTCIceCandidate */ }
      }
    }
  }
}

// Server → Receiver
{
  "type": "message_receive",
  "data": {
    "from": "base64_sender_pk",
    "message": { /* same as above */ }
  }
}
```

**Error Reporting**
```typescript
{
  "type": "message_error",
  "data": {
    "to": "base64_peer_pk",
    "message": { "type": "webrtc_signaling", ... },
    "error": "Error description"
  }
}
```

**Keepalive**
```typescript
// Ping (both directions)
{ "type": "ping", "data": {} }

// Pong (response)
{ "type": "pong", "data": {} }
```

---

### 5. WebRTC Data Channel

Once signaling completes, peers connect via WebRTC DataChannel:
- **Label:** `"landrop_main"`
- **Protocol:** Same encrypted TCP protocol (ChaCha20-Poly1305)
- **Difference:** Runs over SCTP/DTLS instead of raw TCP
- **Handshake:** Same ECDHE + signature verification

---

## IPC API (Main ↔ Renderer)

### Context Bridge API (`window.api`)

#### File Operations
```typescript
// Send files to a device
api.sendFiles(
  files: FileInfo[],           // Array of { path, abstractFilename, tocSize }
  ip: string,                  // Target IP (empty for WebRTC)
  port: number,                // Target port (0 for WebRTC)
  publicKey: string            // Base64 public key
): Promise<void>

// Send text to a device
api.sendText(
  text: string,
  ip: string,
  port: number,
  publicKey: string
): Promise<void>

// Open file picker (multiple files)
api.openFiles(): Promise<string[]>

// Open directory picker (multiple)
api.openDirectories(): Promise<string[]>

// Parse files/directories into transferable FileInfo[]
api.parseFiles(paths: string[]): Promise<FileInfo[]>

// Open single directory picker (with create option)
api.openDirectory(): Promise<string | null>

// Open download folder in system file manager
api.openDownloadFolder(): void
```

#### Device Management
```typescript
// Get this device's identity (Base64 public key)
api.getDeviceId(): Promise<string>

// Get TCP listening port
api.getServerPort(): Promise<number>

// Add device by IP:port (for manual connection)
api.addDeviceViaIpAndPort(ip: string, port: number): Promise<void>

// Add device by Device ID (public key) - queries API server
api.addDeviceViaDeviceId(deviceId: string): Promise<void>

// Fix Windows Firewall (Windows only)
api.fixFirewall(): Promise<void>
```

#### Configuration (Getters - Invoke)
```typescript
api.getDeviceName(): Promise<string>
api.getDownloadPath(): Promise<string>
api.getDiscoverable(): Promise<boolean>
api.getAutoOpenDownloadFolder(): Promise<boolean>
api.getListeningPort(): Promise<number>
api.getTrustedDevices(): Promise<TrustedDevicesConfig>
api.getTrustedDeviceByPublicKey(pk: string): Promise<TrustedDevice | null>
api.getTrustedDeviceAskTimes(pk: string): Promise<number>
api.getLanguage(): Promise<string>
api.getOpenAtLogin(): Promise<boolean>
```

#### Configuration (Setters - Send)
```typescript
api.setDeviceName(name: string): void
api.setDownloadPath(path: string): void
api.setDiscoverable(enabled: boolean): void
api.setAutoOpenDownloadFolder(enabled: boolean): void
api.setListeningPort(port: number): void
api.setLanguage(locale: string): void
api.setOpenAtLogin(enabled: boolean): void
```

#### Trusted Device Management
```typescript
api.addTrustedDevice(device: TrustedDevice): void
api.editTrustedDevice(index: number, device: TrustedDevice): void
api.removeTrustedDeviceByIndex(index: number): void
api.removeTrustedDeviceByPublicKey(pk: string): void
api.incrementTrustedDeviceAskTimes(pk: string): void
```

#### Updates
```typescript
api.startCheckingForUpdates(): void
api.quitAndInstallUpdates(): void
```

#### Analytics (Renderer-side helpers)
```typescript
api.analytics.logSendFiles(connection, type, files, livePhotosCount, textLength)
api.analytics.logToggleDiscoverableProfilePage(value)
api.analytics.logGoToTab(tab)
api.analytics.logTrustDeviceHomepage(connection, trusted)
api.analytics.logTrustDeviceSnackbar(connection)
api.analytics.logAddTrustedDevice(name, publicKey)
api.analytics.logEditTrustedDevice(from, to)
api.analytics.logDeleteTrustedDevice(name, publicKey)
api.analytics.logCopyDeviceId()
api.analytics.logToggleOpenDownloadFolder(value)
api.analytics.logChangeLanguage(language)
api.analytics.logToggleOpenAtLogin(value)
```

#### Event Listeners (Main → Renderer)
```typescript
// Discovered devices list updated
api.on('discovered-devices-updated', (devices: DiscoveredDevice[]) => {})

// Active connections updated
api.on('landrop-connections-updated', (connections: Connection[]) => {})

// Incoming file send request
api.on('file-send-request-recved', (connection: Connection, index: number) => {})

// File receive completed
api.on('file-receive-done', (connection: Connection) => {})

// Text received
api.on('text-recved', (text: string, connection: Connection) => {})

// Update downloaded (ready to install)
api.on('update-downloaded', () => {})

// Announcement from server
api.on('announcement', (message: string) => {})

// Trusted devices list changed
api.on('trusted-devices-updated', (config: TrustedDevicesConfig) => {})
```

---

## Data Structures

### FileInfo (for transfer)
```typescript
interface FileInfo {
  path: string;                    // Absolute source path
  abstractFilename: string;        // Relative destination path
  tocSize: number;                 // File size in bytes
}
```

### DiscoveredDevice
```typescript
interface DiscoveredDevice {
  deviceName: string;
  deviceType: 'windows' | 'macos' | 'linux';
  address: string;                 // IPv4 address (empty for WebRTC-only)
  port: number;                    // TCP port (0 for WebRTC-only)
  publicKey: string;               // Base64 compressed secp256k1
  expirationTime: Date;            // Auto-expires after ~20s
}
```

### Connection (Active Transfer)
```typescript
interface Connection {
  supportedMessageTypes: {
    types: string[];
  };
  deviceInfo: {
    name: string;
    type: string;
  } | null;
  fileSendRequest: {
    files: FileMetadata[];
    supported_compressions: string[];
    ios_live_photos: string[];
  } | null;
  fileTransferredSize: number;
  fileTotalSize: number;
  state: ConnectionState;
  errorMessage: string;
  verifCode: string;               // 6-digit verification code
  publicKeyBase64: string;         // Peer's public key
  fileTransferProgress: number;    // 0.0 - 1.0
  isWebRTC: boolean;
}

enum ConnectionState {
  IDLE = 0,
  FILE_SEND_REQUEST_SENT = 1,
  FILE_SEND_REQUEST_RECVD = 2,
  SENDING_FILES = 3,
  RECEIVING_FILES = 4,
  FILE_TRANSFER_DONE = 5,
  FILE_TRANSFER_ERROR = 6
}

interface FileMetadata {
  filename: string;
  size: number;
  last_modified: number;           // Unix timestamp (seconds)
  permissions: string;             // Octal (e.g., "644")
}
```

### TrustedDevice
```typescript
interface TrustedDevice {
  name: string;
  publicKey: string;               // Base64
  // Additional metadata possible
}
```

### TrustedDevicesConfig
```typescript
interface TrustedDevicesConfig {
  devices: TrustedDevice[];
  askTimes: Record<string, number>;  // pk -> count
}
```

---

## Error Codes

### IPC Errors (thrown from invoke handlers)
| Code | Message | Cause |
|------|---------|-------|
| - | "The receipient closed the connection" | Peer disconnected during transfer |
| - | "The receipient does not support receiving files" | Peer missing file_send_request in message types |
| - | "The receipient refused to receive files" | User rejected or auto-reject |
| - | "Public key mismatch" | WebRTC handshake pk != expected |
| - | "Cannot add yourself" | Adding own public key as device |
| - | "Not supported on this platform" | fixFirewall on non-Windows |

### Network Errors
| Scenario | Handling |
|----------|----------|
| UDP port in use | Auto-bind to random port |
| TCP port in use | Auto-bind to random port |
| Signaling WS disconnect | Reconnect with 5s backoff |
| WebRTC ICE failure | Connection fails, fallback not automatic |
| Handshake signature verify fail | Close connection, emit error |

### File Transfer Errors
| State | Error Handling |
|-------|----------------|
| Sending | Log transfer_error, emit file-receive-done with error |
| Receiving | Log transfer_error, emit error; partial-file cleanup not observed |
| Any | Transition to FILE_TRANSFER_ERROR → IDLE |

---

## REST API (External)

### Base URL
```
https://api.landrop.app/v1
```

### Endpoints

#### GET /devices/:publicKey
Get device info by public key (for Device ID connections)

**Response:**
```json
{
  "data": {
    "public_key": "base64_pk",
    "device_info": {
      "name": "Device Name",
      "type": "windows"
    }
  }
}
```

#### POST /analytics
Log analytics event (production only)

**Request:**
```json
{
  "public_key": "base64_pk",
  "session_id": "uuid",
  "type": "session_start" | "session_retain" | "transfer_starts" | "transfer_ends" | "transfer_error" | "receive_files" | "receive_text" | "add_via_ip_and_port" | "add_via_device_id" | "fix_firewall",
  "data": { ... }
}
```

#### GET /versions.json (for updater)
```json
{
  "announcements": [
    {
      "version": ">=2.7.0 <3.0.0",
      "platforms": ["windows", "macos", "linux"],
      "message": "New version available!"
    }
  ]
}
```

---

## Protocol Versioning

Current: **v2**

Version negotiation:
1. Discovery includes `supported_versions: ["v2"]`
2. TCP handshake includes `supported_versions` in ClientHello
3. ServerHello confirms `version: "v2"`
4. Application protocol uses `supported_message_types` for feature negotiation

Future versions should:
- Add to `supported_versions` array (backward compatible)
- Use `supported_message_types` for optional features
- Maintain v2 as baseline

---

## Implementation Notes for API Consumers

### Connecting to a Device
```typescript
// 1. Discover or get device info
const device = await discoverDevices();
// or
const device = await api.addDeviceViaDeviceId(deviceId);

// 2. Send files
await api.sendFiles(files, device.address, device.port, device.publicKey);

// 3. Monitor progress via 'landrop-connections-updated' event
```

### Receiving Files
```typescript
// 1. Listen for incoming requests
api.on('file-send-request-recved', (conn, index) => {
  // 2. Show UI, get user decision
  const accept = await showDialog(conn);
  
  // 3. Reply
  api.replyFileSendRequest(accept, index);
});

// 4. Monitor progress via 'landrop-connections-updated'
```

### Verification Code Display
```typescript
// Both parties should verify this matches
const code = connection.verifCode;  // e.g., "123456"
```

---

*API Reference generated from LanDrop v2.7.2 reverse engineering*