#!/usr/bin/env bash
# Build a portable folder: dist/tamil-voice2text/{tamil-voice2text, models/}. Copy it anywhere; it runs offline.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release
out=dist/tamil-voice2text
rm -rf "$out" && mkdir -p "$out/models"
cp target/release/tamil-voice2text "$out/"
cp models/*.tzf* models/silero_vad.onnx* models/tinylid.bin* models/tinypar.tpar* "$out/models/" 2>/dev/null || true
cp vendor/tinyasr/LICENSE "$out/LICENSE-tinyasr"
cp README.md "$out/"
echo "packaged: $out ($(du -sh "$out" | cut -f1))"
