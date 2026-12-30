#!/bin/bash
# Stripped size of one mesher linked alone, in Blood and in Rust. Run ../build.sh first.
set -euo pipefail
cd "$(dirname "$0")"
lib="${1:-../target}"
o=../target/size
mkdir -p "$o"
export MACOSX_DEPLOYMENT_TARGET=15.0
cargo build --release --offline --quiet --target-dir "$o/cargo"
cargo build --release --offline --quiet --target-dir "$o/cargo-std" --features std
link() { # name, then compiler arguments
    local name=$1
    shift
    cc -Os stub.c "$@" -Wl,-dead_strip -o "$o/$name"
    # The mesher's own functions, by symbol, before the names are stripped.
    local own
    own=$(nm -n "$o/$name" | awk '{ if (mine) sum += hex($1) - at; mine = ($3 ~ /bfmesh_bfmesh|rust_flat|m_mesh_rows/ && $2 ~ /[tT]/); at = hex($1) }
        function hex(s,  i, n) { for (i = 1; i <= length(s); i++) n = n * 16 + index("0123456789abcdef", substr(s, i, 1)) - 1; return n }
        END { print sum + 0 }')
    strip "$o/$name"
    printf '%-9s file %7d bytes, code %6d (mesher functions %6d), constants %6d\n' "$name" "$(stat -f %z "$o/$name")" \
        "$(size -m "$o/$name" | awk '/Section __text/ {print $3}')" "$own" \
        "$(size -m "$o/$name" | awk '/Section __(const|cstring|literal)/ {s += $3} END {print s + 0}')"
}
link empty
link blood -DMESH=bfm_mesh_rows "$lib/libbfmesh.a"
link rust -DMESH=rsm_mesh_rows "$o/cargo/release/libtwin_size.a"
link rust-std -DMESH=rsm_mesh_rows "$o/cargo-std/release/libtwin_size.a"
