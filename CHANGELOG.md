# Changelog

## 0.3.0-rc.1 (2026-12-15, release candidate)

- Windows 10/11 (**experimental**, not yet tested on real Windows): a tray app with a global
  shortcut (default Ctrl+Shift+2) and the same editor. Built by CI as an unsigned
  `Snapmark-windows-x64.exe`; see windows/README.md.

## 0.2.1 (2026-12-15)

- macOS: the capture overlay works. It opened as an ordinary black window with a title bar
  that took no input, because libcosmic's multi-window support was off in the macOS build.
- macOS: shipped as a disk image (`Snapmark-macos.dmg`) to drag into Applications,
  instead of a zip.
- macOS: the menu-bar icon is created once the app has launched, so it reliably appears.
  Opening Snapmark while it runs, and its first launch, show where it is and a Quit
  button.
- Releases: the Linux package no longer waits for the macOS build.

## 0.2.0 (2026-12-14)

First public release.

- Linux: installable `.deb` with an app-menu entry and icon; clipboard and notifications
  are built in, so `wl-clipboard` and `libnotify-bin` are no longer needed.
- macOS 14+: native menu-bar app with a global shortcut (default ⌘⇧2).
- HiDPI, fractional scaling and Retina: regions are saved at the full resolution
  the desktop draws them at.
- Text boxes: move the caret with the arrow keys, Home and End; paste with Ctrl+V.
- Errors (capture, save, clipboard, config) appear as notifications.
- A second capture in the same second no longer overwrites the first.
- Single-key shortcuts fixed on Wayland; right-click on empty space returns to the
  previous tool; Shift-drag a text box to pull out an attached arrow.
- Colours 1–8 and `[`/`]` work by key position on any layout.
