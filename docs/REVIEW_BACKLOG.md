# ShareCraft code review backlog

Reviewed on 2026-12-22 against [44f4c68](https://github.com/MJKhaani/ShareCraft/commit/44f4c68d6d4ce370d06c32620371f739f533f1b4). The numbers match the original review. Check each box when its acceptance test passes and link the fixing commit beside it.

Start with the three high-priority items before a stable release. The Linux rollback failure was reproduced in isolation. The other items come from source review. Native Windows and macOS upgrade behavior still needs verification.

## High priority

### 01. Preserve the working installation until startup succeeds

The original Unix [installer](../desktop/src/updates.rs) launches the replacement in the background and immediately deletes the backup. In a temporary directory, replacing a working executable with a script whose interpreter was missing produced a launch error, installer exit code 0 and no backup.

Keep the previous version until the new app acknowledges successful initialization for this specific update. On failure or timeout, restore and relaunch the previous version. Retain recovery files if restoration itself fails. Check the same startup contract on Windows and macOS.

**Implemented** — The [Unix](../desktop/src/install_update.sh) and [Windows](../desktop/src/install_update.ps1) installers now wait up to 45 seconds for a per-process startup marker. Linux regression tests cover all four failures and healthy startup. Native macOS and Windows execution remains unverified.

- [x] Test a missing interpreter, an immediate crash, a timeout and a healthy launch. Only the healthy launch may discard the backup. Failed updates must report failure and leave a working installation.

### 02. Preserve signing and installed features across upgrades

The [asset selector](../desktop/src/updates.rs) matches OS and architecture. A generic portable archive can replace a [signed macOS bundle](../.github/workflows/signed-native.yml) or remove [remote preview](../.github/workflows/remote-preview.yml) functionality.

Match package type, release channel and feature set. Verify the expected signing identity for signed builds before replacement. If no compatible asset exists, leave the installation untouched and direct the user to the appropriate distribution channel.

- [ ] Test portable, signed, package-managed and remote-enabled installs against a mixed release. Reject mismatched signatures and incompatible assets before modifying the installed app.

### 03. Expire devices found by active scans

In [poll_scan and merge_discovered](../desktop/src/nearby.rs), a scan result can overwrite a 20-second announcement expiry with `None`. With auto-refresh off, a disconnected device can stay green indefinitely and [avatar fetches](../desktop/src/peer_photo.rs) can keep retrying.

Track the last sighting from either discovery path. Expire automatic entries after a suitable interval and stop their avatar retries. Keep manually added endpoints separate. Preserve the intended recipient of queued transfers.

**Implemented** — [Nearby device handling](../desktop/src/nearby.rs) now expires scan and announcement entries through one path. The desktop regression test covers renewed expiry and manual endpoints. Expired peers leave the avatar fetch loop.

- [x] With auto-refresh disabled, simulate an announcement followed by a scan, then silence. Verify expiry and stopped retries. Repeat in reverse order, with scan-only peers and with a manual endpoint. Fresh sightings must extend visibility.

## Medium priority

### 04. Publish stable tags as stable releases

The [release workflow](../.github/workflows/ci.yml) always passes `--prerelease`. The [stable updater](../desktop/src/updates.rs) filters out every release carrying that flag, even a plain version such as `v1.0.1`.

Derive GitHub prerelease status from the parsed tag and test the publisher and updater together.

- [ ] A stable 1.0.0 client discovers v1.0.1 and ignores v1.1.0-beta.1. A preview client can still discover eligible previews.

### 05. Recover text after failed delivery

[send_draft](../desktop/src/main.rs) clears the editor when a worker starts. The [queue](../desktop/src/send_queue.rs) also releases its copy at dispatch. Connection failure or rejection can leave the sender without a recoverable message.

Keep a bounded in-memory copy per pending job. Offer explicit restore or retry after failure without overwriting newer edits. Clear copies on acknowledgment or discard. Keep message bodies out of logs and history.

- [ ] Test immediate and queued sends through rejection, disconnect and successful delivery. Verify recovery preserves newer drafts and never resends automatically.

### 06. Keep profile edits responsive

[Name edits](../desktop/src/native_input.rs) invoke [settings persistence](../desktop/src/runtime.rs) on the UI thread. [Saving](../src/state.rs) serializes the settings, including avatar data, and synchronizes the file to disk for each valid edit.

Apply valid edits in memory immediately. Coalesce writes in an ordered background worker, flush pending changes on exit and surface save failures.

**Implemented** — [Profile persistence](../desktop/src/profile_save.rs) now coalesces edits for 350 ms and serializes background writes with full saves and shutdown. Tests cover immediate in-memory updates, ordered saves and write failures.

- [x] Simulate slow storage while typing rapidly. The UI stays responsive, the last valid name survives immediate restart and a failed write produces a visible error.

### 07. Prevent unexpected additions to queued folders

The [documented queue behavior](DESKTOP.md) stores paths and [plans directory contents](../src/transfer.rs) at dispatch. A file added to a paused folder after review can therefore be sent without the sender seeing it.

Capture the reviewed file list and source metadata when queuing. Compare them before sending and hold changed jobs for renewed approval. Update the documented behavior alongside the implementation.

- [ ] Pause a queued folder and separately add, replace or remove a file. Each change requires review before dispatch. An unchanged folder sends normally.

### 08. Report the actual discovery listener state

The [health probe](../desktop/src/health.rs) binds an ephemeral UDP port. It can pass when [discovery](../src/discovery.rs) cannot bind UDP 52637 and falls back to outbound advertisements. Windows error 10013 alone does not identify the process responsible.

Preserve the original bind error and show the live listener port, receive capability and fallback state separately from the multicast capability test. Avoid a second bind against the running listener.

**Implemented** — [Listener diagnostics](../desktop/src/health.rs) now report the actual UDP listener separately from the temporary probe. Tests cover fallback errors and the return to a healthy state.

- [x] Simulate permission denied and address in use. Diagnostics show degraded discovery and the original error even if multicast succeeds. A successful rebind clears the warning.

### 09. Refresh pending updates on schedule

The [update scheduler](../desktop/src/updates.rs) requires `self.release.is_none()`. Leaving an update pending prevents subsequent daily checks until a manual check or restart.

Schedule by elapsed time and worker state. Preserve a pending offer on transient errors, refresh it on success and avoid overlapping downloads.

- [ ] With a simulated clock, defer one update, advance 24 hours and publish a newer one. The offer refreshes automatically. Disabling automatic checks suppresses scheduled requests.

## Low priority

### 10. Make dependency resolution reproducible

The reviewed revision tracks neither the [core](../Cargo.toml) nor [desktop](../desktop/Cargo.toml) lockfile. A fresh runner can resolve different versions before later locked commands run.

Commit both application lockfiles and use `--locked` from the first dependency-resolving command in build, test and release workflows.

- [ ] A clean checkout builds both manifests with locked dependencies. An incompatible manifest change fails CI until its lockfile is updated.

### 11. Separate desktop responsibilities

At review time the roughly 2,900-line [desktop entry point](../desktop/src/main.rs) combined rendering, discovery, transfers, settings and lifecycle handling. This makes small changes difficult to review and test independently.

Extract one responsibility at a time, starting with peer expiry and transfer state. Keep behavior changes separate from mechanical moves. Preserve shared theme and input handling.

**Implemented** — Extracted discovery, device rows, the composer, transfers, history, settings, diagnostics and profile persistence from the entry point. Both desktop configurations passed their Linux tests. The GPUI layout suite ran with the standard feature set.

- [x] Cover extracted state transitions with focused tests and run desktop layout tests with remote connectivity both enabled and disabled. Verify navigation, selection and draft state survive view changes.
