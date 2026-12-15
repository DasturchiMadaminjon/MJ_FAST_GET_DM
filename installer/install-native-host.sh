#!/usr/bin/env bash
# MJ Fast Get DM native host'ni Linux/macOS brauzerlariga ro'yxatdan o'tkazadi.
# Foydalanish: ./install-native-host.sh [/yo'l/mjfg-native-host] [EXTENSION_ID]
set -euo pipefail
HOST_PATH="$(realpath "${1:-$(dirname "$0")/mjfg-native-host}")"
EXT_ID="${2:-cikgjbnlmhfejcbaaapbhdcknmocfhba}"
NAME="uz.mjfastget.dm"
[[ "$EXT_ID" =~ ^[a-p]{32}$ ]] || { echo "Noto'g'ri EXTENSION_ID" >&2; exit 1; }
[[ -x "$HOST_PATH" ]] || { echo "Host topilmadi: $HOST_PATH" >&2; exit 1; }

if [[ "$(uname)" == "Darwin" ]]; then
  DIRS=("$HOME/Library/Application Support/Google/Chrome/NativeMessagingHosts"
        "$HOME/Library/Application Support/Microsoft Edge/NativeMessagingHosts")
else
  DIRS=("$HOME/.config/google-chrome/NativeMessagingHosts"
        "$HOME/.config/chromium/NativeMessagingHosts"
        "$HOME/.config/microsoft-edge/NativeMessagingHosts")
fi
for d in "${DIRS[@]}"; do
  mkdir -p "$d"
  cat > "$d/$NAME.json" <<JSON
{
  "name": "$NAME",
  "description": "MJ Fast Get DM native messaging host",
  "path": "$HOST_PATH",
  "type": "stdio",
  "allowed_origins": ["chrome-extension://$EXT_ID/"]
}
JSON
  echo "✓ $d"
done
