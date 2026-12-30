//! Compares the Blood chunk mesher with the engine's Rust one, and with a Rust twin of the
//! Blood algorithm. Run ../compare.sh.

pub mod blood;
pub mod cases;
pub mod flat;
pub mod layout;
pub mod rust_flat;
pub mod tables;

use bfcore::mesher::{K_MAX_INDEX_BYTES, K_MAX_VERTEX_BYTES};

/// Output buffers as big as the engine's own limits.
pub struct Buffers {
    pub vtx: Vec<u32>,
    pub idx: Vec<u32>,
}

impl Default for Buffers {
    fn default() -> Self {
        Buffers {
            vtx: vec![0; K_MAX_VERTEX_BYTES as usize / 4],
            idx: vec![0; K_MAX_INDEX_BYTES as usize / 4],
        }
    }
}

pub fn as_bytes(words: &[u32]) -> &[u8] {
    // u32 has no padding and u8 needs no alignment.
    unsafe { std::slice::from_raw_parts(words.as_ptr().cast(), words.len() * 4) }
}
