//! Every vertex and index byte must match `reference`, the mesher used before #361. The chunks
//! are real terrain from every biome, and random ones that hold every block and run into the
//! buffer limits. One `GreedyMesher` meshes them all, so anything left over from the last chunk
//! shows up too. Run with --nocapture for the counts.

use super::reference::ReferenceMesher;
use super::{ChunkCoord, GreedyMesher, K_MAX_INDEX_BYTES, K_MAX_VERTEX_BYTES};
use crate::chunk::PaletteChunk;
use crate::lighting::light_chunk;
use crate::store::ChunkStore as Chunks;
use crate::worldgen::{
    worldgen_dominant_biome, worldgen_settlement_near, worldgen_surface_height, TerrainGen,
    WORLD_PERIOD_CHUNKS,
};
use std::collections::HashSet;

const HOME: ChunkCoord = ChunkCoord { x: 0, y: 0, z: 0 };

/// A store that also knows which barrels are empty, like the engine's mesh snapshot.
#[derive(Default)]
struct Store {
    chunks: Chunks,
    empty_barrels: HashSet<(ChunkCoord, usize, usize, usize)>,
    /// Only the six face neighbours of this chunk are visible, as in the engine's snapshot.
    snapshot_of: Option<ChunkCoord>,
}

impl super::ChunkStore for Store {
    type Chunk = PaletteChunk;
    fn get(&self, c: ChunkCoord) -> Option<&PaletteChunk> {
        if let Some(o) = self.snapshot_of {
            if (c.x - o.x).abs() + (c.y - o.y).abs() + (c.z - o.z).abs() > 1 {
                return None;
            }
        }
        self.chunks.get(c)
    }
    fn loot_barrel_filled(&self, c: ChunkCoord, x: usize, y: usize, z: usize) -> bool {
        !self.empty_barrels.contains(&(c, x, y, z))
    }
}

struct Case {
    name: String,
    store: Store,
    at: Vec<ChunkCoord>,
}

fn case(name: &str, chunks: Chunks, at: Vec<ChunkCoord>) -> Case {
    Case { name: name.into(), store: Store { chunks, ..Default::default() }, at }
}

fn flat() -> Case {
    let mut ch = PaletteChunk::new(HOME, 0);
    for z in 0..16 {
        for y in 0..8 {
            for x in 0..16 {
                ch.set(x, y, z, if y == 7 { 1 } else { 3 });
            }
        }
    }
    let mut s = Chunks::new();
    s.insert(ch);
    case("flat", s, vec![HOME])
}

fn checker() -> Case {
    let mut ch = PaletteChunk::new(HOME, 0);
    for z in 0..16 {
        for y in 0..16 {
            for x in 0..16 {
                if (x ^ y ^ z) & 1 == 0 {
                    ch.set(x, y, z, 3);
                }
            }
        }
    }
    let mut s = Chunks::new();
    s.insert(ch);
    case("checker", s, vec![HOME])
}

/// Small xorshift, so the random cases are the same on every run.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 16) % n
    }
}

/// A 3x3x3 block of chunks filled at random from `ids`. `air` out of 100 cells stay empty, some
/// chunks are missing, and light is random where `lit`.
fn random(seed: u64, ids: &[u16], air: u64, lit: bool, holes: bool) -> Case {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut chunks = Chunks::new();
    let mut at = Vec::new();
    let mut empty_barrels = HashSet::new();
    for cz in -1..2 {
        for cy in -1..2 {
            for cx in -1..2 {
                let c = ChunkCoord { x: cx, y: cy, z: cz };
                if holes && c != HOME && r.below(4) == 0 {
                    continue;
                }
                let mut ch = PaletteChunk::new(c, 0);
                for i in 0..4096usize {
                    let (x, y, z) = (i & 15, (i >> 4) & 15, i >> 8);
                    if r.below(100) >= air {
                        let id = ids[r.below(ids.len() as u64) as usize];
                        ch.set(x, y, z, id);
                        // Beds and doors come in pairs, beams in runs.
                        if (id == 33 || id == 50) && y < 15 {
                            ch.set(x, y + 1, z, 33 + 17 * (r.below(2) as u16));
                        }
                        if id == 31 && r.below(2) == 0 {
                            empty_barrels.insert((c, x, y, z));
                        }
                    }
                    if lit {
                        ch.set_light(x, y, z, r.below(16) as u8, r.below(16) as u8);
                    }
                }
                // The store wraps x and z, so keep the coordinate the mesher will ask for.
                chunks.insert(ch);
                at.push(c);
            }
        }
    }
    Case { name: format!("random-{seed}"), store: Store { chunks, empty_barrels, snapshot_of: None }, at }
}

struct Terrain {
    case: Case,
    biomes: HashSet<i32>,
}

/// Generate real terrain around `(cx, cz)`, light it twice so light crosses the borders, and
/// list every chunk that has something to draw. The outer ring is generated but not listed.
fn terrain(seed: u64, cx: i32, cz: i32, radius: i32) -> Terrain {
    let mut gen = TerrainGen::new();
    gen.seed(seed);
    let mut chunks = Chunks::new();
    let mut biomes = HashSet::new();
    let mut at = Vec::new();
    for x in cx - radius - 1..=cx + radius + 1 {
        for z in cz - radius - 1..=cz + radius + 1 {
            biomes.insert(worldgen_dominant_biome(x * 16 + 8, z * 16 + 8, seed));
            let ground = worldgen_surface_height(x * 16 + 8, z * 16 + 8, seed).div_euclid(16);
            for y in ground - 3..=ground + 3 {
                let c = ChunkCoord { x, y, z };
                let mut ch = PaletteChunk::new(c, 0);
                gen.generate(c, &mut ch);
                chunks.insert(ch);
                if (x - cx).abs() <= radius && (z - cz).abs() <= radius && y > ground - 3 {
                    at.push(c);
                }
            }
        }
    }
    let lit: Vec<ChunkCoord> = at.clone();
    for _ in 0..2 {
        for &c in &lit {
            light_chunk(&mut chunks, c);
        }
    }
    Terrain { case: case(&format!("terrain-{seed}-{cx}-{cz}"), chunks, at), biomes }
}

/// The first chunk column on a coarse grid whose main biome is `biome` (2 mountains, 4 snowy).
/// Climate follows latitude, so this walks along z first.
fn biome_spot(seed: u64, biome: i32) -> Option<(i32, i32)> {
    (0..WORLD_PERIOD_CHUNKS / 16)
        .flat_map(|z| (0..8).map(move |x| (x * 40, z * 16)))
        .find(|&(x, z)| worldgen_dominant_biome(x * 16 + 8, z * 16 + 8, seed) == biome)
}

/// A place with buildings, so doors, beds and work benches turn up in real chunks.
fn settlement(seed: u64) -> Option<(i32, i32)> {
    worldgen_settlement_near(0, 0, 1500, seed).map(|(_, x, z)| (x.div_euclid(16), z.div_euclid(16)))
}

#[derive(Default)]
struct Tally {
    meshed: usize,
    /// Meshes that ran up against the buffer limits.
    cut: usize,
    empty: usize,
    bytes: usize,
    /// Bytes of the biggest mesh: how much of a worker's output buffers gets touched.
    biggest: usize,
}

struct Rig {
    mesher: GreedyMesher,
    tally: Tally,
}

impl Rig {
    fn new() -> Self {
        Rig { mesher: GreedyMesher::new(), tally: Tally::default() }
    }

    fn check(&mut self, case: &Case, c: ChunkCoord) {
        let (want, want_vtx, want_idx) = ReferenceMesher::new().mesh(c, &case.store, false);
        let (got, vtx, idx) = self.mesher.mesh(c, &case.store, false);
        let at = format!("{} {c:?}", case.name);
        assert_eq!(got, want, "result, {at}");
        // Not assert_eq: a failure would print megabytes.
        assert!(vtx == want_vtx, "vertices differ, {at}");
        assert!(idx == want_idx, "indices differ, {at}");
        // The old mesher stops when the next piece may not fit, and the biggest needs 712.
        let room = K_MAX_VERTEX_BYTES - want.vertex_bytes < 712 * 16
            || K_MAX_INDEX_BYTES - want.index_bytes < 1044 * 4;
        self.tally.cut += room as usize;
        self.tally.meshed += (want.index_count > 0) as usize;
        self.tally.empty += (want.index_count == 0) as usize;
        self.tally.bytes += vtx.len() + idx.len();
        self.tally.biggest = self.tally.biggest.max(vtx.len() + idx.len());
    }

    fn case(&mut self, case: &Case) {
        for &c in &case.at {
            self.check(case, c);
        }
    }

    fn report(&self, what: &str) {
        let t = &self.tally;
        println!("EXACT {what}: {} meshes equal ({} at the buffer limit), {} empty, {} bytes, biggest {}", t.meshed, t.cut, t.empty, t.bytes, t.biggest);
    }
}

const CUBES: [u16; 6] = [1, 2, 3, 10, 55, 200];
const SEE_THROUGH: [u16; 10] = [3, 9, 9, 25, 26, 43, 46, 5, 27, 48];
const SHAPES: [u16; 24] = [
    3, 12, 12, 54, 31, 32, 33, 50, 51, 51, 52, 52, 52, 53, 56, 57, 58, 59, 60, 61, 62, 63, 36, 21,
];

#[test]
fn probe_chunks() {
    let mut rig = Rig::new();
    rig.case(&flat());
    rig.case(&checker());
    rig.report("flat and checkerboard");
}

fn check_random(what: &str, ids: &[u16]) {
    let mut rig = Rig::new();
    for seed in 0..6 {
        for (air, lit) in [(20, false), (50, true), (90, true), (99, false)] {
            let mut case = random(seed * 100 + air, ids, air, lit, seed % 2 == 1);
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
    check_random("random cubes", &CUBES);
}

#[test]
fn random_see_through() {
    check_random("random water, glass and leaves", &SEE_THROUGH);
}

#[test]
fn random_shapes() {
    check_random("random shapes", &SHAPES);
}

#[test]
fn random_everything() {
    let all: Vec<u16> = (1..70).collect();
    check_random("random ids 1 to 69", &all);
}

/// Each block alone, in the middle and in two corners.
#[test]
fn lone_shapes() {
    let mut rig = Rig::new();
    for id in 1..70u16 {
        for (x, y, z) in [(8, 8, 8), (0, 0, 0), (15, 15, 15)] {
            let mut ch = PaletteChunk::new(HOME, 0);
            ch.set(x, y, z, id);
            let mut chunks = Chunks::new();
            chunks.insert(ch);
            rig.case(&case("lone", chunks, vec![HOME]));
        }
    }
    rig.report("lone shapes");
}

/// Doors stacked through whole chunks, among walls and more doors. A run that fills the neighbour
/// chunk goes on past it, where the old mesher reads a wrong cell and the new one must read the
/// same. The random blocks decide which way the doors face. The old one relies on wrapping
/// arithmetic here, so this needs a release build.
#[test]
#[cfg_attr(debug_assertions, ignore = "the old mesher overflows on purpose here")]
fn door_runs() {
    let mut rig = Rig::new();
    let (mut turned, mut opened) = (0, 0);
    for seed in 1..=400u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut chunks = Chunks::new();
        // How often a cell beside the run is a door: near 100 the run goes on and on.
        let more = [20, 60, 95, 100][seed as usize % 4];
        // The run's ends: mostly beyond the neighbours, sometimes inside them.
        let (lo, hi) = (-(r.below(24) as i32) - 1, 16 + r.below(24) as i32);
        for cy in -2..=2 {
            let mut ch = PaletteChunk::new(ChunkCoord { x: 0, y: cy, z: 0 }, 0);
            for i in 0..4096usize {
                let (x, y, z) = (i & 15, (i >> 4) & 15, i >> 8);
                if !(6..=10).contains(&x) || !(4..=12).contains(&z) {
                    continue;
                }
                let wy = cy * 16 + y as i32;
                let door = if r.below(2) == 0 { 33 } else { 50 };
                let id = if x == 8 && (if z == 8 { (lo..hi).contains(&wy) } else { r.below(100) < more }) {
                    door
                } else {
                    [0, 0, 1, 51][r.below(4) as usize]
                };
                ch.set(x, y, z, id);
            }
            chunks.insert(ch);
        }
        let case = case(&format!("doors {seed}"), chunks, vec![HOME]);
        rig.case(&case);
        // The same chunk with the far cells taken away must differ now and then, or this test
        // would not notice if the new mesher stopped reading them.
        let mut flat = super::input::Flat::default();
        assert!(flat.fill(HOME, &case.store));
        let rows = flat.doors.len() / (18 * 18);
        if rows > 50 {
            let mut near = Vec::new();
            for slab in flat.doors.chunks_exact(18 * rows) {
                near.extend_from_slice(&slab[18 * (rows / 2 - 25)..18 * (rows / 2 + 25)]);
                let n = near.len();
                near[n - 18 * 50..n - 18 * 49].fill(1);
                near[n - 18..].fill(0);
            }
            let (mut v, mut i) = (vec![0u32; 1 << 18], vec![0u32; 1 << 17]);
            let whole = super::flat::mesh(&flat.input, &flat.doors, &mut v, &mut i);
            let far = v[..whole.vertices as usize * 4].to_vec();
            super::flat::mesh(&flat.input, &near, &mut v, &mut i);
            turned += (far != v[..far.len()]) as usize;
            opened += 1;
        }
    }
    println!("EXACT door runs: the far cells matter in {turned} of {opened} chunks that reach them");
    rig.report("door runs");
    assert!(turned > 20);
}

/// The same wrong cell is outside the chunk when the doors stand at its z = 0 edge and go down
/// through the chunk below, or at z = 15 and go up through the one above. The old mesher panicked
/// there, which ended the game. The new one ends the run and draws the doors.
#[test]
fn tall_doors_at_a_chunk_edge_no_longer_panic() {
    for (z, other) in [(0, -1), (15, 1)] {
        let mut chunks = Chunks::new();
        for cy in [0, other] {
            let mut ch = PaletteChunk::new(ChunkCoord { x: 0, y: cy, z: 0 }, 0);
            for y in 0..16 {
                ch.set(8, y, z, 33);
            }
            chunks.insert(ch);
        }
        let store = case("edge", chunks, vec![HOME]).store;
        let old = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            ReferenceMesher::new().mesh(HOME, &store, false)
        }));
        assert!(old.is_err(), "z = {z}");
        let (got, _, _) = GreedyMesher::new().mesh(HOME, &store, false);
        assert_eq!(got.index_count, 16 * 36, "z = {z}");
    }
}

#[test]
fn real_terrain() {
    let mut rig = Rig::new();
    let mut biomes = std::collections::HashSet::new();
    let mut ids = std::collections::HashSet::new();
    for seed in [1u64, 42, 777, 20_260_101] {
        let mut spots = vec![(0, 0), (90, -60)];
        spots.extend(settlement(seed));
        spots.extend([2, 4].iter().filter_map(|&b| biome_spot(seed, b)));
        for (cx, cz) in spots {
            let mut t = terrain(seed, cx, cz, 2);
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

/// Next to a chunk, in the order of `light_chunk`'s faces.
const SIDES: [(i32, i32, i32); 6] = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)];

fn beside(c: ChunkCoord, f: usize) -> ChunkCoord {
    let (x, y, z) = SIDES[f];
    ChunkCoord { x: c.x + x, y: c.y + y, z: c.z + z }
}

/// A face behind leaves shows light from up to four cells inside the next chunk (#363). Light and
/// mesh chunks in random order, again wherever lighting says that a neighbour changed, the way
/// the engine does. Then every mesh must be what it would be if it were made now, after lamps
/// have come and gone too.
#[test]
fn leaves_at_a_border_show_the_same_light_in_any_order() {
    let mut mesher = GreedyMesher::new();
    let (mut passes, mut wrong) = (0, 0);
    for seed in 1..=8u64 {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut store = Store::default();
        let mut at = Vec::new();
        for i in 0..27 {
            let c = ChunkCoord { x: 5 + i % 3, y: i / 3 % 3, z: 5 + i / 9 };
            let mut ch = PaletteChunk::new(c, 0);
            for i in 0..4096 {
                let (x, y, z) = (i % 16, i / 16 % 16, i / 256);
                let border = [x, y, z].iter().any(|&k| !(4..12).contains(&k));
                ch.set(x, y, z, match r.below(100) {
                    0..=39 if border => 5,
                    40..=59 => 3,
                    _ => 0,
                });
            }
            store.chunks.insert(ch);
            at.push(c);
        }
        let mut shown = std::collections::HashMap::new();
        let mut dirty = at.clone();
        for round in 0..4 {
            while !dirty.is_empty() {
                let c = dirty.swap_remove(r.below(dirty.len() as u64) as usize);
                let faces = light_chunk(&mut store.chunks, c);
                for n in (0..6).filter(|f| faces >> f & 1 != 0).map(|f| beside(c, f)) {
                    if at.contains(&n) && !dirty.contains(&n) {
                        dirty.push(n);
                    }
                }
                shown.insert(c, mesher.mesh(c, &store, false).1);
                passes += 1;
            }
            wrong += at.iter().filter(|&&c| shown[&c] != mesher.mesh(c, &store, false).1).count();
            // Lamps inside the chunks, so that no neighbour has to be told about the block itself.
            for _ in 0..6 {
                let c = at[r.below(27) as usize];
                let [x, y, z] = [0; 3].map(|_| 1 + r.below(14) as usize);
                let ch = store.chunks.get_mut(c).unwrap();
                match (ch.get(x, y, z), round % 2) {
                    (0, _) => ch.set(x, y, z, 35),
                    (35, 1) => ch.set(x, y, z, 0),
                    _ => continue,
                }
                if !dirty.contains(&c) {
                    dirty.push(c);
                }
            }
        }
    }
    println!("LEAVES {passes} passes, {wrong} meshes with old light");
    assert_eq!(wrong, 0, "meshes with old light, of {}", 8 * 4 * 27);
}

/// The neighbour is told about light behind leaves if its mesh changes, and only then, or filling
/// the view would mesh chunks for nothing. A tunnel through rock crosses a border: leaves on both
/// sides of it, rock or air behind them on the near side, and a lamp put down on the far side.
#[test]
fn a_neighbour_is_told_of_light_behind_leaves_only_if_it_shows() {
    let mut mesher = GreedyMesher::new();
    let mut told = 0;
    for f in 0..6 {
        // The cell `k` steps inside the border that faces `f`.
        let cell = |f: usize, k: usize| {
            let mut p = [8; 3];
            p[f / 2] = if f % 2 == 0 { 15 - k } else { k };
            (p[0], p[1], p[2])
        };
        let lamp_side = ChunkCoord { x: 5, y: 1, z: 5 };
        let near = beside(lamp_side, f);
        for (behind, ahead, end) in (0..=5).flat_map(|b| (1..=5).flat_map(move |a| [(b, a, 3), (b, a, 0)])) {
            let mut store = Store::default();
            for c in std::iter::once(lamp_side).chain((0..6).map(|f| beside(lamp_side, f))) {
                store.chunks.insert(PaletteChunk::new(c, 3));
            }
            let set = |store: &mut Store, c, (x, y, z): (usize, usize, usize), id| {
                store.chunks.get_mut(c).unwrap().set(x, y, z, id)
            };
            (0..behind).for_each(|k| set(&mut store, near, cell(f ^ 1, k), 5));
            set(&mut store, near, cell(f ^ 1, behind), end);
            (0..ahead).for_each(|k| set(&mut store, lamp_side, cell(f, k), 5));
            (ahead..ahead + 2).for_each(|k| set(&mut store, lamp_side, cell(f, k), 0));
            for c in [near, lamp_side, near, lamp_side] {
                light_chunk(&mut store.chunks, c);
            }
            let before = mesher.mesh(near, &store, false).1;
            set(&mut store, lamp_side, cell(f, ahead + 1), 35);
            let faces = light_chunk(&mut store.chunks, lamp_side);
            let shows = mesher.mesh(near, &store, false).1 != before;
            assert_eq!(
                faces,
                (shows as u8) << f,
                "side {f}, {behind} leaves in front of block {end}, {ahead} leaves before the light"
            );
            told += shows as usize;
        }
    }
    assert_eq!(told, 6 * (4 + 3 + 2 + 1), "the light shows when it is at most five steps from the rock");
}
