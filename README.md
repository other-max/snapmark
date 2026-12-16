# snapmark

Region screenshots with in-place annotation, for Wayland desktops (built on COSMIC, Pop!_OS 24.04)
macOS 14+ and Windows 10/11.

Press your shortcut: every monitor freezes and dims. Drag a region, annotate right on
top of it, press Enter. The result is saved as a timestamped PNG with a soft,
transparent drop shadow (pastes cleanly into email) and copied to the clipboard.

![Every kind of annotation, as exported](docs/annotations.png)

## Does it run on my desktop?

| Desktop | Status |
|---|---|
| COSMIC (Pop!_OS 24.04 and later) | Supported; this is where it's used daily. |
| macOS 14 (Sonoma) or later | Supported; Apple Silicon and Intel. |
| Windows 10 (1703+) and 11, 64-bit | Supported, newest: tested on one Windows setup so far. See [windows/README.md](windows/README.md). |
| Other Wayland compositors | Needs `ext-image-copy-capture-v1` and `wlr-layer-shell` (wlroots-based compositors such as Sway may work; untested). |
| GNOME, KDE Plasma, X11 | Not supported: they lack the capture protocol. Snapmark shows a "Capture failed" notification. |

HiDPI and fractional scaling are supported: a region on a 200% or Retina monitor is saved at
the full resolution the desktop draws it at. Rotated monitors are not supported yet.

## Features

- **Region** stays editable: 8 resize handles, drag the border to move it, drag outside for a new one. Works across monitors.
- **Arrows and lines**: right-click the shaft to add a bend anchor (right-click an anchor to remove it); drag an anchor to bend, drag the shaft to move. Anchors show on hover and never appear in the export.
- **Boxes and X-boxes** (box with both diagonals): corner resize, rotate handle.
- **Step markers**: auto-numbered; the pointer sticks at a default length until you pull past it. The step-number controls appear only while the step tool or a step marker is selected; `Q`/`W` or `[`/`]` change the number.
- **Text** on a coloured field: 4-corner resize (also while typing), rotate; S/M/L snap back to presets. Click a text box with the text tool (or double-click it) to edit it; Shift-drag it to pull out an arrow whose tail stays attached to the box.
- **Emoji** pack: 4-corner resize, rotate; S/M/L snap back to presets.
- Each tool remembers its own colour and S/M/L size, across captures too (kept in `~/.local/state/snapmark/state.toml`).
- **Right-click** empty space to switch back to the previous tool, so two tools are always a click apart.
- Icon toolbar with tooltips that show each key. Colours 1–8, undo/redo, Delete.
- **Copy and save** (Shift+Z, Ctrl+S or Enter): saves the PNG and copies it. **Copy** (Z or Ctrl+C): clipboard only, no file. **Esc**: deselect, then cancel.

## Keys

Every shortcut sits on the left half of the keyboard so the right hand stays on the mouse.
The single-key shortcuts, colours 1–8 and `[`/`]` are matched by key position, so they stay
put on non-QWERTY layouts (on AZERTY, colours need no Shift). The Ctrl shortcuts follow your
layout's letters, as in other apps.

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

**Left-handed?** Turn on *Left-handed* in Settings (or `left_handed = true` in the config) and the letter keys mirror onto the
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

**While typing** in a text box: ←/→ move the caret, Home/End jump to the line's ends,
Backspace/Delete remove a character, Enter starts a new line, Ctrl+V pastes, Esc or a click
outside finishes, and Ctrl+Enter copies and saves.

## Install (Linux)

On Pop!_OS 24.04, Ubuntu 24.04 or another amd64 Debian-based system:

```sh
curl -fsSL https://raw.githubusercontent.com/other-max/snapmark/main/linux/install.sh | bash
```

This downloads `snapmark-linux-amd64.deb` from the latest release and installs it with apt
(asking for your password): `/usr/bin/snapmark` and an app-menu entry with an icon. Nothing
else is needed: the clipboard and notifications are built in. Snapmark looks for a new release
once a day (after a capture) and offers to install it from a notification; right-click
Snapmark in the app menu → *Check for Updates* to look now (or set
`check_for_updates = false` to turn the daily check off). The check only asks GitHub for
the latest release; the download is checked against the checksum GitHub publishes. Running the same line again also
updates. `sudo apt remove snapmark` uninstalls. You can also download the `.deb` from a
[release](https://github.com/other-max/snapmark/releases) and run
`sudo apt install ./snapmark-linux-amd64.deb`.

Then bind `snapmark` to a key in COSMIC Settings → Keyboard → Custom shortcuts. The package
also adds *Snapmark Settings* to the app menu. If your
compositor lacks the clipboard's data-control protocol, Snapmark falls back to `wl-copy`
when `wl-clipboard` is installed.

To build it yourself, see [CONTRIBUTING.md](CONTRIBUTING.md).

## Install (macOS)

Download `Snapmark-macos.dmg` from the latest
[release](https://github.com/other-max/snapmark/releases), open it, and drag `Snapmark.app`
onto the Applications shortcut beside it (or into `~/Applications` without admin rights). No Homebrew or Xcode needed.
See [macos/README.md](macos/README.md) for first-run steps, permissions and signing.

Snapmark updates itself on macOS with [Sparkle](https://sparkle-project.org): it checks
once a day, and *Check for Updates…* in its menu checks now. Updating by hand from a new
disk image? Quit Snapmark from its menu first, because macOS won't replace an app that's
running.

On macOS Snapmark lives in the menu bar; open the app again while it runs to get a Quit button. **⌘⇧2** starts a capture (change it in
*Settings…* in its menu). In the editor, Cmd replaces Ctrl (⌘Z, ⌘C, ⌘S).

## Install (Windows)

Download `Snapmark-windows-x64.exe` from the
latest [release](https://github.com/other-max/snapmark/releases) and run it; it needs no
installer. It isn't code-signed, so SmartScreen asks first (**More info → Run anyway**).
Snapmark then sits in the notification area by the clock: **Ctrl+Shift+2** or a click on
its icon starts a capture, and its menu has *Settings…* and *Check for updates*. See
[windows/README.md](windows/README.md) for details, and please report what works and what
doesn't.

## Configuration

The Settings window changes the everyday settings: where screenshots are saved, left-handed
keys, the macOS and Windows shortcut, and the drop shadow, with a live preview. Open it from
the macOS menu bar or the Windows tray icon (*Settings…*), the Linux app menu (*Snapmark
Settings*), or with `snapmark --settings`. Changes are saved as you make them.

They live in `~/.config/snapmark/config.toml` (on Windows
`%APPDATA%\snapmark\config.toml`), and every one is optional. The window edits the file in
place, keeping your comments. [config.example.toml](config.example.toml) lists every
setting with its default, including the ones only the file has, such as your own keys.
`SNAPMARK_DIR` overrides the save folder. A setting Snapmark doesn't know is reported in a
notification, so typos don't fail silently.

When you save, Linux gets the file's path on the clipboard first and then the image: paste
gives the image, and the path sits one entry back in your clipboard history.

## How it works

- Capture: `ext-image-copy-capture-v1` directly on Wayland (no portal round-trip, about
  80 ms for three 1440p monitors); ScreenCaptureKit on macOS; GDI on Windows.
- Overlay: one layer-shell surface per monitor via libcosmic (one borderless window per
  display on macOS and Windows).
- Rendering: tiny-skia and cosmic-text; the same renderer draws the on-screen view and the
  export, so they always match.
- Clipboard: built in. On Wayland a background `snapmark --serve-clipboard` process keeps
  each copy available after Snapmark closes, as `wl-copy` does.

## Contributing

Bug reports and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers
building, testing and how the code is laid out.

## License

[MIT](LICENSE)
