#!/usr/bin/env bash
# Install for the current user: binary + models to ~/.local/share/tamil-voice2text, a menu entry, and a launcher.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release
dest="$HOME/.local/share/tamil-voice2text"
mkdir -p "$dest/models" "$HOME/.local/bin" "$HOME/.local/share/applications"
cp target/release/tamil-voice2text "$dest/"
cp models/* "$dest/models/"
ln -sf "$dest/tamil-voice2text" "$HOME/.local/bin/tamil-voice2text"
sed "s|@EXEC@|$dest/tamil-voice2text|" packaging/tamil-voice2text.desktop > "$HOME/.local/share/applications/tamil-voice2text.desktop"
echo "installed: run 'tamil-voice2text' or find \"Tamil Voice to Text\" in the app menu"
