# LanDrop Extra Features (Backward Compatible)

> **ShareCraft audit amendment — 2026-12-17:** The original already supports custom device names via config and IPC; avatar/profile expansion is new. New application message types are not automatically compatible: use bilateral capability negotiation, authenticated exchange, bounded image decode and no extra messages to legacy peers. Mobile/UniFFI sections are retained for future reference only and are not approved current work. Desktop first, including BSD. Doctor must distinguish local socket checks from peer reachability, include a redacted log export and not modify firewall or platform settings automatically.


This document describes additional features for the Rust+GPUI rewrite that **do not break protocol compatibility** with existing LanDrop v2.7.2 clients. All features are additive and optional.

---

## 1. Custom Device Name with Avatar Support

### Current Behavior (LanDrop v2.7.2)
- Device name defaults to OS hostname
- No avatar/image support
- Stored in config: `device_name`

### Enhanced Behavior

```rust
// landrop-core/src/types.rs
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct DeviceProfile {
    pub name: String,                    // User-customizable (default: hostname)
    pub avatar: Option<Avatar>,          // NEW: User account image or custom
    pub device_type: DeviceType,
    pub public_key: String,              // Base64 compressed secp256k1
    pub platform_info: PlatformInfo,     // NEW: OS version, architecture
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Avatar {
    pub data: Vec<u8>,                   // PNG/JPEG bytes (max 256KB)
    pub mime_type: String,               // "image/png", "image/jpeg"
    pub source: AvatarSource,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum AvatarSource {
    SystemAccount,        // Pulled from OS user account
    CustomUpload,         // User selected file
    Gravatar,             // Hash of email (optional)
    Generated,            // Procedural (identicon)
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct PlatformInfo {
    pub os: String,          // "Windows 11", "macOS 14.2", "Ubuntu 24.04"
    pub arch: String,        // "x86_64", "aarch64"
    pub version: String,     // Kernel/OS version
    pub gui_framework: String, // "GPUI", "Electron", "Qt", etc.
}
```

### Discovery Protocol Extension (Backward Compatible)

```json
// Extended discovery message - OLD clients ignore unknown fields
{
  "request": false,
  "supported_versions": ["v2"],
  "public_key": "BASE64_PK",
  "port": 52638,
  "device_info": {
    "name": "John's Laptop",
    "type": "windows"
  },
  "discoverable": true,
  "profile": {                    // NEW: Optional extended profile
    "avatar_hash": "sha256_hex",  // Hash for change detection
    "platform_info": { ... }
  }
}
```

### Avatar Transfer Protocol (New Message Type)

```json
// Sent after device_info exchange, before file transfer
{
  "type": "avatar_request",
  "data": {
    "requested_hash": "sha256_hex_or_null_for_latest"
  }
}

{
  "type": "avatar_response",
  "data": {
    "mime_type": "image/png",
    "data_base64": "...",        // Base64 encoded (max ~340KB for 256KB binary)
    "hash": "sha256_hex"
  }
}
```

**Compatibility:** Old clients don't send/handle these messages → no avatar shown, but file transfer works normally.

### Implementation

```rust
// landrop-platform/src/avatar.rs
use image::{ImageFormat, DynamicImage};
use std::path::PathBuf;

pub struct AvatarManager {
    cache_dir: PathBuf,
    max_size: usize,  // 256 * 1024
    max_dimensions: (u32, u32),  // (256, 256)
}

impl AvatarManager {
    pub fn from_system_account() -> Result<Option<Avatar>, AvatarError> {
        #[cfg(target_os = "windows")]
        return Self::from_windows_account();
        
        #[cfg(target_os = "macos")]
        return Self::from_macos_account();
        
        #[cfg(target_os = "linux")]
        return Self::from_linux_account();
        
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        return Ok(None);
    }

    #[cfg(target_os = "windows")]
    fn from_windows_account() -> Result<Option<Avatar>, AvatarError> {
        // Use Windows API: GetUserAccountPicturePath or SHGetFolderPath
        // Fallback: C:\Users\{user}\AppData\Roaming\Microsoft\Windows\AccountPictures
    }

    #[cfg(target_os = "macos")]
    fn from_macos_account() -> Result<Option<Avatar>, AvatarError> {
        // Use NSUserAccountPicture or ~/Library/Containers/com.apple.ImageKit.RecentPictures
        // Or: dscl . read /Users/{user} JPEGPhoto
    }

    #[cfg(target_os = "linux")]
    fn from_linux_account() -> Result<Option<Avatar>, AvatarError> {
        // Check: ~/.face, ~/.face.icon, /var/lib/AccountsService/icons/{user}
        // GNOME: gsettings get org.gnome.desktop.interface user-logo
        // KDE: ~/.config/face.icon
    }

    pub fn process_upload(&self, data: &[u8], mime: &str) -> Result<Avatar, AvatarError> {
        let img = image::load_from_memory(data)?;
        let img = Self::resize_and_crop(img, self.max_dimensions)?;
        let mut output = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut output), ImageFormat::Png)?;
        
        if output.len() > self.max_size {
            // Re-encode with lower quality
        }
        
        let hash = sha256::digest(&output);
        Ok(Avatar {
            data: output,
            mime_type: "image/png".to_string(),
            source: AvatarSource::CustomUpload,
        })
    }

    fn resize_and_crop(img: DynamicImage, (w, h): (u32, u32)) -> Result<DynamicImage, AvatarError> {
        // Crop to square from center, then resize
        let (ow, oh) = img.dimensions();
        let size = ow.min(oh);
        let x = (ow - size) / 2;
        let y = (oh - size) / 2;
        let cropped = img.crop_imm(x, y, size, size);
        Ok(cropped.resize_exact(w, h, image::imageops::FilterType::Lanczos3))
    }
}
```

---

## 2. System Integration

### macOS: Share Extension

**Target:** Appear in macOS Share Sheet (NSExtensionContext)

```
┌─────────────────────────────────────────────────────────────┐
│  Share Sheet                                                │
│  ┌─────────────────────────────────────────────────────┐   │
│  │ [Messages] [Mail] [AirDrop] [Notes] [LanDrop 📤]   │   │
│  └─────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────┘
```

**Implementation:** `landrop-macos-share/` (separate bundle target)

```swift
// ShareViewController.swift
import Cocoa
import UniformTypeIdentifiers

class ShareViewController: NSViewController {
    let lanDropCLI = "/Applications/LanDrop.app/Contents/MacOS/landrop-cli"
    
    override func viewDidLoad() {
        super.viewDidLoad()
        
        guard let items = extensionContext?.inputItems as? [NSExtensionItem] else { return }
        
        for item in items {
            if let attachments = item.attachments {
                for provider in attachments {
                    // Handle file URLs
                    if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
                        provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier) { url, _ in
                            if let fileURL = url as? URL {
                                self.sendViaLanDrop([fileURL.path])
                            }
                        }
                    }
                    // Handle text
                    if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) {
                        provider.loadItem(forTypeIdentifier: UTType.plainText.identifier) { text, _ in
                            if let str = text as? String {
                                self.sendTextViaLanDrop(str)
                            }
                        }
                    }
                }
            }
        }
    }
    
    func sendViaLanDrop(_ paths: [String]) {
        // Call CLI: landrop-cli send --files path1 path2 --device <last_used>
        // Or show device picker UI
    }
}
```

**Info.plist:**
```xml
<key>NSExtension</key>
<dict>
    <key>NSExtensionPointIdentifier</key>
    <string>com.apple.share-services</string>
    <key>NSExtensionPrincipalClass</key>
    <string>ShareViewController</string>
    <key>NSExtensionActivationRule</key>
    <dict>
        <key>NSExtensionActivationSupportsFileWithMaxCount</key>
        <integer>10</integer>
        <key>NSExtensionActivationSupportsText</key>
        <true/>
    </dict>
</dict>
```

### Windows: Shell Context Menu

**Target:** Right-click file/folder → "Send with LanDrop"

```
┌─────────────────────────────────────────────────────────────┐
│  File Explorer Context Menu                                 │
│  ┌─────────────────────────────────────────────────────┐   │
│  │  Open                                               │   │
│  │  Open with...                                       │   │
│  │  ─────────────────────────────────────────────────  │   │
│  │  Send with LanDrop  📤                              │   │
│  │  ─────────────────────────────────────────────────  │   │
│  │  Cut / Copy / Paste                                 │   │
│  └─────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────┘
```

**Implementation:** Registry-based (no COM required for simple case)

```rust
// landrop-platform/src/windows_shell.rs
use winreg::{RegKey, enums::*};

pub fn register_shell_extension() -> Result<(), ShellError> {
    let hkcr = RegKey::predef(HKEY_CLASSES_ROOT);
    
    // For all files (*)
    let key = hkcr.create_subkey(r"*\shell\LanDropSend")?;
    key.set_value("", &"Send with LanDrop")?;
    key.set_value("Icon", &format!("\"{}\",0", exe_path()))?;
    key.set_value("NeverDefault", &"")?;
    
    let cmd = key.create_subkey("command")?;
    cmd.set_value("", &format!("\"{}\" send --files \"%1\"", exe_path()))?;
    
    // For directories
    let key = hkcr.create_subkey(r"Directory\shell\LanDropSend")?;
    key.set_value("", &"Send with LanDrop")?;
    key.set_value("Icon", &format!("\"{}\",0", exe_path()))?;
    let cmd = key.create_subkey("command")?;
    cmd.set_value("", &format!("\"{}\" send --files \"%1\"", exe_path()))?;
    
    // For background (right-click empty space in folder)
    let key = hkcr.create_subkey(r"Directory\Background\shell\LanDropSend")?;
    key.set_value("", &"Send with LanDrop (this folder)")?;
    let cmd = key.create_subkey("command")?;
    cmd.set_value("", &format!("\"{}\" send --folder \"%V\"", exe_path()))?;
    
    Ok(())
}

pub fn unregister_shell_extension() -> Result<(), ShellError> {
    let hkcr = RegKey::predef(HKEY_CLASSES_ROOT);
    let _ = hkcr.delete_subkey_all(r"*\shell\LanDropSend");
    let _ = hkcr.delete_subkey_all(r"Directory\shell\LanDropSend");
    let _ = hkcr.delete_subkey_all(r"Directory\Background\shell\LanDropSend");
    Ok(())
}
```

**CLI Entry Point:**
```rust
// landrop-cli/src/main.rs
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "landrop-cli")]
enum Cli {
    #[command(about = "Send files via LanDrop")]
    Send {
        #[arg(long, value_delimiter = ' ')]
        files: Vec<PathBuf>,
        
        #[arg(long)]
        folder: Option<PathBuf>,
        
        #[arg(long)]
        device: Option<String>,  // Device ID or "last"
        
        #[arg(long)]
        text: Option<String>,
    },
    
    #[command(about = "Register shell extensions")]
    RegisterShell,
    
    #[command(about = "Unregister shell extensions")]
    UnregisterShell,
}
```

### Linux/BSD: Desktop Integration

#### GNOME (Nautilus Extension)

```python
# landrop-gnome/landrop_send.py
from gi.repository import Nautilus, GObject
import subprocess
import os

class LanDropSendExtension(GObject.GObject, Nautilus.MenuProvider):
    def get_file_items(self, files):
        if not files:
            return []
        
        item = Nautilus.MenuItem(
            name="LanDropSend::send_files",
            label="Send with LanDrop",
            tip="Send selected files via LanDrop",
            icon="landrop-icon"
        )
        item.connect("activate", self.on_send_files, files)
        return [item]
    
    def get_background_items(self, current_folder):
        item = Nautilus.MenuItem(
            name="LanDropSend::send_folder",
            label="Send this folder with LanDrop",
            tip="Send current folder via LanDrop",
            icon="landrop-icon"
        )
        item.connect("activate", self.on_send_folder, current_folder)
        return [item]
    
    def on_send_files(self, menu, files):
        paths = [f.get_location().get_path() for f in files]
        subprocess.Popen(["landrop-cli", "send", "--files"] + paths)
    
    def on_send_folder(self, menu, folder):
        path = folder.get_location().get_path()
        subprocess.Popen(["landrop-cli", "send", "--folder", path])
```

**Install:** `~/.local/share/nautilus-python/extensions/landrop_send.py`

#### KDE (Dolphin Service Menu)

```ini
# landrop.desktop (install to ~/.local/share/kservices5/ServiceMenus/)
[Desktop Entry]
Type=Service
ServiceTypes=KonqPopupMenu/Plugin
MimeType=all/allfiles;inode/directory;
Actions=SendWithLanDrop;
X-KDE-Priority=TopLevel
Icon=landrop

[Desktop Action SendWithLanDrop]
Name=Send with LanDrop
Icon=landrop
Exec=landrop-cli send --files %F
```

#### Generic: Thunar (Xfce), Nemo (Cinnamon), PCManFM

```xml
<!-- ~/.local/share/Thunar/sendto/landrop.desktop -->
[Desktop Entry]
Type=Application
Version=1.0
Name=Send with LanDrop
Icon=landrop
Exec=landrop-cli send --files %F
```

#### Freedesktop.org Integration (Portable)

```ini
# ~/.local/share/applications/landrop-send.desktop
[Desktop Entry]
Type=Application
Name=LanDrop Send
Exec=landrop-cli send --files %F
MimeType=application/octet-stream;text/plain;image/*;video/*;audio/*;
NoDisplay=true
Terminal=false
Categories=Network;FileTransfer;
```

**Register with:**
```bash
xdg-mime default landrop-send.desktop application/octet-stream
# Or use: gio mime application/octet-stream landrop-send.desktop
```

---

## 3. Doctor Feature (Health Checks)

### Purpose
Diagnose and auto-fix common issues preventing LanDrop from working.

```rust
// landrop-core/src/doctor.rs
use std::collections::HashMap;

#[derive(Debug, Serialize, Deserialize)]
pub struct HealthReport {
    pub overall: HealthStatus,
    pub checks: Vec<HealthCheck>,
    pub recommendations: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub enum HealthStatus {
    Healthy,
    Warning,
    Critical,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct HealthCheck {
    pub name: String,
    pub category: CheckCategory,
    pub status: HealthStatus,
    pub message: String,
    pub fixable: bool,
    pub fix_command: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum CheckCategory {
    Network,
    Firewall,
    Permissions,
    Dependencies,
    Configuration,
    Platform,
}

pub struct Doctor {
    checks: Vec<Box<dyn HealthCheckFn>>,
}

impl Doctor {
    pub fn new() -> Self {
        Self {
            checks: vec![
                Box::new(UdpDiscoveryCheck),
                Box::new(TcpListenerCheck),
                Box::new(FirewallCheck),
                Box::new(PortAvailabilityCheck),
                Box::new(KeychainAccessCheck),
                Box::new(ConfigValidityCheck),
                Box::new(SingleInstanceCheck),
                Box::new(AutoStartCheck),
                Box::new(PlatformSpecificChecks),
            ]
        }
    }
    
    pub async fn run(&self, auto_fix: bool) -> HealthReport {
        let mut checks = Vec::new();
        let mut critical_count = 0;
        let mut warning_count = 0;
        
        for check in &self.checks {
            let result = check.run().await;
            if result.status == HealthStatus::Critical { critical_count += 1; }
            if result.status == HealthStatus::Warning { warning_count += 1; }
            
            if auto_fix && result.fixable {
                if let Some(cmd) = &result.fix_command {
                    let _ = self.execute_fix(cmd).await;
                }
            }
            checks.push(result);
        }
        
        let overall = if critical_count > 0 { HealthStatus::Critical }
                      else if warning_count > 0 { HealthStatus::Warning }
                      else { HealthStatus::Healthy };
        
        HealthReport {
            overall,
            checks,
            recommendations: self.generate_recommendations(&checks),
        }
    }
}

// Example Checks:

struct FirewallCheck;
#[async_trait]
impl HealthCheckFn for FirewallCheck {
    async fn run(&self) -> HealthCheck {
        #[cfg(target_os = "windows")]
        return check_windows_firewall().await;
        
        #[cfg(target_os = "macos")]
        return check_macos_firewall().await;
        
        #[cfg(target_os = "linux")]
        return check_linux_firewall().await;
        
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        return HealthCheck {
            name: "Firewall".to_string(),
            category: CheckCategory::Firewall,
            status: HealthStatus::Warning,
            message: "Firewall check not implemented for this platform".to_string(),
            fixable: false,
            fix_command: None,
        };
    }
}

async fn check_windows_firewall() -> HealthCheck {
    // Check: netsh advfirewall firewall show rule name="LanDrop"
    let output = std::process::Command::new("netsh")
        .args(["advfirewall", "firewall", "show", "rule", "name=LanDrop"])
        .output();
    
    match output {
        Ok(out) if out.status.success() && String::from_utf8_lossy(&out.stdout).contains("LanDrop") => {
            HealthCheck {
                name: "Windows Firewall Rule".to_string(),
                category: CheckCategory::Firewall,
                status: HealthStatus::Healthy,
                message: "Inbound rule exists and is enabled".to_string(),
                fixable: false,
                fix_command: None,
            }
        }
        _ => HealthCheck {
            name: "Windows Firewall Rule".to_string(),
            category: CheckCategory::Firewall,
            status: HealthStatus::Critical,
            message: "Inbound firewall rule missing. LanDrop cannot receive connections.".to_string(),
            fixable: true,
            fix_command: Some(r#"powershell -Command "netsh advfirewall firewall add rule name='LanDrop' dir=in action=allow program='<EXE_PATH>' enable=yes""#.to_string()),
        }
    }
}

async fn check_macos_firewall() -> HealthCheck {
    // Check: /usr/libexec/ApplicationFirewall/socketfilterfw --getapp <EXE_PATH>
}

async fn check_linux_firewall() -> HealthCheck {
    // Check iptables/nftables/ufw/firewalld for port 52637-52638
    // Try multiple backends
}
```

### CLI Integration

```bash
# landrop-cli doctor
landrop-cli doctor                    # Run checks
landrop-cli doctor --fix              # Auto-fix where possible
landrop-cli doctor --json             # Machine-readable output
landrop-cli doctor --category firewall # Specific category
```

### GPUI Integration

```rust
// landrop-gpui/src/windows/doctor_window.rs
pub struct DoctorWindow {
    report: Option<HealthReport>,
    running: bool,
}

impl DoctorWindow {
    fn render_check(&self, check: &HealthCheck) -> impl IntoElement {
        let (icon, color) = match check.status {
            HealthStatus::Healthy => ("✓", rgb(0x00dd00)),
            HealthStatus::Warning => ("⚠", rgb(0xffaa00)),
            HealthStatus::Critical => ("✗", rgb(0xff3333)),
        };
        
        div()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .rounded_md()
            .bg(rgb(0x111122))
            .child(
                div().text_2xl().text_color(color).child(icon)
            )
            .child(
                div().flex_1().flex_col().gap_1()
                    .child(div().font_medium().child(&check.name))
                    .child(div().text_sm().text_color(rgb(0x888888)).child(&check.message))
                    .child(if let Some(cmd) = &check.fix_command {
                        div().flex().gap_2()
                            .child(gpui::Button::new("fix").label("Fix").on_click(...))
                            .child(div().text_xs().font_mono().text_color(rgb(0x666666)).child(cmd))
                    } else { div() })
            )
    }
}
```

---

## 4. Core Library for Android/iOS

### Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                    landrop-core (Rust)                           │
│  ┌─────────────┐ ┌─────────────┐ ┌─────────────┐ ┌──────────┐  │
│  │  Discovery  │ │ Transport   │ │  Protocol   │ │  Crypto  │  │
│  │  (UDP)      │ │ (TCP/WS)    │ │  (Messages) │ │ (Keys)   │  │
│  └─────────────┘ └─────────────┘ └─────────────┘ └──────────┘  │
│           │              │              │             │         │
│           └──────────────┼──────────────┘             │         │
│                          ▼                            │         │
│                 ┌─────────────────┐                   │         │
│                 │  FFI Layer      │                   │         │
│                 │  (C API /       │                   │         │
│                 │   UniFFI)       │                   │         │
│                 └────────┬────────┘                   │         │
└──────────────────────────┼────────────────────────────┼─────────┘
                           │                            │
              ┌────────────┴────────────┐    ┌─────────┴─────────┐
              ▼                         ▼    ▼                   ▼
       ┌─────────────┐           ┌─────────────┐          ┌─────────────┐
       │   Android   │           │     iOS     │          │  Desktop    │
       │  (JNI/      │           │  (Swift/    │          │  (GPUI/     │
       │   UniFFI)   │           │   ObjC)     │          │   Tauri)    │
       └─────────────┘           └─────────────┘          └─────────────┘
```

### UniFFI Interface Definition (`landrop-core/landrop.udl`)

```idl
namespace landrop;

interface DeviceProfile {
    string name;
    bytes? avatar;        // PNG/JPEG
    string avatar_mime_type;
    string device_type;
    string public_key;
    Dictionary platform_info;
};

interface DiscoveredDevice {
    string device_name;
    string device_type;
    string address;
    uint16 port;
    string public_key;
    DeviceProfile? profile;
    int64 expiration_timestamp;
};

enum ConnectionState {
    Idle,
    FileSendRequestSent,
    FileSendRequestRecved,
    SendingFiles,
    ReceivingFiles,
    FileTransferDone,
    FileTransferError,
};

interface Connection {
    ConnectionState state;
    string peer_public_key;
    DeviceProfile? device_info;
    float progress;  // 0.0 - 1.0
    string verification_code;
    boolean is_webrtc;
    FileSendRequest? file_send_request;
    uint64 transferred_size;
    uint64 total_size;
};

interface FileMetadata {
    string filename;
    uint64 size;
    uint64 last_modified;
    string permissions;
};

interface FileSendRequest {
    FileMetadata[] files;
    string[] supported_compressions;
    string[] ios_live_photos;
};

interface LanDrop {
    // Lifecycle
    LanDrop(Config config);
    void start();
    void stop();
    
    // Discovery
    DiscoveredDevice[] get_discovered_devices();
    callback on_devices_updated(DiscoveredDevice[] devices);
    
    // Configuration
    DeviceProfile get_local_profile();
    void set_device_name(string name);
    void set_avatar(bytes data, string mime_type);
    void set_discoverable(boolean enabled);
    void set_download_path(string path);
    
    // Connections
    Connection[] get_connections();
    callback on_connections_updated(Connection[] connections);
    
    // Sending
    void send_files(string[] paths, string device_public_key);
    void send_text(string text, string device_public_key);
    void send_files_webrtc(string[] paths, string device_public_key);
    
    // Receiving (auto-handled, events emitted)
    callback on_file_request(Connection connection);
    void accept_file_request(string connection_id);
    void reject_file_request(string connection_id);
    callback on_transfer_complete(Connection connection);
    callback on_transfer_error(Connection connection, string error);
    
    // Trusted devices
    TrustedDevice[] get_trusted_devices();
    void add_trusted_device(TrustedDevice device);
    void remove_trusted_device(string public_key);
    
    // Doctor
    HealthReport run_doctor(boolean auto_fix);
    
    // System integration
    void register_shell_extensions();
    void unregister_shell_extensions();
};

dictionary Config {
    string device_name;
    string download_path;
    boolean discoverable;
    boolean auto_open_download_folder;
    uint16 listening_port;
    string language;
    boolean open_at_login;
    TrustedDevice[] trusted_devices;
};

dictionary TrustedDevice {
    string name;
    string public_key;
};

dictionary HealthReport {
    string overall;
    HealthCheck[] checks;
    string[] recommendations;
};

dictionary HealthCheck {
    string name;
    string category;
    string status;
    string message;
    boolean fixable;
    string? fix_command;
};
```

### Build Configuration

```toml
# landrop-core/Cargo.toml
[package]
name = "landrop-core"
version = "0.1.0"
edition = "2021"

[lib]
name = "landrop_core"
crate-type = ["cdylib", "staticlib", "rlib"]

[dependencies]
uniffi = { version = "0.28", features = ["serde"] }
# ... other deps

[build-dependencies]
uniffi_build = "0.28"

[[bin]]
name = "landrop-cli"
path = "../landrop-cli/src/main.rs"
```

```bash
# Build for Android (ARM64)
cargo build --target aarch64-linux-android --release

# Build for iOS (ARM64)
cargo build --target aarch64-apple-ios --release

# Build for iOS Simulator (x86_64)
cargo build --target x86_64-apple-ios --release

# Generate bindings
cargo run --bin uniffi-bindgen generate --library target/release/liblandrop_core.so --language kotlin --out-dir ../android/landrop/src/main/java
cargo run --bin uniffi-bindgen generate --library target/release/liblandrop_core.a --language swift --out-dir ../ios/LanDrop/LanDrop
```

### Android Integration (Kotlin)

```kotlin
// android/landrop/src/main/java/com/landrop/LanDropManager.kt
package com.landrop

import android.content.Context
import com.landrop.core.*

class LanDropManager(private val context: Context) {
    private val landrop: LanDrop
    
    init {
        val config = Config(
            deviceName = getDeviceName(),
            downloadPath = context.getExternalFilesDir(null)?.absolutePath ?: "/sdcard/LanDrop",
            discoverable = true,
            autoOpenDownloadFolder = true,
            listeningPort = 0,
            language = "auto",
            openAtLogin = false,
            trustedDevices = emptyArray()
        )
        landrop = LanDrop(config)
        landrop.start()
    }
    
    fun sendFiles(paths: List<String>, devicePublicKey: String) {
        landrop.sendFiles(paths.toTypedArray(), devicePublicKey)
    }
    
    fun sendFilesWebRTC(paths: List<String>, devicePublicKey: String) {
        landrop.sendFilesWebRTC(paths.toTypedArray(), devicePublicKey)
    }
    
    suspend fun getDiscoveredDevices(): List<DiscoveredDevice> = 
        suspendCancellableCoroutine { cont ->
            landrop.onDevicesUpdated = { devices ->
                cont.resume(devices.toList())
            }
        }
    
    // Register for share intent
    fun handleShareIntent(intent: Intent) {
        if (intent.action == Intent.ACTION_SEND) {
            val uris = intent.getParcelableArrayListExtra<Parcelable>(Intent.EXTRA_STREAM) 
                ?: return
            val paths = uris.map { context.contentResolver.openFileDescriptor(it as Uri, "r")?.fileDescriptor?.absolutePath }
                .filterNotNull()
            val deviceId = getLastUsedDeviceId() // From prefs
            if (deviceId != null) sendFiles(paths, deviceId)
        }
    }
}
```

```xml
<!-- android/landrop/src/main/AndroidManifest.xml -->
<activity
    android:name=".ShareActivity"
    android:theme="@style/Theme.Transparent"
    android:exported="true">
    <intent-filter>
        <action android:name="android.intent.action.SEND" />
        <action android:name="android.intent.action.SEND_MULTIPLE" />
        <category android:name="android.intent.category.DEFAULT" />
        <data android:mimeType="*/*" />
    </intent-filter>
</activity>
```

### iOS Integration (Swift)

```swift
// ios/LanDrop/LanDrop/LanDropManager.swift
import Foundation
import LanDropFFI  // Generated by UniFFI

@MainActor
class LanDropManager: ObservableObject {
    let landrop: LanDrop
    @Published var discoveredDevices: [DiscoveredDevice] = []
    @Published var connections: [Connection] = []
    
    init() {
        let config = Config(
            deviceName: UIDevice.current.name,
            downloadPath: FileManager.default.urls(for: .documentDirectory, in: .userDomainMask).first!.path,
            discoverable: true,
            autoOpenDownloadFolder: true,
            listeningPort: 0,
            language: "auto",
            openAtLogin: false,
            trustedDevices: []
        )
        landrop = LanDrop(config: config)
        landrop.start()
        
        landrop.onDevicesUpdated = { [weak self] devices in
            self?.discoveredDevices = devices
        }
        landrop.onConnectionsUpdated = { [weak self] conns in
            self?.connections = conns
        }
    }
    
    func sendFiles(_ paths: [String], to devicePublicKey: String) {
        landrop.sendFiles(paths, devicePublicKey)
    }
    
    func sendFilesWebRTC(_ paths: [String], to devicePublicKey: String) {
        landrop.sendFilesWebRTC(paths, devicePublicKey)
    }
    
    // Share Extension entry point
    static func handleShareExtension(_ items: [NSItemProvider]) {
        // Extract URLs, convert to paths, call sendFiles
    }
}
```

```xml
<!-- ios/LanDrop/LanDrop/ShareExtension/Info.plist -->
<key>NSExtension</key>
<dict>
    <key>NSExtensionPointIdentifier</key>
    <string>com.apple.share-services</string>
    <key>NSExtensionPrincipalClass</key>
    <string>ShareViewController</string>
    <key>NSExtensionActivationRule</key>
    <dict>
        <key>NSExtensionActivationSupportsFileWithMaxCount</key>
        <integer>10</integer>
        <key>NSExtensionActivationSupportsText</key>
        <true/>
        <key>NSExtensionActivationSupportsImageWithMaxCount</key>
        <integer>10</integer>
    </dict>
</dict>
```

### Mobile-Specific Considerations

| Feature | Android | iOS |
|---------|---------|-----|
| **Background discovery** | Foreground service + WorkManager | Background tasks (limited) |
| **WebRTC** | `org.webrtc:google-webrtc` | `WebRTC.framework` |
| **File access** | Storage Access Framework | UIDocumentPicker / Security-scoped bookmarks |
| **Share target** | `ACTION_SEND` intent filter | Share Extension |
| **Local notifications** | `NotificationCompat` | `UNUserNotificationCenter` |
| **Auto-start** | `RECEIVE_BOOT_COMPLETED` | Not applicable (no background) |
| **Keychain** | `AndroidKeyStore` | `Keychain Services` |
| **Bonjour/mDNS** | `NsdManager` | `NetService` |

### Platform Abstraction for Mobile

```rust
// landrop-platform/src/mobile.rs
#[cfg(target_os = "android")]
mod android {
    use jni::JNIEnv;
    
    pub fn get_app_context() -> jni::objects::GlobalRef { ... }
    pub fn request_permissions(perms: &[&str]) -> Result<(), MobileError> { ... }
    pub fn get_download_dir() -> PathBuf { ... }
    pub fn show_notification(title: &str, body: &str) { ... }
    pub fn acquire_wake_lock() { ... }
    pub fn release_wake_lock() { ... }
}

#[cfg(target_os = "ios")]
mod ios {
    use objc2::rc::Retained;
    use objc2_foundation::{NSFileManager, NSURL, NSString};
    
    pub fn get_documents_dir() -> PathBuf { ... }
    pub fn request_local_network_permission() -> Result<(), MobileError> { ... }
    pub fn show_local_notification(title: &str, body: &str) { ... }
    pub fn start_background_task(_: impl FnOnce()) -> UIBackgroundTaskIdentifier { ... }
    pub fn end_background_task(id: UIBackgroundTaskIdentifier) { ... }
}
```

### Shared Mobile Logic

```rust
// landrop-core/src/mobile_transport.rs
pub struct MobileTransportManager {
    // Use WebRTC primarily on mobile (NAT traversal)
    // TCP as fallback when on same WiFi
    
    pub async fn connect_mobile(
        &self,
        peer_pk: String,
        prefer_webrtc: bool,
    ) -> Result<Connection, TransportError> {
        if prefer_webrtc || !self.is_same_network(&peer_pk).await {
            self.connect_webrtc(peer_pk).await
        } else {
            self.connect_tcp(peer_pk).await
        }
    }
    
    async fn is_same_network(&self, peer_pk: &str) -> bool {
        // Check if discovered via UDP (same LAN)
        // vs via signaling server (different NAT)
    }
}
```

---

## Compatibility Matrix

| Feature | LanDrop v2.7.2 | This Spec | Breaking? |
|---------|---------------|-----------|-----------|
| Custom device name | ✅ (configurable, defaults to hostname) | ✅ | No (config only) |
| Avatar support | ❌ | ✅ | Only after bilateral capability negotiation |
| macOS Share Extension | ❌ | ✅ | No (separate bundle) |
| Windows Context Menu | ❌ | ✅ | No (registry only) |
| Linux Desktop Integration | ❌ | ✅ | No (service menus) |
| Doctor/Health checks | ❌ | ✅ | No (diagnostic only) |
| Android/iOS core lib | ❌ | ✅ | No (same protocol) |
| Mobile share targets | ❌ | ✅ | No (platform feature) |

---

## Implementation Priority

| Phase | Features | Effort |
|-------|----------|--------|
| **1** | Custom name, avatar, doctor (desktop) | 3 weeks |
| **2** | macOS Share Extension, Windows Context Menu | 2 weeks |
| **3** | Linux desktop integration (GNOME/KDE) | 2 weeks |
| Deferred | UniFFI bindings, Android core integration | Out of current scope |
| Deferred | iOS core integration, Share Extension | Out of current scope |
| **6** | Polish, testing, cross-platform CI | 3 weeks |
| **Total** | | No validated estimate; desktop scope first |

---

## Testing Compatibility

```bash
# Test matrix for each release
# 1. Desktop (Rust) ↔ Desktop (Electron v2.7.2)
# 2. Desktop (Rust) ↔ Android (UniFFI)
# 3. Desktop (Rust) ↔ iOS (UniFFI)  
# 4. Android ↔ iOS
# 5. Android ↔ Electron
# 6. iOS ↔ Electron

# Automated tests:
# - Discovery interop
# - TCP handshake + encryption
# - File transfer (send/receive)
# - Verification codes match
# - WebRTC signaling + DataChannel
# - Avatar exchange
# - Doctor checks pass
```

---

*EXTRA_FEATURES.md v1.0 - Backward compatible enhancements for LanDrop rewrite*