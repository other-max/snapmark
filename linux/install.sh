#!/bin/bash
# Installs (or updates) Snapmark from the latest GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/other-max/snapmark/master/linux/install.sh | bash
#   linux/install.sh path/to/snapmark-linux-amd64.deb     # install a .deb you already have
#
# Installs /usr/bin/snapmark, an app-menu entry and an icon, plus wl-clipboard and
# libnotify-bin if missing. An old hand-installed ~/.local/bin/snapmark becomes a link to
# /usr/bin/snapmark, so keyboard shortcuts that point at it keep working.
set -euo pipefail

URL=https://github.com/other-max/snapmark/releases/latest/download/snapmark-linux-amd64.deb

if [ "$(dpkg --print-architecture 2>/dev/null)" != amd64 ]; then
  echo "snapmark: only amd64 (x86_64) Debian/Ubuntu/Pop!_OS packages are built" >&2
  exit 1
fi

if [ $# -ge 1 ]; then
  DEB=$(realpath "$1")
else
  TMP=$(mktemp -d)
  trap 'rm -rf "$TMP"' EXIT
  DEB="$TMP/snapmark-linux-amd64.deb"
  echo "Downloading $URL"
  curl -fL --progress-bar -o "$DEB" "$URL"
  chmod 644 "$DEB"   # apt's sandbox user must be able to read it
  chmod 755 "$TMP"
fi

sudo apt-get install -y "$DEB"

OLD="$HOME/.local/bin/snapmark"
if [ -f "$OLD" ] && [ ! -L "$OLD" ]; then
  rm "$OLD"
  ln -s /usr/bin/snapmark "$OLD"
  echo "Replaced the hand-built $OLD with a link to /usr/bin/snapmark"
fi

echo "Installed: $(dpkg-query -W -f='snapmark ${Version}' snapmark)"
