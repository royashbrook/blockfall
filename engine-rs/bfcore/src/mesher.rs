//! Greedy chunk mesher. It turns a chunk and its borders into packed vertices and indices.
//!
//! The work is split so that the middle can be swapped out:
//!   - `input` copies the chunk and one or more cells around it into flat arrays.
//!   - `flat` meshes those arrays into two word buffers. `shapes` and `tables` belong to it.
//!   - `GreedyMesher` owns the arrays and buffers and uses them again for every chunk.
//!
//! Vertex layout: contract/formats.md section 4, 16 bytes. Quads wind counter-clockwise from
//! outside. The bytes must never change by accident: tests compare them with `reference`, the
//! mesher used before #361.

mod flat;
mod input;
mod shapes;
mod tables;

#[cfg(test)]
mod exact_tests;
#[cfg(test)]
mod reference;

pub use crate::types::{BlockId, ChunkCoord, CHUNK_DIM, CHUNK_VOL};

pub use input::OPEN_SKY;
pub(crate) use tables::{class_of, LEAF, LEAF_REACH, OPAQUE};

const CHEST: BlockId = 31;
const DOOR_CLOSED: BlockId = 33;
const DOOR_OPEN: BlockId = 50;
const BED: BlockId = 52;

// ---- result type (mirrors MeshResult in blockcore_interfaces.hpp) -----------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MeshResult {
    pub vertex_bytes: u32,
    pub index_bytes: u32,
    pub index_count: u32,
    pub empty: bool,
}

// ---- chunk access traits (model IChunk / IChunkStore) -----------------------
// Coordinates are always 0..15.

pub trait Chunk {
    fn get(&self, x: usize, y: usize, z: usize) -> BlockId;
    fn sky_light(&self, x: usize, y: usize, z: usize) -> u8;
    fn block_light(&self, x: usize, y: usize, z: usize) -> u8;
    fn is_uniform(&self) -> bool;
    /// False only when the chunk surely holds no `id`.
    fn may_hold(&self, _id: BlockId) -> bool {
        true
    }
    /// Sky light in the high half, block light in the low half.
    fn packed_light(&self, x: usize, y: usize, z: usize) -> u8 {
        self.sky_light(x, y, z) << 4 | self.block_light(x, y, z)
    }
    /// The 16 blocks along x at (y, z).
    fn read_row(&self, y: usize, z: usize, out: &mut [BlockId; 16]) {
        for (x, b) in out.iter_mut().enumerate() {
            *b = self.get(x, y, z);
        }
    }
    /// The packed light along x at (y, z).
    fn read_light_row(&self, y: usize, z: usize, out: &mut [u8; 16]) {
        for (x, l) in out.iter_mut().enumerate() {
            *l = self.packed_light(x, y, z);
        }
    }
}

pub trait ChunkStore {
    type Chunk: Chunk;
    // IChunkStore::get returns a nullable pointer; None == not resident == air.
    fn get(&self, c: ChunkCoord) -> Option<&Self::Chunk>;
    // Runtime worlds override this for contents-aware loot-barrel crests. Generic
    // stores keep the original filled appearance unless they carry chest state.
    fn loot_barrel_filled(&self, _c: ChunkCoord, _x: usize, _y: usize, _z: usize) -> bool {
        true
    }
}

// Worst-case byte budgets. A mesh that would need more is cut short.
pub const K_MAX_QUADS: u32 = (CHUNK_VOL as u32) * 6; // 24576
pub const K_MAX_VERTEX_BYTES: u32 = K_MAX_QUADS * 4 * 16; // 1 572 864
pub const K_MAX_INDEX_BYTES: u32 = K_MAX_QUADS * 6 * 4; // 589 824

/// Meshes chunks one after another in the same memory. Keep one per thread. The buffers have room
/// for the biggest mesh, 2.1 MB, but come from the system zeroed, so only the pages a mesh has
/// reached are real memory: about 0.1 MB in all after one block, 0.2 MB after a town.
#[derive(Default)]
pub struct GreedyMesher {
    flat: input::Flat,
    vtx: Vec<u32>,
    idx: Vec<u32>,
}

impl GreedyMesher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mesh chunk `c`, reading its neighbours through `store`. Returns the packed vertex and
    /// index bytes.
    pub fn mesh<S: ChunkStore>(
        &mut self,
        c: ChunkCoord,
        store: &S,
        _simplified: bool,
    ) -> (MeshResult, Vec<u8>, Vec<u8>) {
        if !self.flat.fill(c, store) {
            let nothing = MeshResult {
                vertex_bytes: 0,
                index_bytes: 0,
                index_count: 0,
                empty: true,
            };
            return (nothing, Vec::new(), Vec::new());
        }
        if self.vtx.is_empty() {
            // Not `resize`: that writes every page.
            self.vtx = vec![0; K_MAX_VERTEX_BYTES as usize / 4];
            self.idx = vec![0; K_MAX_INDEX_BYTES as usize / 4];
        }
        let done = flat::mesh(&self.flat.input, &self.flat.doors, &mut self.vtx, &mut self.idx);
        let result = MeshResult {
            vertex_bytes: done.vertices * 16,
            index_bytes: done.indices * 4,
            index_count: done.indices,
            empty: done.indices == 0 && !done.full,
        };
        (
            result,
            to_bytes(&self.vtx[..done.vertices as usize * 4]),
            to_bytes(&self.idx[..done.indices as usize]),
        )
    }
}

/// The words as the little-endian bytes the renderer reads. Every target is little-endian.
fn to_bytes(words: &[u32]) -> Vec<u8> {
    const _: () = assert!(cfg!(target_endian = "little"));
    // SAFETY: u32 has no padding, and any address is aligned for u8.
    unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), words.len() * 4) }.to_vec()
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::flat::Done;
    use super::tables::{class_of, GLASS, OPAQUE, SHAPED, WET};
    use super::*;
    use std::collections::HashMap;

    const WOOD_BEAM: BlockId = 51;
    const IRON_BARS: BlockId = 53;
    const CHOPPING_BLOCK: BlockId = 56;
    const STONE_RUBBLE: BlockId = 57;
    const MASON_BENCH: BlockId = 58;
    const BLACKSMITH_FORGE: BlockId = 59;
    const HERBALIST_TABLE: BlockId = 60;
    const BUILDER_SAWBENCH: BlockId = 61;
    const COMMUNAL_BENCH: BlockId = 62;
    const BROOM_STAND: BlockId = 63;
    const BF_NX_POS: u32 = 0;
    const BF_NY_POS: u32 = 2;
    const BF_NY_NEG: u32 = 3;
    const BF_NZ_NEG: u32 = 5;
    const VERTEX_SIZE: usize = 16;

    fn is_opaque(id: BlockId) -> bool {
        class_of(id) & OPAQUE != 0
    }
    /// Left to the renderer: the mesher draws nothing for it.
    fn is_prop(id: BlockId) -> bool {
        class_of(id) & (OPAQUE | WET | GLASS | SHAPED) == 0
    }

    /// Mesh a chunk that holds only `id`, into buffers of exactly this many words.
    fn mesh_lone(id: BlockId, vtx_words: usize, idx_words: usize) -> Done {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(0, 0, 0, id);
        store.chunks.insert(ChunkCoord::default(), ch);
        let mut flat = input::Flat::default();
        assert!(flat.fill(ChunkCoord::default(), &store));
        flat::mesh(
            &flat.input,
            &flat.doors,
            &mut vec![0; vtx_words],
            &mut vec![0; idx_words],
        )
    }

    /// A shape that needs `vertices` and `indices` is drawn whole or not at all.
    fn assert_all_or_nothing(id: BlockId, vertices: u32, indices: u32) {
        let (v, i) = (vertices as usize * 4, indices as usize);
        let whole = Done { vertices, indices, full: false };
        let nothing = Done { vertices: 0, indices: 0, full: true };
        assert_eq!(mesh_lone(id, v, i), whole, "block {id} fits exactly");
        assert_eq!(mesh_lone(id, v - 1, i), nothing, "block {id} short of vertices");
        assert_eq!(mesh_lone(id, v, i - 1), nothing, "block {id} short of indices");
    }

    /// The vertex bytes of a filled loot barrel at (0, 0, 0).
    fn barrel_vertices() -> Vec<u8> {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(0, 0, 0, CHEST);
        store.chunks.insert(ChunkCoord::default(), ch);
        GreedyMesher::new().mesh(ChunkCoord::default(), &store, false).1
    }

    /// Which way the door slab at height `y` runs: true when it is thin along x.
    fn door_thin_along_x(vtx: &[u8], y: f32) -> bool {
        let (lo, hi) = decode_position_and_mat(vtx)
            .iter()
            .filter(|(p, m)| *m == DOOR_CLOSED && p[1] >= y && p[1] <= y + 1.0)
            .fold((f32::MAX, f32::MIN), |(lo, hi), (p, _)| (lo.min(p[0]), hi.max(p[0])));
        assert!(lo < hi, "no door at {y}");
        hi - lo < 0.5
    }

    // ---- minimal test chunk / store ----------------------------------------
    // A flat dense chunk with optional light. Mirrors the surface the mesher
    // needs from bfcore's PaletteChunk (get / sky_light / block_light / is_uniform).
    struct TestChunk {
        blocks: Vec<BlockId>,
        sky: Vec<u8>,
        block: Vec<u8>,
        lit: bool,
    }

    impl TestChunk {
        fn new() -> Self {
            TestChunk {
                blocks: vec![0; CHUNK_VOL],
                sky: vec![0; CHUNK_VOL],
                block: vec![0; CHUNK_VOL],
                lit: false,
            }
        }
        fn idx(x: usize, y: usize, z: usize) -> usize {
            x + CHUNK_DIM * (y + CHUNK_DIM * z)
        }
        fn set(&mut self, x: usize, y: usize, z: usize, b: BlockId) {
            self.blocks[Self::idx(x, y, z)] = b;
        }
        // Set explicit per-cell light (also flips `lit` so the arrays are honored
        // instead of the unlit defaults).
        fn set_light(&mut self, x: usize, y: usize, z: usize, sky: u8, block: u8) {
            self.lit = true;
            let i = Self::idx(x, y, z);
            self.sky[i] = sky;
            self.block[i] = block;
        }
    }

    impl Chunk for TestChunk {
        fn get(&self, x: usize, y: usize, z: usize) -> BlockId {
            self.blocks[Self::idx(x, y, z)]
        }
        fn sky_light(&self, x: usize, y: usize, z: usize) -> u8 {
            if !self.lit {
                return 15;
            }
            self.sky[Self::idx(x, y, z)]
        }
        fn block_light(&self, x: usize, y: usize, z: usize) -> u8 {
            if !self.lit {
                return 0;
            }
            self.block[Self::idx(x, y, z)]
        }
        fn is_uniform(&self) -> bool {
            let first = self.blocks[0];
            self.blocks.iter().all(|&b| b == first)
        }
    }

    struct TestStore {
        chunks: HashMap<ChunkCoord, TestChunk>,
        loot_barrels_filled: bool,
    }
    impl TestStore {
        fn new() -> Self {
            TestStore {
                chunks: HashMap::new(),
                loot_barrels_filled: true,
            }
        }
    }
    impl ChunkStore for TestStore {
        type Chunk = TestChunk;
        fn get(&self, c: ChunkCoord) -> Option<&TestChunk> {
            self.chunks.get(&c)
        }
        fn loot_barrel_filled(&self, _c: ChunkCoord, _x: usize, _y: usize, _z: usize) -> bool {
            self.loot_barrels_filled
        }
    }

    // FNV-1a over a byte slice. Same constants as the C++ harness so the hashes
    // are directly comparable.
    fn fnv1a(bytes: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }

    // Build the canonical test chunk used by both the C++ harness and Rust:
    //   stone(1) cube 2x2x2 at (2..4, 2..4, 2..4)
    //   glass_pane(25) single block at (8,2,8)
    //   torch(32) single block at (12,2,12)
    //   color_crystal(40) instanced prop at (5,5,5) - emits no geometry
    // No light set (lit=false) so sky=15, block=0 everywhere, matching the C++
    // chunk whose sky_light/block_light return the unlit defaults.
    fn build_test_chunk() -> TestChunk {
        let mut ch = TestChunk::new();
        for x in 2..4 {
            for y in 2..4 {
                for z in 2..4 {
                    ch.set(x, y, z, 1);
                }
            }
        }
        ch.set(8, 2, 8, 25);
        ch.set(12, 2, 12, 32);
        ch.set(5, 5, 5, 40);
        ch
    }

    #[test]
    fn empty_chunk_is_empty() {
        let mut store = TestStore::new();
        store.chunks.insert(ChunkCoord::default(), TestChunk::new());
        let mut m = GreedyMesher::new();
        let (res, vtx, idx) = m.mesh(ChunkCoord::default(), &store, false);
        assert!(res.empty);
        assert_eq!(res.vertex_bytes, 0);
        assert_eq!(res.index_bytes, 0);
        assert!(vtx.is_empty());
        assert!(idx.is_empty());
    }

    #[test]
    fn null_chunk_is_empty() {
        let store = TestStore::new();
        let mut m = GreedyMesher::new();
        let (res, _, _) = m.mesh(ChunkCoord::default(), &store, false);
        assert!(res.empty);
        assert_eq!(res.index_count, 0);
    }

    #[test]
    fn single_stone_block_has_six_faces() {
        // One isolated solid cube => 6 faces => 24 verts, 36 indices.
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 8, 1);
        store.chunks.insert(ChunkCoord::default(), ch);
        let mut m = GreedyMesher::new();
        let (res, vtx, idx) = m.mesh(ChunkCoord::default(), &store, false);
        assert_eq!(res.vertex_bytes, 24 * 16);
        assert_eq!(res.index_count, 36);
        assert_eq!(vtx.len(), 24 * 16);
        assert_eq!(idx.len(), 36 * 4);
        assert!(!res.empty);
    }

    // Decode each vertex's continuous Y (integer cell + 4-bit fraction/16) and its
    // material id. Used by the snow-overlay test to prove the slab is thin.
    fn decode_y_and_mat(vtx: &[u8]) -> Vec<(f32, u16)> {
        let mut out = Vec::new();
        for ch in vtx.chunks_exact(16) {
            let pos = u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]);
            let y = ((pos >> 6) & 0x3F) as f32;
            let fy = ((pos >> 22) & 0xF) as f32;
            let mat = u16::from_le_bytes([ch[8], ch[9]]);
            out.push((y + fy / 16.0, mat));
        }
        out
    }

    fn decode_position_and_mat(vtx: &[u8]) -> Vec<([f32; 3], u16)> {
        vtx.chunks_exact(16)
            .map(|ch| {
                let pos = u32::from_le_bytes([ch[0], ch[1], ch[2], ch[3]]);
                let reserved = u32::from_le_bytes([ch[12], ch[13], ch[14], ch[15]]);
                let x = (pos & 0x3F) | ((reserved & 1) << 6);
                let y = ((pos >> 6) & 0x3F) | (((reserved >> 1) & 1) << 6);
                let z = ((pos >> 12) & 0x3F) | (((reserved >> 2) & 1) << 6);
                let fx = (pos >> 18) & 0xF;
                let fy = (pos >> 22) & 0xF;
                let fz = (pos >> 26) & 0xF;
                let mat = u16::from_le_bytes([ch[8], ch[9]]);
                (
                    [
                        x as f32 + fx as f32 / 16.0,
                        y as f32 + fy as f32 / 16.0,
                        z as f32 + fz as f32 / 16.0,
                    ],
                    mat,
                )
            })
            .collect()
    }

    fn bed_vertices(vtx: &[u8]) -> Vec<([f32; 3], u16)> {
        decode_position_and_mat(vtx)
            .into_iter()
            .filter(|&(_, mat)| mat == 4 || mat == 28 || mat == BED)
            .collect()
    }

    #[test]
    fn iron_bars_are_a_thin_see_through_lattice() {
        assert!(!is_opaque(IRON_BARS));
        assert!(!is_prop(IRON_BARS));

        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 8, IRON_BARS);
        store.chunks.insert(ChunkCoord::default(), ch);

        let (res, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        let verts = decode_position_and_mat(&vtx);
        assert_eq!(res.index_count, 5 * 36);
        assert_eq!(verts.len(), 5 * 24);
        assert!(verts.iter().all(|(_, mat)| *mat == IRON_BARS));
        let bounds = |axis: usize| {
            verts
                .iter()
                .map(|(p, _)| p[axis])
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        assert_eq!(bounds(0), (8.0625, 8.9375));
        assert_eq!(bounds(1), (8.0, 9.0));
        assert_eq!(bounds(2), (8.375, 8.625));
    }

    #[test]
    fn wood_beam_is_persistent_inset_oak_along_its_neighbour_run() {
        assert!(!is_opaque(WOOD_BEAM));
        assert!(
            !is_prop(WOOD_BEAM),
            "structural timber is not distance-culled"
        );

        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        for x in 7..=9 {
            ch.set(x, 8, 8, WOOD_BEAM);
        }
        store.chunks.insert(ChunkCoord::default(), ch);

        let (res, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        let verts = decode_position_and_mat(&vtx);
        assert_eq!(
            res.index_count,
            3 * 36,
            "each beam cell owns one closed cuboid"
        );
        assert_eq!(verts.len(), 3 * 24);
        assert!(
            verts.iter().all(|(_, mat)| *mat == 21),
            "beam geometry uses real oak-log material, never generic id 51"
        );
        let bounds = |axis: usize| {
            verts
                .iter()
                .map(|(p, _)| p[axis])
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        let (xmin, xmax) = bounds(0);
        let (ymin, ymax) = bounds(1);
        let (zmin, zmax) = bounds(2);
        assert!((xmin - 7.0).abs() < 1e-4 && (xmax - 10.0).abs() < 1e-4);
        assert!((ymin - 8.1875).abs() < 1e-4 && (ymax - 8.8125).abs() < 1e-4);
        assert!((zmin - 8.1875).abs() < 1e-4 && (zmax - 8.8125).abs() < 1e-4);
    }

    #[test]
    fn wood_beam_axis_and_ownership_cross_an_x_chunk_seam() {
        let left_cc = ChunkCoord::default();
        let right_cc = ChunkCoord { x: 1, y: 0, z: 0 };
        let mut store = TestStore::new();
        let mut left = TestChunk::new();
        let mut right = TestChunk::new();
        left.set(15, 8, 8, WOOD_BEAM);
        right.set(0, 8, 8, WOOD_BEAM);
        store.chunks.insert(left_cc, left);
        store.chunks.insert(right_cc, right);

        let (left_res, left_vtx, _) = GreedyMesher::new().mesh(left_cc, &store, false);
        let (right_res, right_vtx, _) = GreedyMesher::new().mesh(right_cc, &store, false);
        assert_eq!(left_res.index_count, 36);
        assert_eq!(right_res.index_count, 36);

        let left_verts = decode_position_and_mat(&left_vtx);
        let right_verts = decode_position_and_mat(&right_vtx);
        let left_x = left_verts
            .iter()
            .map(|(p, _)| p[0])
            .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        let right_x = right_verts
            .iter()
            .map(|(p, _)| p[0])
            .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        assert_eq!(left_x, (15.0, 16.0));
        assert_eq!(right_x, (0.0, 1.0));
        assert!(left_verts
            .iter()
            .chain(&right_verts)
            .all(|(_, mat)| *mat == 21));
    }

    #[test]
    fn stone_rubble_is_persistent_mixed_material_broken_geometry() {
        assert!(!is_opaque(STONE_RUBBLE));
        assert!(!is_prop(STONE_RUBBLE), "rubble must not distance-cull");

        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 8, STONE_RUBBLE);
        store.chunks.insert(ChunkCoord::default(), ch);

        let (res, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        let verts = decode_position_and_mat(&vtx);
        assert_eq!(res.index_count, 4 * 36, "four closed stone masses");
        assert_eq!(verts.len(), 4 * 24);
        assert_eq!(verts.iter().filter(|(_, m)| *m == 10).count(), 24);
        assert_eq!(verts.iter().filter(|(_, m)| *m == 8).count(), 2 * 24);
        assert_eq!(verts.iter().filter(|(_, m)| *m == 29).count(), 24);
        assert!(
            verts.iter().all(|(_, m)| *m != STONE_RUBBLE),
            "id 57 dispatches real stone materials, never a generic cube"
        );

        let bounds = |axis: usize| {
            verts
                .iter()
                .map(|(p, _)| p[axis])
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        let (xmin, xmax) = bounds(0);
        let (ymin, ymax) = bounds(1);
        let (zmin, zmax) = bounds(2);
        assert_eq!((xmin, xmax), (8.0625, 8.9375));
        assert_eq!((zmin, zmax), (8.0625, 8.9375));
        assert_eq!((ymin, ymax), (8.0, 8.9375));
        assert!(
            verts.iter().any(|(p, _)| p[1] < 8.3) && verts.iter().any(|(p, _)| p[1] > 8.9),
            "broad base and chipped high shard keep collision visually legible"
        );
    }

    #[test]
    fn paired_bed_x_is_one_low_finished_furniture_mesh() {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(7, 8, 8, BED);
        ch.set(8, 8, 8, BED);
        store.chunks.insert(ChunkCoord::default(), ch);

        let (res, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        assert_eq!(
            res.index_count,
            12 * 36,
            "the low endpoint emits 12 cuboids once"
        );
        let bed = bed_vertices(&vtx);
        assert_eq!(bed.len(), 12 * 24);
        assert_eq!(bed.iter().filter(|(_, m)| *m == 4).count(), 9 * 24);
        assert_eq!(bed.iter().filter(|(_, m)| *m == 28).count(), 2 * 24);
        assert_eq!(bed.iter().filter(|(_, m)| *m == BED).count(), 24);

        let bounds = |axis: usize| {
            bed.iter()
                .map(|(p, _)| p[axis])
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        let (xmin, xmax) = bounds(0);
        let (ymin, ymax) = bounds(1);
        let (zmin, zmax) = bounds(2);
        assert!(xmax - xmin > 1.8 && zmax - zmin < 1.0, "bed runs along X");
        assert!((ymin - 8.0).abs() < 1e-4, "legs reach the floor");
        assert!(ymax > 8.8 && ymax < 9.0, "headboard is tall but not a cube");
        assert!(
            bed.iter()
                .filter(|(p, m)| *m == 4 && p[1] > 8.8)
                .all(|(p, _)| p[0] < 7.25),
            "with equal outer endpoints, the low X end owns the headboard"
        );
        assert!(
            bed.iter()
                .filter(|(_, m)| *m == BED)
                .all(|(p, _)| p[1] < 9.0),
            "material 52 is a thin quilt, never either old full BED cube"
        );
    }

    #[test]
    fn paired_bed_z_rotates_and_puts_headboard_against_wall() {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 7, BED);
        ch.set(8, 8, 8, BED);
        ch.set(8, 8, 9, 1); // only the high-Z outer endpoint touches a wall
        store.chunks.insert(ChunkCoord::default(), ch);

        let (_, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        let bed = bed_vertices(&vtx);
        assert_eq!(
            bed.len(),
            12 * 24,
            "the wall must not duplicate either bed half"
        );
        let bounds = |axis: usize| {
            bed.iter()
                .map(|(p, _)| p[axis])
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        let (xmin, xmax) = bounds(0);
        let (zmin, zmax) = bounds(2);
        assert!(zmax - zmin > 1.8 && xmax - xmin < 1.0, "bed runs along Z");
        assert!(
            bed.iter()
                .filter(|(p, m)| *m == 4 && p[1] > 8.8)
                .all(|(p, _)| p[2] > 8.75),
            "the opaque high-Z endpoint selects the high-Z headboard"
        );
    }

    #[test]
    fn paired_bed_across_x_chunk_seam_is_emitted_by_low_owner() {
        let mut store = TestStore::new();
        let left_cc = ChunkCoord::default();
        let right_cc = ChunkCoord { x: 1, y: 0, z: 0 };
        let mut left = TestChunk::new();
        let mut right = TestChunk::new();
        left.set(15, 8, 8, BED);
        right.set(0, 8, 8, BED);
        store.chunks.insert(left_cc, left);
        store.chunks.insert(right_cc, right);

        let (left_res, left_vtx, _) = GreedyMesher::new().mesh(left_cc, &store, false);
        assert_eq!(left_res.index_count, 12 * 36);
        let bed = bed_vertices(&left_vtx);
        let xmax = bed.iter().map(|(p, _)| p[0]).fold(f32::MIN, f32::max);
        assert!(
            xmax > 16.9,
            "0..32 cuboid span crosses into the neighbour chunk"
        );

        let (right_res, _, _) = GreedyMesher::new().mesh(right_cc, &store, false);
        assert!(
            right_res.empty,
            "the high chunk half must not emit a duplicate bed"
        );
    }

    #[test]
    fn chopping_block_is_a_finished_west_facing_custom_mesh() {
        assert!(!is_opaque(CHOPPING_BLOCK));

        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 8, CHOPPING_BLOCK);
        store.chunks.insert(ChunkCoord::default(), ch);

        let (res, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        let verts = decode_position_and_mat(&vtx);
        assert_eq!(res.index_count, 13 * 36, "13 closed detail cuboids");
        assert_eq!(res.vertex_bytes, 13 * 24 * VERTEX_SIZE as u32);
        assert_eq!(verts.len(), 13 * 24);
        assert_eq!(verts.iter().filter(|(_, m)| *m == 21).count(), 8 * 24);
        assert_eq!(verts.iter().filter(|(_, m)| *m == 4).count(), 3 * 24);
        assert_eq!(verts.iter().filter(|(_, m)| *m == 53).count(), 2 * 24);
        assert!(
            verts.iter().all(|(_, m)| *m != CHOPPING_BLOCK),
            "id 56 dispatches only real wood/iron materials, never a generic cube"
        );

        let bounds = |axis: usize| {
            verts
                .iter()
                .map(|(p, _)| p[axis])
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };
        let (xmin, xmax) = bounds(0);
        let (ymin, ymax) = bounds(1);
        let (zmin, zmax) = bounds(2);
        assert!((xmin - 8.0625).abs() < 1e-4 && (xmax - 8.9375).abs() < 1e-4);
        assert!((zmin - 8.0625).abs() < 1e-4 && (zmax - 8.9375).abs() < 1e-4);
        assert!((ymin - 8.0).abs() < 1e-4, "stump roots sit on the floor");
        assert!(
            (ymax - 9.0).abs() < 1e-4,
            "raised handle reaches the cell top without entering the unowned voxel above"
        );

        let high_handle: Vec<_> = verts
            .iter()
            .filter(|(p, m)| *m == 4 && p[1] > 8.98)
            .collect();
        assert!(!high_handle.is_empty());
        assert!(
            high_handle.iter().all(|(p, _)| p[2] >= 8.625),
            "handle cants south so the axe reads from the west work cell"
        );
        assert!(
            verts.iter().any(|(p, m)| *m == 53 && p[1] < 9.0),
            "iron blade is embedded down in the split log"
        );
    }

    #[test]
    fn chest_is_a_persistent_round_loot_barrel_with_visible_lock_crests() {
        assert!(!is_opaque(CHEST));
        assert!(
            !is_prop(CHEST),
            "loot barrels stay in persistent chunk meshes"
        );

        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 8, CHEST);
        store.chunks.insert(ChunkCoord::default(), ch);

        let (res, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        let verts = decode_position_and_mat(&vtx);
        assert_eq!(res.index_count, 1044);
        assert_eq!(res.vertex_bytes, 712 * VERTEX_SIZE as u32);
        assert_eq!(verts.iter().filter(|(_, m)| *m == CHEST).count(), 144);
        assert_eq!(verts.iter().filter(|(_, m)| *m == 53).count(), 448);
        assert_eq!(verts.iter().filter(|(_, m)| *m == 7).count(), 120);
        assert!(
            vtx.chunks_exact(VERTEX_SIZE)
                .filter(|v| u16::from_le_bytes([v[8], v[9]]) == 7)
                .all(|v| v[11] == 15),
            "filled loot crests use maximum block light"
        );
        let glow_min_y = verts
            .iter()
            .filter(|(_, material)| *material == 7)
            .map(|(position, _)| position[1])
            .fold(f32::MAX, f32::min);
        assert!((glow_min_y - (8.0 + 11.0 / 16.0)).abs() < 1e-4);

        store.loot_barrels_filled = false;
        let (empty_res, empty_vtx, _) =
            GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        let empty_verts = decode_position_and_mat(&empty_vtx);
        assert_eq!(empty_res.index_count, res.index_count);
        assert_eq!(empty_verts.iter().filter(|(_, m)| *m == 7).count(), 0);
        assert_eq!(empty_verts.iter().filter(|(_, m)| *m == 53).count(), 568);

        for axis in 0..3 {
            let (lo, hi) = verts
                .iter()
                .map(|(p, _)| p[axis])
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
            assert!((lo - 8.0).abs() < 1e-4 && (hi - 9.0).abs() < 1e-4);
        }
        assert!(
            verts.iter().filter(|(_, m)| *m == CHEST).all(|(p, _)| {
                !((p[0] - 8.0).abs() < 1e-4 && (p[2] - 8.0).abs() < 1e-4)
                    && !((p[0] - 9.0).abs() < 1e-4 && (p[2] - 9.0).abs() < 1e-4)
            }),
            "the oak body is faceted, never a full-cube corner"
        );

        assert_all_or_nothing(CHEST, 712, 1044);
    }

    #[test]
    fn loot_barrel_hoops_are_closed_bands() {
        let vtx = barrel_vertices();

        let mut hoop_faces = [false; 5];
        for vertex in vtx.chunks_exact(VERTEX_SIZE) {
            if u16::from_le_bytes([vertex[8], vertex[9]]) != 53 {
                continue;
            }
            let normal_uv = u32::from_le_bytes([vertex[4], vertex[5], vertex[6], vertex[7]]);
            if normal_uv & 0x7 != BF_NY_POS && normal_uv & 0x7 != BF_NY_NEG {
                continue;
            }
            let packed = u32::from_le_bytes([vertex[0], vertex[1], vertex[2], vertex[3]]);
            let fy = ((packed >> 22) & 0xF) as usize;
            if let Some(index) = [2, 4, 9, 11, 13].iter().position(|&y| y == fy) {
                hoop_faces[index] = true;
            }
        }
        assert!(
            hoop_faces.into_iter().all(|present| present),
            "every exposed hoop end has an annular face; the top hoop closes against the oak lid"
        );
    }

    #[test]
    fn loot_barrel_hoops_swell_from_inset_edges_to_rounded_crowns() {
        let vtx = barrel_vertices();
        let verts = decode_position_and_mat(&vtx);
        let extent_at = |y: f32| {
            verts
                .iter()
                .filter(|(p, mat)| *mat == 53 && (p[1] - y).abs() < 1e-4)
                .flat_map(|(p, _)| [p[0], p[2]])
                .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
        };

        assert_eq!(extent_at(2.0 / 16.0), (1.0 / 16.0, 15.0 / 16.0));
        assert_eq!(extent_at(3.0 / 16.0), (0.0, 1.0));
        assert_eq!(extent_at(4.0 / 16.0), (1.0 / 16.0, 15.0 / 16.0));
    }

    #[test]
    fn artisan_workstations_have_distinct_finished_material_silhouettes_and_safe_caps() {
        let cases: &[(BlockId, u32, &[BlockId])] = &[
            (MASON_BENCH, 12, &[3, 4, 8, 10, 14, 53]),
            (BLACKSMITH_FORGE, 13, &[7, 8, 10, 15, 53]),
            (HERBALIST_TABLE, 14, &[4, 5, 14, 21, 36, 37]),
            (BUILDER_SAWBENCH, 14, &[4, 21, 53]),
        ];
        for &(id, cuboids, expected_materials) in cases {
            assert!(!is_opaque(id));
            assert!(!is_prop(id), "station {id} must not distance-cull");

            let mut store = TestStore::new();
            let mut ch = TestChunk::new();
            ch.set(8, 8, 8, id);
            store.chunks.insert(ChunkCoord::default(), ch);

            let (res, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
            let verts = decode_position_and_mat(&vtx);
            assert_no_different_material_coplanar_faces(id, &vtx);
            assert_eq!(res.index_count, cuboids * 36, "station {id} cuboid budget");
            assert_eq!(res.vertex_bytes, cuboids * 24 * VERTEX_SIZE as u32);
            assert!(
                verts.iter().all(|(_, mat)| *mat != id),
                "station {id} leaked its placeholder material"
            );
            let materials: std::collections::HashSet<_> =
                verts.iter().map(|(_, mat)| *mat).collect();
            for material in expected_materials {
                assert!(
                    materials.contains(material),
                    "station {id} missing material {material}"
                );
            }
            let bounds = |axis: usize| {
                verts
                    .iter()
                    .map(|(p, _)| p[axis])
                    .fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
            };
            let (xmin, xmax) = bounds(0);
            let (ymin, ymax) = bounds(1);
            let (zmin, zmax) = bounds(2);
            assert!(xmin >= 8.0 && xmax <= 9.0, "station {id} escaped its X voxel");
            assert!(
                (ymin - 8.0).abs() < 1e-4 && ymax <= 9.0,
                "station {id} lost floor contact or headroom"
            );
            assert!(zmin >= 8.0 && zmax <= 9.0, "station {id} escaped its Z voxel");

            assert_all_or_nothing(id, cuboids * 24, cuboids * 36);
        }
    }

    #[test]
    fn social_props_are_finished_persistent_material_silhouettes() {
        for &(id, cuboids, materials) in &[
            (COMMUNAL_BENCH, 12u32, &[4, 21, 28][..]),
            (BROOM_STAND, 11u32, &[4, 6, 14, 21, 53][..]),
        ] {
            assert!(!is_opaque(id));
            assert!(!is_prop(id), "social prop {id} must persist at distance");
            let mut store = TestStore::new();
            let mut ch = TestChunk::new();
            ch.set(8, 8, 8, id);
            store.chunks.insert(ChunkCoord::default(), ch);
            let (res, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
            assert_no_different_material_coplanar_faces(id, &vtx);
            let verts = decode_position_and_mat(&vtx);
            assert_eq!(res.index_count, cuboids * 36);
            assert_eq!(res.vertex_bytes, cuboids * 24 * VERTEX_SIZE as u32);
            assert!(verts.iter().all(|(_, mat)| *mat != id));
            for material in materials {
                assert!(verts.iter().any(|(_, mat)| mat == material));
            }
            for axis in 0..3 {
                let (lo, hi) = verts.iter().map(|(p, _)| p[axis]).fold(
                    (f32::MAX, f32::MIN),
                    |(lo, hi), v| (lo.min(v), hi.max(v)),
                );
                assert!(lo >= 8.0 && hi <= 9.0, "social prop {id} escaped axis {axis}");
            }
            assert_all_or_nothing(id, cuboids * 24, cuboids * 36);
        }
    }

    // #118 snow overlay: a snow_layer (12) block sitting directly on grass (1) must mesh
    // as a THIN blanket slab, not a full cube. The grass keeps all its faces; the snow
    // emits a separate slab whose top sits well below the top of its cell, so the grass
    // shows on the sides. trodden_snow (54, #117 footprint) is even flatter.
    #[test]
    fn snow_overlay_is_a_thin_slab_over_the_block() {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 8, 1); // grass surface
        ch.set(8, 9, 8, 12); // fresh snow blanket on top
        store.chunks.insert(ChunkCoord::default(), ch);
        let mut m = GreedyMesher::new();
        let (res, vtx, _) = m.mesh(ChunkCoord::default(), &store, false);

        // Grass keeps 6 faces (24 verts), snow adds a 6-quad slab (24 verts). The snow is
        // not a culled cube and not opaque, so the grass top face is NOT removed.
        assert_eq!(res.index_count, 36 + 36, "grass cube + snow slab");

        let vm = decode_y_and_mat(&vtx);
        // Snow material (12) vertices all live in the snow cell's bottom few sixteenths:
        // the slab spans y=9.0 (cell floor, on top of grass) up to a fractional top well
        // under y=10.0 (the cell ceiling). A full cube would reach y=10.0.
        let snow_ys: Vec<f32> = vm
            .iter()
            .filter(|&&(_, m)| m == 12)
            .map(|&(y, _)| y)
            .collect();
        assert!(!snow_ys.is_empty(), "snow slab must emit geometry");
        let snow_top = snow_ys.iter().cloned().fold(f32::MIN, f32::max);
        let snow_bot = snow_ys.iter().cloned().fold(f32::MAX, f32::min);
        assert!(
            (snow_bot - 9.0).abs() < 1e-3,
            "snow slab sits on top of the grass (y=9)"
        );
        assert!(
            snow_top < 9.5,
            "snow slab top {snow_top} must be a thin lip, not a full cube (y<9.5)"
        );
        assert!(snow_top > 9.0, "snow slab must have some thickness");

        // The grass still has its own top face at y=9.0 (cell ceiling of the grass cell),
        // present because snow does not occlude. So the block reads through under the snow.
        let grass_top_faces = vm
            .iter()
            .filter(|&&(y, m)| m == 1 && (y - 9.0).abs() < 1e-3)
            .count();
        assert!(
            grass_top_faces >= 4,
            "grass keeps its top face under the non-opaque snow"
        );
    }

    // #144: trodden snow (54) is no longer a flat slab; it is a pressed bowl with a
    // raised rim and a recessed centre. Two properties prove the shape: its rim stays
    // sunk below fresh snow (so a print reads as compressed into the blanket), and it
    // has a top surface ABOVE its lowest top surface (the rim sits proud of the sunken
    // floor) so the cell reads as an indented track, not a flat patch.
    #[test]
    fn trodden_snow_is_a_pressed_bowl_below_fresh_snow() {
        let snow_ys = |id: BlockId| -> Vec<f32> {
            let mut store = TestStore::new();
            let mut ch = TestChunk::new();
            ch.set(8, 8, 8, 1);
            ch.set(8, 9, 8, id);
            store.chunks.insert(ChunkCoord::default(), ch);
            let (_, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
            decode_y_and_mat(&vtx)
                .iter()
                .filter(|&&(_, m)| m == id)
                .map(|&(y, _)| y)
                .collect()
        };
        let max = |ys: &[f32]| ys.iter().cloned().fold(f32::MIN, f32::max);

        let fresh = snow_ys(12);
        let trod = snow_ys(54);
        let fresh_top = max(&fresh);
        let trod_rim = max(&trod);

        // The bowl's raised rim is still sunk below fresh snow's surface.
        assert!(
            trod_rim < fresh_top,
            "the trodden rim (54) sits below fresh snow (12): {trod_rim} < {fresh_top}"
        );

        // The bowl has at least two distinct top heights: the raised rim and the lower
        // recessed centre floor. Both are above the grass top (y=9.0) but the rim is
        // strictly higher than the sunken floor, so the cell is indented, not flat.
        let mut tops: Vec<f32> = trod
            .iter()
            .cloned()
            .filter(|&y| y > 9.0 + 1e-3) // exclude the bottom cap / wall feet at y=9.0
            .collect();
        tops.sort_by(|a, b| a.partial_cmp(b).unwrap());
        tops.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        assert!(
            tops.len() >= 2,
            "the bowl has a raised rim and a lower recessed floor (distinct tops: {tops:?})"
        );
        let floor = tops[0];
        assert!(
            floor < trod_rim - 1e-3,
            "the recessed floor ({floor}) is below the raised rim ({trod_rim})"
        );
    }

    // #151 floating snow: the snow overlay only renders when the cell directly below is
    // a solid (opaque) block. A snow cell over a carved-out ravine (air below) must emit
    // NO snow geometry, so nothing hangs in the gap; a snow cell over real ground emits
    // its slab unchanged. Both fresh (12) and trodden (54) snow are gated the same way.
    #[test]
    fn snow_only_emits_with_a_solid_block_below() {
        // Count snow-material vertices for a given snow id and a given block below it.
        let snow_verts = |snow_id: BlockId, below: BlockId| -> usize {
            let mut store = TestStore::new();
            let mut ch = TestChunk::new();
            if below != 0 {
                ch.set(8, 8, 8, below); // supporting block (or none for air)
            }
            ch.set(8, 9, 8, snow_id); // snow blanket in the cell above
            store.chunks.insert(ChunkCoord::default(), ch);
            let (_, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
            decode_y_and_mat(&vtx)
                .iter()
                .filter(|&&(_, m)| m == snow_id)
                .count()
        };

        // Solid ground below (grass=1, opaque): snow emits its slab.
        assert!(
            snow_verts(12, 1) > 0,
            "fresh snow on solid ground must emit a slab"
        );
        assert!(
            snow_verts(54, 1) > 0,
            "trodden snow on solid ground must emit its bowl"
        );

        // Air below (carved ravine, #151): snow emits nothing, so it cannot float.
        assert_eq!(
            snow_verts(12, 0),
            0,
            "fresh snow over air must emit no geometry"
        );
        assert_eq!(
            snow_verts(54, 0),
            0,
            "trodden snow over air must emit no geometry"
        );

        // Snow over snow is also unsupported (snow is non-opaque): the upper blanket is
        // skipped so a stranded stack does not hang in the air.
        assert_eq!(
            snow_verts(12, 12),
            0,
            "fresh snow over a non-opaque snow cell must emit no geometry"
        );
    }

    // Decode a packed vertex stream into (normal, sky_light, block_light) tuples,
    // one per vertex. Normal is normal_uv bits [0:3]; sky/block are bytes 10/11.
    fn decode_vertices(vtx: &[u8]) -> Vec<(u32, u8, u8)> {
        let mut out = Vec::new();
        for chunk in vtx.chunks_exact(16) {
            let normal_uv = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            let normal = normal_uv & 0x7;
            let sky = chunk[10];
            let block = chunk[11];
            out.push((normal, sky, block));
        }
        out
    }

    fn decode_normal_and_mat(vtx: &[u8]) -> Vec<(u32, u16)> {
        let mut out = Vec::new();
        for chunk in vtx.chunks_exact(16) {
            let normal_uv = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            let normal = normal_uv & 0x7;
            let mat = u16::from_le_bytes([chunk[8], chunk[9]]);
            out.push((normal, mat));
        }
        out
    }

    // Closed cuboid parts may touch, but two different materials must never own
    // the same outward plane and area: equal-depth fragments flash as the view turns.
    fn assert_no_different_material_coplanar_faces(id: BlockId, vtx: &[u8]) {
        let positions = decode_position_and_mat(vtx);
        let normals = decode_normal_and_mat(vtx);
        let faces: Vec<_> = positions
            .chunks_exact(4)
            .zip(normals.chunks_exact(4))
            .map(|(positions, normals)| {
                let normal = normals[0].0;
                let material = positions[0].1;
                assert!(normal <= BF_NZ_NEG);
                assert!(normals.iter().all(|&(n, m)| n == normal && m == material));
                let axis = (normal / 2) as usize;
                assert!(positions
                    .iter()
                    .all(|&(p, m)| m == material && p[axis] == positions[0].0[axis]));
                let tangents = match axis {
                    0 => [1, 2],
                    1 => [0, 2],
                    2 => [0, 1],
                    _ => unreachable!(),
                };
                let extent = |axis: usize| {
                    positions
                        .iter()
                        .map(|(p, _)| p[axis])
                        .fold((f32::MAX, f32::MIN), |(lo, hi), value| {
                            (lo.min(value), hi.max(value))
                        })
                };
                (
                    normal,
                    material,
                    positions[0].0[axis],
                    extent(tangents[0]),
                    extent(tangents[1]),
                )
            })
            .collect();

        for (index, a) in faces.iter().enumerate() {
            for b in &faces[index + 1..] {
                let (a_normal, a_material, a_plane, a_u, a_v) = a;
                let (b_normal, b_material, b_plane, b_u, b_v) = b;
                if a_normal != b_normal || a_material == b_material || a_plane != b_plane {
                    continue;
                }
                let overlaps =
                    a_u.0 < b_u.1 && b_u.0 < a_u.1 && a_v.0 < b_v.1 && b_v.0 < a_v.1;
                assert!(
                    !overlaps,
                    "station {id} has different-material coplanar faces: {a:?} vs {b:?}"
                );
            }
        }
    }

    #[test]
    fn water_does_not_emit_faces_against_missing_chunk_neighbour() {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(15, 8, 8, 9);
        ch.set(14, 8, 8, 9);
        ch.set(15, 7, 8, 9);
        ch.set(15, 9, 8, 9);
        ch.set(15, 8, 7, 9);
        ch.set(15, 8, 9, 9);
        store.chunks.insert(ChunkCoord::default(), ch);

        let (_, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        let faces = decode_normal_and_mat(&vtx);
        assert!(
            !faces.iter().any(|&(n, m)| m == 9 && n == BF_NX_POS),
            "water at x=15 must not draw a blue +X chunk-edge wall while the neighbour chunk is missing"
        );
    }

    #[test]
    fn water_only_emits_top_surface() {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 8, 9);
        store.chunks.insert(ChunkCoord::default(), ch);

        let (_, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        let water_faces: Vec<u32> = decode_normal_and_mat(&vtx)
            .iter()
            .filter(|&&(_, m)| m == 9)
            .map(|&(n, _)| n)
            .collect();
        assert!(
            !water_faces.is_empty(),
            "water must still render its top surface"
        );
        assert!(
            water_faces.iter().all(|&n| n == BF_NY_POS),
            "water must not emit side/bottom faces that can become blue chunk-line walls: {water_faces:?}"
        );
    }

    #[test]
    fn water_at_chunk_ceiling_emits_top_without_air_chunk_above() {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, CHUNK_DIM - 1, 8, 9);
        store.chunks.insert(ChunkCoord::default(), ch);

        let (_, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        let water_faces: Vec<u32> = decode_normal_and_mat(&vtx)
            .iter()
            .filter(|&&(_, m)| m == 9)
            .map(|&(n, _)| n)
            .collect();
        assert!(
            water_faces.contains(&BF_NY_POS),
            "water at the top of a chunk must still draw its surface when the all-air chunk above is not resident"
        );
    }

    #[test]
    fn door_orientation_is_shared_across_vertical_run() {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 4, 8, DOOR_CLOSED);
        ch.set(8, 5, 8, DOOR_OPEN);

        // Bottom half alone would infer an X-wall; top half alone would infer a
        // Z-wall. The mesher must choose one orientation for the whole door run.
        ch.set(7, 4, 8, 1);
        ch.set(9, 4, 8, 1);
        ch.set(8, 5, 7, 1);
        ch.set(8, 5, 9, 1);
        store.chunks.insert(ChunkCoord::default(), ch);

        let (_, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        assert_eq!(
            door_thin_along_x(&vtx, 4.0),
            door_thin_along_x(&vtx, 5.0),
            "both halves of one door must render on the same axis"
        );
    }

    #[test]
    fn shaped_timber_jambs_define_door_orientation() {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 4, 8, DOOR_CLOSED);
        ch.set(8, 5, 8, DOOR_CLOSED);
        for y in [4, 5] {
            ch.set(8, y, 7, WOOD_BEAM);
            ch.set(8, y, 9, WOOD_BEAM);
        }
        store.chunks.insert(ChunkCoord::default(), ch);

        let (_, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        assert!(
            door_thin_along_x(&vtx, 4.0) && door_thin_along_x(&vtx, 5.0),
            "timber jambs along Z must keep the closed slab across the doorway"
        );
    }

    #[test]
    fn door_state_is_shared_from_bottom_half() {
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 4, 8, DOOR_CLOSED);
        ch.set(8, 5, 8, DOOR_OPEN);
        store.chunks.insert(ChunkCoord::default(), ch);

        // With no walls a closed door is thin along z and an open one along x.
        let (_, vtx, _) = GreedyMesher::new().mesh(ChunkCoord::default(), &store, false);
        assert!(!door_thin_along_x(&vtx, 4.0), "bottom half owns the canonical state");
        assert!(
            !door_thin_along_x(&vtx, 5.0),
            "top half renders with the bottom half's state"
        );
    }

    #[test]
    fn stone_face_against_leaf_is_emitted() {
        // A solid stone block with a leaf in +X. The mesher does not cube-mesh the
        // leaf, so the stone's +X face must still be emitted (not culled into the
        // foliage). All six stone faces should be present.
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 8, 1); // stone
        ch.set(9, 8, 8, 48); // pine leaves directly against the +X face
        store.chunks.insert(ChunkCoord::default(), ch);
        let mut m = GreedyMesher::new();
        let (res, vtx, _) = m.mesh(ChunkCoord::default(), &store, false);

        // Leaves emit no cube geometry, so only the stone's 6 faces exist.
        assert_eq!(res.index_count, 36, "stone should keep all six faces");
        let faces = decode_vertices(&vtx);
        assert!(
            faces.iter().any(|&(n, _, _)| n == BF_NX_POS),
            "the +X stone face (touching the leaf) must be emitted"
        );
    }

    #[test]
    fn stone_face_against_leaf_reads_light_past_the_leaf() {
        // Regression for the black-foliage bug: leaves are lighting-opaque (the
        // canopy casts shade) so a leaf cell stores no light. The stone face that
        // borders the leaf must NOT read the leaf cell's 0/0 light (which renders
        // near-black); it should look past the leaf to the lit air beyond.
        //
        // Layout along +X at y=8,z=8:  stone(8) | leaf(9) | air(10)
        // Leaf cell light = 0/0 (shadowed), air-beyond light = sky 15.
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 8, 1); // stone
        ch.set(9, 8, 8, 48); // pine leaves
                             // Light: leaf cell dark, the air just past it fully sky-lit.
        ch.set_light(9, 8, 8, 0, 0); // leaf cell: no light (would paint black)
        ch.set_light(10, 8, 8, 15, 0); // lit air beyond the foliage
        store.chunks.insert(ChunkCoord::default(), ch);

        let mut m = GreedyMesher::new();
        let (_, vtx, _) = m.mesh(ChunkCoord::default(), &store, false);

        let faces = decode_vertices(&vtx);
        let px = faces
            .iter()
            .find(|&&(n, _, _)| n == BF_NX_POS)
            .expect("stone +X face must exist");
        assert_eq!(
            px.1, 15,
            "the leaf-facing stone face must inherit the lit air past the leaf, not the leaf's dark cell"
        );
    }

    #[test]
    fn instanced_prop_emits_no_geometry() {
        // color_crystal(40) is an instanced prop: no cube faces, no prop geometry.
        let mut store = TestStore::new();
        let mut ch = TestChunk::new();
        ch.set(8, 8, 8, 40);
        store.chunks.insert(ChunkCoord::default(), ch);
        let mut m = GreedyMesher::new();
        let (res, _, _) = m.mesh(ChunkCoord::default(), &store, false);
        assert!(res.empty);
        assert_eq!(res.index_count, 0);
    }

    // ---- the parity test ---------------------------------------------------
    // Numbers + hash captured from the C++ harness (tools/mesher_parity.cpp,
    // compiled against engine/src/mesher.cpp). See the report for the build line.
    #[test]
    fn cpp_parity() {
        let mut store = TestStore::new();
        store
            .chunks
            .insert(ChunkCoord::default(), build_test_chunk());
        let mut m = GreedyMesher::new();
        let (res, vtx, idx) = m.mesh(ChunkCoord::default(), &store, false);

        let vhash = fnv1a(&vtx);
        let ihash = fnv1a(&idx);

        // Golden values from the C++ harness:
        const CPP_VERTEX_BYTES: u32 = CPP_GOLDEN.0;
        const CPP_INDEX_COUNT: u32 = CPP_GOLDEN.1;
        const CPP_VHASH: u64 = CPP_GOLDEN.2;
        const CPP_IHASH: u64 = CPP_GOLDEN.3;

        assert_eq!(res.vertex_bytes, CPP_VERTEX_BYTES, "vertex_bytes mismatch");
        assert_eq!(res.index_count, CPP_INDEX_COUNT, "index_count mismatch");
        assert_eq!(vhash, CPP_VHASH, "packed vertex byte hash mismatch");
        assert_eq!(ihash, CPP_IHASH, "packed index byte hash mismatch");
    }

    // (vertex_bytes, index_count, fnv1a(vertex_bytes), fnv1a(index_bytes))
    // Filled in from the C++ harness run.
    const CPP_GOLDEN: (u32, u32, u64, u64) = (
        include!("cpp_golden_vbytes.in"),
        include!("cpp_golden_icount.in"),
        include!("cpp_golden_vhash.in"),
        include!("cpp_golden_ihash.in"),
    );
}
