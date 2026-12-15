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
