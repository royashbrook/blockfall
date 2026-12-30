#!/bin/bash
# Clean and one-line-change build times for the mesher in both languages, on throwaway copies.
#   ./build-times.sh SCRATCH_DIR [rounds]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
scratch="${1:?give an empty folder to work in}"
rounds="${2:-3}"
blood="${BLOOD:-/tmp/jb/blood-0.0.28/blood}"
export BLOOD_JOBS=4 CARGO_BUILD_JOBS=4 MACOSX_DEPLOYMENT_TARGET=15.0
mkdir -p "$scratch"

now() { node -p 'performance.timeOrigin + performance.now()'; }
timed() { # label, command...
    local label=$1 t0 t1
    shift
    t0=$(now)
    "$@" >/dev/null 2>&1
    t1=$(now)
    node -p "'BUILD $label ' + (($t1 - $t0) / 1000).toFixed(2) + ' s'"
}
blood_build() { (cd "$w/engine-blood" && "$blood" build bfmesh --release --emit staticlib --rt-prefix bfm -o "$w/lib.a"); }
twin_build() { (cd "$w/engine-blood/size" && cargo build --release --offline --target-dir "$w/twin"); }
engine_build() { (cd "$w/engine-rs/bfcore" && cargo build --release --offline --lib --target-dir "$w/engine"); }
# The changed line: how many cells light may look past leaves. It alters real code on both sides.
change() { sed -i '' "$1" "$2"; }

for r in $(seq "$rounds"); do
    w="$scratch/$r"
    mkdir "$w"
    export BLOOD_CACHE_DIR="$w/cache"
    mkdir -p "$w/engine-blood/harness" "$w/engine-rs"
    cp -R "$here/src" "$here/package.blood" "$w/engine-blood/"
    cp -R "$here/harness/src" "$w/engine-blood/harness/"
    mkdir "$w/engine-blood/size"
    cp -R "$here/size/src" "$here/size/Cargo.toml" "$here/size/Cargo.lock" "$w/engine-blood/size/"
    mkdir "$w/engine-rs/bfcore"
    cp -R "$here/../engine-rs/bfcore/src" "$here/../engine-rs/bfcore/Cargo.toml" "$here/../engine-rs/bfcore/Cargo.lock" "$w/engine-rs/bfcore/"
    timed "blood mesher, clean" blood_build
    timed "rust twin, clean" twin_build
    timed "rust engine (bfcore), clean" engine_build
    change 's/for step in 2u64..6 {/for step in 2u64..5 {/' "$w/engine-blood/src/mesher.blood"
    change 's/for step in 2..=5usize/for step in 2..=4usize/' "$w/engine-blood/harness/src/rust_flat.rs"
    change 's/const MAX_LEAF_SKIP: i32 = 4;/const MAX_LEAF_SKIP: i32 = 3;/' "$w/engine-rs/bfcore/src/mesher.rs"
    timed "blood mesher, one line" blood_build
    timed "rust twin, one line" twin_build
    timed "rust engine (bfcore), one line" engine_build
done
