#!/bin/bash
# Builds Snapmark.app (universal: Apple Silicon + Intel) and a disk image to install it
# from. Runs on macOS.
#
#   macos/bundle.sh            ad-hoc signature (macOS forgets Screen Recording on update)
#   SIGN_P12=cert.p12 SIGN_P12_PASSWORD=... macos/bundle.sh
#                              signed with that certificate: a stable identity, so the
#                              Screen Recording permission survives updates
#
# Output: dist/Snapmark.app and dist/Snapmark-macos.dmg
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
BUILD=${BUILD_NUMBER:-$(git rev-list --count HEAD 2>/dev/null || echo 1)}
ID=dev.snapmark.Snapmark

for t in aarch64-apple-darwin x86_64-apple-darwin; do
  rustup target add "$t" >/dev/null
  MACOSX_DEPLOYMENT_TARGET=14.0 cargo build --release --target "$t"
done

APP=dist/Snapmark.app
rm -rf dist && mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
lipo -create -output "$APP/Contents/MacOS/snapmark" \
  target/aarch64-apple-darwin/release/snapmark target/x86_64-apple-darwin/release/snapmark
cp macos/Snapmark.icns "$APP/Contents/Resources/"
# macOS 26 and later draw icons from Assets.car, compiled from the Icon Composer file;
# given only the .icns they shrink it onto a gray tile. Needs Xcode 26 or later. Older
# macOS versions keep using Snapmark.icns.
ICONS=$(mktemp -d)
xcrun actool macos/Snapmark.icon --compile "$ICONS" \
  --app-icon Snapmark --platform macosx --target-device mac \
  --minimum-deployment-target 14.0 --output-partial-info-plist "$ICONS/partial.plist" \
  --errors --warnings --output-format human-readable-text
cp "$ICONS/Assets.car" "$APP/Contents/Resources/"
rm -rf "$ICONS"
sed -e "s/@VERSION@/$VERSION/" -e "s/@BUILD@/$BUILD/" macos/Info.plist > "$APP/Contents/Info.plist"

if [ -n "${SIGN_P12:-}" ]; then
  echo "Signing with the certificate in $SIGN_P12"
  rcodesign sign \
    --p12-file "$SIGN_P12" --p12-password "${SIGN_P12_PASSWORD:-}" "$APP"
else
  echo "No certificate given: ad-hoc signature"
  codesign --force --identifier "$ID" --sign - "$APP"
fi
# A broken signature fails the build here rather than on someone's Mac.
codesign --verify --strict --verbose=2 "$APP"
codesign -d -r- "$APP"

# The disk image opens as a window with the app beside an Applications shortcut, to drag
# one onto the other.
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
ditto "$APP" "$STAGE/Snapmark.app"
ln -s /Applications "$STAGE/Applications"
# hdiutil now and then fails with "Resource busy" on CI machines; a retry clears it.
for try in 1 2 3; do
  if hdiutil create -volname Snapmark -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov dist/Snapmark-macos.dmg; then
    break
  fi
  [ "$try" = 3 ] && exit 1
  sleep 5
done
hdiutil verify dist/Snapmark-macos.dmg
echo "dist/Snapmark-macos.dmg"
