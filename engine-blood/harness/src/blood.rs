//! The C ABI of the Blood static library.

extern "C" {
    fn bfm_probe(xs: *const u16, xs_len: usize, out: *mut u32, out_len: usize) -> u32;
}

pub fn probe(xs: &[u16], out: &mut [u32]) -> u32 {
    unsafe { bfm_probe(xs.as_ptr(), xs.len(), out.as_mut_ptr(), out.len()) }
}
