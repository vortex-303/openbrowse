#!/bin/sh
# Install the OpenBrowse Chrome native-messaging host for local browsers.
# Usage: scripts/install-browser-host.sh   (after cargo build --release)
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN="${OPENBROWSE_BIN:-$ROOT/target/release/openbrowse}"
[ -x "$BIN" ] || ( cd "$ROOT" && cargo build --release )
[ -x "$BIN" ] || { echo "openbrowse binary not built: $BIN" >&2; exit 1; }

HOST_NAME="com.openbrowse.browser"

EXT_ID=$(python3 - "$ROOT/extension/manifest.json" <<'PY'
import base64, hashlib, json, sys
manifest = json.load(open(sys.argv[1]))
public = base64.b64decode(manifest["key"])
digest = hashlib.sha256(public).digest()[:16]
print(''.join(chr(ord('a') + (b >> 4)) + chr(ord('a') + (b & 15)) for b in digest))
PY
)

WRAPPER_DIR="$HOME/.openbrowse/bin"
WRAPPER="$WRAPPER_DIR/openbrowse-chrome-native-host"
mkdir -p "$WRAPPER_DIR"
cat > "$WRAPPER" <<WRAP
#!/bin/sh
exec "$BIN" --chrome-native-host
WRAP
chmod 755 "$WRAPPER"

HOST_JSON=$(mktemp)
python3 - "$HOST_JSON" "$WRAPPER" "$EXT_ID" "$HOST_NAME" <<'PY'
import json, sys
path, wrapper, ext_id, host = sys.argv[1:5]
json.dump({
    "name": host,
    "description": "OpenBrowse browser bridge",
    "path": wrapper,
    "type": "stdio",
    "allowed_origins": [f"chrome-extension://{ext_id}/"],
}, open(path, "w"), indent=2)
PY

install_host() {
  dir="$1"
  [ -n "$dir" ] || return 0
  mkdir -p "$dir"
  cp "$HOST_JSON" "$dir/$HOST_NAME.json"
  echo "installed $dir/$HOST_NAME.json"
}

case "$(uname -s)" in
  Darwin)
    install_host "$HOME/Library/Application Support/Google/Chrome/NativeMessagingHosts"
    install_host "$HOME/Library/Application Support/Chromium/NativeMessagingHosts"
    install_host "$HOME/Library/Application Support/Microsoft Edge/NativeMessagingHosts"
    install_host "$HOME/Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts"
    install_host "$HOME/Library/Application Support/Arc/User Data/NativeMessagingHosts"
    install_host "$HOME/Library/Application Support/Vivaldi/NativeMessagingHosts"
    install_host "$HOME/Library/Application Support/com.operasoftware.Opera/NativeMessagingHosts"
    ;;
  Linux)
    install_host "$HOME/.config/google-chrome/NativeMessagingHosts"
    install_host "$HOME/.config/chromium/NativeMessagingHosts"
    install_host "$HOME/.config/microsoft-edge/NativeMessagingHosts"
    install_host "$HOME/.config/BraveSoftware/Brave-Browser/NativeMessagingHosts"
    install_host "$HOME/.config/vivaldi/NativeMessagingHosts"
    ;;
  *)
    echo "unsupported platform: $(uname -s)" >&2
    exit 1
    ;;
esac

rm -f "$HOST_JSON"
echo
echo "OpenBrowse native host installed."
echo "Extension ID: $EXT_ID"
echo "Load unpacked extension: chrome://extensions -> Developer mode -> Load unpacked -> $ROOT/extension"
echo "Set OPENBROWSE_BROWSER_BACKEND=extension to require it, or auto (default) to prefer it when connected."
