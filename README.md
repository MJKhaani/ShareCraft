# ShareCraft

Independent Rust desktop file and text sharing application targeting LANDrop v2 wire interoperability. Desktop only: macOS, Windows, Linux and BSD. A separate GPUI desktop preview now consumes the portable networking core.

## Development preview

Build: `cargo build --release`.

Initialize a reusable, password-encrypted identity on each device (optional; otherwise ephemeral):

```sh
cargo run -- identity-init
cargo run -- doctor
cargo run -- identity-show
```

On the receiving computer create a private directory and run:

```sh
mkdir received
cargo run -- serve 0.0.0.0:52638 received
```

On the sending computer:

```sh
cargo run -- probe
cargo run -- send-text 192.168.1.20:52638 BASE64_PEER_PUBLIC_KEY "Hello"
cargo run -- send-files 192.168.1.20:52638 BASE64_PEER_PUBLIC_KEY report.pdf Pictures
```

Compare the displayed verification codes over a separate trusted channel and type the matching code on both computers. The receiver separately consents to each transfer. Replace the example address and public key with the discovered values; discovery does not prove identity.

`serve-hidden` disables discovery; `receive` and `receive-text` are one-shot direct IP commands. Set SHARECRAFT_DEVICE_NAME to customize advertised name, SHARECRAFT_INTERFACE to select a discovery IPv4 address, SHARECRAFT_IDENTITY to use an explicitly initialized encrypted identity file.

Each accepted file batch is staged in a unique private directory inside the chosen existing download root. Completed content is published as the `files` subdirectory; `.partial` identifies an interrupted or active batch. No overwrites, no symlinks, no remote permissions restored. Directory trees supported for regular files; empty directories are not represented by v2. Up to 1024 files and 10 GiB per batch. Do not choose a shared writable destination. v2 has no final delivery receipt. Ctrl+C or a system crash can leave a partial batch; `recover-list DIR` lists candidates without deleting them. No native keychain or WebRTC yet; the separate graphical preview has explicit clipboard actions. No claim of interoperability until real LANDrop tests.

See PROGRESS.md, PROJECT.md, docs/DIAGNOSTICS.md and [the corrected detailed specifications](docs/detailed/README.md). No original LANDrop executable, JavaScript, images or dependencies are distributed. LANDrop is a separate product by SkyArc LLC; no affiliation is implied.

## Managed background transfers

Run `cargo run -- manage 0.0.0.0:52638 received` on each device (separate hosts, or distinct direct-IP ports on one host). The command accepts up to four concurrent incoming/outgoing jobs without blocking on a terminal prompt.

Commands: list, verify ID CODE, accept ID, reject ID, cancel ID, send-text IP:PORT PUBLIC_KEY TEXT, send-files IP:PORT PUBLIC_KEY ["file","folder"], quit. A non-wildcard bind does not advertise via discovery. Verification is mandatory; the receiver also approves individual text/file requests. Approval expires after 90 seconds. The job list is an in-memory UI-ready snapshot, not durable transfer history. quit cancels jobs and attempts a bounded graceful shutdown. Use a private download directory. See the separate graphical preview below.

## Saved settings and verified devices
```sh
cargo run -- settings name "My Desktop"
cargo run -- settings download received
cargo run -- settings visible true
cargo run -- settings history true
cargo run -- start
```
Use settings without arguments to inspect values. Saved startup is hidden by default; visibility must be enabled. History is opt-in, and records only terminal outcome, timestamp, direction and byte counts. In managed mode, remember ID LABEL saves a manually verified public key as an address-book entry; trusted lists entries and forget KEY removes one. Saved peers still require verification and transfer approval. history displays retained records; history clear resets them. Use only one writer per config directory, and stop managed services before editing settings or clearing history. No OS keychain yet.

## GPUI desktop development preview

Configure a private existing receive directory and optionally initialize an encrypted identity using the CLI. Then run from a terminal:

```sh
cargo run -- settings download received
cargo run -- settings visible true
cargo run --manifest-path desktop/Cargo.toml
```

The native desktop window includes Devices, Transfers, History, Settings and Diagnostics pages. Refresh scans the LAN; manual peers can be pasted as numeric IP:PORT PUBLIC_KEY. Select a device to send files, folders or clipboard text. The Transfers page shows code verification, separate incoming consent, progress and cancellation. Settings and history use the core's local state. The current listener is started before window creation; changes to saved service settings require restart. A persistent key is unlocked using the launching terminal, not a graphical wizard. Do not run CLI and desktop receivers on the same port/configuration concurrently.

The GPUI crate is isolated from root Cargo.toml so CLI support on all seven targets is preserved. Desktop build preview targets: Linux, Windows, macOS Intel/ARM and FreeBSD. OpenBSD and NetBSD have core/CLI support only; graphical support requires a compatible GPUI backend or separate native frontend. See docs/DESKTOP.md. Desktop CI builds artifacts independently; existing tag release remains CLI-only until native GUI builds and runtime tests are confirmed.

### Graphical startup and diagnostics
Launch the desktop binary directly: its welcome screen allows choosing the receive directory, enabling visibility/history and starting the receiver. An existing encrypted identity still needs terminal passphrase entry; launch from a terminal when using it. The Devices page offers opt-in 20-second auto-refresh while that page is open. History can be cleared in the UI. Diagnostics can copy the last 100 recognized redacted desktop log records. The Linux GPUI dependency repair is local to the desktop crate; see desktop/compat/xattr/README.md.

### Graphical identity setup
The welcome screen creates or unlocks the portable encrypted identity directly (no terminal needed). Choose a passphrase and confirm it, or explicitly select temporary mode on first run. Optional OS keychain storage remembers the unlock passphrase, not an unencrypted identity file. Existing identities cannot be bypassed or silently replaced. Use Unlock using OS keychain or manually enter the passphrase; Remove saved unlock credential removes only the keychain entry. Keep your passphrase independently: OS keychain availability and access policy depend on the platform. The preview password control is masked, keyboard-only, and does not support clipboard paste or IME composition.
