# Discover ShareCraft devices across VLANs

Use this mode when clients have IP routes to each other but broadcast discovery stays inside each VLAN. Only the directory needs a fixed address. Clients automatically register with a signed heartbeat. The server uses the connection's source IP and the advertised TCP port. Files, text and profile photos travel directly between devices. Normal transfer approval and identity checks still apply.

## Run the server

Use a release that includes `sharecraft-signaling-linux-x86_64`, `sharecraft-signaling-windows-x86_64.exe`, `sharecraft-signaling-macos-x86_64` or `sharecraft-signaling-macos-aarch64`. Verify the download against SHA256SUMS. On Unix, make the downloaded binary executable. For a source build, run `cargo build --release --features signaling-tls --bin sharecraft-signaling`.

Save this example as `lan.json`. Replace the address with the server's private IPv4 interface and list only trusted client networks.

```json
{
  "listen": "192.168.1.20:52639",
  "allowed_networks": [
    "192.168.1.0/24",
    "192.168.4.0/24",
    "192.168.5.0/24"
  ],
  "heartbeat_interval": 10,
  "device_timeout": 30
}
```

Supply a TLS server certificate with a matching subject alternative name, its unencrypted PKCS#8 DER private key readable only by the service account, and any intermediate DER certificates in issuer order. For private CA fingerprint verification, include the issuing CA in the chain. For example, on Linux with a directly issued certificate, run

```sh
./sharecraft-signaling-linux-x86_64 --lan lan.json server.der server-key.pk8 ca.der
```

On Windows use `.\sharecraft-signaling-windows-x86_64.exe` with the same arguments. Keep the private key on the server. Restart the service after changing the policy. Use a separate process and port for the existing allowlisted WebRTC signaling mode.

## Connect each desktop

1. Permit TCP 52639 from the allowed client networks to the directory. Permit direct client-to-client TCP on the configured receiving ports (default 52638). Preserve client source addresses between VLANs. UDP forwarding is unnecessary.
2. Copy the server address and certificate name as one line, for example `192.168.1.20:52639 discovery.example.org`. By default the desktop verifies the server using system trust.
3. For a private CA outside system trust, append a space and the CA certificate's 64 hexadecimal SHA-256 digits. Obtain them independently from your administrator or run `openssl dgst -sha256 ca.der` on a trusted copy and copy only the digest.
4. In **Settings → Network → Routed LAN discovery**, select **Paste server settings**. Verify the address and TLS name, then enable **Discover devices across VLANs**. Enable LAN visibility and keep the receiver running.
5. Open **Nearby devices**. Allow one heartbeat cycle for both clients to see each other. If devices appear but transfers fail, check the inter-VLAN route, client firewalls and receiving ports.

## Scope and privacy

Any device on an allowed subnet can register its own identity and see other registered devices' names, keys, platforms, endpoints and optional avatar checksums. Exclude guest networks. This mode has no per-device administrator approval. Do not expose the directory to the public Internet.

The server accepts 1–128 canonical private IPv4 networks and up to 256 active identities. Heartbeats default to 10 seconds (5–60 supported). Expiry defaults to 30 seconds (at least twice the interval and at most 300 seconds). The server excludes expired entries on the next registration. Disabling discovery, hiding the device or pausing the receiver stops future heartbeats. Other clients may still show cached entries briefly after expiry.

Local discovery works independently. Only updated ShareCraft clients register with the directory. LANDrop peers still rely on local discovery.
