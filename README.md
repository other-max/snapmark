# snapmark

Region screenshots with in-place annotation for the COSMIC desktop (Pop!_OS 24.04, Wayland) and macOS 14+.

Press your shortcut: every monitor freezes and dims. Drag a region, annotate right on
top of it, press Enter. The result is saved as a timestamped PNG with a soft,
transparent drop shadow (pastes cleanly into email) and copied to the clipboard.

## Features

- **Region** stays editable: 8 resize handles, drag the border to move it, drag outside for a new one. Works across monitors.
- **Arrows and lines**: right-click the shaft to add a bend anchor (right-click an anchor to remove it); drag an anchor to bend, drag the shaft to move. Anchors show on hover and never appear in the export.
- **Boxes and X-boxes** (box with both diagonals): corner resize, rotate handle.
- **Step markers**: auto-numbered; the pointer sticks at a default length until you pull past it. The step-number controls appear only while the step tool or a step marker is selected; `Q`/`W` or `[`/`]` change the number.
- **Text** on a coloured field: 4-corner resize (also while typing), rotate; S/M/L snap back to presets. Double-click a text box to edit it; Shift-drag it to pull out an arrow whose tail stays attached to the box.
- **Emoji** pack: 4-corner resize, rotate; S/M/L snap back to presets.
- Each tool remembers its own colour and S/M/L size, across captures too (kept in `~/.local/state/snapmark/state.toml`).
- **Right-click** empty space to switch back to the previous tool, so two tools are always a click apart.
- Icon toolbar with tooltips that show each key. Colours 1–8, undo/redo, Delete.
- **Copy and save** (Shift+Z, Ctrl+S or Enter): saves the PNG and copies it. **Copy** (Z or Ctrl+C): clipboard only, no file. **Esc**: deselect, then cancel.

## Keys

Every shortcut sits on the left half of the keyboard so the right hand stays on the mouse.
Keys are matched by position, so they stay put on non-QWERTY layouts.

| Key | Action | Key | Action |
|---|---|---|---|
| V | Select | D / F | Smaller / bigger |
| A | Arrow | R / Shift+R | Next / previous colour |
| S | Line | 1–8 | Colour |
| B | Box | Q / W | Lower / raise step number |
| X | X-box | G | Delete selected |
| C | Step incrementor | Z or Ctrl+C | Copy |
| T | Text | Shift+Z or Ctrl+S | Copy and save |
| E | Emoji | Ctrl+Z / Ctrl+Shift+Z | Undo / redo |

**Left-handed?** Set `left_handed = true` in the config and the letter keys mirror onto the
right half (A↔;, S↔L, D↔K, F↔J, Q↔P, V↔M, and so on), with Ctrl+/ undo, Ctrl+, copy and
Ctrl+L save added. Enter, Delete, Backspace, `[`/`]`, Esc and the usual Ctrl keys work in both modes.

**Your own keys.** Any single-key shortcut can be rebound in a `[keys]` table. Names: `select`,
`arrow`, `line`, `box`, `xbox`, `step`, `text`, `emoji`, `smaller`, `bigger`, `next_color`,
`prev_color`, `step_down`, `step_up`, `delete`, `copy`, `copy_save`. Keys: a letter, digit,
punctuation (`;` `/` `.` `,` `'` `[` `]` `-` `=` `` ` `` `\`), `Space`, `Tab` or `F1`–`F12`, optionally
with `Shift+`. A key you rebind is taken from whatever action had it. Tooltips show your keys.

```toml
[keys]
copy_save = "Space"
step = "Shift+S"
```

## How it works

- Capture: `ext-image-copy-capture-v1` directly (no portal round-trip, ~80 ms for three 1440p monitors).
- Overlay: one layer-shell surface per monitor via libcosmic.
- Rendering: tiny-skia + cosmic-text; the same renderer draws the on-screen view and the export.
- Clipboard: built in via wl-clipboard-rs; a background `snapmark --serve-clipboard` process serves each copy (the file path first, then the image, so the path sits one entry back in clipboard history).
- Notifications: built in, over D-Bus.

## Install (Linux)

On Pop!_OS 24.04, Ubuntu 24.04 or another amd64 Debian-based system:

```sh
curl -fsSL https://raw.githubusercontent.com/other-max/snapmark/master/linux/install.sh | bash
```

This downloads `snapmark-linux-amd64.deb` from the latest release and installs it with apt
(asking for your password): `/usr/bin/snapmark` and an app-menu entry with an icon. Nothing
else is needed: the clipboard and notifications are built in. Run the same line again to update;
`sudo apt remove snapmark` uninstalls. You can also download the `.deb` from a release (or
from the latest *Linux package* run in GitHub Actions) and run `sudo apt install ./snapmark-linux-amd64.deb`.

Then bind `snapmark` to a key in COSMIC Settings → Keyboard → Custom shortcuts. Needs a
Wayland compositor offering `ext-image-copy-capture-v1`, `wlr-layer-shell` and a data-control
protocol for the clipboard (cosmic-comp does). If data control is missing, Snapmark falls back
to `wl-copy` when `wl-clipboard` is installed.

### Build from source

Only needed if you want to build it yourself. Requires Rust and these headers:

```sh
sudo apt install libxkbcommon-dev libwayland-dev libudev-dev libinput-dev libdbus-1-dev libfontconfig-dev libfreetype-dev
```

```sh
cargo build --release
install -m755 target/release/snapmark ~/.local/bin/
cargo install cargo-deb && cargo deb   # or build the .deb: target/debian/snapmark_*.deb
```

## macOS

Download `Snapmark-macos.zip` from the latest *macOS app* run in GitHub Actions (or a
release), unzip, and move `Snapmark.app` to `/Applications` (or `~/Applications` without
admin rights). No Homebrew or Xcode needed. See [macos/README.md](macos/README.md) for
first-run steps, permissions and signing.

On macOS Snapmark lives in the menu bar. **⌘⇧2** starts a capture (change it with
`hotkey` in the config). In the editor, Cmd replaces Ctrl (⌘Z, ⌘C, ⌘S).

## Configuration

`~/.config/snapmark/config.toml` (all optional):

```toml
save_dir = "~/Pictures/Screenshots"
left_handed = false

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
