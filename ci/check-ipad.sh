#!/usr/bin/env bash
# Blockfall — check-ipad.sh : the iPad app checks its own screens (#360).
# It runs on a simulator made for this and deleted afterwards, never on one you use, and
# without opening Simulator.app or making a sound. Build first: ci/build-ipad.sh Debug
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
APP="${1:-$ROOT/build/ipad-derived/Build/Products/Debug-iphonesimulator/Blockfall.app}"
MODEL="${BF_IPAD_MODEL:-iPad Air 11-inch (M4)}"
[ -d "$APP" ] || { echo "ERROR: no app at $APP, run ci/build-ipad.sh Debug first" >&2; exit 1; }

DEVICE="$(xcrun simctl create "Blockfall check $$" "$MODEL")"
OUT="$(mktemp)"
trap 'xcrun simctl shutdown "$DEVICE" >/dev/null 2>&1 || true; xcrun simctl delete "$DEVICE"; rm -f "$OUT"' EXIT
xcrun simctl bootstatus "$DEVICE" -b >/dev/null
xcrun simctl install "$DEVICE" "$APP"
xcrun simctl launch --console-pty "$DEVICE" com.blockfall.game --padcheck 2>&1 \
  | grep --line-buffered -i "padcheck\|FAIL" | tee "$OUT" || true
grep -q "^PADCHECK OK" "$OUT"
