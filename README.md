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

The estimates below track development on **main**. They estimate implementation only: user/manual acceptance testing is excluded from every percentage. Automated CI results and acceptance remain separate from the estimates. The compact chart is generated from the tracked progress data and checked by CI.

<p align="center">
  <img src="resources/development-progress-grid.svg" alt="ShareCraft development progress — compact three-column grid" width="768">
</p>

[Development log](PROGRESS.md) · [Main branch](https://github.com/MJKhaani/ShareCraft/tree/main) · [CI results](https://github.com/MJKhaani/ShareCraft/actions)

## Platforms

| Target | Core / CLI | Native desktop preview |
| :--- | :--- | :--- |
| Windows x86-64 | CI target | Desktop preview |
| macOS ARM64 | CI target | Desktop preview |
| macOS Intel | CI target | Desktop preview |
| Linux x86-64 | CI target | Desktop preview |
| FreeBSD x86-64 | CI target | Experimental |
| OpenBSD | CI target | Backend pending |
| NetBSD | CI target | Backend pending |

The seven core build targets are independent of the graphical crate. Consult [Actions](https://github.com/MJKhaani/ShareCraft/actions) for actual results; successful compilation does not certify runtime behavior.

## Quick start

### Desktop preview

The GUI and graphical identity setup are available on main. To try the latest source:

```sh
git clone https://github.com/MJKhaani/ShareCraft.git
cd ShareCraft
cargo run --manifest-path desktop/Cargo.toml
```

Choose an existing private receive folder, configure visibility and history, and create or unlock the encrypted identity. Drop or choose files/folders, review every staged item across pages, remove individual items if needed, optionally check the local file count and total size, select the recipient, then send. Transfers supports status filters and estimated live speed/remaining time. Text composition and network fields support grapheme-aware keyboard editing, clipboard operations and bounded undo/redo. A persistent theme is also available. Launch with `sharecraft-desktop -- PATH ...` to stage files after unlocking; subsequent launches forward to the existing desktop instance for that configuration root. No automatic send. Optional keychain unlock depends on the OS credential service. See the [desktop build guide](docs/DESKTOP.md) for prerequisites and limitations.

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

Completed batches are published in a unique `files` subdirectory; `.partial` means incomplete or active. Use `recover-list DIR` for read-only recovery inventory. Use a private receive root. The v2 format supports up to 1024 files and 10 GiB. Empty directories are omitted. Compatible ShareCraft desktops negotiate LAN resume and publication receipts separately. See [diagnostics](docs/DIAGNOSTICS.md) for platform-specific logs and network checks.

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

The main branch calls the reusable five-target GUI build and packaging workflow from seven-target core CI. Tags require the twelve CLI/GUI target jobs and a Fedora-native RPM job, publishing seven CLI binaries, five portable GUI archives, two macOS DMGs, one Debian package and one Fedora RPM plus SHA256SUMS as a prerelease. Native packages are preview builds; signed installers and runtime validation are pending. No release tag has been created by this milestone.

## License and attribution

ShareCraft's license has not yet been finalized. The extracted LANDrop application and its assets are not redistributed. LANDrop is a separate product.

### File-manager integration
Windows portable builds offer **Show more options → Send with ShareCraft** for one file or folder and **Send To** for multiple selections. Enable either in Settings → System. For the Windows 11 primary menu, install the signed x64 MSIX. Its installer also accepts `-LegacySendTo`. All routes stage selections for review.

On Linux and FreeBSD, Settings manages the launcher, KDE service menu, GNOME Files Scripts and login entry. See the [desktop guide](docs/DESKTOP.md#file-explorer-on-windows-11).

### Background operation
**Settings → System → Keep running on close** hides the unlocked app on Windows and macOS. Linux and FreeBSD minimize the window. The tray can pause the outgoing queue or LAN receiver, show pending requests, open History, System settings and Diagnostics, or quit. Quitting from the tray asks before discarding pending work. If the tray is unavailable, closing exits normally.

### Diagnostics

Open **Settings → Diagnostics** to run local connectivity and folder checks, verify single-instance handoff, adjust log verbosity, filter or freeze recent events, and copy a redacted report. ShareCraft supports Windows Event Log, macOS Unified Logging and Unix syslog. See [diagnostics](docs/DIAGNOSTICS.md) for filtering and privacy details.

### Desktop LAN sharing

Enable visibility on each device that should appear in discovery. Choose a recipient, stage files or type a message, and send. The recipient can accept once, accept and remember the key, or decline. Desktop LAN transfers no longer ask for a comparison code. An unfamiliar device can imitate another device’s name. Check the public key independently for sensitive transfers. Remote sessions and the managed CLI retain code verification.

### Notifications and macOS file opening
Optional generic native transfer alerts are disabled by default, with a test action in Settings. Packaged Windows and bundled macOS applications use their own app identity; portable Windows uses its explicitly enabled or repaired Start-menu launcher identity. Linux/FreeBSD use the desktop notification service. macOS alternate document-open events stage local paths for review without changing default file associations. Native runtime verification remains pending; the signed macOS distribution can embed the Share Extension. Optional login launch is managed in Settings on portable Windows and Linux/BSD, with native MSIX StartupTask and macOS 13+ Login Items previews for signed applications. Normal identity unlock is still required; OS consent and policy apply. Portable Windows can opt in to a separately managed open-window notification URI for completed-transfer alerts; pending review and invitations remain live-only. macOS notification waits are cancellable. On Linux and FreeBSD, a temporary helper can reopen ShareCraft from a result alert for up to ten minutes.

### Outgoing queue
Explicitly queue file selections or text messages for the selected recipient. Up to eight jobs can wait for four shared active slots. Hold, release, prioritize or remove individual jobs, pause dispatch or cancel all. Waiting jobs are session-only; each incoming LAN transfer requires recipient consent.

### Incoming transfer review
Inspect the complete offered file list, individual file sizes, destination and remaining decision time before accepting. The graphical review is paginated. Managed CLI users can use `review ID` during the live approval prompt. No files are staged before acceptance.

### Received files and recovery

Use **Review and retry** on a failed outgoing LAN file job. Review the files and send again to the original device. Two compatible ShareCraft desktops can resume from a matching checkpoint for up to 15 minutes during the same session. The recipient must approve again. A different file manifest, changed prefix or expired checkpoint starts a fresh transfer. Standard v2 peers restart from the beginning.

Completed incoming file transfers have a native file-manager reveal action. Diagnostics > Received batches provides a bounded, read-only inventory of published and incomplete/active batches, including batches from previous sessions. The CLI also offers `batch-list DIR`. Nothing is automatically deleted, recovered, or opened. Explicit quarantine can preserve an abandoned leased partial tree separately from published files; it does not resume or verify incomplete content.

### Direct and remembered devices
Enter or paste a numeric `IP:PORT PUBLIC_KEY` to select a direct peer. Remembered devices can have local labels and explicitly saved endpoints for future sessions. Addresses are routing hints, not online status or authentication; every transfer still requires identity verification and consent.

### Experimental signaling service (development only)
A separate local test executable is available from source with `cargo run --bin sharecraft-signaling -- --local-test 127.0.0.1:52639 allowlist.json`. It tests authenticated signaling routing only. The allowlist is a JSON array of device public keys. This plaintext test mode does not provide TLS or remote transfers; do not proxy or expose it. LAN sharing remains independent. See [protocol documentation](docs/PROTOCOL.md).

Optional experimental TLS signaling transport: build with `cargo build --features signaling-tls --bin sharecraft-signaling`. See protocol documentation for loopback-only TLS test configuration. This is not a production remote-sharing service.

The separate **Remote desktop preview** GitHub Actions workflow builds commit-matched desktop and TLS-signaling test binaries for Linux, Windows, and macOS. Follow the [two-desktop acceptance checklist](docs/DESKTOP.md#exact-commit-remote-preview-acceptance). Preview artifacts are not tagged releases.

For the experimental desktop remote UI, build with `cargo run --manifest-path desktop/Cargo.toml --features remote-connectivity`. In Remote connectivity settings, configure TLS trust and optionally enable **Connect after unlock** (off by default), then save. This applies on the next successful unlock. Use Devices to connect or disconnect manually. Transfers always require explicit invitation decisions, verification and content approval. See [desktop guide](docs/DESKTOP.md).

Private-network TLS deployment preview: use `--tls-private` with an explicitly assigned RFC1918 or IPv6 unique-local interface, allowlist and TLS certificate/key. Restrict access with a firewall. Public Internet deployment is not supported yet; see [protocol guide](docs/PROTOCOL.md).

Native installer previews include Debian DEB, Fedora RPM, FreeBSD PKG, macOS DMG, and the Windows MSIX preview inside the desktop ZIP. Tagged release automation validates the expected 21 development/preview artifacts and checksums; signing and live desktop acceptance remain separate. See the [desktop build guide](docs/DESKTOP.md#freebsd-native-package-preview).

Optional protected tag workflows build a trusted, timestamped Windows MSIX, notarized macOS DMGs with the Share Extension, and signed APT/RPM/FreeBSD repository snapshots. Configure signing credentials and deployment in [Native release signing](docs/RELEASE_SIGNING.md). Default releases remain unsigned previews until explicitly enabled.

Free development builds now include a self-signed Windows MSIX test bundle, ad-hoc-signed macOS DMG previews, and three ephemeral-key package repository snapshots. These are not production trust anchors; see the [development installation and certificate guide](docs/RELEASE_SIGNING.md#free-development-distribution-no-purchased-credentials).

First launch has a guided four-step setup; existing profiles retain direct unlock. Settings categories differentiate live preferences from restart-required service changes. File drops provide target feedback and keep an assigned device key until explicitly changed. See [desktop build guide](docs/DESKTOP.md#guided-setup-settings-categories-and-recipient-safe-drag-and-drop).
