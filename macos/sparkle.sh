# Sourced by bundle.sh and appcast.sh: makes sure Sparkle is unpacked in target/ and sets
# SPARKLE to its folder (Sparkle.framework, bin/generate_appcast, ...).
# Pinned: bump the version and its checksum together.
SPARKLE_VERSION=2.10.1
SPARKLE_SHA256=1a856d2a9edb8e628de88121d7be04cf0e2167f8641650b78fca00b14244cf27
SPARKLE=target/sparkle-$SPARKLE_VERSION
if [ ! -d "$SPARKLE" ]; then
  mkdir -p target
  SPARKLE_TMP=$(mktemp -d target/sparkle-tmp.XXXXXX)
  curl -fsSL -o "$SPARKLE_TMP/sparkle.tar.xz" \
    "https://github.com/sparkle-project/Sparkle/releases/download/$SPARKLE_VERSION/Sparkle-$SPARKLE_VERSION.tar.xz"
  echo "$SPARKLE_SHA256  $SPARKLE_TMP/sparkle.tar.xz" | shasum -a 256 -c -
  mkdir "$SPARKLE_TMP/out"
  tar -xJf "$SPARKLE_TMP/sparkle.tar.xz" -C "$SPARKLE_TMP/out"
  # Only a complete unpack takes the final name, so a failed one is never reused.
  mv "$SPARKLE_TMP/out" "$SPARKLE"
  rm -rf "$SPARKLE_TMP"
fi
