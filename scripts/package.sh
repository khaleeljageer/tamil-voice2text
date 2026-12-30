#!/usr/bin/env bash
# Build dist/tamil-voice2text/: the executable (speech models inside; it runs offline, on its own), licence and README.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release
out=dist/tamil-voice2text
rm -rf "$out" && mkdir -p "$out"
cp target/release/tamil-voice2text "$out/"
cp vendor/tinyasr/LICENSE "$out/LICENSE-tinyasr"
cp README.md "$out/"
echo "packaged: $out ($(du -sh "$out" | cut -f1))"
