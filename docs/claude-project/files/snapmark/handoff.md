# Handoff: snapmark

## Status
Working and installed. snapmark is a region screenshot and in-place annotation tool for COSMIC (Pop!_OS 24.04, Wayland), bound to both of Max's former Flameshot shortcuts and published at https://github.com/other-max/snapmark.
- Core: capture, full-screen overlay editor, all annotation tools, export with drop shadow, clipboard, and notification are done.

## Next step
Use it day to day and collect rough edges; nothing is queued.

## Open threads
- Monitors at a scale other than 100%, or rotated, are not supported: crops would be misplaced (waiting on: nothing; only matters if the monitor setup changes).
- Large regions re-render fully on every drag frame; if dragging lags on big regions, cache the static part of the composite (waiting on: Max's feedback).

## Decisions
- 2026-12-14: macOS via a native build of this repo from GitHub Actions, self-signed (free) rather than Developer ID (Max).
- 2026-12-11: Capture directly with ext-image-copy-capture-v1 instead of the screenshot portal, which took about 3 seconds (Claude, accepted by Max).
- 2026-12-11: No full-screen capture mode at all; region only (Max).
- 2026-12-11: Annotate in place on the frozen overlay with a resizable region, not in a separate window (Max).
- 2026-12-11: Both COSMIC shortcuts Super+Ctrl+Alt+Shift+S and +A run ~/.local/bin/snapmark; the old file is at ~/.config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom.bak-2026-12-11-snapmark (Max).
- 2026-12-12: Ctrl+C copies only; Enter and Ctrl+S copy and save (Max asked for separate copy and copy-and-save buttons).
- 2026-12-12: Step tool hotkey is I for "incrementor" (Max).
- 2026-12-13: Shortcuts all on the left half, with a left-handed mirror option (Max).
- 2026-12-12: Public repo on other-max, MIT license, commits authored with the GitHub no-reply address (Max).

## Notes for the next session
- Once the .deb is installed, update by re-running linux/install.sh (needs a v* release) rather than copying binaries into ~/.local/bin.
- Inside one iced canvas, shapes draw under images, so images and handles live on separate canvas layers.
- iced uploads images of 2 MB or more on a worker thread and skips them until ready (flicker); images are cut into 512 px tiles and unchanged tiles are reused.
- `snapmark --render-test out.png` renders every annotation type; `SNAPMARK_DEBUG_REGION=x,y,w,h snapmark` opens with a preset region and samples. ydotool on this machine cannot hold buttons, so drags must be tested by hand.

## Session log
### 2026-12-14: Installable Linux package (branch claude/project-thread-ffu21y)
- `cargo deb` packaging in Cargo.toml: /usr/bin/snapmark, app-menu entry (linux/snapmark.desktop), icon (linux/snapmark.svg). Version 0.2.0. No runtime packages: clipboard via wl-clipboard-rs (a `snapmark --serve-clipboard MIME` child serves each copy; falls back to wl-copy if the compositor lacks data control), notifications via notify-rust.
- .github/workflows/linux.yml builds snapmark-linux-amd64.deb on ubuntu-24.04 (revision = run number) and attaches it to v* releases.
- linux/install.sh installs the latest release's .deb and turns an old ~/.local/bin/snapmark into a link to /usr/bin/snapmark so existing shortcuts keep working.
### 2026-12-14: Hotkeys fixed on Wayland; right-click swaps tools (branch claude/project-thread-uum5l7)
- libcosmic's Wayland path subtracts 8 from key codes sctk already gave as evdev numbers, so every physical key arrived 8 low (V as ;, Shift as G = delete). keys::PhysicalFix adds the 8 back and turns itself off if a modifier key ever arrives with its true code.
- Right-click on empty space (not an arrow) switches to the previous tool.
- Shift-drag a text box pulls out an attached arrow; double-click now only edits (the double-click-drag pull is gone).
### 2026-12-14: Native macOS build (branch claude/project-thread-tmzet1)
- Max's work Mac is locked down (admin possible, no Homebrew); he chose a native build from this repo, built by GitHub Actions, with free signing.
- src/mac/: ScreenCaptureKit capture at point size, overlay windows raised over the menu bar (level 26), NSPasteboard, osascript notifications, menu-bar agent with global hotkey (default cmd+shift+2) that spawns `snapmark --shot` per capture.
- Editor: Wayland bits behind cfg(linux); Cmd replaces Ctrl on macOS; emoji font is Apple Color Emoji.
- macos/bundle.sh + .github/workflows/macos.yml build a universal Snapmark.app; signs with secrets MACOS_SIGN_P12_* via rcodesign if present, else ad-hoc.
- Untested on a real Mac so far: compiles for both macOS targets; behaviour needs Max's testing.
### 2026-12-13: Per-tool settings, left-hand keys, text resize (branch claude/project-thread-ky39ko)
- Colour and size remembered per tool, saved to ~/.local/state/snapmark/state.toml on exit.
- Step-number controls show only for the step tool or a selected step marker.
- All single-key shortcuts moved to the left half (physical key codes); `left_handed = true` mirrors them. Line is now S and step is C (were L and I).
- Text corner handles work while typing; S/M/L snaps a resized text back.
- Z copies, Shift+Z copies and saves; a `[keys]` table in config.toml rebinds any single-key shortcut.

### 2026-12-12: Copy-only and copy-and-save buttons (master)
- Done button replaced by two icons: Copy (Ctrl+C, clipboard only, no file) and Copy and save (Enter or Ctrl+S, the old behaviour).
- Copy-only skips the path entry and shows a "not saved" notification.

### 2026-12-12: Icon toolbar and tool hotkeys (master)
- Tool buttons, undo/redo, step number, and discard are now symbolic SVG icons (src/icons.rs) with tooltips showing name and key.
- Tool keys: V, A, L, B, X, I (step incrementor, was S), T, E; active tool highlighted.

### 2026-12-12: Build snapmark from scratch (master)
- Capture spike, then libcosmic editor, then rebuilt as an in-place layer-shell overlay editor.
- Tools: bendable arrows and lines, boxes, X-boxes, sticky-pointer step markers, text fields, emoji, arrows attached to text boxes; rotate and resize handles.
- Fixed handle layering, atlas holes, and flicker; worked through an adversarial review (crash on undo mid-drag, undo history bugs, blur, region clamping, export after overlay closes).
- Published to GitHub as a public MIT repo.

## Earlier summary
None yet.
