#!/bin/sh
# Signs a locally built FlowShip.app with the development identity from
# scripts/dev-cert.sh (hardened runtime and FlowShip's entitlements), sidecar first.
set -eu
APP="${1:?usage: sign-dev.sh path/to/FlowShip.app}"
KC="$HOME/Library/Keychains/flowship-dev.keychain-db"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
HASH="$(sh "$ROOT/scripts/dev-cert.sh")"
ENT="$ROOT/apps/desktop/src-tauri/entitlements.plist"
for helper in "$APP"/Contents/MacOS/*; do
  case "$helper" in
    */flowship-engine | */flowship-voice | */flowship-mcp | */flowship-llm) codesign --force --options runtime --keychain "$KC" --sign "$HASH" "$helper" ;;
  esac
done
codesign --force --options runtime --entitlements "$ENT" --keychain "$KC" --sign "$HASH" "$APP"
codesign --verify --strict --verbose=1 "$APP"
echo "Designated requirement:"
codesign -d -r- "$APP" 2>&1 | sed -n 's/^designated => /  /p'
