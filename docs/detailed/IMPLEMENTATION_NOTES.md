# LanDrop Rust+GPUI Implementation Guide

> **ShareCraft audit amendment — 2026-12-17:** Historical illustrative guide, not a buildable implementation. Corrections below fix wire-critical pseudocode, but do not certify all snippets. In the actual ShareCraft repository `src/lib.rs` and its tests supersede these examples. Important: original file receive pseudocode is unsafe and MUST NOT be used; do not trust path joins, overwrite, blindly restore permissions or auto-accept. No mobile implementation in current scope; no vendor analytics. GPUI on FreeBSD requires native verification; other BSD GUI backends remain unresolved. Pin dependencies and commit Cargo.lock after CI. A genuine end-to-end compatibility run remains required.


## Project Overview

This document provides a comprehensive guide for reimplementing LanDrop in **Rust + GPUI** (Graphical Processing UI), based on the reverse-engineered architecture of LanDrop v2.7.2 (Electron/React).

### Target Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                      LanDrop-RS (Rust + GPUI)                    │
├─────────────────────────────────────────────────────────────────┤
│                                                                  │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐              │
│  │   GPUI App  │  │  Core Lib   │  │  Platform   │              │
│  │  (Frontend) │◄─│  (Business) │◄─│  Abstraction│              │
│  └─────────────┘  └─────────────┘  └─────────────┘              │
│        │                │                │                        │
│        ▼                ▼                ▼                        │
│  ┌─────────────────────────────────────────────────────────┐    │
│  │                    Tokio Runtime                          │    │
│  │  ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐    │    │
│  │  │ Discovery│ │ Transport│ │ Crypto   │ │ Config   │    │    │
│  │  │ Service  │ │ Manager  │ │ Engine   │ │ Store    │    │    │
│  │  └──────────┘ └──────────┘ └──────────┘ └──────────┘    │    │
│  └─────────────────────────────────────────────────────────┘    │
│                                                                  │
└─────────────────────────────────────────────────────────────────┘
```

---

## Crate Structure

### Recommended Workspace Layout

```
landrop-rs/
├── Cargo.toml                 # Workspace root
├── landrop-core/              # Core library (no GPUI)
│   ├── Cargo.toml
│   ├── src/
│   │   ├── lib.rs
│   │   ├── discovery.rs       # UDP discovery service
│   │   ├── transport.rs       # TCP/WebRTC transport
│   │   ├── crypto.rs          # Cryptographic operations
│   │   ├── protocol.rs        # Application protocol
│   │   ├── config.rs          # Configuration management
│   │   ├── signaling.rs       # WebRTC signaling client
│   │   ├── transfer.rs        # File transfer engine
│   │   ├── error.rs           # Error types
│   │   └── types.rs           # Shared data structures
├── landrop-gpui/              # GPUI frontend
│   ├── Cargo.toml
│   ├── src/
│   │   ├── main.rs
│   │   ├── app.rs
│   │   ├── windows/
│   │   │   ├── main_window.rs
│   │   │   ├── settings_window.rs
│   │   │   ├── transfer_window.rs
│   │   ├── components/
│   │   │   ├── device_list.rs
│   │   │   ├── connection_card.rs
│   │   │   ├── progress_bar.rs
│   │   │   ├── verification_dialog.rs
│   │   ├── state/
│   │   │   ├── app_state.rs
│   │   │   ├── discovery_state.rs
│   │   │   ├── transfer_state.rs
│   │   ├── platform/
│   │   │   ├── tray.rs
│   │   │   ├── notifications.rs
│   │   │   ├── file_picker.rs
├── landrop-platform/          # Platform abstractions
│   ├── Cargo.toml
│   ├── src/
│   │   ├── lib.rs
│   │   ├── keychain.rs        # OS keychain integration
│   │   ├── tray.rs            # System tray
│   │   ├── notifications.rs   # Desktop notifications
│   │   ├── autostart.rs       # Auto-start management
│   │   ├── firewall.rs        # Firewall configuration
│   │   ├── file_picker.rs     # Native file dialogs
│   │   └── single_instance.rs # Single instance enforcement
├── landrop-cli/               # Optional CLI for testing
│   ├── Cargo.toml
│   └── src/main.rs
└── build.rs                   # Build script for version embedding
```

---

## Cargo.toml (Workspace Root)

```toml
[workspace]
resolver = "2"
members = [
    "landrop-core",
    "landrop-gpui",
    "landrop-platform",
    "landrop-cli",
]

[workspace.dependencies]
# Async runtime
tokio = { version = "1.38", features = ["full", "tracing"] }

# Serialization
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
bincode = "1.3"

# Crypto
k256 = "0.13"                    # secp256k1 (pure Rust)
x25519-dalek = "2.0"             # X25519 (pure Rust)
chacha20poly1305 = "0.10"        # AEAD encryption
blake2 = "0.10"                  # Blake2b hashing
zeroize = "1.7"                  # Secure memory zeroing
secrecy = "0.10"                 # Secret types
rand = { version = "0.8", features = ["rng_core"] }
getrandom = "0.2"

# Network
socket2 = "0.5"                  # Low-level socket config
tokio-util = { version = "0.7", features = ["codec"] }

# WebRTC
webrtc = { version = "0.11", features = ["data-channel"] }
# OR: gstwebrtc = "0.21" (if using GStreamer)

# Signaling
tokio-tungstenite = { version = "0.21", features = ["native-tls", "rustls-tls"] }
rustls = { version = "0.23", features = ["dangerous_configuration", "std"] }
webpki-roots = "0.26"

# Config & Storage
dirs = "5.0"                     # Platform directories
keyring = "0.10"                 # OS keychain
toml = "0.8"                     # Config format
notify = "6.1"                   # Config file watching

# GPUI
gpui = { git = "https://github.com/zeke/gpui", branch = "main" }
# Note: GPUI is pre-1.0, track specific commit

# Utilities
uuid = { version = "1.7", features = ["v4", "serde"] }
thiserror = "1.0"
anyhow = "1.0"
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
clap = { version = "4.5", features = ["derive"] }  # For CLI

# Platform-specific
#[cfg(target_os = "windows")]
windows = { version = "0.59", features = [
    "Win32_Foundation",
    "Win32_UI_Shell",
    "Win32_System_Registry",
    "Win32_NetworkManagement_WinHttp",
    "Win32_Security_Cryptography",
] }

#[cfg(target_os = "macos")]
objc2 = { version = "0.6", features = ["foundation", "appkit", "security_framework"] }
objc2-foundation = "0.6"
objc2-app-kit = "0.6"

#[cfg(target_os = "linux")]
dbus = "0.10"
xdg = "0.6"
```

---

## Core Module: Crypto Engine (`landrop-core/src/crypto.rs`)

```rust
use chacha20poly1305::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    ChaCha20Poly1305, Key, Nonce,
};
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret as X25519StaticSecret};
use k256::{
    ecdsa::{SigningKey, VerifyingKey, signature::{Signer, Verifier}},
    elliptic_curve::sec1::ToEncodedPoint,
    PublicKey as Secp256k1PublicKey,
    SecretKey as Secp256k1SecretKey,
};
use blake2::{Blake2b, Blake2b512, digest::consts::{U16,U32}, Digest};
type Blake2b256 = Blake2b<U32>;
use k256::ecdsa::signature::hazmat::PrehashVerifier;
use secrecy::{Secret, ExposeSecret};
use zeroize::Zeroize;
use serde::{Serialize, Deserialize};
use std::sync::Arc;

/// Long-term identity key (secp256k1)
#[derive(Clone, Debug, Zeroize)]
#[zeroize(drop)]
pub struct IdentityKey {
    #[zeroize(skip)]
    pub verifying_key: VerifyingKey,
    signing_key: Secret<SigningKey>,
}

impl IdentityKey {
    /// Generate new identity keypair
    pub fn generate() -> Self {
        let signing_key = SigningKey::random(&mut OsRng);
        let verifying_key = *signing_key.verifying_key();
        Self {
            verifying_key,
            signing_key: Secret::new(signing_key),
        }
    }

    /// Load from raw private key bytes (32 bytes)
    pub fn from_bytes(bytes: &[u8; 32]) -> Result<Self, CryptoError> {
        let signing_key = SigningKey::from_bytes(bytes.into())
            .map_err(|_| CryptoError::InvalidKey)?;
        let verifying_key = *signing_key.verifying_key();
        Ok(Self {
            verifying_key,
            signing_key: Secret::new(signing_key),
        })
    }

    /// Get compressed public key (33 bytes: 0x02/0x03 + 32-byte X)
    pub fn public_key_compressed(&self) -> [u8; 33] {
        self.verifying_key
            .to_encoded_point(true)
            .as_bytes()
            .try_into()
            .expect("compressed secp256k1 key is 33 bytes")
    }

    /// Get public key as Base64 string
    pub fn public_key_base64(&self) -> String {
        base64::engine::general_purpose::STANDARD
            .encode(self.public_key_compressed())
    }

    /// Sign data with identity key (RFC 6979 deterministic)
    pub fn sign(&self, data: &[u8]) -> [u8; 64] {
        let hash = Blake2b256::digest(data);
        let (signature, _) = self.signing_key
            .expose_secret()
            .sign_prehash_recoverable(&hash)
            .expect("signing should not fail");
        signature.to_bytes()
    }

    /// Verify signature
    pub fn verify(pk: &VerifyingKey, data: &[u8], sig: &[u8; 64]) -> bool {
        let hash = Blake2b256::digest(data);
        let signature = k256::ecdsa::Signature::from_slice(sig)
            .map(|s| s.normalize_s().unwrap_or(s))
            .is_ok_and(|s| pk.verify_prehash(&hash, &s).is_ok());
        signature
    }
}

/// Ephemeral session keys (X25519 + ChaCha20-Poly1305)
#[derive(Clone, Debug, Zeroize)]
#[zeroize(drop)]
pub struct SessionKeys {
    pub k_sc: [u8; 32],  // Server -> Client (rx for client, tx for server)
    pub k_cs: [u8; 32],  // Client -> Server (tx for client, rx for server)
    #[zeroize(skip)]
    client: bool,
    rx_nonce: [u8; 12],  // 96-bit nonce for receiving
    tx_nonce: [u8; 12],  // 96-bit nonce for sending
}

impl SessionKeys {
    /// Create from X25519 key agreement (client side)
    pub fn client_keys(
        client_secret: &X25519StaticSecret,
        server_public: &X25519PublicKey,
    ) -> Result<Self, CryptoError> {
        let shared = client_secret.diffie_hellman(server_public);
        let client_public = X25519PublicKey::from(client_secret);
        let (rx, tx) = libsodium_kx(shared.as_bytes(), client_public.as_bytes(), server_public.as_bytes())?;
        Ok(Self {
            client: true,
            k_sc: rx,
            k_cs: tx,
            rx_nonce: [0; 12],
            tx_nonce: [0; 12],
        })
    }

    /// Create from X25519 key agreement (server side)
    pub fn server_keys(
        server_secret: &X25519StaticSecret,
        client_public: &X25519PublicKey,
    ) -> Result<Self, CryptoError> {
        let shared = server_secret.diffie_hellman(client_public);
        let server_public = X25519PublicKey::from(server_secret);
        let (sc, cs) = libsodium_kx(shared.as_bytes(), client_public.as_bytes(), server_public.as_bytes())?;
        Ok(Self {
            client: false,
            k_sc: sc,
            k_cs: cs,
            rx_nonce: [0; 12],
            tx_nonce: [0; 12],
        })
    }

    /// Encrypt a frame (with push bit)
    pub fn encrypt_frame(&mut self, plaintext: &[u8], is_last: bool) -> Vec<u8> {
        let cipher = ChaCha20Poly1305::new(Key::from_slice(if self.client { &self.k_cs } else { &self.k_sc }));
        let nonce = Nonce::from_slice(&self.tx_nonce);
        
        let mut frame = Vec::with_capacity(1 + plaintext.len());
        frame.push(if is_last { 0x01 } else { 0x00 });
        frame.extend_from_slice(plaintext);
        
        let ciphertext = cipher.encrypt(nonce, frame.as_ref())
            .expect("encryption should not fail");
        
        self.increment_tx_nonce();
        ciphertext
    }

    /// Decrypt a frame
    pub fn decrypt_frame(&mut self, ciphertext: &[u8]) -> Result<(Vec<u8>, bool), CryptoError> {
        let cipher = ChaCha20Poly1305::new(Key::from_slice(if self.client { &self.k_sc } else { &self.k_cs }));
        let nonce = Nonce::from_slice(&self.rx_nonce);
        
        let plaintext = cipher.decrypt(nonce, ciphertext)
            .map_err(|_| CryptoError::DecryptionFailed)?;
        
        self.increment_rx_nonce();
        
        if plaintext.is_empty() {
            return Err(CryptoError::EmptyFrame);
        }
        
        let push_bit = plaintext[0];
        let data = &plaintext[1..];
        let is_last = push_bit == 0x01;
        
        Ok((data.to_vec(), is_last))
    }

    fn increment_tx_nonce(&mut self) {
        // Little-endian increment
        for byte in &mut self.tx_nonce {
            *byte = byte.wrapping_add(1);
            if *byte != 0 { break; }
        }
    }

    fn increment_rx_nonce(&mut self) {
        for byte in &mut self.rx_nonce {
            *byte = byte.wrapping_add(1);
            if *byte != 0 { break; }
        }
    }

    /// Compute 6-digit verification code
    pub fn verification_code(&self) -> String {
        let mut hasher = Blake2b::<U16>::new();
        hasher.update(&self.k_sc);
        hasher.update(&self.k_cs);
        let digest = hasher.finalize();
        
        let t = u64::from_le_bytes(digest[0..8].try_into().unwrap());
        let s = u64::from_le_bytes(digest[8..16].try_into().unwrap());
        let code = (t ^ s) % 1_000_000;
        
        format!("{:06}", code)
    }
}

/// libsodium crypto_kx: role-ordered public keys, 64-byte digest split in half.
fn libsodium_kx(shared: &[u8; 32], client_pk: &[u8; 32], server_pk: &[u8; 32]) -> Result<([u8; 32], [u8; 32]), CryptoError> {
    if shared.iter().all(|b| *b == 0) { return Err(CryptoError::InvalidKey); }
    let mut h = Blake2b512::new();
    h.update(shared); h.update(client_pk); h.update(server_pk);
    let mut digest = h.finalize();
    let sc = digest[..32].try_into().unwrap();
    let cs = digest[32..].try_into().unwrap();
    digest.as_mut_slice().zeroize();
    Ok((sc, cs))
}

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("Invalid key format")]
    InvalidKey,
    #[error("Decryption failed (auth tag mismatch)")]
    DecryptionFailed,
    #[error("Empty frame received")]
    EmptyFrame,
    #[error("Signature verification failed")]
    SignatureFailed,
}
```

---

## Core Module: Discovery Service (`landrop-core/src/discovery.rs`)

```rust
use socket2::{Socket, Domain, Type, Protocol, SockAddr};
use std::net::{Ipv4Addr, IpAddr, SocketAddr, UdpSocket};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{interval, sleep};
use serde::{Serialize, Deserialize};
use crate::crypto::IdentityKey;
use crate::types::{DiscoveredDevice, DeviceInfo, DeviceType};

const DISCOVERY_MULTICAST_GROUP: Ipv4Addr = Ipv4Addr::new(239, 192, 52, 63);
const DISCOVERY_PORT: u16 = 52637;
const DISCOVERY_INTERVAL: Duration = Duration::from_secs(2);
const DEVICE_TTL: Duration = Duration::from_secs(20);

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct DiscoveryMessage {
    pub request: bool,
    pub supported_versions: Vec<String>,
    pub public_key: String,  // Base64
    pub port: u16,
    pub device_info: DeviceInfo,
    pub discoverable: bool,
}

pub struct DiscoveryService {
    socket: UdpSocket,
    multicast_group: Ipv4Addr,
    port: u16,
    our_public_key: String,
    our_device_info: DeviceInfo,
    our_port: u16,
    discoverable: bool,
    detect_mode: bool,
    devices: DashMap<String, DiscoveredDevice>,  // pk -> device
    update_tx: mpsc::Sender<Vec<DiscoveredDevice>>,
}

impl DiscoveryService {
    pub fn new(
        identity: &IdentityKey,
        device_info: DeviceInfo,
        listen_port: u16,
        discoverable: bool,
    ) -> Result<(Self, mpsc::Receiver<Vec<DiscoveredDevice>>), DiscoveryError> {
        let socket = UdpSocket::bind(format!("0.0.0.0:{}", DISCOVERY_PORT))?;
        socket.set_multicast_ttl_v4(32)?;
        socket.set_broadcast(true)?;
        socket.set_multicast_loop_v4(false)?;
        socket.set_nonblocking(true)?;
        
        // Join multicast group on all interfaces
        for iface in get_ipv4_interfaces()? {
            socket.join_multicast_v4(&DISCOVERY_MULTICAST_GROUP, &iface)?;
        }

        let (tx, rx) = mpsc::channel(32);

        Ok((
            Self {
                socket,
                multicast_group: DISCOVERY_MULTICAST_GROUP,
                port: DISCOVERY_PORT,
                our_public_key: identity.public_key_base64(),
                our_device_info: device_info,
                our_port: listen_port,
                discoverable,
                detect_mode: false,
                devices: DashMap::new(),
                update_tx: tx,
            },
            rx,
        ))
    }

    pub fn set_discoverable(&mut self, discoverable: bool) {
        self.discoverable = discoverable;
        if discoverable {
            self.send_announcement();
        }
    }

    pub fn set_detect_mode(&mut self, detect: bool) {
        self.detect_mode = detect;
        if detect {
            self.send_probe();
        }
    }

    pub fn set_port(&mut self, port: u16) {
        self.our_port = port;
        self.send_announcement();
    }

    pub async fn run(mut self) {
        let mut announcement_interval = interval(DISCOVERY_INTERVAL);
        let mut cleanup_interval = interval(Duration::from_secs(1));
        let mut buf = [0u8; 2048];

        loop {
            tokio::select! {
                _ = announcement_interval.tick() => {
                    self.join_multicast_groups();
                    self.send_announcement();
                    if self.detect_mode {
                        self.send_probe();
                    }
                }
                _ = cleanup_interval.tick() => {
                    self.cleanup_expired();
                }
                result = self.socket.recv_from(&mut buf) => {
                    if let Ok((len, src)) = result {
                        self.handle_packet(&buf[..len], src);
                    }
                }
            }
        }
    }

    fn send_announcement(&self) {
        let msg = DiscoveryMessage {
            request: false,
            supported_versions: vec!["v2".to_string()],
            public_key: self.our_public_key.clone(),
            port: self.our_port,
            device_info: self.our_device_info.clone(),
            discoverable: self.discoverable,
        };
        self.send_packet(&msg);
    }

    fn send_probe(&self) {
        let msg = DiscoveryMessage {
            request: true,
            supported_versions: vec!["v2".to_string()],
            public_key: self.our_public_key.clone(),
            port: self.our_port,
            device_info: self.our_device_info.clone(),
            discoverable: self.discoverable,
        };
        self.send_packet(&msg);
    }

    fn send_packet(&self, msg: &DiscoveryMessage) {
        let data = serde_json::to_vec(msg).unwrap();
        
        // Send to multicast group
        let _ = self.socket.send_to(&data, SocketAddr::new(
            IpAddr::V4(self.multicast_group), 
            self.port
        ));
        
        // Send to broadcast on each interface
        for (addr, broadcast) in get_ipv4_interfaces_with_broadcast() {
            let _ = self.socket.send_to(&data, SocketAddr::new(
                IpAddr::V4(broadcast), 
                self.port
            ));
            let _ = self.socket.send_to(&data, SocketAddr::new(
                IpAddr::V4(addr), 
                self.port
            ));
        }
    }

    fn handle_packet(&mut self, data: &[u8], src: SocketAddr) {
        // Ignore self
        if self.is_own_address(src.ip()) {
            return;
        }

        let msg: DiscoveryMessage = match serde_json::from_slice(data) {
            Ok(m) => m,
            Err(_) => return,
        };

        // Only process discoverable devices
        if !msg.discoverable {
            self.devices.remove(&msg.public_key);
            self.emit_update();
            return;
        }

        let device = DiscoveredDevice {
            device_name: msg.device_info.name,
            device_type: msg.device_info.r#type,
            address: src.ip().to_string(),
            port: msg.port,
            public_key: msg.public_key,
            expiration_time: std::time::SystemTime::now() + DEVICE_TTL,
        };

        self.devices.insert(device.public_key.clone(), device);
        self.emit_update();
    }

    fn is_own_address(&self, ip: IpAddr) -> bool {
        get_ipv4_interfaces()
            .unwrap_or_default()
            .contains(&ip.to_string().parse().unwrap_or(Ipv4Addr::UNSPECIFIED))
    }

    fn cleanup_expired(&mut self) {
        let now = std::time::SystemTime::now();
        let before = self.devices.len();
        
        self.devices.retain(|_, d| d.expiration_time > now);
        
        if before != self.devices.len() {
            self.emit_update();
        }
    }

    fn join_multicast_groups(&self) {
        for iface in get_ipv4_interfaces().unwrap_or_default() {
            let _ = self.socket.join_multicast_v4(&self.multicast_group, &iface);
        }
    }

    fn emit_update(&self) {
        let devices: Vec<_> = self.devices.iter().map(|d| d.value().clone()).collect();
        let _ = self.update_tx.try_send(devices);
    }
}

fn get_ipv4_interfaces() -> Result<Vec<Ipv4Addr>, DiscoveryError> {
    let mut addrs = Vec::new();
    for iface in netdev::get_interfaces() {
        if !iface.is_up() || iface.is_loopback() {
            continue;
        }
        for ip in iface.ipv4 {
            addrs.push(ip.addr);
        }
    }
    Ok(addrs)
}

fn get_ipv4_interfaces_with_broadcast() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let mut result = Vec::new();
    for iface in netdev::get_interfaces() {
        if !iface.is_up() || iface.is_loopback() {
            continue;
        }
        for ip in iface.ipv4 {
            let broadcast = ip.addr | !ip.netmask;
            result.push((ip.addr, broadcast));
        }
    }
    result
}

#[derive(Debug, thiserror::Error)]
pub enum DiscoveryError {
    #[error("Socket error: {0}")]
    Socket(#[from] std::io::Error),
    #[error("Interface error: {0}")]
    Interface(String),
}
```

---

## Core Module: Transport (`landrop-core/src/transport.rs`)

```rust
use tokio::net::{TcpListener, TcpStream};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use bytes::{BytesMut, BufMut};
use crate::crypto::{IdentityKey, SessionKeys, CryptoError};
use crate::protocol::{AppMessage, MessageType, FileSendRequest, FileMetadata};
use crate::types::ConnectionState;
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct TransportManager {
    identity: Arc<IdentityKey>,
    listener: Option<TcpListener>,
    port: u16,
    connections: Arc<Mutex<HashMap<String, Connection>>>, // pk -> connection
}

impl TransportManager {
    pub fn new(identity: Arc<IdentityKey>) -> Self {
        Self {
            identity,
            listener: None,
            port: 0,
            connections: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub async fn start_listener(&mut self, port: u16) -> Result<u16, TransportError> {
        let listener = TcpListener::bind(format!("0.0.0.0:{}", port)).await?;
        let actual_port = listener.local_addr()?.port();
        self.port = actual_port;
        self.listener = Some(listener);
        Ok(actual_port)
    }

    pub async fn accept_loop(&self, handler: ConnectionHandler) {
        let listener = self.listener.as_ref().unwrap();
        loop {
            match listener.accept().await {
                Ok((stream, addr)) => {
                    let identity = self.identity.clone();
                    let handler = handler.clone();
                    tokio::spawn(async move {
                        if let Err(e) = handle_incoming(stream, identity, handler).await {
                            tracing::warn!("Connection from {} failed: {}", addr, e);
                        }
                    });
                }
                Err(e) => tracing::error!("Accept error: {}", e),
            }
        }
    }

    pub async fn connect(
        &self,
        addr: SocketAddr,
        expected_pk: Option<String>,
    ) -> Result<Connection, TransportError> {
        let stream = TcpStream::connect(addr).await?;
        let conn = Connection::new_client(stream, self.identity.clone(), expected_pk).await?;
        Ok(conn)
    }
}

struct Connection {
    stream: TcpStream,
    session_keys: SessionKeys,
    peer_pk: String,
    is_client: bool,
    state: ConnectionState,
    read_buffer: BytesMut,
}

impl Connection {
    async fn new_client(
        mut stream: TcpStream,
        identity: Arc<IdentityKey>,
        expected_pk: Option<String>,
    ) -> Result<Self, TransportError> {
        // Generate ephemeral X25519 keypair
        let client_secret = X25519StaticSecret::random(&mut OsRng);
        let client_public = X25519PublicKey::from(&client_secret);

        // Build ClientHello
        let ecdhe_pk_b64 = base64::engine::general_purpose::STANDARD.encode(client_public.as_bytes());
        let sig = identity.sign(client_public.as_bytes());
        let sig_b64 = base64::engine::general_purpose::STANDARD.encode(sig);

        let client_hello = serde_json::json!({
            "supported_versions": ["v2"],
            "public_key": identity.public_key_base64(),
            "ecdhe": {
                "public_key": ecdhe_pk_b64,
                "sig": sig_b64
            }
        });

        // Send ClientHello
        send_json_frame(&mut stream, &client_hello).await?;

        // Receive ServerHello
        let server_hello: serde_json::Value = recv_json_frame(&mut stream).await?;
        
        // Verify server hello
        let server_pk_b64 = server_hello["public_key"].as_str().unwrap();
        if let Some(expected) = &expected_pk {
            if server_pk_b64 != expected {
                return Err(TransportError::PublicKeyMismatch);
            }
        }

        let server_ecdhe_pk_b64 = server_hello["ecdhe"]["public_key"].as_str().unwrap();
        let server_sig_b64 = server_hello["ecdhe"]["sig"].as_str().unwrap();
        
        let server_ecdhe_pk = base64::engine::general_purpose::STANDARD.decode(server_ecdhe_pk_b64)?;
        let server_sig = base64::engine::general_purpose::STANDARD.decode(server_sig_b64)?;
        
        // Verify signature
        let server_verifying_key = VerifyingKey::from_sec1_bytes(&base64::engine::general_purpose::STANDARD.decode(server_pk_b64)?)?;
        if !IdentityKey::verify(&server_verifying_key, &server_ecdhe_pk, &server_sig.try_into()?) {
            return Err(TransportError::SignatureVerificationFailed);
        }

        // Derive session keys
        let server_public = X25519PublicKey::from(<&[u8; 32]>::try_from(&server_ecdhe_pk[..])?);
        let session_keys = SessionKeys::client_keys(&client_secret, &server_public)?;

        Ok(Self {
            stream,
            session_keys,
            peer_pk: server_pk_b64.to_string(),
            is_client: true,
            state: ConnectionState::Idle,
            read_buffer: BytesMut::new(),
        })
    }

    // ... similar new_server() for listener side

    pub async fn send_message(&mut self, msg: &AppMessage) -> Result<(), TransportError> {
        let json = serde_json::to_vec(msg)?;
        self.send_encrypted(&json).await
    }

    pub async fn recv_message(&mut self) -> Result<Option<AppMessage>, TransportError> {
        loop {
            if let Some(msg) = self.try_parse_frame()? {
                return Ok(Some(msg));
            }
            if self.read_frame().await?.is_none() {
                return Ok(None);
            }
        }
    }

    async fn send_encrypted(&mut self, data: &[u8]) -> Result<(), TransportError> {
        const MAX_BLOCK: usize = 65518;
        let mut offset = 0;
        
        while offset < data.len() {
            let chunk = &data[offset..std::cmp::min(offset + MAX_BLOCK, data.len())];
            let is_last = offset + chunk.len() == data.len();
            
            let ciphertext = self.session_keys.encrypt_frame(chunk, is_last);
            send_frame(&mut self.stream, &ciphertext).await?;
            
            offset += chunk.len();
        }
        Ok(())
    }

    async fn read_frame(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        // Read length prefix (2 bytes big-endian)
        while self.read_buffer.len() < 2 {
            let n = self.stream.read_buf(&mut self.read_buffer).await?;
            if n == 0 { return Ok(None); }
        }
        
        let len = u16::from_be_bytes([self.read_buffer[0], self.read_buffer[1]]) as usize;
        
        // Read payload
        while self.read_buffer.len() < 2 + len {
            let n = self.stream.read_buf(&mut self.read_buffer).await?;
            if n == 0 { return Ok(None); }
        }
        
        let payload = self.read_buffer[2..2+len].to_vec();
        self.read_buffer.advance(2 + len);
        
        Ok(Some(payload))
    }

    fn try_parse_frame(&mut self) -> Result<Option<AppMessage>, TransportError> {
        if let Some(ciphertext) = self.read_frame().await? {
            let (plaintext, is_last) = self.session_keys.decrypt_frame(&ciphertext)?;
            // Accumulate until is_last
            // For simplicity, assuming single-frame messages here
            let msg: AppMessage = serde_json::from_slice(&plaintext)?;
            Ok(Some(msg))
        } else {
            Ok(None)
        }
    }
}

// Frame encoding helpers
async fn send_frame(stream: &mut TcpStream, data: &[u8]) -> Result<(), TransportError> {
    let len = data.len() as u16;
    let mut frame = Vec::with_capacity(2 + data.len());
    frame.extend_from_slice(&len.to_be_bytes());
    frame.extend_from_slice(data);
    stream.write_all(&frame).await?;
    Ok(())
}

async fn send_json_frame(stream: &mut TcpStream, value: &serde_json::Value) -> Result<(), TransportError> {
    let data = serde_json::to_vec(value)?;
    send_frame(stream, &data).await
}

async fn recv_json_frame(stream: &mut TcpStream) -> Result<serde_json::Value, TransportError> {
    let data = recv_frame(stream).await?;
    Ok(serde_json::from_slice(&data)?)
}

async fn recv_frame(stream: &mut TcpStream) -> Result<Vec<u8>, TransportError> {
    let mut len_buf = [0u8; 2];
    stream.read_exact(&mut len_buf).await?;
    let len = u16::from_be_bytes(len_buf) as usize;
    let mut payload = vec![0u8; len];
    stream.read_exact(&mut payload).await?;
    Ok(payload)
}

#[derive(Debug, thiserror::Error)]
pub enum TransportError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Crypto error: {0}")]
    Crypto(#[from] CryptoError),
    #[error("Base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
    #[error("Public key mismatch")]
    PublicKeyMismatch,
    #[error("Signature verification failed")]
    SignatureVerificationFailed,
    #[error("Connection closed")]
    ConnectionClosed,
}
```

---

## Core Module: File Transfer (`landrop-core/src/transfer.rs`)

```rust
use tokio::fs::File;
use tokio::io::{AsyncReadExt, AsyncWriteExt, AsyncSeekExt};
use tokio::sync::mpsc;
use std::path::{Path, PathBuf};
use std::time::Instant;
use crate::protocol::{AppMessage, FileSendRequest, FileMetadata, FileSendRequestReply};
use crate::transport::Connection;
use crate::types::{ConnectionState, TransferProgress};

pub struct TransferEngine {
    connection: Connection,
    state: ConnectionState,
    file_request: Option<FileSendRequest>,
    transferred: u64,
    total: u64,
    error: Option<String>,
    progress_tx: mpsc::Sender<TransferProgress>,
}

impl TransferEngine {
    pub fn new(connection: Connection, progress_tx: mpsc::Sender<TransferProgress>) -> Self {
        Self {
            connection,
            state: ConnectionState::Idle,
            file_request: None,
            transferred: 0,
            total: 0,
            error: None,
            progress_tx,
        }
    }

    pub async fn send_files(&mut self, files: Vec<FileInfo>) -> Result<(), TransferError> {
        // Build file metadata
        let mut metadata = Vec::new();
        let mut total_size = 0u64;
        
        for file in &files {
            let meta = tokio::fs::metadata(&file.path).await?;
            let file_meta = FileMetadata {
                filename: file.abstract_filename.clone(),
                size: meta.len(),
                last_modified: meta.modified()?
                    .duration_since(std::time::UNIX_EPOCH)?
                    .as_secs(),
                permissions: format!("{:o}", meta.permissions().mode() & 0o777),
            };
            total_size += meta.len();
            metadata.push(file_meta);
        }

        self.total = total_size;
        self.transferred = 0;
        self.state = ConnectionState::FileSendRequestSent;
        self.emit_progress();

        // Send file send request
        let request = FileSendRequest {
            files: metadata.clone(),
            supported_compressions: vec!["none".to_string()],
            ios_live_photos: vec![],
        };
        
        let msg = AppMessage::file_send_request(request.clone());
        self.connection.send_message(&msg).await?;
        self.file_request = Some(request);

        // Wait for reply
        let reply = self.wait_for_reply().await?;
        if !reply.accept {
            return Err(TransferError::Rejected);
        }

        self.state = ConnectionState::SendingFiles;
        self.emit_progress();

        let start = Instant::now();
        
        // Send each file
        for file in &files {
            let mut f = File::open(&file.path).await?;
            let mut buffer = vec![0u8; 65518];
            
            loop {
                let n = f.read(&mut buffer).await?;
                if n == 0 { break; }
                
                self.connection.send_encrypted(&buffer[..n]).await?;
                self.transferred += n as u64;
                self.emit_progress();
            }
        }

        let duration = start.elapsed().as_secs_f64();
        self.state = ConnectionState::FileTransferDone;
        self.emit_progress();
        
        // Log analytics
        log_transfer_end("send", duration, files.len() as u64, total_size);
        
        Ok(())
    }

    pub async fn handle_incoming(&mut self) -> Result<(), TransferError> {
        loop {
            let msg = self.connection.recv_message().await?
                .ok_or(TransferError::ConnectionClosed)?;
            
            match msg.type_name() {
                "file_send_request" => {
                    let request: FileSendRequest = msg.into_data()?;
                    self.handle_file_send_request(request).await?;
                }
                "file_send_request_reply" => {
                    let reply: FileSendRequestReply = msg.into_data()?;
                    self.handle_reply(reply).await?;
                }
                _ => {
                    // Send ACK for unknown
                    self.connection.send_message(&AppMessage::ack(false)).await?;
                }
            }
        }
    }

    async fn handle_file_send_request(&mut self, request: FileSendRequest) -> Result<(), TransferError> {
        self.file_request = Some(request.clone());
        self.total = request.files.iter().map(|f| f.size).sum();
        self.transferred = 0;
        self.state = ConnectionState::FileSendRequestRecved;
        self.emit_progress();

        // Check if trusted
        // ShareCraft default: a trusted identity is not permission to receive files.
        let trusted = false; // explicit opt-in auto-accept policy may be added later
        
        if trusted {
            self.reply(true).await?;
            self.receive_files().await?;
        } else {
            // Emit event for UI to prompt user
            self.emit_file_request_event();
            // Wait for user reply via reply_channel
            let accept = self.wait_for_user_reply().await?;
            self.reply(accept).await?;
            if accept {
                self.receive_files().await?;
            }
        }
        Ok(())
    }

    async fn receive_files(&mut self) -> Result<(), TransferError> {
        self.state = ConnectionState::ReceivingFiles;
        self.emit_progress();

        let download_path = get_download_path().await;
        let mut name_map = HashMap::new();
        let start = Instant::now();

        let request = self.file_request.as_ref().unwrap();
        
        for file_meta in &request.files {
            // SECURITY BLOCKER: implement verified no-follow exclusive staging and atomic no-clobber commit.
            // This historical example is not suitable for use with untrusted input.
            let dest_path = resolve_path(&download_path, &file_meta.filename, &mut name_map).await?;
            tokio::fs::create_dir_all(dest_path.parent().unwrap()).await?;
            
            let mut file = File::create(&dest_path).await?;
            let mut remaining = file_meta.size;
            
            while remaining > 0 {
                let chunk = self.connection.recv_encrypted().await?;
                if chunk.is_empty() || chunk.len() as u64 > remaining {
                    return Err(TransferError::ConnectionClosed);
                }
                file.write_all(&chunk).await?;
                remaining -= chunk.len() as u64;
                self.transferred += chunk.len() as u64;
                self.emit_progress();
            }
            
            // Preserve metadata
            file.flush().await?;
            let modified = std::time::UNIX_EPOCH + 
                std::time::Duration::from_secs(file_meta.last_modified);
            file.set_times(
                tokio::fs::FileTimes::new().set_modified(modified)
            ).await?;
            
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let perms = std::fs::Permissions::from_mode(
                    u32::from_str_radix(&file_meta.permissions, 8).unwrap_or(0o644)
                );
                tokio::fs::set_permissions(&dest_path, perms).await?;
            }
        }

        let duration = start.elapsed().as_secs_f64();
        self.state = ConnectionState::FileTransferDone;
        self.emit_progress();
        
        log_transfer_end("receive", duration, request.files.len() as u64, self.total);
        
        Ok(())
    }

    // ... helper methods for progress, replies, etc.
}

#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Transport error: {0}")]
    Transport(#[from] crate::transport::TransportError),
    #[error("Transfer rejected by peer")]
    Rejected,
    #[error("Connection closed unexpectedly")]
    ConnectionClosed,
    #[error("User cancelled")]
    Cancelled,
    #[error("Internal error: {0}")]
    Internal(String),
}
```

---

## GPUI Frontend Structure (`landrop-gpui/src/`)

### Main App (`app.rs`)

```rust
use gpui::{App, Application, Bounds, WindowOptions, WindowBackend};
use gpui::backend::Backend;
use landrop_core::{DiscoveryService, TransportManager, Config, IdentityKey};
use landrop_platform::{Tray, Notifications, AutoStart, SingleInstance};
use std::sync::Arc;
use tokio::sync::mpsc;

pub struct LanDropApp {
    config: Config,
    identity: Arc<IdentityKey>,
    discovery: DiscoveryService,
    transport: TransportManager,
    tray: Tray,
    notifications: Notifications,
    windows: Vec<gpui::WindowHandle<MainWindow>>,
}

impl LanDropApp {
    pub fn new(cx: &mut App) -> Self {
        // Load config
        let config = Config::load().unwrap_or_default();
        
        // Load or generate identity
        let identity = load_or_generate_identity(&config);
        
        // Initialize platform services
        let tray = Tray::new(&config).expect("Failed to create tray");
        let notifications = Notifications::new().expect("Failed to create notifications");
        
        // Single instance check
        SingleInstance::ensure().expect("Another instance is running");
        
        // Start core services
        let (discovery, device_rx) = DiscoveryService::new(
            &identity,
            config.device_info(),
            config.listening_port,
            config.discoverable,
        ).expect("Failed to create discovery");
        
        let transport = TransportManager::new(identity.clone());
        
        // Spawn discovery task
        cx.spawn(|cx| async move {
            discovery.run().await;
        });
        
        // Spawn transport listener
        cx.spawn(|cx| async move {
            transport.accept_loop(ConnectionHandler::new(cx)).await;
        });

        Self {
            config,
            identity,
            discovery,
            transport,
            tray,
            notifications,
            windows: Vec::new(),
        }
    }

    fn open_main_window(&mut self, cx: &mut App) {
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(Bounds::centered(None, (1072.0, 670.0))),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("LanDrop".to_string()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |cx| cx.new(|cx| MainWindow::new(cx)),
        ).expect("Failed to open main window");
        
        self.windows.push(window);
    }
}

impl Application for LanDropApp {
    fn on_startup(&mut self, cx: &mut App) {
        self.open_main_window(cx);
        
        // Handle tray events
        self.tray.on_click(move |cx| {
            if let Some(window) = self.windows.first() {
                window.focus(cx);
            }
        });
    }

    fn on_shutdown(&mut self, cx: &mut App) {
        self.config.save().ok();
    }
}
```

### Main Window (`windows/main_window.rs`)

```rust
use gpui::{div, px, rem, rgb, App, Context, Entity, FocusHandle, InteractiveElement, Render, Window, ParentElement, Styled, ElementId};
use landrop_core::types::{DiscoveredDevice, Connection, ConnectionState};
use std::sync::Arc;

pub struct MainWindow {
    focus_handle: FocusHandle,
    devices: Vec<DiscoveredDevice>,
    connections: Vec<Connection>,
    selected_tab: Tab,
    device_list: Entity<DeviceList>,
    transfer_list: Entity<TransferList>,
    settings: Entity<SettingsPanel>,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Devices,
    Transfers,
    Settings,
}

impl MainWindow {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let device_list = cx.new(|cx| DeviceList::new(cx));
        let transfer_list = cx.new(|cx| TransferList::new(cx));
        let settings = cx.new(|cx| SettingsPanel::new(cx));

        Self {
            focus_handle: cx.focus_handle(),
            devices: Vec::new(),
            connections: Vec::new(),
            selected_tab: Tab::Devices,
            device_list,
            transfer_list,
            settings,
        }
    }

    fn render_tab_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .border_b_1()
            .border_color(rgb(0x333333))
            .px_4()
            .py_2()
            .child(self.tab_button("Devices", Tab::Devices, cx))
            .child(self.tab_button("Transfers", Tab::Transfers, cx))
            .child(self.tab_button("Settings", Tab::Settings, cx))
    }

    fn tab_button(&self, label: &str, tab: Tab, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.selected_tab == tab;
        div()
            .px_3()
            .py_1()
            .rounded_md()
            .bg(if selected { rgb(0x1a1a2e) } else { rgb(0x0f0f1a) })
            .text_color(if selected { rgb(0x00d4aa) } else { rgb(0x888888) })
            .cursor_pointer()
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected_tab = tab;
                cx.notify();
            }))
    }
}

impl Render for MainWindow {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .bg(rgb(0x0a0a0f))
            .text_color(rgb(0xe0e0e0))
            .child(self.render_tab_bar(cx))
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .child(match self.selected_tab {
                        Tab::Devices => self.device_list.clone(),
                        Tab::Transfers => self.transfer_list.clone(),
                        Tab::Settings => self.settings.clone(),
                    })
            )
    }
}
```

### Device List Component (`components/device_list.rs`)

```rust
use gpui::{div, px, rem, rgb, App, Context, Entity, Render, ParentElement, Styled, InteractiveElement};
use landrop_core::types::DiscoveredDevice;
use std::sync::Arc;

pub struct DeviceList {
    devices: Vec<DiscoveredDevice>,
    selected: Option<String>,  // public_key
}

impl DeviceList {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            devices: Vec::new(),
            selected: None,
        }
    }

    pub fn update_devices(&mut self, devices: Vec<DiscoveredDevice>, cx: &mut Context<Self>) {
        self.devices = devices;
        cx.notify();
    }
}

impl Render for DeviceList {
    fn render(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .size_full()
            .p_4()
            .child(
                div()
                    .text_xl()
                    .font_bold()
                    .text_color(rgb(0x00d4aa))
                    .mb_4()
                    .child("Available Devices")
            )
            .child(
                div()
                    .flex_1()
                    .overflow_y_auto()
                    .child(
                        self.devices.iter().map(|device| self.render_device(device, cx))
                    )
            )
    }
}

impl DeviceList {
    fn render_device(&self, device: &DiscoveredDevice, cx: &mut Context<Self>) -> impl IntoElement {
        let is_selected = self.selected.as_ref() == Some(&device.public_key);
        let is_webrtc = device.address.is_empty() || device.port == 0;
        
        div()
            .flex()
            .items_center()
            .px_4()
            .py_3()
            .rounded_lg()
            .bg(if is_selected { rgb(0x1a1a3e) } else { rgb(0x111122) })
            .border_1()
            .border_color(if is_selected { rgb(0x00d4aa) } else { rgb(0x333333) })
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = Some(device.public_key.clone());
                cx.notify();
            }))
            .child(self.device_icon(&device.device_type))
            .child(
                div()
                    .flex_1()
                    .ml_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_medium()
                                    .text_color(rgb(0xffffff))
                                    .child(&device.device_name)
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x888888))
                                    .child(format!("({})", device.device_type))
                            )
                            .child(if is_webrtc {
                                div()
                                    .text_xs()
                                    .px_2()
                                    .py_0_5()
                                    .rounded()
                                    .bg(rgb(0x004433))
                                    .text_color(rgb(0x00d4aa))
                                    .child("WebRTC")
                            } else {
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x666666))
                                    .child(format!("{} : {}", device.address, device.port))
                            })
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x666666))
                            .child(&device.public_key[..16])
                            .child("...")
                    )
            )
            .child(
                div()
                    .ml_3()
                    .child(
                        gpui::Button::new("send-files")
                            .label("Send Files")
                            .on_click(cx.listener(move |_, _, _, cx| {
                                // Open file picker, then send
                            }))
                    )
            )
    }

    fn device_icon(&self, device_type: &str) -> impl IntoElement {
        let (icon, color) = match device_type {
            "windows" => ("🪟", rgb(0x0078d4)),
            "macos" => ("🍎", rgb(0x999999)),
            "linux" => ("🐧", rgb(0xfcc624)),
            _ => ("📱", rgb(0x888888)),
        };
        div()
            .w_10()
            .h_10()
            .flex()
            .items_center()
            .justify_center()
            .rounded_md()
            .bg(color / 3)
            .text_2xl()
            .child(icon)
    }
}
```

### Transfer Component (`components/transfer_card.rs`)

```rust
use gpui::{div, px, rem, rgb, App, Context, Render, ParentElement, Styled};
use landrop_core::types::{Connection, ConnectionState, FileMetadata};

pub struct TransferCard {
    connection: Connection,
}

impl TransferCard {
    pub fn new(connection: Connection) -> Self {
        Self { connection }
    }
}

impl Render for TransferCard {
    fn render(&mut self, _cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.connection.state;
        let progress = self.connection.file_transfer_progress;
        let verif_code = &self.connection.verif_code;
        
        let (state_color, state_label) = match state {
            ConnectionState::Idle => (rgb(0x666666), "Idle"),
            ConnectionState::FileSendRequestSent => (rgb(0xffaa00), "Waiting for acceptance"),
            ConnectionState::FileSendRequestRecved => (rgb(0xffaa00), "Incoming files"),
            ConnectionState::SendingFiles => (rgb(0x00d4aa), "Sending"),
            ConnectionState::ReceivingFiles => (rgb(0x00aaff), "Receiving"),
            ConnectionState::FileTransferDone => (rgb(0x00dd00), "Complete"),
            ConnectionState::FileTransferError => (rgb(0xff3333), "Error"),
        };

        div()
            .flex()
            .flex_col()
            .w_full()
            .p_4()
            .rounded_lg()
            .bg(rgb(0x111122))
            .border_1()
            .border_color(rgb(0x333333))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .child(
                                div()
                                    .font_medium()
                                    .text_color(rgb(0xffffff))
                                    .child(self.connection.device_info.as_ref()
                                        .map(|d| d.name.clone())
                                        .unwrap_or_else(|| "Unknown Device".to_string()))
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0x888888))
                                    .child(&self.connection.public_key_base64[..16])
                                    .child("...")
                            )
                    )
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(state_color / 3)
                            .text_color(state_color)
                            .text_sm()
                            .font_medium()
                            .child(state_label)
                    )
            )
            .child(
                div()
                    .mt_3()
                    .child(
                        div()
                            .h_2()
                            .rounded_full()
                            .bg(rgb(0x222233))
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(state_color)
                                    .w_pct((progress * 100.0) as i32)
                            )
                    )
            )
            .child(
                div()
                    .mt_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x888888))
                            .child(format!(
                                "{} / {}",
                                format_bytes(self.connection.file_transferred_size),
                                format_bytes(self.connection.file_total_size)
                            ))
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x888888))
                                    .child("Verify:")
                            )
                            .child(
                                div()
                                    .font_mono()
                                    .text_lg()
                                    .text_color(rgb(0x00d4aa))
                                    .tracking_wider()
                                    .child(format!("{} {}", &verif_code[..3], &verif_code[3..]))
                            )
                    )
            )
            .child(
                div()
                    .mt_3()
                    .flex()
                    .gap_2()
                    .child(if matches!(state, ConnectionState::FileSendRequestRecved) {
                        Some(self.action_button("Accept", rgb(0x00dd00), |_| {}))
                    } else { None })
                    .child(if matches!(state, ConnectionState::FileSendRequestRecved) {
                        Some(self.action_button("Reject", rgb(0xff3333), |_| {}))
                    } else { None })
                    .child(if matches!(state, ConnectionState::FileTransferDone) {
                        Some(self.action_button("Open Folder", rgb(0x00d4aa), |_| {}))
                    } else { None })
            )
    }

    fn action_button(&self, label: &str, color: gpui::Hsla, on_click: impl FnOnce() + 'static) -> impl IntoElement {
        gpui::Button::new(label.to_lowercase().replace(' ', "-"))
            .label(label)
            .style(move |s| s
                .px_4()
                .py_2()
                .rounded_md()
                .bg(color / 3)
                .text_color(color)
                .border_1()
                .border_color(color)
            )
    }
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    format!("{:.1} {}", size, UNITS[unit])
}
```

---

## Platform Abstraction Layer (`landrop-platform/src/`)

### Keychain (`keychain.rs`)

```rust
use keyring::Entry;
use secrecy::{Secret, ExposeSecret};
use std::sync::OnceLock;

const SERVICE_NAME: &str = "LanDrop";
const IDENTITY_KEY_ACCOUNT: &str = "secp256k1_identity";

static KEYCHAIN: OnceLock<Entry> = OnceLock::new();

fn get_entry() -> &'static Entry {
    KEYCHAIN.get_or_init(|| Entry::new(SERVICE_NAME, IDENTITY_KEY_ACCOUNT).unwrap())
}

pub fn store_identity_key(key: &Secret<[u8; 32]>) -> Result<(), KeychainError> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(key.expose_secret());
    get_entry().set_password(&encoded)?;
    Ok(())
}

pub fn load_identity_key() -> Result<Option<Secret<[u8; 32]>>, KeychainError> {
    match get_entry().get_password() {
        Ok(encoded) => {
            let bytes = base64::engine::general_purpose::STANDARD.decode(encoded)?;
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            Ok(Some(Secret::new(key)))
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(KeychainError::Keyring(e)),
    }
}

pub fn delete_identity_key() -> Result<(), KeychainError> {
    get_entry().delete_password()?;
    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum KeychainError {
    #[error("Keyring error: {0}")]
    Keyring(#[from] keyring::Error),
    #[error("Base64 decode error: {0}")]
    Base64(#[from] base64::DecodeError),
}
```

### System Tray (`tray.rs`)

```rust
use tray_icon::{TrayIconBuilder, MenuBuilder, MenuItemBuilder, Icon};
use std::sync::mpsc;
use std::thread;

pub struct Tray {
    _icon: TrayIcon,
    tx: mpsc::Sender<TrayEvent>,
}

#[derive(Clone, Debug)]
pub enum TrayEvent {
    ShowWindow,
    SendFiles,
    SendText,
    OpenDownloadFolder,
    Settings,
    About,
    Quit,
}

impl Tray {
    pub fn new(config: &Config) -> Result<Self, TrayError> {
        let (tx, rx) = mpsc::channel();
        
        let icon = load_tray_icon()?;
        
        let menu = MenuBuilder::new()
            .item(&MenuItemBuilder::new()
                .text(&format!("LanDrop v{}", env!("CARGO_PKG_VERSION")))
                .enabled(false)
                .build())
            .separator()
            .item(&MenuItemBuilder::new()
                .text("Send Files...")
                .id("send-files")
                .build())
            .item(&MenuItemBuilder::new()
                .text("Send Text...")
                .id("send-text")
                .build())
            .item(&MenuItemBuilder::new()
                .text("Open Download Folder")
                .id("open-downloads")
                .build())
            .separator()
            .item(&MenuItemBuilder::new()
                .text("Settings...")
                .id("settings")
                .build())
            .separator()
            .item(&MenuItemBuilder::new()
                .text("About...")
                .id("about")
                .build())
            .item(&MenuItemBuilder::new()
                .text("Exit")
                .id("quit")
                .build())
            .build();

        let tray = TrayIconBuilder::new()
            .icon(icon)
            .menu(Box::new(menu))
            .on_event(move |event| {
                if let tray_icon::Event::MenuItemClick(id) = event {
                    let event = match id.0.as_str() {
                        "send-files" => TrayEvent::SendFiles,
                        "send-text" => TrayEvent::SendText,
                        "open-downloads" => TrayEvent::OpenDownloadFolder,
                        "settings" => TrayEvent::Settings,
                        "about" => TrayEvent::About,
                        "quit" => TrayEvent::Quit,
                        _ => return,
                    };
                    let _ = tx.send(event);
                }
            })
            .build()?;

        // Handle events in background thread
        thread::spawn(move || {
            while let Ok(event) = rx.recv() {
                handle_tray_event(event);
            }
        });

        Ok(Self { _icon: tray, tx })
    }

    pub fn on_click<F>(&self, f: F) 
    where F: FnOnce() + Send + 'static {
        // TrayIcon doesn't expose click event directly in all backends
        // Platform-specific handling needed
    }
}

fn load_tray_icon() -> Result<Icon, TrayError> {
    // Load platform-specific icon
    #[cfg(target_os = "windows")]
    let icon_data = include_bytes!("../resources/icon/icon.ico");
    #[cfg(target_os = "macos")]
    let icon_data = include_bytes!("../resources/icon/macosTrayIconTemplate@2x.png");
    #[cfg(target_os = "linux")]
    let icon_data = include_bytes!("../resources/icon/icon.png");
    
    let (width, height) = {
        let img = image::load_from_memory(icon_data)?;
        (img.width(), img.height())
    };
    let rgba = image::load_from_memory(icon_data)?.to_rgba8();
    
    Ok(Icon::from_rgba(rgba.into_raw(), width, height)?)
}

#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    #[error("Tray icon error: {0}")]
    TrayIcon(#[from] tray_icon::Error),
    #[error("Image error: {0}")]
    Image(#[from] image::ImageError),
}
```

---

## Configuration (`landrop-core/src/config.rs`)

```rust
use serde::{Serialize, Deserialize};
use std::path::PathBuf;
use dirs::config_dir;
use tokio::fs;
use crate::crypto::IdentityKey;
use crate::types::DeviceType;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Config {
    pub device_name: String,
    pub download_path: PathBuf,
    pub discoverable: bool,
    pub auto_open_download_folder: bool,
    pub listening_port: u16,
    pub trusted_devices: TrustedDevicesConfig,
    pub language: String,
    pub open_at_login: bool,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct TrustedDevicesConfig {
    pub devices: Vec<TrustedDevice>,
    pub ask_times: std::collections::HashMap<String, u32>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct TrustedDevice {
    pub name: String,
    pub public_key: String,
}

impl Config {
    pub fn load() -> Result<Self, ConfigError> {
        let path = config_path()?;
        if !path.exists() {
            return Ok(Self::default());
        }
        let content = fs::read_to_string(&path).await?;
        let config: Config = toml::from_str(&content)?;
        Ok(config)
    }

    pub async fn save(&self) -> Result<(), ConfigError> {
        let path = config_path()?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).await?;
        }
        let content = toml::to_string_pretty(self)?;
        fs::write(path, content).await?;
        Ok(())
    }

    fn default() -> Self {
        let download_dir = dirs::download_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("LanDrop");
        
        Self {
            device_name: hostname::get()
                .ok()
                .and_then(|h| h.to_str().map(String::from))
                .unwrap_or_else(|| "LanDrop".to_string()),
            download_path: download_dir,
            discoverable: true,
            auto_open_download_folder: true,
            listening_port: 0,
            trusted_devices: TrustedDevicesConfig::default(),
            language: "auto".to_string(),
            open_at_login: false,
        }
    }

    pub fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            name: self.device_name.clone(),
            r#type: current_platform_type(),
        }
    }
}

fn config_path() -> Result<PathBuf, ConfigError> {
    let mut path = config_dir().ok_or(ConfigError::NoConfigDir)?;
    path.push("landrop");
    path.push("config.toml");
    Ok(path)
}

fn current_platform_type() -> DeviceType {
    #[cfg(target_os = "windows")] { DeviceType::Windows }
    #[cfg(target_os = "macos")] { DeviceType::MacOS }
    #[cfg(target_os = "linux")] { DeviceType::Linux }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))] 
    { DeviceType::Unknown }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TOML error: {0}")]
    Toml(#[from] toml::ser::Error),
    #[error("No config directory found")]
    NoConfigDir,
}
```

---

## Build & Release

### Build Script (`build.rs`)

```rust
use std::env;
use std::path::PathBuf;

fn main() {
    // Embed version from Cargo.toml
    let version = env::var("CARGO_PKG_VERSION").unwrap();
    println!("cargo:rustc-env=LANDROP_VERSION={}", version);
    
    // Platform-specific resources
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("resources/icon/icon.ico");
        res.set("FileDescription", "LanDrop - LAN File Transfer");
        res.set("ProductName", "LanDrop");
        res.compile().unwrap();
    }
    
    #[cfg(target_os = "macos")]
    {
        // Icons handled by bundle
    }
    
    // Copy resources to output
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let resources = PathBuf::from("resources");
    if resources.exists() {
        copy_dir_all(&resources, &out_dir.join("resources")).unwrap();
    }
}

fn copy_dir_all(src: &PathBuf, dst: &PathBuf) -> std::io::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_all(&src_path, &dst_path)?;
        } else {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}
```

### Release Workflow (`.github/workflows/release.yml`)

```yaml
name: Release

on:
  push:
    tags:
      - 'v*'

jobs:
  build:
    strategy:
      matrix:
        include:
          - os: windows-latest
            target: x86_64-pc-windows-msvc
            artifact: landrop-windows.exe
          - os: macos-latest
            target: x86_64-apple-darwin
            artifact: landrop-macos
          - os: ubuntu-latest
            target: x86_64-unknown-linux-gnu
            artifact: landrop-linux

    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      
      - name: Install Rust
        uses: dtolnay/rust-toolchain@stable
        with:
          targets: ${{ matrix.target }}
      
      - name: Install dependencies
        run: |
          # Platform-specific deps
          # Windows: none extra
          # macOS: xcode-select --install
          # Linux: sudo apt-get install -y libwebkit2gtk-4.1-dev libgtk-4-dev libayatana-appindicator3-dev
      
      - name: Build
        run: cargo build --release --target ${{ matrix.target }}
      
      - name: Package
        run: |
          # Create release archives
          # Windows: .exe + resources
          # macOS: .app bundle
          # Linux: AppImage or tar.gz
      
      - name: Upload artifacts
        uses: actions/upload-artifact@v4
        with:
          name: ${{ matrix.artifact }}
          path: target/${{ matrix.target }}/release/landrop*

  release:
    needs: build
    runs-on: ubuntu-latest
    steps:
      - name: Download artifacts
        uses: actions/download-artifact@v4
      
      - name: Create Release
        uses: softprops/action-gh-release@v1
        with:
          files: |
            landrop-windows.exe
            landrop-macos
            landrop-linux
```

---

## Development Workflow

### 1. Initial Setup

```bash
# Create workspace
cargo new landrop-rs --workspace
cd landrop-rs

# Add crates
cargo new landrop-core --lib
cargo new landrop-gpui --bin
cargo new landrop-platform --lib
cargo new landrop-cli --bin

# Add dependencies to each Cargo.toml
```

### 2. Implement Core First

```bash
# In landrop-core
cargo test --lib

# Implement in order:
# 1. crypto.rs (unit test with known vectors)
# 2. types.rs (serialization tests)
# 3. discovery.rs (integration test with two processes)
# 4. transport.rs (handshake test)
# 5. protocol.rs (message round-trip)
# 6. transfer.rs (file transfer test)
```

### 3. Platform Layer

```bash
# In landrop-platform
# Test keychain on each platform
# Test tray icon
# Test notifications
# Test file picker
```

### 4. GPUI Frontend

```bash
# In landrop-gpui
# Start with simple window
# Add device list
# Add transfer UI
# Add settings
# Polish styling
```

### 5. Integration

```bash
# Connect all pieces
# Test end-to-end with Electron LanDrop
# Verify verification codes match
# Test WebRTC fallback
```

---

## Testing Strategy

### Unit Tests (Core)

```rust
#[cfg(test)]
mod tests {
    use super::*;
    
    #[test]
    fn test_identity_key_generation() {
        let key = IdentityKey::generate();
        let pk = key.public_key_compressed();
        assert_eq!(pk.len(), 33);
        assert!(matches!(pk[0], 0x02 | 0x03));
    }
    
    #[test]
    fn test_session_key_derivation() {
        let client_secret = X25519StaticSecret::random(&mut OsRng);
        let server_secret = X25519StaticSecret::random(&mut OsRng);
        
        let client_keys = SessionKeys::client_keys(&client_secret, &X25519PublicKey::from(&server_secret));
        let server_keys = SessionKeys::server_keys(&server_secret, &X25519PublicKey::from(&client_secret));
        
        assert_eq!(client_keys.k_sc, server_keys.k_sc);
        assert_eq!(client_keys.k_cs, server_keys.k_cs);
        assert_eq!(client_keys.verification_code(), server_keys.verification_code());
    }
    
    #[test]
    fn test_encryption_roundtrip() {
        let mut keys = SessionKeys::generate_test();
        let plaintext = b"Hello, World!";
        
        let ciphertext = keys.encrypt_frame(plaintext, true);
        let (decrypted, is_last) = keys.decrypt_frame(&ciphertext).unwrap();
        
        assert_eq!(decrypted, plaintext);
        assert!(is_last);
    }
}
```

### Integration Tests

```rust
#[tokio::test]
async fn test_discovery() {
    let key1 = IdentityKey::generate();
    let key2 = IdentityKey::generate();
    
    let (disc1, mut rx1) = DiscoveryService::new(&key1, device_info(), 0, true).unwrap();
    let (disc2, mut rx2) = DiscoveryService::new(&key2, device_info(), 0, true).unwrap();
    
    tokio::spawn(disc1.run());
    tokio::spawn(disc2.run());
    
    // Wait for discovery
    let devices1 = rx1.recv().await.unwrap();
    let devices2 = rx2.recv().await.unwrap();
    
    assert!(devices1.iter().any(|d| d.public_key == key2.public_key_base64()));
    assert!(devices2.iter().any(|d| d.public_key == key1.public_key_base64()));
}
```

---

## Migration Checklist from Electron

- [ ] **Crypto**: Identity keys, session keys, verification codes ✅
- [ ] **Discovery**: UDP multicast/broadcast, 2s interval ✅
- [ ] **TCP Transport**: Handshake, encryption, framing ✅
- [ ] **Application Protocol**: 6 message types, state machine ✅
- [ ] **File Transfer**: Metadata, progress, resume (not supported) ✅
- [ ] **WebRTC**: Signaling, DataChannel, same encryption ⏳
- [ ] **Signaling Client**: WSS, auth, routing ⏳
- [ ] **Config**: electron-store → TOML + keychain ✅
- [ ] **Tray**: System tray with menu ✅
- [ ] **Notifications**: Desktop notifications ⏳
- [ ] **Auto-start**: Platform-specific ✅
- [ ] **Firewall**: Windows netsh ⏳
- [ ] **Single Instance**: Mutex/lock file ✅
- [ ] **Updates**: electron-updater → self_update or custom ⏳
- [ ] **Analytics**: Optional, same events ⏳
- [ ] **i18n**: fluent-rs or similar ⏳
- [ ] **GPUI UI**: Device list, transfers, settings ⏳

---

## Resources

### Reference Implementations
- **Electron LanDrop**: `C:\Users\Bagher\AppData\Local\Programs\landrop-v2-electron\resources\app.asar` (extracted)
- **GPUI Examples**: https://github.com/zeke/gpui/tree/main/examples
- **WebRTC Rust**: https://github.com/webrtc-rs/webrtc

### Key Specifications
- **Protocol**: See `PROTOCOL.md`
- **API**: See `API.md`
- **Security**: See `SECURITY.md`
- **Architecture**: See `ARCHITECTURE.md`

### Useful Crates
| Purpose | Crate |
|---------|-------|
| GPUI | `gpui` (git) |
| secp256k1 | `k256` or `secp256k1` |
| X25519 | `x25519-dalek` |
| ChaCha20-Poly1305 | `chacha20poly1305` |
| Blake2b | `blake2` |
| Keychain | `keyring` |
| System Tray | `tray-icon` |
| Notifications | `notify-rust` |
| File Picker | `rfd` (Rust File Dialog) |
| Single Instance | `single-instance` |
| Auto-start | `autolaunch` |
| Self-update | `self_update` |

---

## Estimated Effort

| Component | Effort | Priority |
|-----------|--------|----------|
| Crypto engine | 2 weeks | Critical |
| Discovery service | 1 week | Critical |
| TCP transport | 2 weeks | Critical |
| Application protocol | 1 week | Critical |
| File transfer engine | 2 weeks | Critical |
| WebRTC signaling | 3 weeks | High |
| WebRTC DataChannel | 2 weeks | High |
| Config/Keychain | 1 week | High |
| Platform abstractions | 2 weeks | High |
| GPUI Device List | 2 weeks | High |
| GPUI Transfer UI | 2 weeks | High |
| GPUI Settings | 1 week | Medium |
| System tray | 1 week | High |
| Notifications | 1 week | Medium |
| Auto-update | 1 week | Medium |
| i18n | 1 week | Low |
| **Total** | **~26 weeks** | |

---

*Implementation Guide v1.0 - For LanDrop Rust+GPUI Rewrite*