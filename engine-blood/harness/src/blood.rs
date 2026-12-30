//! The C ABI of the Blood static library.

use crate::layout::MeshInput;
use crate::rust_flat::Done;
use std::ffi::{c_char, CStr};

type MeshFn = unsafe extern "C" fn(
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

extern "C" {
    fn bfm_mesh(i: *const MeshInput, d: *const u16, dn: usize, v: *mut u32, vn: usize, x: *mut u32, xn: usize, o: *mut u32, on: usize) -> u32;
    fn bfm_mesh_rows(i: *const MeshInput, d: *const u16, dn: usize, v: *mut u32, vn: usize, x: *mut u32, xn: usize, o: *mut u32, on: usize) -> u32;
    fn bfm_last_trap_msg() -> *const c_char;
    fn bfm_last_trap_code() -> i32;
    fn bfm_thread_leave();
}

pub fn mesh(input: &MeshInput, doors: &[u16], vtx: &mut [u32], idx: &mut [u32]) -> Done {
    call(bfm_mesh, input, doors, vtx, idx)
}

pub fn mesh_rows(input: &MeshInput, doors: &[u16], vtx: &mut [u32], idx: &mut [u32]) -> Done {
    call(bfm_mesh_rows, input, doors, vtx, idx)
}

/// `mesh_rows` for a caller that wants to fall back. None means Blood trapped: the output
/// buffers may be half written, and the next call starts clean.
pub fn try_mesh_rows(input: &MeshInput, doors: &[u16], vtx: &mut [u32], idx: &mut [u32]) -> Option<Done> {
    let mut out = [0u32; 3];
    let ok = unsafe {
        bfm_mesh_rows(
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
    (ok == 1).then_some(Done { vertices: out[0], indices: out[1], full: out[2] != 0 })
}

pub fn last_trap() -> (i32, String) {
    unsafe {
        let msg = bfm_last_trap_msg();
        let text = if msg.is_null() { String::new() } else { CStr::from_ptr(msg).to_string_lossy().into_owned() };
        (bfm_last_trap_code(), text)
    }
}

/// Call with a null input, which Blood must refuse.
pub fn null_input() -> u32 {
    let (mut v, mut x, mut o) = ([0u32; 64], [0u32; 64], [0u32; 3]);
    unsafe {
        bfm_mesh_rows(std::ptr::null(), [0u16].as_ptr(), 0, v.as_mut_ptr(), 64, x.as_mut_ptr(), 64, o.as_mut_ptr(), 3)
    }
}

/// Give this thread's Blood memory back before the thread ends.
pub fn thread_leave() {
    unsafe { bfm_thread_leave() }
}

/// A Blood trap comes back as 0 and panics here.
#[inline]
fn call(f: MeshFn, input: &MeshInput, doors: &[u16], vtx: &mut [u32], idx: &mut [u32]) -> Done {
    let mut out = [0u32; 3];
    let ok = unsafe {
        f(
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
