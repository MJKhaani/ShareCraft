<p align="center">
  <img src="resources/logo.png" alt="ShareCraft logo" width="128">
</p>

<h1 align="center">ShareCraft</h1>

<p align="center"><strong>Share across devices. Stay on your network.</strong></p>
<p align="center">A privacy-focused desktop file and text sharing application, built in Rust with a native GPUI frontend in development.</p>

<p align="center">
  <a href="https://github.com/MJKhaani/ShareCraft/actions/workflows/ci.yml"><img src="https://github.com/MJKhaani/ShareCraft/actions/workflows/ci.yml/badge.svg?branch=main" alt="Core CI"></a>
  <img src="https://img.shields.io/badge/Rust-2021-DEA584?logo=rust&amp;logoColor=white" alt="Rust">
  <img src="https://img.shields.io/badge/GPUI-desktop-3478d8" alt="GPUI desktop">
  <img src="https://img.shields.io/badge/status-development%20preview-2ea043" alt="Development preview">
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> ·
  <a href="#development-progress">Progress</a> ·
  <a href="#platforms">Platforms</a> ·
  <a href="docs/README.md">Documentation</a> ·
  <a href="https://github.com/MJKhaani/ShareCraft/releases">Releases</a>
</p>

---

## Designed for local sharing

| Private by design | Built for desktop |
| :--- | :--- |
| Encrypted peer sessions and explicit consent | Rust core with a native GPUI interface in development |
| LAN-first discovery without implicit vendor services | Windows, macOS, Linux and BSD targets |
| Safe file staging and no silent overwrite | Background transfers, diagnostics and recovery |

ShareCraft is an independent implementation targeting LANDrop v2 wire interoperability. Real LANDrop interoperability and production readiness are not yet verified. No affiliation with SkyArc LLC is implied. Mobile is outside the current scope.

## Development progress

The estimates below track the **active development branch**, including work awaiting merge into main. They are planning estimates, not test coverage or verified completion.

![ShareCraft development progress](resources/development-progress.svg)

<details>
<summary>Progress as text</summary>

| Feature | Estimate |
| :--- | ---: |
| Protocol and cryptography | 85% |
| Device discovery | 85% |
| Identity management | 90% |
| Native credential integration | 80% |
| File and directory transfers | 80% |
| Background transfer management | 85% |
| Settings and configuration | 85% |
| Transfer history | 85% |
| Logging and diagnostics | 90% |
| Desktop GUI | 70% |
| Graphical setup wizard | 85% |
| CI and release automation | 85% |
| System tray integration | 70% |
| Native notifications | 60% |
| Drag-and-drop sharing | 60% |
| Native share-menu integration | 85% |
| WebRTC connectivity | 0% |
| Native installation packages | 40% |

</details>

[Development log](PROGRESS.md) · [Active development branch](https://github.com/MJKhaani/ShareCraft/tree/milestone-3-persistent-state) · [Pull request #1](https://github.com/MJKhaani/ShareCraft/pull/1)

## Platforms

| Target | Core / CLI | Native desktop preview |
| :--- | :--- | :--- |
| Windows x86-64 | CI target | Development branch |
| macOS ARM64 | CI target | Development branch |
| macOS Intel | CI target | Development branch |
| Linux x86-64 | CI target | Development branch |
| FreeBSD x86-64 | CI target | Experimental |
| OpenBSD | CI target | Backend pending |
| NetBSD | CI target | Backend pending |

The seven core build targets are independent of the graphical crate. Consult [Actions](https://github.com/MJKhaani/ShareCraft/actions) for actual results; successful compilation does not certify runtime behavior.

## Quick start

### Desktop preview

The GUI and graphical identity setup are currently on the development branch. To try the latest source:

```sh
git clone https://github.com/MJKhaani/ShareCraft.git
cd ShareCraft
git switch milestone-3-persistent-state
cargo run --manifest-path desktop/Cargo.toml
```

Choose an existing private receive folder, configure visibility and history, and create or unlock the encrypted identity. Drop or choose files/folders, review the staged selection and recipient, then send. Text composition, editable device/network settings and a persistent theme are also available in this preview. Launch with `sharecraft-desktop -- PATH ...` to stage files after unlocking; subsequent launches forward to the existing desktop instance for that configuration root. No automatic send. Optional keychain unlock depends on the OS credential service. See the [desktop build guide](https://github.com/MJKhaani/ShareCraft/blob/milestone-3-persistent-state/docs/DESKTOP.md) for prerequisites and limitations.

### Portable CLI

```sh
cargo build --release
cargo run -- identity-init
cargo run -- doctor
mkdir received
cargo run -- serve 0.0.0.0:52638 received
```

On another device, discover peers and send a file or text:

```sh
cargo run -- probe
cargo run -- send-text 192.168.1.20:52638 BASE64_PEER_PUBLIC_KEY "Hello"
cargo run -- send-files 192.168.1.20:52638 BASE64_PEER_PUBLIC_KEY report.pdf Pictures
```

Replace the example address and public key. Compare verification codes over a trusted channel on both devices and separately approve the incoming request.

<details>
<summary>Managed transfers and troubleshooting</summary>

Run `cargo run -- manage 0.0.0.0:52638 received` for up to four concurrent incoming/outgoing jobs. Commands: `list`, `verify ID CODE`, `accept ID`, `reject ID`, `cancel ID`, `send-text IP:PORT KEY TEXT`, `send-files IP:PORT KEY JSON_PATHS`, `quit`.

Use `serve-hidden` to disable discovery, or `receive` / `receive-text` for one-shot direct connections. Set `SHARECRAFT_DEVICE_NAME`, `SHARECRAFT_INTERFACE` or `SHARECRAFT_IDENTITY` to override the corresponding defaults.

Completed batches are published in a unique `files` subdirectory; `.partial` means incomplete or active. Use `recover-list DIR` for read-only recovery inventory. Use a private receive root. Current v2 limits: 1024 files, 10 GiB, no empty-directory representation or final delivery receipt. See [diagnostics](docs/DIAGNOSTICS.md) for platform-specific logs and network checks.

</details>

## Documentation

| Guide | Purpose |
| :--- | :--- |
| [Documentation index](docs/README.md) | Canonical specifications |
| [Project scope](PROJECT.md) | Goals and requirements |
| [Architecture](docs/ARCHITECTURE.md) | Core and frontend boundaries |
| [Protocol](docs/PROTOCOL.md) | v2 wire contract |
| [Security](docs/SECURITY.md) | Threat model and safeguards |
| [Diagnostics](docs/DIAGNOSTICS.md) | Logs and troubleshooting |
| [Progress](PROGRESS.md) | Milestones and verification |

## Build and release

The development branch now calls the reusable five-target GUI build and packaging workflow from seven-target core CI. Tags require all twelve target jobs and publish seven CLI binaries, five portable GUI archives and SHA256SUMS as a prerelease. Native app bundles/portable archives are implemented; signed installers and runtime validation are pending. No release tag has been created by this milestone.

## License and attribution

ShareCraft's license has not yet been finalized. The extracted LANDrop application and its assets are not redistributed. LANDrop is a separate product.

### File-manager integration
Portable desktop packages include optional per-user Windows Explorer Send To and Linux/BSD XDG launcher/KDE service-menu registration scripts. See [desktop guide](docs/DESKTOP.md) for install/remove commands. Selected files are staged for review, never automatically sent. The native Windows 11 primary context-menu handler and MSIX build are implemented as an unsigned preview; signing and real Explorer acceptance remain required. Legacy Send To remains available.

### Background operation
The desktop preview includes a native tray/status item and an opt-in **Keep running on close** setting. This minimizes an unlocked application rather than hiding it entirely. The tray offers Open ShareCraft, View transfers and Quit and cancel transfers; no sensitive transfer content is displayed. Native tray availability varies with the OS/session and is awaiting runtime validation.

### Notifications and macOS file opening
Optional generic native transfer alerts are disabled by default, with a test action in Settings. Packaged Windows and bundled macOS applications use their own app identity; Linux/FreeBSD use the desktop notification service. macOS alternate document-open events stage local paths for review without changing default file associations. Native runtime verification and the full macOS Share Extension remain pending.
