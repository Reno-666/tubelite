#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local}"
rm -f "$PREFIX/bin/tubelite"
rm -f "$PREFIX/share/applications/tubelite.desktop"
rm -f "$PREFIX/share/icons/hicolor/scalable/apps/tubelite.svg"

for sz in 16 24 32 48 64 128 256 512; do
  rm -f "$PREFIX/share/icons/hicolor/${sz}x${sz}/apps/tubelite.png"
done

command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$PREFIX/share/icons/hicolor" || true
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$PREFIX/share/applications" || true

echo "Uninstalled TubeLite from $PREFIX"
