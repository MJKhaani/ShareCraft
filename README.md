# ShareCraft

Independent Rust desktop file and text sharing application targeting LANDrop v2 wire interoperability. Desktop only: macOS, Windows, Linux and BSD. GPUI is planned; networking remains independent of UI.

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

Each accepted file batch is written to a unique private directory inside the chosen existing download root. No overwrites, no symlinks, no remote permissions restored. Directory trees supported for regular files; empty directories are not represented by v2. Up to 1024 files and 10 GiB per batch. Do not choose a shared writable destination. v2 has no final delivery receipt. Ctrl+C or a system crash can leave a partial batch; see diagnostics. No native keychain, persistent trust, GUI, clipboard integration or WebRTC yet. No claim of interoperability until real LANDrop tests.

See PROGRESS.md, PROJECT.md, docs/DIAGNOSTICS.md and [the corrected detailed specifications](docs/detailed/README.md). No original LANDrop executable, JavaScript, images or dependencies are distributed. LANDrop is a separate product by SkyArc LLC; no affiliation is implied.
