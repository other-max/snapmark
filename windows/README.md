# Snapmark on Windows

> **New.** The Windows app has been tested on one setup so far. Please
> [report what you find](https://github.com/other-max/snapmark/issues/new?template=bug.md),
> including your Windows version and monitor setup (sizes and scaling).

A native build of the same app: GDI for capture, one borderless window per monitor for
the frozen overlay, the Windows clipboard for copying. It runs as a small tray app that
owns the global shortcut (default **Ctrl+Shift+2**) and starts a fresh editor process for
each capture.

Requires 64-bit Windows 10 (version 1703 or later) or Windows 11.

## Install

1. Download `Snapmark-windows-x64.exe` from the latest
   [release](https://github.com/other-max/snapmark/releases) (or, for a build of the latest
   code, the `Snapmark-windows` artifact of the newest *Windows* run under
   the *Actions* tab, which GitHub wraps in a zip).
2. Put it somewhere it can stay, for example a `Snapmark` folder in your user folder.
   It needs no installer and no admin rights.
3. Double-click it. The build isn't code-signed, so Windows SmartScreen says it protected
   your PC from an unrecognized app: click **More info**, then **Run anyway**. This is
   needed once per download.
4. Press **Ctrl+Shift+2**.

Snapmark has no window. Its icon sits in the notification area by the clock; Windows may
tuck it behind the **^** arrow. Click the icon to take a screenshot, right-click it for
the menu: open the screenshots folder, Settings…, Check for updates, quit.

To start it when you sign in: press Win+R, type `shell:startup`, and put a shortcut to
the .exe in the folder that opens.

Screenshots are saved to `Pictures\Screenshots`.

**Updates.** Once a day Snapmark asks GitHub whether there's a newer release and, if so,
says so in a notification. Tray icon → *Check for updates* checks now and opens the
download page of a newer version: download it, quit Snapmark from the tray, and replace
the old .exe with the new one. `check_for_updates = false` in the config turns the daily
check off. The check only asks GitHub for the latest release; it sends nothing else. Notifications appear under the name
*Windows PowerShell*: Windows only shows an app's own name for installed apps.

## Configuration

Tray icon → *Settings…* changes the capture shortcut, the save folder, left-handed keys
and the shadow; a new shortcut works as soon as the window closes. Everything is kept in
`%APPDATA%\snapmark\config.toml` (see [config.example.toml](../config.example.toml)), which
you can also edit by hand; restart Snapmark after that. For a folder there, use single quotes or forward slashes, since TOML treats `\` in double
quotes as an escape: `save_dir = 'D:\Screenshots'` or `save_dir = "D:/Screenshots"`.

Windows itself uses PrtScn and Win+Shift+S for its own screenshot tool, so pick a
shortcut nothing else uses. If the shortcut is taken, a notification says so and the
tray icon still works.

## What to test (if you're helping test)

- One monitor, then several, ideally with different scaling (for example a laptop at 150%
  next to an external monitor at 100%). The frozen overlay should cover each monitor
  exactly, and the saved image should be sharp.
- The overlay should sit above the taskbar and take the keyboard straight away.
- Paste into Paint (white margin) and into a browser, Word or a chat app (transparent
  shadow).
- Emoji and text in the editor.
- Start a capture both ways, with the shortcut and with a click on the tray icon: the
  editor should take the keyboard straight away each time (keys like V and A switch
  tools).

## Known limits

- Not code-signed, so SmartScreen warns on first run. A code-signing certificate would
  remove that, but costs money every year.
- Windows that block screen capture (some video players and password managers) come out
  black in the screenshot.
- HDR monitors may capture with washed-out colours.
