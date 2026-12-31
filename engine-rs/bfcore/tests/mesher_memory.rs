//! Every worker keeps its mesher for good, with buffers sized for the biggest mesh there can be.
//! Only what a mesh reaches may become real memory. This is alone in its file, so in its own
//! process: next to other tests the allocator may hand out a used block, which is real already.
#![cfg(target_os = "macos")]

use bfcore::chunk::PaletteChunk;
use bfcore::mesher::GreedyMesher;
use bfcore::store::ChunkStore;
use bfcore::types::ChunkCoord;
use bfcore::worldgen::{worldgen_surface_height, TerrainGen};

/// The process's real memory in bytes, as Activity Monitor counts it.
fn footprint() -> usize {
    extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    // rusage_info_v0: a 16 byte id, then ten u64s. ri_phys_footprint is the eighth of those.
    let mut info = [0u64; 12];
    let ok = unsafe { proc_pid_rusage(std::process::id() as i32, 0, info.as_mut_ptr()) };
    assert_eq!(ok, 0);
    info[9] as usize
}

#[test]
fn a_mesher_only_uses_the_memory_its_meshes_reach() {
    let at = ChunkCoord { x: 0, y: 0, z: 0 };
    let mut one = ChunkStore::new();
    one.get_or_create(at).set(8, 8, 8, 3);

    let mut gen = TerrainGen::new();
    gen.seed(42);
    let mut land = ChunkStore::new();
    let mut coords = Vec::new();
    for x in 0..5 {
        for z in 0..5 {
            let ground = worldgen_surface_height(x * 16 + 8, z * 16 + 8, 42).div_euclid(16);
            for y in ground - 2..=ground + 2 {
                let c = ChunkCoord { x, y, z };
                let mut ch = PaletteChunk::new(c, 0);
                gen.generate(c, &mut ch);
                land.insert(ch);
                coords.push(c);
            }
        }
    }

    let before = footprint();
    let mut mesher = GreedyMesher::new();
    assert_eq!(mesher.mesh(at, &one, false).0.index_count, 36);
    let small = footprint().saturating_sub(before);
    let mut biggest = 0;
    for &c in &coords {
        let (_, vtx, idx) = mesher.mesh(c, &land, false);
        biggest = biggest.max(vtx.len() + idx.len());
    }
    let real = footprint().saturating_sub(before);
    println!("MEMORY one mesher: {small} bytes after one block, {real} after terrain (biggest mesh {biggest})");
    assert!(small < 256 * 1024, "{small} bytes after one block");
    // This also counts what the returned meshes left behind in the allocator.
    assert!(real < 1536 * 1024, "{real} bytes after terrain");
}
