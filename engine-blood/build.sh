#!/bin/bash
# Build the Blood mesher as a static library. No install, nothing outside BLOOD_CACHE_DIR and OUT.
#   BLOOD=/path/to/blood ./build.sh [OUT_DIR] [extra blood build flags]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
blood="${BLOOD:-/tmp/jb/blood-0.0.28/blood}"
out="${1:-$here/target}"
[ $# -gt 0 ] && shift
export BLOOD_CACHE_DIR="${BLOOD_CACHE_DIR:-/tmp/jb/blood-cache}"
export BLOOD_JOBS="${BLOOD_JOBS:-4}"
mkdir -p "$out"
cd "$here"
"$blood" build bfmesh --release --emit staticlib --emit-header "$out/bfmesh.h" --rt-prefix bfm "$@" -o "$out/libbfmesh.a"
