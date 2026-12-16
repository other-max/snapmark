# Changelog

## Unreleased

- Windows: the tray menu has *Settings…* (a new shortcut works as soon as the window
  closes) in place of *Open config file*, and *Check for updates*. Snapmark also checks
  once a day and says when a newer version is out (`check_for_updates = false` turns that
  off).

## 0.3.0 (2026-12-16)

- Windows 10/11: a tray app with a global
  shortcut (default Ctrl+Shift+2) and the same editor. Built by CI as an unsigned
  `Snapmark-windows-x64.exe`; see windows/README.md.
- macOS: notifications come from Snapmark itself, with its icon, instead of from Script
  Editor. A saved screenshot's notification shows a thumbnail, and clicking it shows the
  file in Finder. macOS asks once whether Snapmark may show notifications.
- macOS: the disk image opens to a styled window, with the app, an arrow and the
  Applications shortcut laid out to drag across.
- macOS: the menu-bar icon starts at the right end of the menu bar, next to the system
  icons. macOS put it at the left end, which on a MacBook with a full menu bar is behind
  the camera notch. Anyone who had moved it finds it there once; ⌘-drag it to move it.
- New, more colorful app icon (orange to violet). On macOS 26 and later it ships in the
  new icon format, so macOS shows it in full color instead of shrinking it onto a gray
  tile.
- macOS: automatic updates with Sparkle. Snapmark checks once a day and offers new
  versions; *Check for Updates…* in the menu checks now. Install this version by hand
  once (quit Snapmark first); later ones install themselves.
- Linux: *Check for Updates* in the app-menu entry's right-click menu (or
  `snapmark --check-updates`), and a daily check after a capture that offers to install
  the new `.deb` (`check_for_updates = false` turns it off).
- macOS: the app's build number (`CFBundleVersion`) is now its version.
- A Settings window for the save folder, left-handed keys, the macOS capture shortcut and the
  drop shadow (softness, drop and darkness, with a live preview). macOS: *Settings…* in the
  menu bar replaces *Open config file*, and a new shortcut applies when the window closes.
  Linux: *Snapmark Settings* in the app menu, or `snapmark --settings`. Changes are written
  to config.toml as you make them, keeping its comments and other settings.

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
