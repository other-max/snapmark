#!/bin/bash
# Builds Snapmark.app (universal: Apple Silicon + Intel) and a disk image to install it
# from. Runs on macOS.
#
#   macos/bundle.sh            ad-hoc signature (macOS forgets Screen Recording on update)
#   SIGN_P12=cert.p12 SIGN_P12_PASSWORD=... macos/bundle.sh
#                              signed with that certificate: a stable identity, so the
#                              Screen Recording permission survives updates
#
#   RELEASE_TAG=v1.2.3 SPARKLE_ED_PRIVATE_KEY=... macos/bundle.sh
#                              also writes dist/appcast.xml, the signed update feed
#                              that release.yml publishes with the disk image
#
# Output: dist/Snapmark.app and dist/Snapmark-macos.dmg (and dist/appcast.xml)
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ID=dev.snapmark.Snapmark

# Sparkle, the updater (src/platform/macos/updater.rs). Pinned: bump both lines together.
SPARKLE_VERSION=2.10.1
SPARKLE_SHA256=1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27
SPARKLE=target/sparkle-$SPARKLE_VERSION
if [ ! -d "$SPARKLE/Sparkle.framework" ]; then
  rm -rf "$SPARKLE" && mkdir -p "$SPARKLE"
  curl -fsSL -o "$SPARKLE.tar.xz" \
    "https://github.com/sparkle-project/Sparkle/releases/download/$SPARKLE_VERSION/Sparkle-$SPARKLE_VERSION.tar.xz"
  echo "$SPARKLE_SHA256  $SPARKLE.tar.xz" | shasum -a 256 -c -
  tar -xJf "$SPARKLE.tar.xz" -C "$SPARKLE"
  rm "$SPARKLE.tar.xz"
fi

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

# Sparkle's update feed: one item, the disk image as it will be published under the tag,
# with its EdDSA signature and this version's CHANGELOG section as release notes.
if [ -n "${RELEASE_TAG:-}" ] && [ -n "${SPARKLE_ED_PRIVATE_KEY:-}" ]; then
  if [ "$RELEASE_TAG" != "v$VERSION" ]; then
    echo "error: tag $RELEASE_TAG doesn't match Cargo.toml's version $VERSION" >&2
    exit 1
  fi
  FEED=$(mktemp -d)
  cp dist/Snapmark-macos.dmg "$FEED/"
  awk -v v="$VERSION" '/^## / { on = ($2 == v); next } on' CHANGELOG.md \
    > "$FEED/Snapmark-macos.md"
  printf '%s' "$SPARKLE_ED_PRIVATE_KEY" | "$SPARKLE/bin/generate_appcast" --ed-key-file - \
    --download-url-prefix "https://github.com/other-max/snapmark/releases/download/$RELEASE_TAG/" \
    --embed-release-notes -o "$PWD/dist/appcast.xml" "$FEED"
  rm -rf "$FEED"
  grep -q 'sparkle:edSignature' dist/appcast.xml
  cat dist/appcast.xml
fi
