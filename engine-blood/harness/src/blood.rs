//! The C ABI of the Blood static library.

use crate::flat::MeshInput;
use crate::rust_flat::Done;
use std::ffi::{c_char, CStr};

extern "C" {
    fn bfm_mesh(
        input: *const MeshInput,
        doors: *const u16,
        doors_len: usize,
        vtx: *mut u32,
        vtx_len: usize,
        idx: *mut u32,
        idx_len: usize,
        out: *mut u32,
        out_len: usize,
    ) -> u32;
    fn bfm_last_trap_msg() -> *const c_char;
}

/// Mesh in Blood. A Blood trap comes back as 0 and panics here.
pub fn mesh(input: &MeshInput, doors: &[u16], vtx: &mut [u32], idx: &mut [u32]) -> Done {
    let mut out = [0u32; 3];
    let ok = unsafe {
        bfm_mesh(
            input,
            doors.as_ptr(),
            doors.len(),
            vtx.as_mut_ptr(),
            vtx.len(),
            idx.as_mut_ptr(),
            idx.len(),
            out.as_mut_ptr(),
            out.len(),
        )
    };
    if ok != 1 {
        let msg = unsafe { CStr::from_ptr(bfm_last_trap_msg()) };
        panic!("Blood trapped: {}", msg.to_string_lossy());
    }
    Done { vertices: out[0], indices: out[1], full: out[2] != 0 }
}
