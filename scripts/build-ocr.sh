#!/bin/sh
# Build the optional macOS Vision OCR helper used when OPENBROWSE_BROWSER_IMAGE_ENGINE=ocr.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
OUT="${1:-$ROOT/target/release/openbrowse-ocr}"
mkdir -p "$(dirname "$OUT")"
xcrun swiftc -O \
  -framework Foundation \
  -framework ImageIO \
  -framework Vision \
  -framework CoreGraphics \
  "$ROOT/macos/openbrowse-ocr/main.swift" \
  -o "$OUT"
echo "built $OUT"
