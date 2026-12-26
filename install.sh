#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${PREFIX:-$HOME/.local}"
BIN_DIR="$PREFIX/bin"
APP_DIR="$PREFIX/share/applications"
ICON_DIR="$PREFIX/share/icons/hicolor"

echo "Building TubeLite (release)..."
cargo build --release --manifest-path "$SCRIPT_DIR/Cargo.toml"

install -Dm755 "$SCRIPT_DIR/target/release/tubelite" "$BIN_DIR/tubelite"
mkdir -p "$APP_DIR"
sed "s|^Exec=tubelite|Exec=$BIN_DIR/tubelite|" "$SCRIPT_DIR/assets/tubelite.desktop" > "$APP_DIR/tubelite.desktop"
chmod 644 "$APP_DIR/tubelite.desktop"
install -Dm644 "$SCRIPT_DIR/assets/icons/hicolor/scalable/apps/tubelite.svg" \
  "$ICON_DIR/scalable/apps/tubelite.svg"

for sz in 16 24 32 48 64 128 256 512; do
  install -Dm644 "$SCRIPT_DIR/assets/icons/hicolor/${sz}x${sz}/apps/tubelite.png" \
    "$ICON_DIR/${sz}x${sz}/apps/tubelite.png"
done

command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$ICON_DIR" || true
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$APP_DIR" || true
command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 --noincremental >/dev/null 2>&1 || true

echo "Installed TubeLite to $BIN_DIR/tubelite"
