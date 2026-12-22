# Desktop UI

Use the button at the top of the icon-only sidebar to expand it. ShareCraft remembers the choice. Hover over an icon to see its label. Drop files anywhere in the main window to open **Devices** for review. Dropping directly on a device targets that recipient.

Select **Settings → Profile → Appearance → Light or Midnight**. The choice saves immediately. The wizard reads the same preference. Existing dark profiles map to Midnight and existing light profiles stay light. Native file pickers, OS notifications, tray menus and window chrome follow their host OS.

- **Devices** filters nearby peers by name, remembered label, address or device type. Search leaves the selected recipient intact. Click the selected row again or click × in the recipient header to remove the recipient. Switching between Files and Text keeps both drafts. A file drop returns to Files for review. Open the information button for device details or the … menu for additional file actions.
- **Transfers** shows filters, direction, progress and actions. A compact strip on Devices links to the active queue when a transfer reports its total size.
- **Settings** groups identity and appearance under Profile, receiving and remembered peers under Transfers, visibility and addressing under Network, desktop integration under System, and diagnostics under About.

## Native desktop screenshots

[Setup](screenshots/setup.png) · [Devices in Light](screenshots/devices-light.png) · [Devices in Midnight](screenshots/devices-midnight.png) · [Profile](screenshots/profile.png)

These Linux GPUI captures use a sample account picture, devices and files. Native icons vary by platform. **Settings → About** and `--version` show the build revision when built from Git.

## Setup and receiving

New desktop installations start in Light. The four steps cover the device name and avatar, receive directory, sharing preferences and identity. ShareCraft automatically previews the OS account picture when available unless you have chosen a custom photo, initials or a pattern. The **Share my profile picture** switch in Sharing preferences and Settings → Profile controls whether other ShareCraft devices can fetch the photo while this device is visible on the LAN. New setups start with this switch on. Upgrades preserve the previous local-only behavior until you enable sharing. Click the pencil in setup or **Settings → Profile → Change photo** to choose a PNG or JPEG, or select **Account photo** to save a local 96 × 96 copy. Selecting initials or a pattern clears that copy and disables automatic preview.

The passphrase encrypts the local identity key. It never travels over the LAN. Selecting **Save in system keychain and unlock automatically** lets ShareCraft start without showing the passphrase form. The OS can request permission. A missing, invalid or inaccessible item returns you to manual unlock. Keep a separate backup of your passphrase.

In **Nearby devices**, scroll the device list to browse peers while search and the send panel stay in place. The send panel scrolls separately, including when it sits below the list in narrow windows. Hover over a device card to preview its shared picture or hardware icon and device name.

Incoming file and text offers open over the current page. **Later** and Escape keep the request pending until the sender withdraws it or the deadline passes. Open **Transfers → Needs review** to return to it. The file review shows the active destination and five names per page. **Remember this device** saves a LAN contact only after acceptance. Every offer needs a separate decision. Remote sessions retain their verification step.

Desktop banners clear after three seconds. Transfer approvals and pending review actions remain available. In **Settings → System**, use **Send test notification** to check delivery. The latest submission result stays in the panel after the banner disappears. On portable Windows, ShareCraft can use the tray for a passive alert if the toast fails. Open the app to review the request. Windows notification permissions still apply.

**Settings → System** has separate request and result alerts under the main notifications switch. **Settings → Transfers** shows the receive directory, staging options, remembered contacts and local batch recovery. Changing the directory takes effect after restarting ShareCraft.

## Unlock and recovery

The original ShareCraft passphrase opens the saved identity. Removing the saved credential only removes the automatic unlock copy. If the keyboard layout or input method has changed, use **Paste passphrase** to replace the entire field with a single line. Spaces count. The app keeps the field masked.

After a successful automatic unlock the desktop reports that the system keychain was used. Opening a second instance may also bring an already running desktop to the front. To require manual unlock, remove the saved credential in **Settings → Profile**, then quit the app fully.

If you cannot recover your passphrase and accept a different device key, choose **Forgot passphrase? Create a new identity**. Enter and confirm a new passphrase, then click **Back up and create new identity**. Cancel leaves the original unchanged. This option is available for a readable default identity. Explicit `SHARECRAFT_IDENTITY` paths are excluded.

The original encrypted file is kept as `identity-backup-*.scid` beside `identity.scid`. For macOS look in `~/Library/Application Support/ShareCraft/`. You still need the original passphrase to open that backup. Settings and history remain in place. Other devices may need to remember your new public key.

**Direct IP only** in the sidebar means the LAN receiver is running but discovery is unavailable. See **Settings → Network** for details.

## Building a control

Use the palette passed by the render method. The semantic colors in [theme.rs](../desktop/src/theme.rs) cover surfaces, focus, text, actions, errors and avatars. Avoid caching a palette in a view. Changes should appear on the next render, including in already-open controls.

[widgets.rs](../desktop/src/widgets.rs) contains the shared button, tab, navigation, switch, progress, panel, heading and input functions. Use a unique, stable element ID for each interactive control. Keep event handling, model updates and validation in the owning view.

```rust
let input = Input {
    colors: c,
    focused: focus.is_focused(window),
    empty: editor.is_empty(),
    placeholder: "Enter device name",
    error: widgets::profile_error(false, editor.text()),
};
let control = input.frame("device-name", &focus)
    .child(editor.display(input.focused, input.placeholder))
    .on_click(move |_, window, _| window.focus(&focus))
    .on_key_down(handler);
input.wrap(control)
```

The frame draws the border and focus state. The wrapper places validation text outside the editable area. Pass only masked content to the secret display helper. Keep message composition and hit testing inside the frame. Validate again before saving.

## Assets

The logo uses transparent 32, 64 and 96 pixel assets for different display scales. The GPUI asset source generates monochrome SVG masks from the Icon paths on a 24-unit grid with rounded 1.8-unit strokes. Add each icon to the enum, path and name matches and ICONS list. Use Icon::draw with a semantic tint so GPUI can recolor the same mask across themes.

[Artwork](../resources/artwork) contains twelve transparent PNG illustrations. [Art](../desktop/src/artwork.rs) embeds them once per process. Both themes share these images. [OS badges](../resources/artwork/os) identify iOS, macOS, Windows, Debian, Ubuntu, FreeBSD, Arch Linux, openSUSE and Android. Visible peers may send a short optional `device_info.os` identifier alongside the legacy `type`. Older peers that advertise only Linux use the generic laptop. Badges do not verify identity.

File rows use Windows Shell associations, macOS NSWorkspace or installed XDG MIME and icon themes on Linux and FreeBSD. Common icons are preloaded. Built-in artwork appears while a native lookup runs in the background. A local directory uses a folder icon even if its name ends in a file extension. Incoming names contribute only a restricted extension. Icons do not verify file contents. Built-in artwork covers missing icons and transfer actions. To exercise a real XDG theme, run `cargo test --manifest-path desktop/Cargo.toml --bin sharecraft-desktop -- installed_theme --ignored`.
Live transfers show direction folders so the UI does not need to retain filenames after review.

## Layout checks

Run `cargo test --manifest-path desktop/Cargo.toml --features layout-tests --bin sharecraft-desktop -- layout_tests` to exercise GPUI layout in a disposable profile. The checks cover all four setup steps at 768 × 530 and the device list, composer, sidebar and profile action at 1060 × 720. The test also opens a real disposable encrypted identity with a simulated keychain and checks manual fallback when no item exists. It measures element bounds with the GPUI test platform. Native font rendering and operating system window decorations vary.
