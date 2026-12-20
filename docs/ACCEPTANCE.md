# Desktop release acceptance

Use the same full source commit on both devices. Starting an app, passing a
loopback engine test, and transferring between two desktop devices are
separate results. Record not-run cases as such.

## Verified baseline

| Check | Evidence |
| --- | --- |
| Packaged startup on Windows x64 and Intel and Apple silicon macOS | [Native preview runs](https://github.com/MJKhaani/ShareCraft/actions/runs/50583658718) |
| Packaged Linux desktop: code verification, refusal without publication, identical file and copied text, reconnect and disconnect | [Linux graphical job](https://github.com/MJKhaani/ShareCraft/actions/runs/50583658718/job/156082088947) |
| Managed remote file and text on Linux, Windows and both macOS architectures | [Native loopback engine CI](https://github.com/MJKhaani/ShareCraft/actions/runs/50586394427) |

## Windows and Mac desktop transfer

Use separate Windows 11 x64 and Mac desktop sessions on a private LAN.
Download their preview ZIPs from the same run. Check `BUILD.txt` against
the source commit and verify `SHA256SUMS`. Start with disposable profiles,
fresh identities, empty receive directories and dummy data.

1. Enable LAN discovery and check both directions. Hide one device and
   confirm it no longer advertises. Check a direct numeric endpoint with
   its independently verified public key separately.
2. Exchange a dummy file in both directions. Compare codes before approving.
   Reject once and confirm nothing appears under the receive directory;
   accept another time and compare SHA-256 at source and destination
   (`Get-FileHash -Algorithm SHA256` on Windows and `shasum -a 256` on macOS).
   Verify Reveal opens the actual receive directory.
3. Send multiline text with non-ASCII characters in both directions.
   Copy received text and compare exactly, including line breaks.
4. Disconnect during a larger dummy file transfer. Neither peer should
   report successful delivery or publish a partial file. Reconnect and
   explicitly start a fresh transfer.
5. Repeat over the experimental Remote Devices path using the
   [private TLS test procedure](DESKTOP.md#exact-commit-remote-preview-acceptance).
   Keep the test service off the public Internet. Verify separate invitation
   and content consent, reconnect, and that explicit disconnect stops it.

## Windows 11 primary Explorer menu

Follow the [MSIX procedure](DESKTOP.md#windows-11-msix-build-and-installation)
with an authorized trusted signer and an actual Windows 11 x64 session.
Right-click files, directories and a mixed selection. **Send with
ShareCraft** must appear in the primary menu and stage the selection without
sending while the app is stopped, locked, or running. Test installation,
update to a newer four-part version, and uninstall; verify registration is
removed and unrelated data stays intact. The portable **Send To** fallback
does not count.

## Other gates

- Verify Finder file opening, keychain, tray, notifications, keyboard access
  and installer behavior on native sessions.
- Test genuine LANDrop v2 discovery, pairing, file and text in both
  directions; keep evidence separate from ShareCraft-to-ShareCraft tests.
- Verify FreeBSD in a graphical session. OpenBSD and NetBSD CLI builds do
  not establish GUI support.
- Record: commit, OS builds/architectures, transport, scenario, expected
  and observed results, and pass/fail/not run. Do not capture real keys,
  passphrases, personal paths, or private content.
