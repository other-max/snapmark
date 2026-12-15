#!/bin/bash
# Builds Snapmark.app (universal: Apple Silicon + Intel) and a disk image to install it
# from. Runs on macOS.
#
#   macos/bundle.sh            ad-hoc signature (macOS forgets Screen Recording on update)
#   SIGN_P12=cert.p12 SIGN_P12_PASSWORD=... macos/bundle.sh
#                              signed with that certificate: a stable identity, so the
#                              Screen Recording permission survives updates
#
# Output: dist/Snapmark.app and dist/Snapmark-macos.dmg. For a release, macos/appcast.sh
# then writes the update feed.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ID=dev.snapmark.Snapmark

# Sparkle, the updater (src/platform/macos/updater.rs): fetched once into target/.
source macos/sparkle.sh

for t in aarch64-apple-darwin x86_64-apple-darwin; do
  rustup target add "$t" >/dev/null
  MACOSX_DEPLOYMENT_TARGET=14.0 cargo build --release --target "$t"
done

APP=dist/Snapmark.app
rm -rf dist && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
lipo -create -output "$APP/Contents/MacOS/snapmark" \
  target/aarch64-apple-darwin/release/snapmark target/x86_64-apple-darwin/release/snapmark
cp macos/Snapmark.icns "$APP/Contents/Resources/"
# macOS 26 and later draw the icon from Assets.car, compiled from the Icon Composer file
# by Xcode 26's actool; given only the .icns they shrink it onto a gray tile. Without
# Xcode 26 the app ships with the .icns alone (fine before macOS 26). ICON_XCODE names an
# Xcode to take actool from without switching the whole build to it; REQUIRE_ICON=1 (CI)
# makes a missing actool an error.
actool() {
  if [ -n "${ICON_XCODE:-}" ]; then
    DEVELOPER_DIR="$ICON_XCODE/Contents/Developer" xcrun actool "$@"
  else
    xcrun actool "$@"
  fi
}
ACTOOL_VERSION=$(actool --version 2>/dev/null \
  | sed -n '/short-bundle-version/{n;s/.*<string>\([0-9]*\).*/\1/p;}' || true)
if [ "${ACTOOL_VERSION:-0}" -ge 26 ]; then
  ICONS=$(mktemp -d)
  actool macos/Snapmark.icon --compile "$ICONS" \
    --app-icon Snapmark --platform macosx --target-device mac \
    --minimum-deployment-target 14.0 --output-partial-info-plist "$ICONS/partial.plist" \
    --errors --warnings --output-format human-readable-text
  ls "$ICONS" && cat "$ICONS/partial.plist"
  cp "$ICONS/Assets.car" "$APP/Contents/Resources/"
  rm -rf "$ICONS"
elif [ "${REQUIRE_ICON:-}" = 1 ]; then
  echo "error: Xcode 26 or later is needed to compile macos/Snapmark.icon" >&2
  exit 1
else
  echo "warning: no Xcode 26 actool; macOS 26+ will show the icon on a gray tile" >&2
fi
# Sparkle compares CFBundleVersion, so it is the release version too: CI builds between
# releases carry the last release's number and are offered the next one.
sed -e "s/@VERSION@/$VERSION/g" macos/Info.plist > "$APP/Contents/Info.plist"

# ditto keeps the framework's symlinks. Its XPC services are only for sandboxed apps,
# which Snapmark isn't (Sparkle's docs say they can go).
FW="$APP/Contents/Frameworks/Sparkle.framework"
ditto "$SPARKLE/Sparkle.framework" "$FW"
rm -rf "$FW/XPCServices" "$FW/Versions/B/XPCServices"

if [ -n "${SIGN_P12:-}" ]; then
  echo "Signing with the certificate in $SIGN_P12"
  # Signs the nested Sparkle helpers and framework too, inside out.
  rcodesign sign \
    --p12-file "$SIGN_P12" --p12-password "${SIGN_P12_PASSWORD:-}" "$APP"
else
  echo "No certificate given: ad-hoc signature"
  # Inside out: Sparkle's helpers, the framework (re-sealed without its XPC services),
  # then the app.
  for code in "$FW/Versions/B/Autoupdate" "$FW/Versions/B/Updater.app" "$FW"; do
    codesign --force --sign - "$code"
  done
  codesign --force --identifier "$ID" --sign - "$APP"
fi
codesign --verify --deep --strict "$APP"
# A broken signature fails the build here rather than on someone's Mac.
codesign --verify --strict --verbose=2 "$APP"
codesign -d -r- "$APP"

# The disk image opens as a window with the app beside an Applications shortcut and an
# arrow between them, to drag one onto the other.
STAGE=$(mktemp -d)
RW=dist/Snapmark-rw.dmg
MNT=
cleanup() {
  [ -n "$MNT" ] && hdiutil detach "$MNT" -force >/dev/null 2>&1 || true
  rm -rf "$STAGE" "$RW"
}
trap cleanup EXIT
ditto "$APP" "$STAGE/Snapmark.app"
ln -s /Applications "$STAGE/Applications"
mkdir "$STAGE/.background"
# One TIFF with both resolutions, so Retina screens get the sharp one.
tiffutil -cathidpicheck macos/dmg-background.png macos/dmg-background@2x.png \
  -out "$STAGE/.background/background.tiff"

# hdiutil now and then fails with "Resource busy" on CI machines; a retry clears it.
retry() {
  for try in 1 2 3; do
    "$@" && return 0
    echo "retrying: $*" >&2
    sleep 5
  done
  return 1
}

retry hdiutil create -volname Snapmark -srcfolder "$STAGE" -fs HFS+ -format UDRW -ov "$RW"
MNT=$(hdiutil attach -readwrite -noverify -noautoopen "$RW" | awk -F'\t' '/Apple_HFS/ {print $NF}')
VOL=$(basename "$MNT")

# Finder stores the window layout in the image's .DS_Store. If Finder can't be scripted
# (no GUI session), the image still works, just without the layout.
if ! osascript <<APPLESCRIPT
tell application "Finder"
  with timeout of 120 seconds
    tell disk "$VOL"
      open
      set current view of container window to icon view
      set toolbar visible of container window to false
      set statusbar visible of container window to false
      set the bounds of container window to {200, 120, 860, 548}
      set opts to the icon view options of container window
      set arrangement of opts to not arranged
      set icon size of opts to 128
      set text size of opts to 13
      set background picture of opts to file ".background:background.tiff"
      set position of item "Snapmark.app" of container window to {170, 190}
      set position of item "Applications" of container window to {490, 190}
      close
      open
      update without registering applications
      delay 2
      close
    end tell
  end timeout
end tell
APPLESCRIPT
then
  echo "warning: Finder layout failed; the disk image has the default window" >&2
fi
sync
retry hdiutil detach "$MNT"
MNT=
retry hdiutil convert "$RW" -format UDZO -imagekey zlib-level=9 -ov -o dist/Snapmark-macos.dmg
hdiutil verify dist/Snapmark-macos.dmg
echo "dist/Snapmark-macos.dmg"
