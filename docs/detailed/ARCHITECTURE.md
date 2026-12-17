# LanDrop Architecture Documentation

> **ShareCraft audit amendment — 2026-12-17:** Source audit: `out/main/index.js` 1021–1150, 1407–1640. Original desktop platform selection throws on other OSes, including BSD; ShareCraft explicitly requires BSD. Local communication does not need internet, but the original starts analytics and vendor signaling automatically. ShareCraft must be LAN-first, no default telemetry, and no implicit vendor service calls. Electron safeStorage is not synonymous with private keys stored directly in the keychain: it encrypts a key stored in electron-store; on Linux it can fall back to plaintext. Progress notifications are permille-throttled but the exposed fraction is 0–1 (1 for zero total). GPUI is planned, native FreeBSD support must be verified; OpenBSD/NetBSD GUI support remains an open engineering task.


## Overview

LanDrop is a cross-platform local network file sharing application built with Electron. It enables seamless file and text transfer between devices on the same LAN (and across NATs via WebRTC) without requiring internet connectivity for local transfers.

**Version analyzed:** 2.7.2  
**Platform:** Windows/macOS/Linux  
**Framework:** Electron + React (MUI/Radix UI) + TypeScript (compiled)

---

## High-Level Architecture

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                           LanDrop Application                                │
├─────────────────────────────────────────────────────────────────────────────┤
│                                                                              │
│  ┌──────────────┐    ┌──────────────┐    ┌──────────────┐                  │
│  │   Renderer   │    │    Main      │    │   Preload    │                  │
│  │  (React UI)  │◄───│  (Node.js)   │◄───│  (Bridge)    │                  │
│  └──────────────┘    └──────────────┘    └──────────────┘                  │
│         │                   │                   │                           │
│         ▼                   ▼                   ▼                           │
│  ┌──────────────────────────────────────────────────────────────────────┐   │
│  │                        IPC Layer (contextBridge)                      │   │
│  └──────────────────────────────────────────────────────────────────────┘   │
│                                                                              │
│  ┌──────────────────────────────────────────────────────────────────────┐   │
│  │                         Core Services (Main Process)                  │   │
│  │  ┌─────────────┐ ┌─────────────┐ ┌─────────────┐ ┌─────────────┐    │   │
│  │  │  Discovery  │ │  Connection │ │  Transfer   │ │   Config    │    │   │
│  │  │   Service   │ │   Manager   │ │   Engine    │ │   Store     │    │   │
│  │  └─────────────┘ └─────────────┘ └─────────────┘ └─────────────┘    │   │
│  │  ┌─────────────┐ ┌─────────────┐ ┌─────────────┐ ┌─────────────┐    │   │
│  │  │  Signaling  │ │   Crypto    │ │  Analytics  │ │  Updater    │    │   │
│  │  │   Client    │ │   Engine    │ │   Logger    │ │             │    │   │
│  │  └─────────────┘ └─────────────┘ └─────────────┘ └─────────────┘    │   │
│  └──────────────────────────────────────────────────────────────────────┘   │
│                                                                              │
└─────────────────────────────────────────────────────────────────────────────┘
```

---

## Process Architecture

### Main Process (`out/main/index.js` - ~1895 lines)
Single-threaded Node.js process with full system access. Responsibilities:
- **Window management**: BrowserWindow, system tray, native menus
- **Network services**: UDP discovery, TCP server, WebRTC signaling
- **File transfer**: Encrypted TCP/WebRTC data channels
- **Configuration**: electron-store persistence
- **Crypto**: Identity keys, session encryption, verification codes
- **IPC handlers**: Bridge to renderer via preload

### Renderer Process (bundled in `out/renderer/assets/index-*.js`)
React 18 application with:
- **UI Framework**: Material UI (MUI) + Radix UI primitives
- **Styling**: Tailwind CSS + Tailwind Merge + CSS variables
- **State**: React hooks + Context (no Redux/Zustand)
- **Internationalization**: i18next with HTTP backend
- **Components**: Modular component structure (Home, Settings, DeviceList, Transfer, etc.)

### Preload Script (`out/preload/index.mjs` - 149 lines)
Secure IPC bridge using Electron's `contextBridge`:
- Exposes `window.api` object with typed methods
- Separates `invoke` (async request/response) from `send` (fire-and-forget)
- Analytics logging helpers
- No direct Node.js APIs exposed to renderer

---

## Core Services

### 1. Discovery Service (`DiscoveryService` class)
**Protocol:** UDP multicast + broadcast  
**Port:** 52637 (multicast group: 239.192.52.63)  
**Interval:** 2 seconds

```
┌─────────────────────────────────────────────────────────────────┐
│                      Discovery Flow                              │
├─────────────────────────────────────────────────────────────────┤
│                                                                  │
│  [Device A] ──UDP Discovery Packet──► [Device B]                │
│      │                                    │                      │
│      │  { request, versions, pk, port,   │                      │
│      │    device_info, discoverable }    │                      │
│      │                                    │                      │
│      │                    { request, versions, pk, port,        │
│      │                     device_info, discoverable }          │
│      │ ◄───────────────────────────────── │                      │
│      │                                    │                      │
│      ▼                                    ▼                      │
│  Both devices now know each other's public key, port,           │
│  device name/type, and can initiate connection                  │
│                                                                  │
└─────────────────────────────────────────────────────────────────┘
```

**Key features:**
- IPv4 only (filters IPv6)
- Joins multicast group on all interfaces
- Sends to both multicast and broadcast addresses
- Tracks device expiration (20 second TTL)
- Supports "detect mode" for active scanning

### 2. Connection Manager (`LanDropConnectionManager` / `ot` class)
Manages two connection types:

| Connection Type | Transport | Use Case |
|----------------|-----------|----------|
| **Direct TCP** | Encrypted TCP | Same LAN, no NAT |
| **WebRTC** | Encrypted DataChannel | Cross-NAT, relay via STUN |

```
┌─────────────────────────────────────────────────────────────────┐
│                    Connection Establishment                      │
├─────────────────────────────────────────────────────────────────┤
│                                                                  │
│  DIRECT TCP:                                                     │
│  ┌─────────┐     TCP Connect      ┌─────────────┐              │
│  │ Sender  │ ──────────────────► │   Server    │              │
│  │         │ ◄────────────────── │  (Listener) │              │
│  └─────────┘   Encrypted Stream   └─────────────┘              │
│       │                                    │                    │
│       └──── Handshake (ECDHE + secp256k1) ────┘                │
│                                                                  │
│  WEBRTC:                                                         │
│  ┌─────────┐     Signaling (WSS)    ┌─────────┐                │
│  │ Sender  │ ─────────────────────► │ Receiver│                │
│  │         │   Offer/Answer/ICE     │         │                │
│  └─────────┘ ◄───────────────────── └─────────┘                │
│       │                                    │                    │
│       └──── DataChannel (encrypted) ──────┘                    │
│                                                                  │
└─────────────────────────────────────────────────────────────────┘
```

### 3. Transfer Engine (`Connection` / `p` class)
State machine for file/text transfer:

```
State Machine:
┌──────────────┐
│    IDLE      │
└──────┬───────┘
       │ sendFiles() / handleFileSendRequest()
       ▼
┌─────────────────────┐     ┌──────────────────────┐
│ FILE_SEND_REQUEST_  │     │ FILE_SEND_REQUEST_   │
│      SENT           │     │      RECVD           │
└─────────┬───────────┘     └──────────┬───────────┘
          │                            │
          │ replyFileSendRequest()     │ replyFileSendRequest(true)
          ▼                            ▼
┌─────────────────────┐     ┌──────────────────────┐
│    SENDING_FILES    │     │   RECEIVING_FILES    │
└─────────┬───────────┘     └──────────┬───────────┘
          │                            │
          │ all files sent             │ all files received
          ▼                            ▼
┌─────────────────────┐     ┌──────────────────────┐
│  FILE_TRANSFER_DONE │     │  FILE_TRANSFER_DONE  │
└─────────────────────┘     └──────────────────────┘
          │                            │
          └──────────────┬─────────────┘
                         ▼
              ┌─────────────────────┐
              │     IDLE (reset)    │
              └─────────────────────┘

Error at any state → FILE_TRANSFER_ERROR → IDLE
```

**Transfer features:**
- Chunked encryption (max 65,518 bytes/block)
- Progress tracking (0-1000 permille)
- Resume not supported (full restart on error)
- File metadata preserved (mtime, permissions)
- iOS Live Photos support (placeholder)

### 4. Crypto Engine
**Identity:** secp256k1 keypair (persisted, encrypted with OS keychain)  
**Session:** libsodium (X25519 + ChaCha20-Poly1305)  
**Verification:** 6-digit code from Blake2b digest

```
Identity Key (long-term):
  sk: 32 bytes (encrypted in electron-store via safeStorage)
  pk: 33 bytes (compressed secp256k1)

Session Keys (per connection):
  ECDHE: X25519 (libsodium crypto_kx)
  Encryption: ChaCha20-Poly1305 (AEAD)
  Nonce: 12 bytes (incrementing per block)
  Verification Code: Blake2b-128(kSc||kCs) → 6 digits
```

### 5. Signaling Client (`SignalingClient` / `nt` class)
**Endpoint:** `wss://api.landrop.app/v1/signaling`  
**Purpose:** WebRTC offer/answer/ICE exchange for NAT traversal

- Persistent WebSocket with auto-reconnect (5s backoff)
- Authentication via secp256k1 challenge-response
- Message routing by session ID
- Periodic ping (30s) for keepalive

### 6. Configuration Store (`Config` / `f` class)
Backed by `electron-store` (JSON file in user data directory):

| Key | Default | Description |
|-----|---------|-------------|
| `device_name` | OS hostname | Display name |
| `download_path` | `~/Downloads/LANDrop` | Save location |
| `discoverable` | `true` | Announce on LAN |
| `auto_open_download_folder` | `true` | Open folder after receive |
| `listening_port` | `0` (auto) | TCP port |
| `trusted_devices` | `[]` | Auto-accept list |
| `language` | `auto` | i18n locale |

---

## Data Structures

### Device Identity
```typescript
interface DeviceInfo {
  name: string;
  type: 'windows' | 'macos' | 'linux';
}

interface DiscoveredDevice {
  deviceName: string;
  deviceType: string;
  address: string;      // Empty for WebRTC-only
  port: number;         // 0 for WebRTC-only
  publicKey: string;    // Base64 compressed secp256k1
  expirationTime: Date;
}
```

### Connection Object
```typescript
interface Connection {
  supportedMessageTypes: string[];
  deviceInfo: DeviceInfo;
  fileSendRequest: FileSendRequest;
  fileTransferredSize: number;
  fileTotalSize: number;
  state: ConnectionState;
  errorMessage: string;
  verifCode: string;           // 6-digit
  publicKeyBase64: string;
  fileTransferProgress: number; // 0-1
  isWebRTC: boolean;
}
```

### File Transfer Request
```typescript
interface FileSendRequest {
  files: FileInfo[];
  supportedCompressions: string[];  // ["none"]
  iosLivePhotos: string[];
}

interface FileInfo {
  filename: string;       // Relative path
  size: number;
  lastModified: number;   // Unix timestamp (seconds)
  permissions: string;    // Octal (e.g., "644")
}
```

---

## Network Protocol Summary

### UDP Discovery (Port 52637)
```
Packet: JSON(DiscoveryMessage)
DiscoveryMessage = {
  request: boolean,
  supported_versions: ["v2"],
  public_key: string,      // Base64 pk
  port: number,            // TCP port (0 = WebRTC only)
  device_info: DeviceInfo,
  discoverable: boolean
}
```

### TCP Connection (Encrypted)
```
1. Handshake (ECDHE + secp256k1 signatures)
2. Encrypted JSON messages (ChaCha20-Poly1305)
3. Length-prefixed frames (2-byte big-endian length)
```

### Application Protocol (over encrypted transport)
```
Message = { type: string, data: object }

Types:
- ack
- supported_message_types  (negotiation)
- device_info              (exchange names)
- file_send_request        (sender → receiver)
- file_send_request_reply  (receiver → sender)
- text_send                (text transfer)
```

### WebRTC Signaling (WSS)
```
Messages routed via signaling server:
- auth_challenge / auth_response / auth_result
- message_send / message_receive / message_error
  - webrtc_signaling: { offer, answer, ice }
- ping / pong
```

---

## IPC API (Main ↔ Renderer)

### Invoke (Async Request/Response)
| Method | Parameters | Returns |
|--------|------------|---------|
| `sendFiles` | files, ip?, port?, publicKey? | void |
| `sendText` | text, ip?, port?, publicKey? | void |
| `openFiles` | - | string[] |
| `openDirectories` | - | string[] |
| `parseFiles` | paths[] | FileInfo[] |
| `openDirectory` | - | string? |
| `getDeviceId` | - | string (base64 pk) |
| `getServerPort` | - | number |
| `fixFirewall` | - | void |
| `addDeviceViaIpAndPort` | ip, port | void |
| `addDeviceViaDeviceId` | deviceId | void |
| `logEvent` | event, data | void |
| `getDeviceName` | - | string |
| `getDownloadPath` | - | string |
| `getDiscoverable` | - | boolean |
| `getAutoOpenDownloadFolder` | - | boolean |
| `getListeningPort` | - | number |
| `getTrustedDevices` | - | TrustedDevice[] |
| `getTrustedDeviceByPublicKey` | pk | TrustedDevice? |
| `getTrustedDeviceAskTimes` | pk | number |
| `getLanguage` | - | string |
| `getOpenAtLogin` | - | boolean |

### Send (Fire-and-Forget)
| Event | Parameters |
|-------|------------|
| `replyFileSendRequest` | accept, connectionIndex |
| `openDownloadFolder` | - |
| `startCheckingForUpdates` | - |
| `quitAndInstallUpdates` | - |
| `setDeviceName` | name |
| `setDownloadPath` | path |
| `setDiscoverable` | boolean |
| `setAutoOpenDownloadFolder` | boolean |
| `setListeningPort` | port |
| `addTrustedDevice` | device |
| `editTrustedDevice` | index, device |
| `removeTrustedDeviceByIndex` | index |
| `removeTrustedDeviceByPublicKey` | pk |
| `incrementTrustedDeviceAskTimes` | pk |
| `setLanguage` | locale |
| `setOpenAtLogin` | boolean |

### Main → Renderer Events
| Event | Payload |
|-------|---------|
| `discovered-devices-updated` | DiscoveredDevice[] |
| `landrop-connections-updated` | Connection[] |
| `file-send-request-recved` | Connection, index |
| `file-receive-done` | Connection |
| `text-recved` | text, Connection |
| `update-downloaded` | - |
| `announcement` | string |
| `trusted-devices-updated` | TrustedDevicesConfig |

---

## Security Model

### Threat Model
- **Local network**: Passive eavesdropping, active MITM
- **Internet**: Signaling server compromise, relay attacks
- **Device**: Key extraction, config tampering

### Protections
| Layer | Mechanism |
|-------|-----------|
| Identity | secp256k1 keypair (encrypted at rest) |
| Session | X25519 ECDHE + ChaCha20-Poly1305 |
| Authentication | Mutual signature verification |
| Verification | 6-digit code (Blake2b of session keys) |
| Trust | TOFU + user-approved trusted devices |
| Signaling | WSS + challenge-response auth |
| Storage | OS keychain (safeStorage) for private keys |

### Verification Code
```
digest = Blake2b-128(kSc || kCs)  // 16 bytes
code = (digest[0..7] as u64 ^ digest[8..15] as u64) % 1,000,000
```
Both parties must verify matching 6-digit codes.

---

## Platform-Specific Behavior

| Feature | Windows | macOS | Linux |
|---------|---------|-------|-------|
| Tray icon | ✓ | ✓ | ✓ |
| Dock integration | - | ✓ (hide/show) | - |
| Firewall auto-config | ✓ (PowerShell) | - | - |
| Keychain | DPAPI | Keychain | Secret Service |
| Single instance | ✓ | ✓ | ✓ |
| Auto-start | ✓ | ✓ | ✓ |

---

## Dependencies (Runtime)

### Core
- `electron` - Framework
- `electron-store` - Config persistence
- `electron-updater` - Auto-updates
- `@electron-toolkit/utils` - Helpers

### Crypto
- `libsodium-wrappers` - X25519, ChaCha20-Poly1305, Blake2b
- `secp256k1` - Identity keys, signing

### Network
- `ws` - WebSocket (signaling)
- `@ca9io/electron-webrtc-relay` - WebRTC native binding

### UI
- `react`, `react-dom` - UI
- `@mui/material`, `@mui/icons-material` - Components
- `@radix-ui/*` - Primitives (dialog, select, toast, etc.)
- `lucide-react` - Icons
- `tailwindcss`, `tailwind-merge`, `tailwindcss-animate` - Styling
- `class-variance-authority`, `clsx` - Class utilities
- `i18next`, `react-i18next` - i18n

### Utilities
- `ajv` - JSON schema validation
- `semver` - Version comparison
- `conf` - (transitive)

---

## File Structure (Source)

```
landrop-v2-electron/
├── src/
│   ├── main/              # Main process (TypeScript)
│   │   ├── index.ts       # Entry point
│   │   ├── services/      # Discovery, Connection, Transfer, Crypto, etc.
│   │   ├── ipc/           # IPC handlers
│   │   └── utils/         # Helpers
│   ├── preload/           # Preload script
│   │   └── index.ts
│   └── renderer/          # React app
│       ├── src/
│       │   ├── components/
│       │   ├── pages/
│       │   ├── hooks/
│       │   ├── context/
│       │   ├── utils/
│       │   └── styles/
│       └── index.html
├── resources/             # Icons, images
├── package.json
└── build/                 # Electron builder config
```

---

## Build & Distribution

- **Bundler:** Vite (likely) + electron-builder
- **Output:** `out/main/index.js`, `out/preload/index.mjs`, `out/renderer/assets/*`
- **Packaging:** ASAR archive (`app.asar`) + unpacked native modules
- **Updates:** GitHub Releases via `electron-updater`
- **Code signing:** Required for production (not in analyzed build)

---

## Key Implementation Insights

1. **Single main process file** - All services in one compiled JS (~1895 lines)
2. **No TypeScript at runtime** - Source compiled to plain ES modules
3. **Event-driven architecture** - Heavy use of EventEmitter for state propagation
4. **Minimal IPC surface** - Preload exposes only necessary APIs
5. **WebRTC as fallback** - Direct TCP preferred, WebRTC for NAT traversal
6. **Verification codes mandatory** - No silent acceptance
7. **Trust-on-first-use** - Devices remembered after user approval
8. **Analytics optional** - Only in production, logged to console in dev

---

## Extension Points for Rust+GPUI

| Component | Replacement Strategy |
|-----------|---------------------|
| Main process | Single Rust binary (tokio + async) |
| Renderer | GPUI application (native UI) |
| Preload | Not needed (no sandbox bridge) |
| electron-store | `dirs` + `serde_json` / `sled` / `redb` |
| WebRTC | `webrtc` crate or `gstwebrtc` |
| libsodium | `libsodium-sys` / `chacha20poly1305` / `x25519-dalek` / `blake2` |
| secp256k1 | `secp256k1` / `k256` crate |
| electron-updater | Custom or `self_update` crate |
| System tray | `tray-icon` / `tauri` tray API |
| Auto-start | Platform-specific launch agents |
| Firewall | Platform APIs (netsh, pf, iptables/nftables) |

---

*Document generated from reverse engineering of LanDrop v2.7.2 Electron build*