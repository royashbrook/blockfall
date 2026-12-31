#!/usr/bin/env bash
# Blockfall - looks-app.sh : a copy of the Mac app to try the looks in (#362).
#
#   ci/looks-app.sh <folder>         makes <folder>/Blockfall Looks.app from a release build
#
# It can't touch the real app or its worlds, for three reasons, each enough on its own:
#   - its own app id, so its own preferences,
#   - its own data folder, named in its Info.plist,
#   - the App Sandbox: macOS itself keeps it out of every other app's files.
# It has no update feed, so it never looks for updates. It opens in a new world, in the look
# named by BFFirstLook. APP_ID and SANDBOX=0 are for ci checks that must see what it writes.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT="${1:?which folder?}"
APP="$OUT/Blockfall Looks.app"
APP_ID="${APP_ID:-com.blockfall.looks}"
BUILT="$ROOT/app/.build/release/BlockfallApp"
SPARKLE="$ROOT/app/.build/artifacts/sparkle/Sparkle/Sparkle.xcframework/macos-arm64_x86_64/Sparkle.framework"

( cd "$ROOT/app" && swift build -c release -j "${JOBS:-3}" -Xlinker -w >&2 )
[ ! -e "$APP" ] || { echo "ERROR: $APP is already there" >&2; exit 1; }
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
cp "$BUILT" "$APP/Contents/MacOS/Blockfall Looks"
ditto "$SPARKLE" "$APP/Contents/Frameworks/Sparkle.framework"
cp -R "$ROOT/content" "$APP/Contents/Resources/content"
cp "$ROOT/LICENSE" "$APP/Contents/Resources/LICENSE.txt"
cp "$ROOT/THIRD_PARTY_NOTICES.md" "$APP/Contents/Resources/THIRD_PARTY_NOTICES.md"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Blockfall Looks</string>
  <key>CFBundleDisplayName</key><string>Blockfall Looks</string>
  <key>CFBundleIdentifier</key><string>$APP_ID</string>
  <key>CFBundleVersion</key><string>$(git -C "$ROOT" rev-list --count HEAD)</string>
  <key>CFBundleShortVersionString</key><string>0.1.1</string>
  <key>CFBundleExecutable</key><string>Blockfall Looks</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
  <key>NSBonjourServices</key><array><string>_blockfall._udp</string></array>
  <key>NSLocalNetworkUsageDescription</key><string>Blockfall uses your local network to find and join family multiplayer games.</string>
  <key>BFDataFolder</key><string>Blockfall Looks</string>
  <key>BFFirstLook</key><string>fresh-morning</string>
  <key>BFFirstWorldSeed</key><integer>${SEED:-23}</integer>
</dict></plist>
PLIST
plutil -lint "$APP/Contents/Info.plist" >&2

RIGHTS="$(mktemp)"
trap 'rm -f "$RIGHTS"' EXIT
cat > "$RIGHTS" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>com.apple.security.app-sandbox</key><true/>
  <key>com.apple.security.network.client</key><true/>
  <key>com.apple.security.network.server</key><true/>
</dict></plist>
PLIST
codesign --force --deep --sign - "$APP/Contents/Frameworks/Sparkle.framework" 2>&1 | grep -v 'replacing existing' >&2 || true
if [ "${SANDBOX:-1}" = 1 ]; then
  codesign --force --sign - --entitlements "$RIGHTS" "$APP"
else
  codesign --force --sign - "$APP"
fi
codesign --verify --deep --strict "$APP"
echo "$APP"
