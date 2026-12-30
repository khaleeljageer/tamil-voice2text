#!/usr/bin/env bash
# Install for the current user: the executable (speech models inside) to ~/.local/share/tamil-voice2text, a menu entry, and a launcher.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release
dest="$HOME/.local/share/tamil-voice2text"
mkdir -p "$dest" "$HOME/.local/bin" "$HOME/.local/share/applications"
cp target/release/tamil-voice2text "$dest/"
ln -sf "$dest/tamil-voice2text" "$HOME/.local/bin/tamil-voice2text"
sed "s|@EXEC@|$dest/tamil-voice2text|" packaging/tamil-voice2text.desktop > "$HOME/.local/share/applications/tamil-voice2text.desktop"
echo "installed: run 'tamil-voice2text' or find \"Voice2Text\" in the app menu"
if [ -d "$dest/models" ]; then
  echo "note: $dest/models (from an earlier install) is used instead of the built-in models; delete it if you did not add models there"
fi
