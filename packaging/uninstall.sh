#!/bin/sh
# Remove MoonLantern for the current user. Your mods, load order and the
# settings folder (~/.config/moonlantern) are left alone.
set -eu

bin="${XDG_BIN_HOME:-$HOME/.local/bin}"
data="${XDG_DATA_HOME:-$HOME/.local/share}"

rm -f "$bin/moonlantern" "$data/applications/moonlantern.desktop"
for s in 16 24 32 48 64 128 256 512; do
    rm -f "$data/icons/hicolor/${s}x${s}/apps/moonlantern.png"
done
rm -f "$data/icons/hicolor/scalable/apps/moonlantern.svg"
rm -rf "$data/doc/moonlantern"

command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$data/applications" || true
echo "MoonLantern is removed. Your settings are still in ~/.config/moonlantern; delete that folder too if you want."
