//! The Rust twin behind the same C function as `bfm_mesh_rows`. With the `std` feature a failed
//! check prints its message, as in the engine; without it the twin needs only `core` and stops.
#![allow(dead_code)]
#![cfg_attr(not(feature = "std"), no_std)]

#[path = "../../harness/src/layout.rs"]
mod layout;
#[path = "../../harness/src/rust_flat.rs"]
mod rust_flat;
#[path = "../../harness/src/tables.rs"]
mod tables;

use core::slice::{from_raw_parts, from_raw_parts_mut};

#[cfg(not(feature = "std"))]
#[panic_handler]
fn stop(_: &core::panic::PanicInfo) -> ! {
    extern "C" {
        fn abort() -> !;
    }
    unsafe { abort() }
}

/// # Safety
/// Every pointer must be valid for its length, and the output buffers must not overlap.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn rsm_mesh_rows(
    input: *const layout::MeshInput,
    doors: *const u16,
    doors_len: usize,
    vtx: *mut u32,
    vtx_len: usize,
    idx: *mut u32,
    idx_len: usize,
    out: *mut u32,
    out_len: usize,
) -> u32 {
    let done = rust_flat::mesh_rows(
        &*input,
        from_raw_parts(doors, doors_len),
        from_raw_parts_mut(vtx, vtx_len),
        from_raw_parts_mut(idx, idx_len),
    );
    let out = from_raw_parts_mut(out, out_len);
    out[0] = done.vertices;
    out[1] = done.indices;
    out[2] = done.full as u32;
    1
}
