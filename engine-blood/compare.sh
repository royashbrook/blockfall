#!/bin/bash
# The whole comparison: build both sides, check every byte, then time them in alternating rounds.
#   ./compare.sh build            Blood library, exact tests, one bench per Rust setting
#   ./compare.sh run [rounds]     one outer round is about a minute; default 5
#   ./compare.sh report           per case and Rust setting: fastest calls ("calm"), median, ratio
set -euo pipefail
cd "$(dirname "$0")"
here=$PWD
# `thin` is the engine's own tuned profile (issue #345).
# `-in` is the same Rust with its passes inlined into one function.
settings=(plain plain-in thin thin-in lto-native lto-native-in)
results="$here/target/results.txt"
export CARGO_BUILD_JOBS="${JOBS:-2}" BLOOD_JOBS="${JOBS:-2}" BFMESH_LIB_DIR="$here/target"

bench() { # setting, extra environment...
    local name=$1
    shift
    (cd harness && env "$@" CARGO_TARGET_DIR="$here/harness/target/$name" cargo build --release --offline --quiet --bin bench ${features:-})
    cp "harness/target/$name/release/bench" "target/bench-$name"
}

case "${1:-}" in
build)
    ./build.sh target
    (cd harness && cargo test --release --offline --test exact -- --nocapture --test-threads 2 2>&1 | grep -E "EXACT|test result|FAILED|panicked")
    fat=(CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1)
    for tail in "" "-in"; do
        features=${tail:+--features inlined}
        bench "plain$tail"
        bench "thin$tail" CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_PANIC=abort
        bench "lto-native$tail" "${fat[@]}" RUSTFLAGS="-C target-cpu=native"
    done
    ;;
run)
    for r in $(seq "${2:-5}"); do
        echo "ROUND $r $(uptime)" | tee -a "$results"
        for s in "${settings[@]}"; do
            "target/bench-$s" 1 "$s" >>"$results"
        done
    done
    uptime
    ;;
report)
    awk -F' [|] ' '
        function keep(k, a, b) { if (!(k in lo) || a < lo[k]) lo[k] = a; v[k, ++n[k]] = b }
        /^BENCH/ && $4 ~ /^min/ {
            split($1, a, " "); split($5, d, " "); split($7, c, " ")
            keep($2 " | " $3 " | " a[2], c[2] + 0, d[2] + 0)
        }
        /^BENCH/ && $3 ~ /^blood \/ rust/ {
            split($1, a, " "); m = split($3, r, " "); split($4, c, " ")
            keep($2 " | blood / rust, rows, per round | " a[2], r[m] + 0, r[m] + 0)
            keep($2 " | blood / rust, rows, calm | " a[2], c[3] + 0, c[3] + 0)
        }
        END {
            for (k in n) {
                num = n[k]
                for (i = 1; i <= num; i++) s[i] = v[k, i]
                for (i = 2; i <= num; i++) { x = s[i]; for (j = i - 1; j > 0 && s[j] > x; j--) s[j + 1] = s[j]; s[j + 1] = x }
                mid = num % 2 ? s[(num + 1) / 2] : (s[num / 2] + s[num / 2 + 1]) / 2
                printf "%s | best %.3f | median %.3f | highest %.3f | runs %d\n", k, lo[k], mid, s[num], num
            }
        }' "$results" | sort
    ;;
*)
    echo "usage: $0 build | run [rounds] | report" >&2
    exit 2
    ;;
esac
