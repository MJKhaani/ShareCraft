# Native release signing and package repositories

Normal main/PR builds use no production signing credentials. The default tagged
release keeps the 17 preview artifacts. Signing is opt-in and never falls back
to unsigned output once enabled. Tagged releases remain prereleases while the
project is in alpha.

## Configure native application signing

Create a protected GitHub Actions environment named `native-release-signing`.
Restrict deployment to trusted version tags and require reviewer approval where
available. Set the following environment values (do not commit or send keys in
chat). Enable the repository variable `SHARECRAFT_SIGNED_RELEASE=true` only when
all required credentials are configured.

| Environment kind | Name | Value |
|---|---|---|
| Secret | SHARECRAFT_WINDOWS_PFX_BASE64 | One-line base64 of an exportable trusted code-signing PFX |
| Secret | SHARECRAFT_WINDOWS_PFX_PASSWORD | PFX password |
| Variable | SHARECRAFT_WINDOWS_PUBLISHER | Exact certificate Subject |
| Variable | SHARECRAFT_WINDOWS_TIMESTAMP_URL | Trusted HTTPS RFC 3161 timestamp endpoint |
| Secret | SHARECRAFT_MACOS_P12_BASE64 | One-line base64 Developer ID Application P12 |
| Secret | SHARECRAFT_MACOS_P12_PASSWORD | P12 password |
| Secret | SHARECRAFT_MACOS_NOTARY_P8_BASE64 | One-line base64 App Store Connect team API private key |
| Variable | SHARECRAFT_MACOS_NOTARY_KEY_ID | Team API key ID |
| Variable | SHARECRAFT_MACOS_NOTARY_ISSUER_ID | Team API issuer UUID |
| Variable | SHARECRAFT_MACOS_SHARE_TEAM_ID | 10-character Apple Developer Team ID |

Windows signs the MSIX using the certificate matching the stated publisher,
requires a timestamp, verifies with SignTool and runs the installer identity
and version preflight. No root certificates are installed by the workflow.
A hardware-backed or cloud-only signing credential cannot be exported as PFX;
such providers need an alternative signing adapter. Public trust is not
created by this automation. For sideload MSIX versions use
`vMAJOR.MINOR.PATCH`, `-alpha`, `-beta`, `-rc` or the corresponding `.N`
suffix (N between 0 and 16382). The four-part native version preserves
prerelease/production ordering. This is not a Microsoft Store version scheme.

macOS builds the Share Extension into each architecture's app, signs nested
code then the host, submits the signed DMG to Apple's notarization service,
requires acceptance, staples, verifies the ticket and checks the mounted
bundle. This requires an Apple Developer ID and the correct team/App Group
capabilities. Signing workflows pin their action revisions and delete temporary key material; do not enable
debug tracing with secrets. Credentials are used only on protected tagged jobs.

The three signed artifacts are distinctly named `*-signed.msix` and
`*-signed.dmg` alongside the original portable previews. Prefer signed
installers rather than unsigned copies. Use install-msix.ps1 with the configured
publisher, or the Windows package installer. A valid timestamp and signature
are not proof that every user's system will permit installation.

## Configure signed package-manager repository snapshots

Create a separate protected environment named `native-repository-signing`.
Use an isolated release signing key, not a personal key. Enable repository
variable `SHARECRAFT_SIGNED_REPOSITORIES=true` only after configuring all values.

| Environment kind | Name | Value |
|---|---|---|
| Secret | SHARECRAFT_REPOSITORY_KEY_BASE64 | One-line base64 of an exported OpenPGP v4 signing private key (APT/RPM) |
| Secret | SHARECRAFT_REPOSITORY_KEY_PASSWORD | Key passphrase, if any |
| Variable | SHARECRAFT_REPOSITORY_KEY_FINGERPRINT | Full 40-hex primary key fingerprint |
| Secret | SHARECRAFT_FREEBSD_REPO_RSA_BASE64 | One-line base64 unencrypted RSA private PEM accepted by pkg repo (FreeBSD only) |
| Variable | SHARECRAFT_FREEBSD_REPO_PUBLIC_SHA256 | 64-hex SHA-256 of the corresponding public PEM from openssl rsa -pubout |

The native repository jobs create one-version snapshots, not a rolling or
mirrored repository. APT indexes and Release metadata are generated with
native Debian tools and signed; RPM payloads and repomd.xml are signed using
Fedora's native rpm/createrepo tools; the FreeBSD pkg catalogue is signed natively
and verified with a separate pkg database. Public keys and fingerprints are
included, never signing private keys. Main CI uses ephemeral throwaway keys to
exercise repository creation. Never trust those keys as release keys.

When enabled, the release attaches the following archives:

- `sharecraft-repository-apt.tar.gz`
- `sharecraft-repository-rpm.tar.gz`
- `sharecraft-repository-freebsd.tar.gz`

With both signing switches enabled, the release gate requires exactly 23
payloads plus the generated SHA256SUMS. A signing failure prevents publication.

### Deploy a repository

Release archives are deployment-ready snapshots, not live HTTPS package feeds.
Extract each archive into an isolated versioned directory on a trusted HTTPS
static host; publish the directory atomically and use a stable URL only after
validation against the intended OS/ABI. Verify the publisher's key fingerprint
through an independent trusted channel before installing its public key.
A key included in the same archive is not independent proof of trust.

Example APT source (.sources format), after separately trusting the key:

```
Types: deb
URIs: https://YOUR-HOST/sharecraft/apt/
Suites: preview
Components: main
Architectures: amd64
Signed-By: /etc/apt/keyrings/sharecraft-archive-keyring.gpg
```

Example Fedora .repo after publishing a matching signed RPM snapshot:

```
[sharecraft-preview]
name=ShareCraft preview
baseurl=https://YOUR-HOST/sharecraft/rpm/
enabled=1
gpgcheck=1
repo_gpgcheck=1
gpgkey=https://YOUR-HOST/sharecraft/rpm/RPM-GPG-KEY-ShareCraft
```

Example FreeBSD local repository configuration:

```
ShareCraft: {
  url: "https://YOUR-HOST/sharecraft/freebsd/",
  enabled: yes,
  signature_type: "PUBKEY",
  pubkey: "/usr/local/etc/pkg/sharecraft-repo.pub"
}
```

Maintain the target-specific ABI, dependency and release channels. No
unverified repository or trust-store modifications are performed automatically.

## Native desktop acceptance (requires real desktop sessions)

Use a disposable user account and non-sensitive sample files. On Windows 11,
install signed MSIX, verify modern Explorer menu from multi-file and folder
selections, stage in locked/unlocked and already-running app, inspect native
share status, confirm no automatic send, then remove the package and verify
its menu disappears. Test Startup Apps consent and disabled-by-user policies.
On macOS Intel and ARM, install the notarized DMG app in Applications, enable
the Share Extension in system settings, test Finder share and alternate
document-open events (nested folders and Unicode), confirm staged selection is
reviewed, and check Login Items approval. Remove the app and verify the OS
updates registration. On GNOME and KDE (Linux/FreeBSD), install the native
package, check the read-only launcher row, independently register/remove the
file-manager entry and autostart, test logout/login, tray, native notification
permission, and peer drop targets. Verify uninstall does not remove user data.
Record OS version, desktop/shell version, package hash, and expected/observed
behavior. Native CI does not substitute for graphical acceptance.
