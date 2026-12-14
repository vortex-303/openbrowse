#!/bin/sh
# Build release binary and install it (default: ~/.local/bin/openbrowse).
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
DEST="${1:-$HOME/.local/bin/openbrowse}"
mkdir -p "$(dirname "$DEST")"
cd "$ROOT"
cargo build --release
install -m 755 target/release/openbrowse "$DEST"
echo "installed $DEST"
