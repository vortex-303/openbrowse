#!/bin/sh
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DEST="${OPENBROWSE_OCR_DEST:-$HOME/.openbrowse/bin/openbrowse-ocr}"
mkdir -p "$(dirname "$DEST")"
"$ROOT/scripts/build-ocr.sh" "$DEST"
echo "installed $DEST"
