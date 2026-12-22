# Diagnostics

## Desktop logging

Open **Settings → Diagnostics**. The default is Info with OS logging enabled. Settings take effect immediately. To reproduce a failure, choose Debug, run the operation once, then select **Copy diagnostic report**. Change back to Info afterward.

| Level | Additional events |
| --- | --- |
| Off | No new events go to either output. Existing records remain. |
| Error | Failures, operation or transfer stage, error category, OS code when available |
| Warn | Declined transfers and rejected drops |
| Info | Startup, shutdown, receiver and queue changes, completed transfers and test events |
| Debug | Transfer phases, drop counts, queue changes and job IDs, discovery counts and notification submissions |
| Trace | Scan boundaries and settings writes |

The OS switch is independent of the rotating file output. **Write test event** requires Info or higher. **Show logs** opens the location of `desktop.log`. A background worker writes events through a bounded queue, rotates at about 1 MiB and keeps `desktop.log.1`. Select a level from the icon strip to change the logging threshold immediately. The OS decides which events it retains. A submission can succeed even if the OS discards it.

| Platform | Where to look |
| --- | --- |
| Windows | Event Viewer → Windows Logs → Application. Filter by source ShareCraft. Check Details for the message if the portable executable has no registered message resource. |
| macOS | Console or `log stream --level debug --predicate 'subsystem == "com.sharecraft.desktop"'` |
| Linux | System journal or local syslog. On systemd try `journalctl --since "10 min ago" --grep ShareCraft`. |
| FreeBSD | Inspect the local syslog destinations configured in `/etc/syslog.conf`. |

**Run checks** validates the saved configuration, tests the authenticated single-instance handoff without staging files, refreshes login registration and checks TCP loopback, local UDP broadcast configuration and multicast membership. It creates and removes temporary probe files in the receive, configuration and log directories. A passing result cannot establish that another machine can reach the listener through its firewall.

**Test file picker** discards the dialog result. **Check saved credential** is available for persistent identities and may trigger OS authorization. These two tests run only on request. The report includes their latest status and the number of held jobs and free slots. Debug events link a waiting queue ID to the transfer ID assigned at dispatch. They omit paths and recipient names.

The copied report includes the build, platform, status counters, local check results and up to 100 recognized records from the current file. Job numbers are local to this process. Logs exclude file paths, names, messages, device keys, verification codes and credentials. Additional metadata retained by OS logging services follows the local system policy.

## CLI diagnostics

Run sharecraft doctor and sharecraft --version; then sharecraft probe with a LANDrop peer visible on the same LAN. Doctor currently checks local UDP broadcast/multicast membership and TCP loopback. A PASS does not prove remote access. Use a trusted LAN; no firewall changes are automatic. A probe is unauthenticated; manual IP and a verified public key are required for send-text.

| Platform | Default log directory | Local commands |
|---|---|---|
| Windows | %LOCALAPPDATA%\ShareCraft\Logs | Get-Content "$env:LOCALAPPDATA\ShareCraft\Logs\sharecraft.log" -Tail 100; Get-NetUDPEndpoint; Get-NetTCPConnection; Test-NetConnection PEER -Port 52638 |
| macOS | ~/Library/Logs/ShareCraft | tail -n 100 ~/Library/Logs/ShareCraft/sharecraft.log; lsof -nP -iUDP:52637; nc -vz PEER 52638 |
| Linux | $XDG_STATE_HOME/sharecraft/logs or ~/.local/state/sharecraft/logs | tail -n 100 ~/.local/state/sharecraft/logs/sharecraft.log; ss -lunp; ss -ltnp; ip addr |
| FreeBSD | same XDG convention | sockstat -4 -l; ifconfig; nc -vz PEER 52638 |
| OpenBSD/NetBSD | same XDG convention | netstat -an; ifconfig; nc -vz PEER 52638 |

Set SHARECRAFT_LOG_DIR to override (PowerShell: $env:SHARECRAFT_LOG_DIR='C:\Temp\ShareCraft'; POSIX: export SHARECRAFT_LOG_DIR=/path). Log records contain Unix timestamp and event; approximate 1 MiB rotation retains previous file. Current logs are best-effort and not multi-process coordinated. Check console for detailed error. Share only redacted logs, OS/version, commands and reproduction steps; don't share keys, codes or content. On Windows inspect firewall private-network rules; macOS verify Local Network permission if offered; Linux/BSD check host firewall, multicast interface, VLAN/client isolation. UDP 52637 and selected TCP port are separate. No internet required for direct TCP. The initial receiver does not announce itself; use its printed address/key.

## Milestone 1 commands and troubleshooting

- Run sharecraft identity-init to create a passphrase-encrypted key; identity-show displays the public key. Do not delete a key unless intentionally resetting device identity. A lost passphrase is not recoverable. Back up the encrypted identity file securely. SHARECRAFT_IDENTITY overrides the file path; default Windows %APPDATA%\ShareCraft\identity.scid, macOS ~/Library/Application Support/ShareCraft/identity.scid, Linux/BSD $XDG_CONFIG_HOME/sharecraft/identity.scid (or ~/.config/sharecraft/identity.scid). No native keychain yet. A missing default identity uses an ephemeral key; a missing explicit override fails closed.
- Run sharecraft serve 0.0.0.0:52638 EXISTING_PRIVATE_DIRECTORY to advertise and accept transfers serially; use serve-hidden for direct TCP only, or receive for one-shot direct IP. UDP port 52637 must be free for visible operation; direct IP still works if multicast discovery fails. On multi-NIC hosts set SHARECRAFT_INTERFACE to a local IPv4 address to restrict discovery; restart after network changes. Probe sends on all eligible non-loopback IPv4 interfaces by default.
- Compare the verification code with the sender/receiver over a trusted channel before typing it. A code mismatch or changed public key should abort the transfer. Never include codes in issue logs.
- File transfers: sharecraft send-files IP:PORT PUBLIC_KEY FILE_OR_FOLDER [...]. The receiver must explicitly accept after verifying the session. Limit 1024 files/10 GiB, 32 levels, 256 KiB sender chunks; normal errors remove the unique batch directory. Existing files are never overwritten. Empty directories, symlinks, special files and unsafe names are not supported. Destination paths may appear in console output, not event logs.
- On disk-full, permission, disconnect, or invalid-path errors, check the console and free space before retrying. After Ctrl+C or a crash, inspect ShareCraft-transfer-* directories within the chosen download root and remove confirmed incomplete batches manually; no automated deletion of possibly valid batches. Sender success means bytes sent, not confirmed delivery. Check receiver output for completion.
- In the logs look for discovery responder started/unavailable, incoming/outgoing handshake authenticated, file send/receive approved, file receive completed, incoming transfer failed. These events are intentionally redacted; copy a relevant console error only after checking it for private paths.

## Managed transfers and recovery
Use sharecraft manage 0.0.0.0:52638 PRIVATE_DIRECTORY. The same process accepts incoming connections and outgoing send-text/send-files commands. list displays job IDs, phases and byte progress. verify ID CODE requires matching codes on both peers. accept ID/reject ID respond to local incoming offers; cancel ID interrupts a job; quit requests cancellation of all active jobs. Four active jobs maximum; a fifth is refused, not silently queued. Approval timeout 90 seconds. Network deadline one hour; idle reads 120 seconds, writes 30 seconds. Direct bind to a specific IP disables discovery. The CLI logs redacted job IDs and phases; console output contains private data, review before sharing.

On every platform, completed batches contain a files subdirectory. .partial means incomplete or active. Run sharecraft recover-list PRIVATE_DIRECTORY to enumerate candidates; stop all receivers before inspecting/removing abandoned batches. This command never removes data. If a job reports bytes sent, confirm on the receiver (v2 does not send final receipt). In-memory history is discarded at exit.

## Persistent settings and redacted history
State lives under %APPDATA%\ShareCraft (Windows), ~/Library/Application Support/ShareCraft (macOS), or $XDG_CONFIG_HOME/sharecraft (Linux/BSD; ~/.config/sharecraft fallback). SHARECRAFT_CONFIG_DIR overrides settings.json and history.json; SHARECRAFT_IDENTITY independently selects identity storage. settings shows configuration; settings name/listen/download/visible/history VALUE changes it, and start uses saved settings. History is disabled by default; settings history true enables it for managed jobs on next start. history and history clear inspect/reset history. Disable history and clear it if no longer wanted; disabling alone does not remove old records. Stop all managed processes before modifying state or clearing history. Back up invalid files before repairing; unknown schemas are not silently reset. Never share settings.json without checking trusted labels, public IDs and local paths. history.json omits those fields. Windows cancellation now checks every 250ms during blocked reads; writes may still take up to the configured 30s idle timeout if shutdown cannot interrupt them.

## GPUI preview
Start the desktop executable from a terminal so identity unlock and startup failures are visible. Set a private download directory with CLI settings download before launching. If launch fails, check whether another ShareCraft process is holding the configured TCP port. Linux: check DISPLAY/WAYLAND_DISPLAY, Vulkan driver, fontconfig and file-picker portal. macOS: Xcode/Metal build tools and local network permission. Windows: MSVC SDK and local firewall. FreeBSD: graphics driver and X11/Wayland/Vulkan dependencies. OpenBSD/NetBSD: use the CLI for now. The Diagnostics page shows active listener, discovery status, identity mode, paths and a read-only incomplete-batch count. Review console/output for private data; GUI redacted event-file logging remains pending. See docs/DESKTOP.md for the manual test checklist.

## Desktop startup

The wizard can create or unlock an identity. Invalid settings are preserved for repair. Use one desktop writer per log directory. The CLI writes `sharecraft.log` separately.

## Graphical identity and keychain
The welcome screen now accepts masked passphrases and optionally remembers the unlock credential through GPUI's OS keychain API. The portable identity.scid format and CLI unlock remain compatible. A random per-file salt identifies the credential slot; no secret is stored in settings or logs. If the native keychain is unavailable, unlock manually. macOS: check Keychain access; Windows: Credential Manager; Linux/FreeBSD: check the desktop Secret Service/session credential backend. The app does not change keychain policy or fall back to plaintext. Removing the saved credential leaves the encrypted file intact. If creation succeeded but the listener failed, retry as an existing identity. Do not delete identity.scid as a troubleshooting step. Retain the original passphrase for recovery.

## Staged sending and settings
Dropped paths and picker selections do not create a transfer until Send files is pressed. Choose a recipient, review the staged list, and check Transfers for validation or network errors. If native file drop is unavailable on a desktop backend, use the picker. Invalid device name/listening address is rejected; changes to listener settings require restart. Light/dark theme is persisted. The minimal text fields are keyboard-only and do not yet implement IME or caret editing.

## Native launch packages
Use sharecraft-desktop --version to check a packaged executable without starting the receiver. Verify release SHA256SUMS before extracting. macOS app bundles are unsigned/unnotarized; OS policy may block launch. Windows archives are portable unsigned executables, not MSI installers. Linux/FreeBSD require compatible system graphics libraries and session services; desktop entry requires executable on PATH. Subsequent desktop invocations using the same config root forward to the primary instance. The CLI is separate; avoid using the same receiver port/config root concurrently. Paths are staged, never automatically sent.

## Desktop instance troubleshooting
The configuration root contains desktop-instance/owner.lock and desktop-instance/endpoint. The lock file may remain after exit; this is normal, and its existence does not indicate a live instance. Never delete or replace it while ShareCraft is running. The endpoint contains a temporary IPC authentication key; never share it or include it in diagnostic exports. Unix desktop-instance permissions must be 0700, endpoint 0600; Windows depends on private per-user config-directory ACLs. Use a local user-controlled directory, not a shared or network filesystem. If forwarding fails, check the existing GUI, configuration path and permissions, then close it normally and retry. Do not delete identity.scid. IPC requests are authenticated, bounded and staged only; a successful launch confirms enqueue, not sending. No CLI lock or tray support yet.

## File-manager integration
Windows portable Send To and Linux/BSD XDG/KDE/GNOME registration are opt-in from Settings > System integration; see DESKTOP.md. If menu entries do not appear, check the current user Send To folder or XDG data directory, desktop-environment service-menu support, and executable location. Do not overwrite unrelated shortcuts. Uninstall before moving the package. On Linux/BSD verify tar member execute modes; archive permissions are normalized to target OS, independent of the packaging host. Existing-instance forwarding reports enqueue only; inspect the primary window before sending.

## Windows 11 primary context-menu preview
The optional x64 MSIX contains the COM handler registered through package identity; portable builds support Show more options and Send To. See [Explorer setup](DESKTOP.md#file-explorer-on-windows-11) for the available routes. Unsigned CI MSIX files must be signed with a trusted publisher before installation. Verify registration using `Get-AppxPackage -Name ShareCraft.Desktop`; if the modern command does not appear, check package signature, architecture, publisher and Windows version, then sign out and back in. Do not disable the modern menu. Check the app diagnostics after launch; the COM handler performs no transfer and does not log selected paths. Extremely long selections may exceed the Windows process command-line limit; split them into smaller batches. Packaged-versus-portable identity/config path behavior requires native validation.

## Background mode and tray
Check the tray status under Settings → Diagnostics. On Windows check notification area overflow. On macOS check the menu bar. Linux and FreeBSD require a session D-Bus and a compatible StatusNotifierItem host. ShareCraft checks for a desktop tray host on Linux and FreeBSD every 30 seconds. Failed registration retries at the same interval. Closing exits until registration succeeds. If background operation is enabled after unlock, use Open ShareCraft or launch the app again to restore it. Use Quit to stop the unlocked receiver.

## Native notifications and Finder open events
Enable notifications and select Send test notification. Check Diagnostics for last submission status; NotificationSubmitted/NotificationFailed are redacted event names, not proof a banner was visible. Windows portable executable lacks package AUMID; use the signed MSIX preview for native toasts. macOS use ShareCraft.app with OS notification authorization. Linux/FreeBSD check session D-Bus and desktop notification service. Check OS Do Not Disturb settings. Wait at least five seconds between tests. Native open accepts local file URLs only; if Finder cannot offer Open With, try explicit open -a ShareCraft with a local path or use the picker. Queue saturation is reported without logging file URLs; retry with smaller batches. Never share verification codes or identity files in a diagnostic export.


## Native system integration diagnostics
Use Settings > System integration > Refresh registration status or `sharecraft-desktop --integration status`. Registered means the managed entry matches the current binary, not that the desktop shell has refreshed its menu. Repair recommended means a managed entry differs; Enable/Repair rewrites it. Unmanaged entries and unexpected symlinks/reparse points are left untouched. On Linux/FreeBSD inspect XDG_DATA_HOME/applications, kio/servicemenus, nautilus/scripts and XDG_CONFIG_HOME/autostart (defaults ~/.local/share and ~/.config). On portable Windows inspect the per-user Programs, SendTo and Startup known folders. The normal unlock screen opens at login. Disable through the app before moving/removing the package. No Python or PowerShell needed for portable registration. The optional signed MSIX is installed using Windows package tools; see DESKTOP.md. No identity file deletion or OS trust bypass.

### Signed-app login integration
On macOS 13+, use a code-signed ShareCraft.app, check System Settings > General > Login Items and refresh status in the app. Raw binaries and older systems report unavailable. On installed Windows MSIX, check Settings > Apps > Startup or Task Manager Startup apps; ShareCraftLogin starts disabled and user/policy decisions are respected. Do not use portable shortcuts to bypass a disabled packaged startup task. Native state queries can fail if OS services or signatures are unavailable; consult package signing and runtime prerequisites. No secrets are included in registration status.

### Selection check and transfer speed
Use Check selection size and files to inspect local metadata and identify source planning failures before sending. Check permissions, supported portable filenames, duplicate paths, symlinks/reparse points, file count (1024), depth and total size (10 GiB). A successful check is advisory: filesystem contents may change. A speed estimate appears only when a live transfer has measurable payload progress; stalled or short transfers may never show a usable estimate. Outgoing bytes sent do not establish receipt of a v2 file batch. No preflight paths, speed samples or ETA are written to diagnostic logs.

### Outgoing queue diagnosis
Check Transfers > Queued for pause state, recipient and removal controls. A queued job waits for a free shared active slot. WouldBlock at manager spawn indicates slot exhaustion; other launch errors pause the queue. Review or remove the job before resuming. No queued paths, text or keys appear in diagnostic logs. Cancel all clears queued work and requests active cancellation; a blocking filesystem operation may delay active cancellation. No automatic failed-network-job retry or byte-offset resume.

### Approval review
Use Transfers > Needs review, or managed CLI `review ID`, before accepting. The countdown uses the core's existing 90-second approval timeout. An expired or already-submitted prompt is no longer actionable. Review pages do not renew the deadline. If a peer disconnects, the worker may leave the prompt and report a failed job; inspect the current transfer state. No offered filenames or key material are added to diagnostic logs.

### Published and incomplete batch inventory
Diagnostics > Received batches refreshes a read-only, bounded inventory off the GUI thread. Published indicates a recognized batch wrapper with `files` and no `.partial`; incomplete/active indicates `.partial` and no `files`. Both-present, symlink/reparse, unrelated and malformed entries are excluded. A published structure does not prove current integrity or historic transfer origin. A limited scan is not exhaustive and is not sorted by recency. Recheck state when revealing a directory; refresh if it changed. CLI `batch-list DIR` provides the same bounded inventory. Never automatically remove partial batches or treat an active partial as abandoned. No batch paths are added to persisted diagnostics.

### Direct and saved endpoints
If discovery fails, use Direct connection with the peer's actual numeric IP:PORT and canonical public key, obtained over a separate trusted channel. IPv6 addresses require brackets. The endpoint parser does not perform DNS or reachability checks. Saved endpoints can become stale after network changes; explicitly enter/select the new address, verify the identity during a transfer and update the saved endpoint if appropriate. Removing a saved endpoint does not cancel an existing transfer or queue entry. Inspect the active/queued transfer controls separately. No endpoint/key material is added to diagnostic log events.

## Connectivity and recovery

- **Waiting for LAN** means the responder has no eligible IPv4 interface. Check Wi-Fi, VPN routing and any SHARECRAFT_INTERFACE override. Memberships refresh every five seconds. A stopped responder retries after up to ten seconds while sharing remains enabled.
- **Remote devices** shows a countdown after a signaling failure. Retry now reconnects signaling only. After five consecutive failures, use Connect. If ICE gathers no candidates, check for a non-loopback interface or an authenticated TURN relay. A virtual network test verifies the encrypted channel independently of host network access.
- If backup fails, choose a writable private folder without an existing ShareCraft-identity.scid. If the source changed after unlock, restart and verify the active identity. A failed backup restore leaves existing identity files intact. Deleting a keychain item cannot recover the original passphrase.
- Disabling result notifications invalidates pending result actions. Windows retries notification initialization on the next request. Use the test alert and check the OS notification settings if no banner appears.

## One-way LAN discovery

If Windows sees the Mac but the Mac cannot see Windows, first check the border around the Windows sidebar picture. A hidden machine can scan for others. Click its picture, then enable **Visible to nearby devices** on a trusted LAN. For discovery in both directions enable visibility on both machines. Visible desktops send an announcement every five seconds and can receive announcements even when automatic scanning is off.

If both indicators pulse green, check that both machines are on the same LAN, with local network access enabled for ShareCraft. Client isolation or filters on UDP 52637 can prevent discovery. Successful discovery does not establish that the configured TCP listening port is reachable.

### Windows discovery error 10013

If Windows denies the UDP 52637 bind or another process holds the port, a visible desktop keeps advertising its TCP endpoint every five seconds from temporary UDP ports. Settings → Network shows the fallback status. Click Refresh on Windows to include the endpoint in an outgoing scan that a listening Mac can observe. Pause or hide the receiver to stop advertising. ShareCraft retries the normal listener after about 30 seconds.

Check that both devices have LAN visibility enabled and the Mac has local network access. On Windows, inspect UDP reservations with `netsh interface ipv4 show excludedportrange protocol=udp` and current listeners with `Get-NetUDPEndpoint -LocalPort 52637`. Check the private network firewall policy for ShareCraft. The fallback cannot override blocked outbound traffic or allow incoming TCP connections through a firewall.
