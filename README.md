<p align="center">
  <img src="resources/brand/logo-96.png" width="96" height="96" alt="">
</p>

<h1 align="center">ShareCraft</h1>

<p align="center">
  <strong>Send files, folders, and text directly between nearby computers.</strong><br>
  ShareCraft uses encrypted connections over your local network. No account or cloud storage required.
</p>

<p align="center">
  <a href="https://github.com/MJKhaani/ShareCraft/actions/workflows/ci.yml"><img alt="Build and test" src="https://github.com/MJKhaani/ShareCraft/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <a href="#get-sharecraft"><img alt="Desktop preview" src="https://img.shields.io/badge/desktop-preview-2563eb"></a>
  <a href="#build-from-source"><img alt="Rust and GPUI" src="https://img.shields.io/badge/Rust-GPUI-334155?logo=rust&amp;logoColor=white"></a>
</p>

<p align="center">
  <a href="#get-sharecraft"><strong>Get ShareCraft</strong></a> &nbsp;·&nbsp;
  <a href="#your-first-transfer">First transfer</a> &nbsp;·&nbsp;
  <a href="#build-from-source">Build</a> &nbsp;·&nbsp;
  <a href="#development-progress">Progress</a> &nbsp;·&nbsp;
  <a href="docs/README.md">Documentation</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/devices-midnight.png">
    <img src="docs/screenshots/devices-light.png" width="920" alt="Nearby devices on the left and files staged for Studio Mac on the right">
  </picture>
</p>

<p align="center">
  <sub>Linux desktop preview with sample devices ·
  <a href="docs/screenshots/devices-light.png">Light</a> ·
  <a href="docs/screenshots/devices-midnight.png">Midnight</a> ·
  <a href="docs/screenshots/setup.png">Setup</a> ·
  <a href="docs/screenshots/profile.png">Profile</a></sub>
</p>

## Get ShareCraft

**[Browse desktop builds](https://github.com/MJKhaani/ShareCraft/actions/workflows/ci.yml?query=branch%3Amain)** · [Tagged releases](https://github.com/MJKhaani/ShareCraft/releases) · [Build from source](#build-from-source)

For a development preview, sign in to GitHub, open a successful **main** run and scroll to **Artifacts**. Download the archive for your computer and extract it before launching ShareCraft.

| Platform | Desktop artifact | Installer preview |
| --- | --- | --- |
| Windows x64 | `desktop-windows-x86_64` | [Development MSIX](docs/RELEASE_SIGNING.md#free-development-distribution-no-purchased-credentials) |
| macOS · Apple Silicon | `desktop-macos-aarch64` | `dmg-preview-macos-aarch64` |
| macOS · Intel | `desktop-macos-x86_64` | `dmg-preview-macos-x86_64` |
| Linux x64 | `desktop-linux-x86_64` | [Debian DEB](docs/DESKTOP.md#debian-upgrade-acceptance) · [Fedora RPM](docs/DESKTOP.md#fedora-rpm-upgrade-acceptance) |
| FreeBSD x64 · experimental | `desktop-freebsd-x86_64` | `freebsd-package-preview` |

The command-line app also runs on **OpenBSD** and **NetBSD**. Fedora packages come from the separate [RPM workflow](https://github.com/MJKhaani/ShareCraft/actions/workflows/rpm-preview.yml).

> [!IMPORTANT]
> Preview packages can use self-signed or temporary certificates. Read the [installation and signing guide](docs/RELEASE_SIGNING.md#free-development-distribution-no-purchased-credentials) before trusting a development certificate.

<details>
<summary><strong>Windows x64 · Install the development MSIX and enable Send To</strong></summary>

The current x64 MSIX targets **Windows 10 version 2004 (build 19041) or later**, including Windows Server 2022 and Windows 11.

**Using v0.0.1-alpha?** Its MSIX requires build 22000. On Windows 10 or Server 2022, error `0x80073CFD` can indicate this version mismatch. [Download the portable ZIP](https://github.com/MJKhaani/ShareCraft/releases/download/v0.0.1-alpha/sharecraft-desktop-windows-x86_64.zip), extract it and run `ShareCraft\sharecraft-desktop.exe`. Enable **Send To** in **Settings → System**.

1. Download `sharecraft-desktop-windows-x86_64-development.zip` from a trusted release or the `windows-development-msix` CI artifact. Extract it to a test machine. If `ShareCraft-Development.cer` is missing, check that you downloaded the development ZIP. The portable ZIP contains an unsigned MSIX.
2. Verify the archive and included files against their SHA-256 checksums. In the extracted folder, open **Windows PowerShell as administrator** and check the certificate.

   ```powershell
   Get-FileHash .\ShareCraft-Development.cer -Algorithm SHA256
   ```

3. Compare the result with the expected certificate hash from an independent trusted source. Each build uses a fresh certificate. Only after verifying it, import the certificate into **Trusted People** and install the package for your account.

   ```powershell
   $cert = Import-Certificate -FilePath .\ShareCraft-Development.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople
   .\install-msix.ps1 -LegacySendTo
   ```

Use **Send To** on Windows 10 and Server 2022. On Windows 11, omit `-LegacySendTo` if you only want the primary Explorer menu. Never import the certificate into Trusted Root Certification Authorities. Follow the [cleanup instructions](docs/RELEASE_SIGNING.md#install-on-a-disposable-windows-11-test-machine) when testing ends.

</details>

<details>
<summary><strong>macOS · Add Share with ShareCraft to Finder</strong></summary>

Copy **ShareCraft.app** to **Applications** and launch it once. In preview DMGs starting with [64921ee](https://github.com/MJKhaani/ShareCraft/commit/64921ee7dc3d9f43278eccc602c5ac2fc15c9787), double-click **Share with ShareCraft.workflow** and choose **Install**.

**For v0.0.1-alpha or a ZIP build**, create the action manually.

1. In **Automator**, choose **New Document → Quick Action**.
2. Set the workflow to receive **files or folders** in **Finder**.
3. Add **Run Shell Script**, select `/bin/sh` and set **Pass input** to **as arguments**. Replace the sample script with the following command.

   ```sh
   /bin/sh /Applications/ShareCraft.app/Contents/Resources/finder-quick-action.sh "$@"
   ```

4. Save as **Share with ShareCraft**.

Select files or folders in Finder, right-click and choose **Quick Actions → Share with ShareCraft**. Enable the action in Finder extensions if needed. ShareCraft stages the selection for review. The separate **Share** menu extension is available only in Developer ID builds configured with the shared App Group and notarization.

</details>

## Discovery across VLANs

For routed private networks, run [ShareCraft Signaling in LAN mode](docs/ROUTED_LAN.md) and configure **Settings → Network → Routed LAN discovery**. Allow trusted subnets once. Each visible client registers automatically without an identity allowlist. Files transfer directly between devices.

Tagged builds include standalone TLS signaling binaries for Linux x64, Windows x64 and macOS on Intel and Apple Silicon.

## Your first transfer

1. **Set up both computers.** Choose a device name, a private receive folder and an identity. Enable **Visible on local network** on the receiving computer.
2. **Choose a recipient.** Open **Devices** on the sender and select the other computer. If it’s missing, refresh the list or use **Add device** with its address and public key.
3. **Review and send.** Drop files or folders anywhere in the window, or switch to **Text**. Check the recipient and selection, then send. Dropping files only stages them.
4. **Accept on the other computer.** Review the request and choose **Accept** or **Decline**. Remembering a device saves its key locally. Future transfers still need approval.

> [!TIP]
> If discovery works in only one direction, open **Settings → Diagnostics** on both computers. Check the UDP 52637 listener and the receive port, which defaults to TCP 52638. [Troubleshoot discovery](docs/DIAGNOSTICS.md)

## On the desktop

| Area | What you can do |
| --- | --- |
| **Devices** | Search nearby computers, save direct addresses and label remembered devices. Hover over an avatar for a larger preview. |
| **Transfers** | Queue files and messages, pause dispatch, check speed and time remaining, or review a failed transfer before retrying. |
| **History** | Filter by direction, result or date. Export a redacted record without message contents, filenames or paths. |
| **System** | Stage files from your file manager, enable native notifications and manage background transfers from the tray. |
| **Diagnostics** | Check connectivity, choose a log level, open the log folder and copy a redacted report. |
| **Appearance** | Choose Light, Dark or Midnight. Use an account photo, custom picture, initials or a generated pattern. |

<details>
<summary><strong>What happens if a transfer stops?</strong></summary>

Open **Transfers** and choose **Review and retry** on a failed or cancelled outgoing LAN file transfer. Two compatible ShareCraft desktops can resume from a matching checkpoint for up to 15 minutes in the same session. The receiver approves the request again.

Changed content, expired checkpoints and standard v2 peers require a fresh transfer. Open **Settings → Diagnostics → Received batches** to inspect completed and incomplete batches. A `.partial` directory can still be active.

[Transfer queue](docs/DESKTOP.md#session-only-outgoing-transfer-queue) · [Recovery and diagnostics](docs/DIAGNOSTICS.md)

</details>

<details>
<summary><strong>How do file-manager shortcuts work?</strong></summary>

- **Windows** — Enable **Send with ShareCraft** or **Send To** in **Settings → System**. The Windows 11 primary context menu requires the signed x64 MSIX. On Windows 10 and Server 2022, use **Send To**.
- **macOS** — Open files with ShareCraft to stage them. Preview DMGs built after v0.0.1-alpha include an optional [Finder Quick Action](docs/DESKTOP.md#optional-macos-finder-quick-action). The Share menu extension requires a separate Developer ID build with an App Group.
- **Linux and FreeBSD** — Configure the launcher, KDE service menu or GNOME Files scripts in Settings.

Each shortcut opens a selection for review. [Desktop integration guide](docs/DESKTOP.md#file-explorer-on-windows-11)

</details>

For [desktop updates](docs/DESKTOP.md#desktop-updates), open **Settings → About → Check for updates**. Automatic checks are opt-in. If you installed through a package manager, use it for upgrades.

## Privacy and trust

- **Device identity.** Nearby names and photos can be imitated. For sensitive transfers, compare the recipient’s public key through a trusted channel. Desktop LAN sharing uses explicit approval without a comparison code.
- **Profile photos.** New setups enable photo sharing by default. Nearby ShareCraft devices can cache your photo while you’re visible. Turn off **Share my profile picture** during setup or in **Settings → Profile**. The hover preview has its own switch.
- **Local storage.** You can protect a persistent identity with a passphrase and use the OS keychain for automatic unlock. Choose whether to keep transfer history after restart.

[Security model](docs/SECURITY.md) · [Protocol](docs/PROTOCOL.md) · [Compatibility evidence](docs/AUDIT.md)

## Build from source

Install stable Rust and the [native prerequisites for your platform](docs/DESKTOP.md#build-and-run).

```sh
git clone https://github.com/MJKhaani/ShareCraft.git
cd ShareCraft
cargo run --release --manifest-path desktop/Cargo.toml
```

<details>
<summary><strong>Use the command line</strong></summary>

From the repository root, initialize an identity on each computer if you don’t already have one.

```sh
cargo run -- identity-init
cargo run -- doctor
```

On the receiving computer, create a private folder and start the listener.

```sh
mkdir received
cargo run -- serve 0.0.0.0:52638 received
```

On the sender, run `cargo run -- probe`. Replace the example address and key below with the receiver’s values. Choose either command and compare verification codes on both devices before approving.

```sh
cargo run -- send-text 192.168.1.20:52638 BASE64_PEER_PUBLIC_KEY "Hello"
cargo run -- send-files 192.168.1.20:52638 BASE64_PEER_PUBLIC_KEY report.pdf Pictures
```

Use `serve-hidden` for direct connections without discovery, `manage` for concurrent jobs and `recover-list received` to inspect incomplete batches. The v2 file limit is 1,024 files and 10 GiB per batch. Empty directories are omitted.

</details>

<details>
<summary><strong>Try experimental remote transfers</strong></summary>

LAN transfers work independently of any signaling server. To test remote connections, use the [remote preview workflow](https://github.com/MJKhaani/ShareCraft/actions/workflows/remote-preview.yml) for matching desktop and signaling binaries, or build both from the same checkout.

```sh
cargo build --features signaling-tls --bin sharecraft-signaling
cargo run --manifest-path desktop/Cargo.toml --features remote-connectivity
```

Follow the [two-computer setup checklist](docs/DESKTOP.md#exact-commit-remote-preview-acceptance) for TLS trust, the device allowlist and private-network configuration. The recipient accepts an invitation, both people compare codes, then the recipient approves the content. Keep plaintext test mode on loopback. Public Internet deployment is unsupported.

</details>

## Development progress

<p align="center">
  <img src="resources/development-progress-grid.svg" width="768" alt="Implementation estimates by feature, detailed in the development log">
</p>

The chart tracks implementation on `main`. It excludes manual testing. See [CI results](https://github.com/MJKhaani/ShareCraft/actions) and the [acceptance checklist](docs/ACCEPTANCE.md) for verification coverage.

[Development log](PROGRESS.md) · [Review backlog](docs/REVIEW_BACKLOG.md) · [Architecture](docs/ARCHITECTURE.md) · [All guides](docs/README.md)

## License and attribution

ShareCraft is an independent project by **Mohamad Javad Khaani**. It targets LANDrop v2 interoperability. Full compatibility with LANDrop remains unverified. ShareCraft is unaffiliated with SkyArc LLC and does not redistribute LANDrop binaries or assets.

The project license is pending.
