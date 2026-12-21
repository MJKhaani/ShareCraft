# Native release signing and package repositories

Normal main/PR builds use no production signing credentials. The default tagged
release includes 21 development/preview artifacts. Signing is opt-in and never falls back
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

With both signing switches enabled, the release gate requires exactly 27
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

## Free development distribution (no purchased credentials)

The default main and tagged builds create a separate
`sharecraft-desktop-windows-x86_64-development.zip` archive. On the isolated
GitHub-hosted Windows runner, the development build creates a non-exportable
self-signed code-signing key valid for 90 days, trusts only its exact public
leaf in LocalMachine Trusted People, signs the MSIX, exercises install,
upgrade, downgrade rejection and removal, and cleans up registration, trust
and key. The ZIP contains the signed MSIX, its **public** CER,
installer script, README and SHA256SUMS. The hosted runner is not a real
Windows 11 Explorer desktop session; visual context-menu acceptance remains
separate. The unsigned package remains in the portable ZIP for validation.

### Install on a disposable Windows 11 test machine

Download the development ZIP from a trusted ShareCraft CI run or release.
Verify the release SHA256SUMS and then its internal SHA256SUMS. Independently
verify the expected public certificate SHA-256 before trusting it. Run the
following in an elevated Windows PowerShell session, in the extracted folder,
only after making that verification:

```powershell
Get-FileHash .\ShareCraft-Development.cer -Algorithm SHA256
$cert = Import-Certificate -FilePath .\ShareCraft-Development.cer -CertStoreLocation Cert:\LocalMachine\TrustedPeople
.\install-msix.ps1 -Package .\ShareCraft-x64.msix
```

Never install development certificates into Trusted Root Certification
Authorities. When testing is over, remove the package and exact trusted leaf:

```powershell
.\install-msix.ps1 -Action Remove
Remove-Item -LiteralPath "Cert:\LocalMachine\TrustedPeople\$($cert.Thumbprint)"
```

Do not remove a certificate that was trusted independently before the test.
Every development build generates a fresh signing key; a subsequent build
requires verification/trust of its own public certificate. Development builds
are not timestamped or publicly trusted, and expire with their certificate.

The normal macOS DMG preview now uses an ad-hoc-signed app bundle and checks
its signature on the mounted image. It is not notarized, has no Developer ID
identity, and cannot provide the production App Group Share Extension.
Gatekeeper/application policy may prevent normal installation from a download;
do not disable system-wide security protections. The native Share Extension
source/bundle fixture still receives CI coverage separately.

Default release/CI snapshots also include:

- `sharecraft-development-repository-apt.tar.gz`
- `sharecraft-development-repository-rpm.tar.gz`
- `sharecraft-development-repository-freebsd.tar.gz`

These are signed with **fresh test keys** in disposable runners. The OpenPGP
keys expire after 90 days. Never use these keys as a stable production trust
anchor; verify the correct public fingerprint for each test snapshot. No
private signing keys are distributed. Package manager and repository tests
perform build/verification and, for APT/FreeBSD, isolated index access.

### Generate persistent repository signing keys for free

For a stable repository someday, generate keys on a trusted workstation:
```bash
bash scripts/init_repository_keys.sh "$HOME/sharecraft-repository-keys"
```

The script creates a private directory and passphrase-protected OpenPGP key
with a two-year expiry, a FreeBSD RSA private PEM for the native pkg signer,
and public keys/fingerprints. It does not upload any files or configure GitHub.
Back up private keys securely. Follow the protected signing environment
configuration above if you choose to use these persistent keys. This does not
require a commercial code-signing certificate or a paid account.
