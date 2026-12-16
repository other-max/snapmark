# Snapmark on macOS

A native build of the same app: ScreenCaptureKit for capture, one borderless window per
display for the frozen overlay, the system pasteboard for copying. It runs as a small
menu-bar app that owns the global shortcut (default **⌘⇧2**) and starts a fresh editor
process for each capture.

Requires macOS 14 (Sonoma) or later, Apple Silicon or Intel (the app is universal).

## Install

1. Download `Snapmark-macos.dmg` from the latest
   [release](https://github.com/other-max/snapmark/releases) (or, for a build of the latest
   code, the `Snapmark-macos` artifact of the newest *macOS* run under the *Actions* tab,
   which GitHub wraps in a zip: unzip it to get the .dmg).
2. Open it and drag `Snapmark.app` onto the *Applications* shortcut in the same window.
   Then eject the disk image. Run the copy in Applications, not the one in the disk image.
3. Double-click it. macOS says it can't verify the developer: click **Done**, then open
   **System Settings → Privacy & Security**, scroll down, and click **Open Anyway** next to
   the Snapmark message. Confirm with your password. This is needed once per download.
4. Snapmark asks for **Screen Recording**. Click *Open System Settings*, turn on
   Snapmark under *Screen & System Audio Recording*, then quit Snapmark from its
   menu-bar icon and open it again (macOS only applies the permission after a restart).
5. Press **⌘⇧2**.

Snapmark has no window or Dock icon. Its menu-bar icon is a frame with an arrow. It starts
at the right end of the menu bar, next to the system icons, where the camera notch on a
MacBook is much less likely to hide it; hold ⌘ and drag it to move it. If you can't see
it, check *System Settings → Menu Bar* (macOS 26 and later) that Snapmark is allowed in
the menu bar. Opening Snapmark again while it runs (Finder, Spotlight, Launchpad) shows a
note with a **Quit Snapmark** button (the same note appears on first launch), so you can
always stop it, for example to move it to the Trash.

## Updates

Snapmark checks for a new version once a day using [Sparkle](https://sparkle-project.org),
the updater most Mac apps outside the App Store use. When there is one, Sparkle shows
what changed with an *Install Update* button. If you're busy in another app it waits
behind it instead: a notification says so and the menu item becomes *Install Update
x.y.z…*, which brings it forward. Snapmark then quits, replaces itself and starts again. *Check for Updates…* in the
menu checks right away. To turn the daily check off, run
`defaults write dev.snapmark.Snapmark SUEnableAutomaticChecks -bool false`.

Each download is checked against the signature key built into the app before it is
installed, and an app installed by Sparkle isn't quarantined, so there's no *Open
Anyway* step after an update.

To update by hand instead, quit Snapmark from its menu first: macOS can't replace an app
that is running ("The operation can't be completed because the item is in use").

Versions before 0.3.0 don't have the updater: install 0.3.0 by hand once.

To start it at login: System Settings → General → Login Items → add Snapmark.

macOS asks you to re-confirm Screen Recording for screen-capture apps about once a month.
That prompt is from the system and is expected.

## Configuration

Menu-bar icon → *Settings…* opens the Settings window: save folder, left-handed keys,
the capture shortcut and the drop shadow (with a preview). Changes are saved to
`~/.config/snapmark/config.toml` as you make them (a shortcut once you press Enter), and a
new shortcut takes effect when the window closes. Its *Edit config file* button opens that
file for the rest, such as your own keys. A shortcut edited in the file by hand takes
effect when you next close Settings, or quit and reopen Snapmark. The
macOS-only setting is the capture shortcut:

```toml
hotkey = "cmd+shift+2"   # e.g. "ctrl+shift+s", "cmd+alt+a"
```

## Signing, and why permissions can reset

macOS ties the Screen Recording permission to the app's code signature.

- **Without a certificate** the build is *ad-hoc* signed. Every new build has a different
  signature, so after updating you need to turn Screen Recording off and on again for
  Snapmark (or remove it with − and re-add it).
- **With a self-signed certificate** in the repository secrets, every build carries the
  same identity and the permission survives updates. It costs nothing. Gatekeeper still
  shows the *Open Anyway* step once per download, because the certificate isn't from
  Apple.

To sign with your own certificate, add two repository secrets under *Settings → Secrets
and variables → Actions*:

| Secret | Value |
| --- | --- |
| `MACOS_SIGN_P12_BASE64` | the `.p12` file, base64-encoded (`base64 -i cert.p12`) |
| `MACOS_SIGN_P12_PASSWORD` | its password |

Any code-signing certificate works. To make one with OpenSSL:

```sh
cat > ext.cnf <<'CNF'
[req]
distinguished_name=dn
prompt=no
[dn]
CN=Snapmark Self-Signed
[ext]
basicConstraints=critical,CA:false
keyUsage=critical,digitalSignature
extendedKeyUsage=critical,codeSigning
CNF
openssl req -x509 -newkey rsa:2048 -nodes -keyout key.pem -out cert.pem -days 7300 -config ext.cnf -extensions ext
openssl pkcs12 -export -inkey key.pem -in cert.pem -out cert.p12 -certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -macalg sha1
```

Keep the key private: anyone holding it could sign an app that macOS would treat as
Snapmark, with its Screen Recording permission.

Releases also need a third secret, `SPARKLE_ED_PRIVATE_KEY`, for updates: the private
half of the key in `SUPublicEDKey` in [Info.plist](Info.plist), which signs the update feed
(`appcast.xml`) each release publishes. Without it a release still builds but installed
copies aren't offered it. Sparkle's `bin/generate_keys` (in its release download) makes a
key pair; `generate_keys -x file` exports the private key in this format. If you fork
Snapmark, make your own key pair and change `SUPublicEDKey` and `SUFeedURL`.

A paid Apple Developer ID (notarized builds) would remove the *Open Anyway* step too; the
build script would need `rcodesign notary-submit` added.

## Building on a Mac yourself

Install Rust with [rustup](https://rustup.rs) and the Xcode Command Line Tools
(`xcode-select --install`), then run `macos/bundle.sh`. A locally built app isn't
quarantined, so Gatekeeper doesn't ask.

The app icon for macOS 26 and later is compiled from `macos/Snapmark.icon` by Xcode 26's
`actool`, so that step needs the full Xcode 26 or later (set `ICON_XCODE=/Applications/Xcode.app`
if it isn't your selected Xcode). Without it the build still works, and the app uses
`macos/Snapmark.icns`, which macOS 26 and later show shrunk onto a gray tile.

### Changing the icon

The artwork is drawn three times, on the same 1024 px grid: `linux/snapmark.svg` (the
source), the layers in `macos/Snapmark.icon/Assets/` (the same shapes full-bleed, without
shadows, background as its own layer; open the folder in Icon Composer to preview it), and
`macos/Snapmark.icns`. Render the SVG at 16 to 1024 px into a `Snapmark.iconset` folder and
run `iconutil -c icns Snapmark.iconset` to rebuild the .icns.

## Corporate Macs

Admin rights cover the *Open Anyway* step. They don't override a management (MDM)
profile: if your organisation blocks Screen Recording for unapproved apps, or only lets
approved apps run, Snapmark can't work until IT allows it. `sudo profiles show` lists the
installed profiles.

## Resolution

Captures are taken at each display's full backing resolution (the pixels macOS draws, which
for a scaled Retina mode can differ from the panel's), so a region on a Retina display is
saved at about twice its size in points, as sharp as it looks on screen.
