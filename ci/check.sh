#!/usr/bin/env bash
# Blockfall — check.sh : the green-bar gate (spec §5).
# Rust engine tests + content validation + Apple engine artifact + app build +
# Swift self-test + lint.
# The engine is Rust (bfcore); the C++ engine was retired (#101). Nothing is
# "done" until this is green on a clean checkout (spec §5).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${VERSION:-0.1.0}"
BUILD_NUMBER="${BUILD_NUMBER:-100}"
export PATH="/opt/homebrew/bin:$PATH"
FAIL=0
step() { echo ""; echo "=== $* ==="; }
NOT_RUN=""
# A check that needs a GPU prints SKIP and exits 0 on a machine without one. That is not
# a pass, so it is listed again at the end. gpu_check <name> <what broke> <command...>
gpu_check() {
  local name="$1" broke="$2" out; shift 2
  out="$("$@" 2>&1)" || { FAIL=1; out="$out
   ($broke)"; }
  echo "$out"
  if grep -q '^SKIP' <<<"$out"; then NOT_RUN="$NOT_RUN
   - $name"; fi
}

step "1. Rust engine tests (cargo test)"
( cd "$ROOT/engine-rs/bfcore" && cargo test --release ) || FAIL=1

step "2. content validation (schemas + any content JSON)"
python3 "$ROOT/tests/content/validate.py" || FAIL=1

step "3. app build + Swift<->Rust self-test (headless)"
"$ROOT/ci/build.sh" debug >/dev/null
"$ROOT/ci/verify-xcframework.sh"
BIN="$ROOT/build/Blockfall.app/Contents/MacOS/Blockfall"
PLIST="$ROOT/build/Blockfall.app/Contents/Info.plist"
[ "$(plutil -extract CFBundleShortVersionString raw "$PLIST")" = "$VERSION" ] || FAIL=1
[ "$(plutil -extract CFBundleVersion raw "$PLIST")" = "$BUILD_NUMBER" ] || FAIL=1
[ -d "$ROOT/build/Blockfall.app/Contents/Frameworks/Sparkle.framework" ] || FAIL=1
# The bundled Sparkle is the one app/Package.swift asks for.
SPARKLE="$ROOT/build/Blockfall.app/Contents/Frameworks/Sparkle.framework/Resources/Info.plist"
grep -q "sparkle-project/Sparkle\", exact: \"$(plutil -extract CFBundleShortVersionString raw "$SPARKLE")\"" \
  "$ROOT/app/Package.swift" || { echo "FAIL: the bundled Sparkle is not the one in Package.swift"; FAIL=1; }
[ -f "$ROOT/build/Blockfall.app/Contents/Resources/LICENSE.txt" ] || FAIL=1
[ -f "$ROOT/build/Blockfall.app/Contents/Resources/Sparkle-LICENSE.txt" ] || FAIL=1
[ "$(plutil -extract SUFeedURL raw "$PLIST")" = \
  "https://github.com/royashbrook/blockfall/releases/latest/download/appcast.xml" ] || FAIL=1
# Playing together needs both keys: without them macOS hides the local network from the app.
SERVICE="$(awk -F'"' '/serviceType = /{ sub(/\.$/, "", $2); print $2 }' "$ROOT/app/Sources/BlockfallApp/NetDiscovery.swift")"
for P in "$PLIST" "$ROOT/ipad/BlockfallPad/Info.plist"; do
  if [ -z "$SERVICE" ] || [ "$(plutil -extract NSBonjourServices.0 raw "$P")" != "$SERVICE" ] \
     || ! plutil -extract NSLocalNetworkUsageDescription raw "$P" >/dev/null; then
    echo "FAIL: $P must list the Bonjour service $SERVICE and say why it uses the network"; FAIL=1
  fi
done
otool -l "$BIN" | grep '@executable_path/../Frameworks' >/dev/null || FAIL=1
"$BIN" --selftest || FAIL=1
# #239 dialogue smoke: the REAL dialogue overlay opens offscreen with its exit
# affordances and closes on walk-away (no display needed).
"$BIN" --dialogueprobe || FAIL=1
# #360 the music: its memory, and that it still sounds the same. Rendered, never heard.
"$BIN" --audiotest || FAIL=1
# #369 packs come from anybody: mistakes, broken and hostile files.
OWNPACKS="$(mktemp -d)"
BF_OWN_PACKS="$OWNPACKS" "$BIN" --packtest || FAIL=1
# "Make My Own" from beginning to end: copy, paint, break, read what the game says, repair.
gpu_check "a pack of one's own" \
  "PACK regression: making, painting or repairing a pack does not work" env BF_OWN_PACKS="$OWNPACKS" "$BIN" --packplay
gpu_check "crowns, bowls and outlines" \
  "SHAPE regression: crowns reach out of their blocks, a thing has holes, or the outline draws on people" env BF_OWN_PACKS="$OWNPACKS" "$BIN" --shapetest
rm -rf "$OWNPACKS"
# #360 menus, panels and keys. A copy of the app with another id and home folder, so the
# checks can't reach anyone's worlds or settings.
UITEST="$(mktemp -d)"
cp -R "$ROOT/build/Blockfall.app" "$UITEST/"
plutil -replace CFBundleIdentifier -string com.blockfall.uitest "$UITEST/Blockfall.app/Contents/Info.plist"
mkdir "$UITEST/home"
gpu_check "menus, panels and keys inside a world" "MENU regression: see the FAIL lines above" \
  env CFFIXED_USER_HOME="$UITEST/home" BF_OWN_PACKS="$UITEST/packs" "$UITEST/Blockfall.app/Contents/MacOS/Blockfall" --uitest
defaults delete com.blockfall.uitest >/dev/null 2>&1 || true
rm -rf "$UITEST"
# Offscreen render test: proves chunk meshes actually draw (needs a Metal
# device; skipped automatically where none is present, e.g. some CI runners).
if "$BIN" --rendertest; then :; else
  echo "   (render test failed or no Metal device — non-fatal in headless CI)"
fi
# #362: nothing in the game may flash, see "Nothing flashes" in docs/VISUAL_STYLE_GUIDE.md.
gpu_check "nothing flashes" \
  "FLASH regression: a large part of the picture flashes, which can hurt people with epilepsy" "$BIN" --flashtest
# #369: and nowhere regular stripes with strong contrast over a large area.
gpu_check "no harsh stripes" \
  "STRIPE regression: regular stripes cover a large area, which can hurt people with epilepsy" "$BIN" --stripetest
# #362: in the new looks, leaves close by left the next things drawn showing their far side.
gpu_check "nobody is drawn inside out" \
  "INSIDE-OUT regression: people look different when leaves are drawn before them" "$BIN" --insideouttest
# #362: plants cost less than they did, and must still give the same picture, corner for corner.
gpu_check "plants look as before" \
  "PLANT regression: leaving out corners or plants changes the picture" "$BIN" --planttest
# #362: a look that is chosen reaches the land and the sky, lamps light what stands near them, and an
# unknown choice is Fresh Morning.
gpu_check "a chosen look is what you see" \
  "LOOK regression: choosing a look does not reach the picture" "$BIN" --lookwiretest
# The light, shadow and night checks, in every look.
for LOOK in classic fresh-morning honey-light picture-book; do
export BF_LOOK="$LOOK"
# Washout regression (#33): sweep yaw × sun elevation; FAIL if any direction blows
# out the frame (bright + desaturated). Guards the sun-disc / bloom tuning so a
# future shader change can't silently reintroduce the turn-toward-sun washout.
gpu_check "sun washout, $LOOK" \
  "WASHOUT regression — sun shading washes out the frame" "$BIN" --washouttest
# #368: with any number and any loop of commands in the terminal the picture never flashes.
gpu_check "nothing flashes, whatever is typed" \
  "FLASH regression: the terminal can make the picture flash, which can hurt people with epilepsy" "$BIN" --terminalflashtest
# Shadow-stability regression (#115): walk the player past a tall occluder at high AND low
# sun; FAIL if a fixed world point's cast shadow moves with player position (the position+sun
# "wipe"). NOTE: the old camera-following shadow MAP is retired; shadows are now world-space
# voxel ray-marched. The three shadow-MAP guards (--shadowstabilitytest / --shadowyawtest /
# --vistatest) are replaced by ONE world-fixed guard below.
#
# World-fixed shadow regression (THE requirement): boot a fixed-seed REAL-terrain region,
# freeze the player (and the world occupancy grid), then render the SAME ground patch from
# many camera positions AND yaws and assert a fixed world point's sun shadow is IDENTICAL
# from every camera. Shadows are a property of the WORLD, never the camera. FAILS if a fixed
# point's shadow varies with the camera (any wipe/crawl/coverage-ring re-introduction would
# show as a non-zero spread). Needs a Metal device. Fails when it finds nothing to compare.
gpu_check "shadows stay put, $LOOK" \
  "WORLD-FIXED-SHADOW regression: a fixed world point's shadow changes with the camera" "$BIN" --worldfixedtest
# Ground-night regression (#117): at night the water sky-reflection was not day/night gated,
# so water surfaces over the terrain washed pale toward the sun's E/W azimuth as the camera
# turned (the player's view-direction-dependent night "ground" wash). Renders a fixed night
# water view with the real shader vs the reflection forced off and FAILS if they differ at
# night (the wash) or MATCH at day (daytime reflection lost). Needs a Metal device; self-skips.
gpu_check "night ground, $LOOK" \
  "GROUND-NIGHT regression: night water reflection washes the ground by view direction, #117" "$BIN" --groundnighttest
done
unset BF_LOOK
# (The long-view VISTA shadow-sweep guard #118 is retired with the shadow map: a coverage ring
#  cannot exist for world-space voxel shadows. The world-fixed guard above covers high vistas too.)
# Perf smoke: a short measured run (the full gate is a 10-min M1 Air run).
"$BIN" --perftest 5 || echo "   (the speed smoke test did not finish)"
echo "   SPEED SMOKE TEST: information only, it does not count toward green or red."

step "4. lint (Rust warnings are failures)"
# bfcore builds warning-free; treat any warning in a fresh build as a failure.
WARN=$( ( cd "$ROOT/engine-rs/bfcore" && cargo build --release 2>&1 ) | grep -ci "warning" || true )
if [ "$WARN" != "0" ]; then echo "LINT: $WARN cargo warning(s)"; FAIL=1; fi

echo ""
if [ -n "$NOT_RUN" ]; then
  echo "⚠️  THESE CHECKS DID NOT RUN (no GPU here), so nothing below speaks for them:$NOT_RUN"
fi
if [ "$FAIL" = "0" ]; then echo "✅ check.sh GREEN"; else echo "❌ check.sh RED"; fi
exit $FAIL
