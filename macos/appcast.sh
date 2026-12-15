#!/bin/bash
# Writes dist/appcast.xml, the Sparkle update feed for a release, after macos/bundle.sh
# has built dist/Snapmark-macos.dmg. Runs on macOS.
#
#   SPARKLE_ED_PRIVATE_KEY=... macos/appcast.sh v1.2.3
#
# The feed has one item: the disk image as it will be published under that tag, its
# EdDSA signature (checked by installed copies against SUPublicEDKey in Info.plist), and
# that version's CHANGELOG section as release notes. release.yml uploads it with the
# release; installed copies read it from releases/latest/download/appcast.xml.
set -euo pipefail
cd "$(dirname "$0")/.."

TAG=${1:?usage: macos/appcast.sh TAG}
: "${SPARKLE_ED_PRIVATE_KEY:?the feed signing key is needed (see macos/README.md)}"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
if [ "$TAG" != "v$VERSION" ]; then
  echo "error: tag $TAG doesn't match Cargo.toml's version $VERSION" >&2
  exit 1
fi
source macos/sparkle.sh

FEED=$(mktemp -d)
trap 'rm -rf "$FEED"' EXIT
cp dist/Snapmark-macos.dmg "$FEED/"
# generate_appcast takes release notes from a file named like the archive.
awk -v v="$VERSION" '/^## / { on = ($2 == v); next } on' CHANGELOG.md > "$FEED/Snapmark-macos.md"
if ! grep -q '[^[:space:]]' "$FEED/Snapmark-macos.md"; then
  echo "error: CHANGELOG.md has no \"## $VERSION\" section for the release notes" >&2
  exit 1
fi
printf '%s' "$SPARKLE_ED_PRIVATE_KEY" | "$SPARKLE/bin/generate_appcast" --ed-key-file - \
  --download-url-prefix "https://github.com/other-max/snapmark/releases/download/$TAG/" \
  --embed-release-notes -o "$PWD/dist/appcast.xml" "$FEED"
grep -q 'sparkle:edSignature' dist/appcast.xml
cat dist/appcast.xml
