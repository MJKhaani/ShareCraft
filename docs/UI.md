# Desktop UI

Select **Settings → Profile → Appearance → Light or Midnight**. The choice saves immediately. The wizard reads the same preference. Existing dark profiles map to Midnight and existing light profiles stay light. Native file pickers, OS notifications, tray menus and window chrome follow their host OS.

- **Devices** filters nearby peers by name, remembered label, address or device type. Search leaves the selected recipient intact. Click the selected row again or use Clear to remove the recipient. Switching between Files and Text keeps both drafts. A file drop returns to Files for review.
- **Transfers** shows filters, direction, progress and actions. A compact strip on Devices links to the active queue when a transfer reports its total size.
- **Settings** groups identity and appearance under Profile, receiving and remembered peers under Transfers, visibility and addressing under Network, desktop integration under System, and diagnostics under About.

## Setup and receiving

New desktop installations start in Light. The four steps cover the device name and avatar, receive directory, sharing preferences and identity. Click the avatar to pick a PNG or JPEG. **Account photo** in setup and **Settings → Profile** imports the current OS account picture when available. This is a one-time copy. ShareCraft does not advertise the photo to other devices. The app processes it off the UI thread and stores a 96 × 96 thumbnail locally. Selecting initials or a generated icon clears the photo.

The passphrase encrypts the local identity key. It never travels over the LAN. Selecting **Save in system keychain and unlock automatically** lets ShareCraft start without showing the passphrase form. The OS can request permission. A missing, invalid or inaccessible item returns you to manual unlock. Keep a separate backup of your passphrase.

Incoming file and text offers open over the current page. **Later** and Escape keep the request pending until the sender withdraws it or the deadline passes. Open **Transfers → Needs review** to return to it. The file review shows the active destination and five names per page. **Remember this device** saves a LAN contact only after acceptance. Every offer needs a separate decision. Remote sessions retain their verification step.

**Settings → System** has separate request and result alerts under the main notifications switch. **Settings → Transfers** shows the receive directory, staging options, remembered contacts and local batch recovery. Changing the directory takes effect after restarting ShareCraft.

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

The logo uses the original artwork with transparent corners. The GPUI asset source generates monochrome SVG masks from the Icon paths on a 24-unit grid with rounded 1.8-unit strokes. Add each icon to the enum, path and name matches and ICONS list. Use Icon::draw with a semantic tint so GPUI can recolor the same mask across themes.

[Artwork](../resources/artwork) contains twelve transparent PNG illustrations. [Art](../desktop/src/artwork.rs) embeds them once per process. Both themes share these images. [OS badges](../resources/artwork/os) identify iOS, macOS, Windows, Debian, Ubuntu, FreeBSD, Arch Linux, openSUSE and Android. Visible peers may send a short optional `device_info.os` identifier alongside the legacy `type`. Older peers that advertise only Linux use the generic laptop. Badges do not verify identity.

File rows use Windows Shell associations, macOS NSWorkspace or installed XDG MIME and icon themes on Linux and FreeBSD. Lookup runs in the background. A local directory uses a folder icon even if its name ends in a file extension. Incoming names contribute only a restricted extension. Icons do not verify file contents. Built-in artwork covers missing icons and transfer actions. To exercise a real XDG theme, run `cargo test --manifest-path desktop/Cargo.toml --bin sharecraft-desktop -- installed_theme --ignored`.
Live transfers show direction folders so the UI does not need to retain filenames after review.

## Layout checks

Run `cargo test --manifest-path desktop/Cargo.toml --features layout-tests --bin sharecraft-desktop -- layout_tests` to exercise GPUI layout in a disposable profile. The checks cover all four setup steps at 768 × 600 and the device list, composer, sidebar and profile action at 1060 × 720. The test also opens a real disposable encrypted identity with a simulated keychain and checks manual fallback when no item exists. It measures element bounds with the GPUI test platform. Native font rendering and operating system window decorations vary.
