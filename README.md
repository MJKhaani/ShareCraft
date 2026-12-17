# ShareCraft

Independent Rust desktop file and text sharing application targeting LANDrop v2 wire interoperability. Desktop only: macOS, Windows, Linux and BSD. GPUI is planned; the networking core must stay independent of UI.

## Development preview

```sh
cargo test
cargo run -- doctor
cargo run -- probe
cargo run -- receive-text 0.0.0.0:52638
cargo run -- send-text 192.168.1.20:52638 BASE64_PEER_PUBLIC_KEY "Hello"
```

The receiver prints its ephemeral public key and both peers display a six-digit verification code. Compare codes over a separate trusted channel before consenting. This initial CLI is an engineering preview: identities are ephemeral, one text connection is handled per receiver invocation, and file transfer, GUI, persistent identity, background discovery and WebRTC are not implemented. LANdrop interoperability is not yet runtime-verified. Do not use for sensitive production transfers.

See PROGRESS.md, PROJECT.md, docs/DIAGNOSTICS.md and [the corrected detailed specifications](docs/detailed/README.md). No original LANDrop executable, JavaScript, images or dependencies are distributed. LANDrop is a separate product by SkyArc LLC; no affiliation is implied.
