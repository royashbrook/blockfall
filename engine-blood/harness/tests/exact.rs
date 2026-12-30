//! Every vertex and index byte must match the engine's Rust mesher.

use bfcore::mesher::GreedyMesher;
use bfcore::types::ChunkCoord;
use bfmesh_harness::blood;
use bfmesh_harness::cases::{self, Case};
use bfmesh_harness::flat::Flat;
use bfmesh_harness::rust_flat::{self, Done};
use bfmesh_harness::{as_bytes, Buffers};

#[derive(Default)]
struct Tally {
    meshed: usize,
    /// Meshes cut short because the engine's buffer limits were reached.
    cut: usize,
    empty: usize,
    bytes: usize,
}

struct Rig {
    flat: Flat,
    out: Buffers,
    tally: Tally,
}

type Mesher = fn(&Flat, &mut [u32], &mut [u32]) -> Done;

const MESHERS: [(&str, Mesher); 4] = [
    ("rust twin", |f, v, i| rust_flat::mesh(&f.input, &f.doors, v, i)),
    ("rust twin, rows", |f, v, i| rust_flat::mesh_rows(&f.input, &f.doors, v, i)),
    ("blood", |f, v, i| blood::mesh(&f.input, &f.doors, v, i)),
    ("blood, rows", |f, v, i| blood::mesh_rows(&f.input, &f.doors, v, i)),
];

impl Rig {
    fn new() -> Self {
        Rig { flat: Flat::default(), out: Buffers::default(), tally: Tally::default() }
    }

    fn check(&mut self, case: &Case, c: ChunkCoord) {
        let (want, vtx, idx) = GreedyMesher::new().mesh(c, &case.store, false);
        if !self.flat.fill(c, &case.store) {
            assert!(want.empty && vtx.is_empty());
            self.tally.empty += 1;
            return;
        }
        let mut full = false;
        for (name, mesh) in MESHERS {
            // Leftovers from the last chunk must not be able to pass for output.
            self.out.vtx[..vtx.len() / 4].fill(0xDEAD_BEEF);
            self.out.idx[..idx.len() / 4].fill(0xDEAD_BEEF);
            let got = mesh(&self.flat, &mut self.out.vtx, &mut self.out.idx);
            full = got.full;
            let at = format!("{name}, {} {c:?}", case.name);
            assert_eq!(got.vertices * 16, want.vertex_bytes, "vertex bytes, {at}");
            assert_eq!(got.indices, want.index_count, "indices, {at}");
            assert!(as_bytes(&self.out.vtx[..vtx.len() / 4]) == &vtx[..], "vertices differ, {at}");
            assert!(as_bytes(&self.out.idx[..idx.len() / 4]) == &idx[..], "indices differ, {at}");
        }
        self.tally.cut += full as usize;
        self.tally.meshed += (want.index_count > 0) as usize;
        self.tally.empty += (want.index_count == 0) as usize;
        self.tally.bytes += vtx.len() + idx.len();
    }

    fn case(&mut self, case: &Case) {
        for &c in &case.at {
            self.check(case, c);
        }
    }

    fn report(&self, what: &str) {
        let t = &self.tally;
        println!("EXACT {what}: {} meshes equal ({} cut at the buffer limit), {} empty, {} bytes", t.meshed, t.cut, t.empty, t.bytes);
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

const CUBES: [u16; 6] = [1, 2, 3, 10, 55, 200];
const SEE_THROUGH: [u16; 10] = [3, 9, 9, 25, 26, 43, 46, 5, 27, 48];
const SHAPES: [u16; 24] = [
    3, 12, 12, 54, 31, 32, 33, 50, 51, 51, 52, 52, 52, 53, 56, 57, 58, 59, 60, 61, 62, 63, 36, 21,
];

#[test]
fn golden_hashes() {
    let case = cases::golden();
    let mut rig = Rig::new();
    rig.case(&case);
    let vbytes: usize = include!("../../../engine-rs/bfcore/src/cpp_golden_vbytes.in");
    let icount: usize = include!("../../../engine-rs/bfcore/src/cpp_golden_icount.in");
    let vhash: u64 = include!("../../../engine-rs/bfcore/src/cpp_golden_vhash.in");
    let ihash: u64 = include!("../../../engine-rs/bfcore/src/cpp_golden_ihash.in");
    assert_eq!(fnv1a(as_bytes(&rig.out.vtx[..vbytes / 4])), vhash);
    assert_eq!(fnv1a(as_bytes(&rig.out.idx[..icount])), ihash);
}

#[test]
fn probe_chunks() {
    let mut rig = Rig::new();
    rig.case(&cases::flat());
    rig.case(&cases::checker());
    rig.report("flat and checkerboard");
}

fn random(what: &str, ids: &[u16]) {
    let mut rig = Rig::new();
    for seed in 0..6 {
        for (air, lit) in [(20, false), (50, true), (90, true), (99, false)] {
            let mut case = cases::random(seed * 100 + air, ids, air, lit, seed % 2 == 1);
            rig.case(&case);
            for c in case.at.clone() {
                case.store.snapshot_of = Some(c);
                rig.check(&case, c);
            }
        }
    }
    rig.report(what);
}

#[test]
fn random_cubes() {
    random("random cubes", &CUBES);
}

#[test]
fn random_see_through() {
    random("random water, glass and leaves", &SEE_THROUGH);
}

#[test]
fn random_shapes() {
    random("random shapes", &SHAPES);
}

#[test]
fn random_everything() {
    let all: Vec<u16> = (1..70).collect();
    random("random ids 1 to 69", &all);
}

/// Each shape alone, then a tower of doors across a chunk border. The run stays within 16 cells
/// of each chunk: past that the engine's `sample_block` steps over one border only and reads a
/// wrong cell.
#[test]
fn lone_shapes_and_tall_doors() {
    use bfcore::chunk::PaletteChunk;
    use bfcore::store::ChunkStore;
    let mut rig = Rig::new();
    for id in 1..70u16 {
        for (x, y, z) in [(8, 8, 8), (0, 0, 0), (15, 15, 15)] {
            let mut case = cases::flat();
            case.store.chunks = ChunkStore::new();
            let mut ch = PaletteChunk::new(cases::HOME, 0);
            ch.set(x, y, z, id);
            case.store.chunks.insert(ch);
            rig.case(&case);
        }
    }
    for wall in [(7, 8), (8, 7)] {
        let mut case = cases::flat();
        case.store.chunks = ChunkStore::new();
        case.at.clear();
        for cy in -1..2 {
            let c = ChunkCoord { x: 0, y: cy, z: 0 };
            let mut ch = PaletteChunk::new(c, 0);
            for y in 0..16 {
                if cy * 16 + y as i32 >= -8 && cy * 16 + (y as i32) < 5 {
                    ch.set(8, y, 8, if y % 3 == 0 { 50 } else { 33 });
                }
                if cy == -1 {
                    ch.set(wall.0, y, wall.1, 1);
                }
            }
            case.store.chunks.insert(ch);
            case.at.push(c);
        }
        rig.case(&case);
    }
    rig.report("lone shapes and tall doors");
}

#[test]
fn real_terrain() {
    let mut rig = Rig::new();
    let mut biomes = std::collections::HashSet::new();
    let mut ids = std::collections::HashSet::new();
    for seed in [1u64, 42, 777, 20_260_101] {
        let mut spots = vec![(0, 0), (90, -60)];
        spots.extend(cases::settlement(seed));
        spots.extend([2, 4].iter().filter_map(|&b| cases::biome_spot(seed, b)));
        for (cx, cz) in spots {
            let mut t = cases::terrain(seed, cx, cz, 2);
            biomes.extend(t.biomes.iter().copied());
            rig.case(&t.case);
            for c in t.case.at.clone() {
                let ch = t.case.store.chunks.get(c).unwrap();
                ids.extend(ch.palette().iter().copied());
                t.case.store.snapshot_of = Some(c);
                rig.check(&t.case, c);
            }
        }
    }
    let mut biomes: Vec<_> = biomes.into_iter().collect();
    let mut ids: Vec<_> = ids.into_iter().collect();
    biomes.sort();
    ids.sort();
    println!("EXACT terrain biomes {biomes:?}, block ids {ids:?}");
    rig.report("real terrain, full store and engine snapshot");
    assert!(rig.tally.meshed >= 1000 && biomes.len() == 7);
}
