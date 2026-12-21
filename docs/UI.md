# Desktop UI

Select **Settings → Profile → Appearance → Light or Midnight**. The choice saves immediately. The wizard reads the same preference. Existing dark profiles map to Midnight and existing light profiles stay light. Native file pickers, OS notifications, tray menus and window chrome follow their host OS.

- **Devices** filters nearby peers by name, remembered label, address or device type. Search leaves the selected recipient intact. Use Clear selection to remove the recipient. Switching between Files and Text keeps both drafts. A file drop returns to Files for review.
- **Transfers** shows filters, direction, progress and actions. A compact strip on Devices links to the active queue when a transfer reports its total size.
- **Settings** groups identity and appearance under Profile, receiving and remembered peers under Transfers, visibility and addressing under Network, desktop integration under System, and diagnostics under About.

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

The original logo is embedded unchanged. The GPUI asset source generates monochrome SVG masks from the Icon paths on a 24-unit grid with rounded 1.8-unit strokes. Add each icon to the enum, path and name matches and ICONS list. Use Icon::draw with a semantic tint so GPUI can recolor the same mask across themes. Device markers use a mirrored pattern derived locally from the peer key. They are decorative and do not verify identity.
