#!/bin/sh
# Install MoonLantern for the current user (no admin rights needed).
# Run from the unpacked release folder:  ./install.sh
set -eu

here=$(cd "$(dirname "$0")" && pwd)
bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"

install -Dm755 "$here/moonlantern" "$bin/moonlantern"
install -Dm644 "$here/moonlantern.desktop" "$data/applications/moonlantern.desktop"
for s in 16 24 32 48 64 128 256 512; do
    install -Dm644 "$here/icons/moonlantern-$s.png" "$data/icons/hicolor/${s}x${s}/apps/moonlantern.png"
done
install -Dm644 "$here/icons/moonlantern.svg" "$data/icons/hicolor/scalable/apps/moonlantern.svg"
install -Dm644 "$here/LICENSE" "$data/doc/moonlantern/LICENSE"
install -Dm644 "$here/THIRD-PARTY-LICENSES.txt" "$data/doc/moonlantern/THIRD-PARTY-LICENSES.txt"
install -Dm644 "$here/README.md" "$data/doc/moonlantern/README.md"

# Refresh the menu and icon caches when the tools exist (harmless if they don't).
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$data/applications" || true
command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$data/icons/hicolor" || true

echo "MoonLantern is installed. Find it in your apps menu, or run: $bin/moonlantern"
case ":$PATH:" in
    *":$bin:"*) ;;
    *) echo "Note: $bin is not on your PATH, so typing 'moonlantern' in a terminal won't work; the menu entry will." ;;
esac
