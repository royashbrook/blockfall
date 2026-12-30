#!/bin/bash
# Which Apple versions the Blood library builds and links for. Runs only the macOS programs.
set -euo pipefail
cd "$(dirname "$0")"
o="$PWD/target/min"
minos() { otool -l "$1" | awk '/minos/ {print $2}' | sort -u | tr '\n' ' '; }
for v in 14.0 14.4 15.0; do
    MACOSX_DEPLOYMENT_TARGET=$v ./build.sh "$o/$v" >/dev/null
    echo "PLATFORM asked for macOS $v, library says $(minos "$o/$v/libbfmesh.a")"
done
for app in 14.0 14.4; do
    MACOSX_DEPLOYMENT_TARGET=$app cc -Os size/stub.c -DMESH=bfm_mesh_rows "$o/14.4/libbfmesh.a" -Wl,-dead_strip -o "$o/app-$app"
    "$o/app-$app"
    echo "PLATFORM program for macOS $app linked, and ran on $(sw_vers -productVersion)"
    # New in macOS 14.4 and iOS 17.4. A strong import stops the program from starting on older ones.
    nm -m -u "$o/app-$app" | grep os_sync
done
for t in ios-arm64 ios-sim-arm64; do
    ./build.sh "$o/$t" --target "$t" >/dev/null
    echo "PLATFORM $t built, library says $(minos "$o/$t/libbfmesh.a")"
done
