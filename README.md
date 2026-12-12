# snapmark

Region screenshots with in-place annotation for the COSMIC desktop (Pop!_OS 24.04, Wayland).

Press your shortcut: every monitor freezes and dims. Drag a region, annotate right on
top of it, press Enter. The result is saved as a timestamped PNG with a soft,
transparent drop shadow (pastes cleanly into email) and copied to the clipboard.

## Features

- **Region** stays editable: 8 resize handles, drag the border to move it, drag outside for a new one. Works across monitors.
- **Arrows and lines**: right-click the shaft to add a bend anchor (right-click an anchor to remove it); drag an anchor to bend, drag the shaft to move. Anchors show on hover and never appear in the export.
- **Boxes and X-boxes** (box with both diagonals): corner resize, rotate handle.
- **Step markers**: auto-numbered; the pointer sticks at a default length until you pull past it. `−`/`+` or `[`/`]` change the number.
- **Text** on a coloured field: 4-corner resize, rotate. Double-click and drag a text box to pull out an arrow whose tail stays attached to the box.
- **Emoji** pack: 4-corner resize, rotate; S/M/L snap back to presets.
- Icon toolbar with tooltips. Tool keys: **V** select, **A** arrow, **L** line, **B** box, **X** X-box, **I** step incrementor, **T** text, **E** emoji.
- Colours (keys 1–8), S/M/L sizes, undo/redo (Ctrl+Z / Ctrl+Shift+Z), Delete.
- **Copy and save** (Enter or Ctrl+S): saves the PNG and copies it. **Copy** (Ctrl+C): clipboard only, no file. **Esc**: deselect, then cancel.

## How it works

- Capture: `ext-image-copy-capture-v1` directly (no portal round-trip, ~80 ms for three 1440p monitors).
- Overlay: one layer-shell surface per monitor via libcosmic.
- Rendering: tiny-skia + cosmic-text; the same renderer draws the on-screen view and the export.
- Clipboard: `wl-copy` (copies the file path first, then the image, so the path sits one entry back in clipboard history).

## Build and install

Requires Rust, `wl-clipboard`, and a compositor offering `ext-image-copy-capture-v1` and `wlr-layer-shell` (cosmic-comp does).

```sh
cargo build --release
install -m755 target/release/snapmark ~/.local/bin/
```

Bind `~/.local/bin/snapmark` to a key in COSMIC Settings → Keyboard → Custom shortcuts.

## Configuration

`~/.config/snapmark/config.toml` (all optional):

```toml
save_dir = "~/Pictures/Screenshots"

[shadow]
enabled = true
radius = 22
offset_y = 9
opacity = 0.55
```

`SNAPMARK_DIR` overrides `save_dir`. `snapmark --render-test out.png` renders a sample of every annotation.

## Limitations

Assumes 100% scale, unrotated monitors.

## License

MIT
