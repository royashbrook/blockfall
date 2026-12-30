//! Chunks to compare on: hand-built ones that hold every shape, the two from the engine's own
//! speed probe, and real generated terrain.

use bfcore::chunk::PaletteChunk;
use bfcore::lighting::light_chunk;
use bfcore::mesher;
use bfcore::store::ChunkStore;
use bfcore::types::ChunkCoord;
use bfcore::worldgen::{worldgen_dominant_biome, worldgen_settlement_near, worldgen_surface_height, TerrainGen, WORLD_PERIOD_CHUNKS};
use std::collections::HashSet;

pub const HOME: ChunkCoord = ChunkCoord { x: 0, y: 0, z: 0 };

/// A store that also knows which barrels are empty, like the engine's mesh snapshot.
#[derive(Default)]
pub struct Store {
    pub chunks: ChunkStore,
    pub empty_barrels: HashSet<(ChunkCoord, usize, usize, usize)>,
    /// Only the six face neighbours of this chunk are visible, as in the engine's snapshot.
    pub snapshot_of: Option<ChunkCoord>,
}

impl mesher::ChunkStore for Store {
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

pub struct Case {
    pub name: String,
    pub store: Store,
    pub at: Vec<ChunkCoord>,
}

fn case(name: &str, chunks: ChunkStore, at: Vec<ChunkCoord>) -> Case {
    Case { name: name.into(), store: Store { chunks, ..Default::default() }, at }
}

pub fn flat() -> Case {
    let mut ch = PaletteChunk::new(HOME, 0);
    for z in 0..16 {
        for y in 0..8 {
            for x in 0..16 {
                ch.set(x, y, z, if y == 7 { 1 } else { 3 });
            }
        }
    }
    let mut s = ChunkStore::new();
    s.insert(ch);
    case("flat", s, vec![HOME])
}

pub fn checker() -> Case {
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
    let mut s = ChunkStore::new();
    s.insert(ch);
    case("checker", s, vec![HOME])
}

/// The chunk behind the engine's golden hashes.
pub fn golden() -> Case {
    let mut ch = PaletteChunk::new(HOME, 0);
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
    let mut s = ChunkStore::new();
    s.insert(ch);
    case("golden", s, vec![HOME])
}

/// Small xorshift, so the random cases are the same on every run.
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: u64) -> u64 {
        (self.next() >> 16) % n
    }
}

/// A 3x3x3 block of chunks filled at random from `ids`. `air` out of 100 cells stay empty, some
/// chunks are missing, and light is random where `lit`.
pub fn random(seed: u64, ids: &[u16], air: u64, lit: bool, holes: bool) -> Case {
    let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut chunks = ChunkStore::new();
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

pub struct Terrain {
    pub case: Case,
    pub biomes: HashSet<i32>,
}

/// Generate real terrain around `(cx, cz)`, light it twice so light crosses the borders, and
/// list every chunk that has something to draw. The outer ring is generated but not listed.
pub fn terrain(seed: u64, cx: i32, cz: i32, radius: i32) -> Terrain {
    let mut gen = TerrainGen::new();
    gen.seed(seed);
    let mut chunks = ChunkStore::new();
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
pub fn biome_spot(seed: u64, biome: i32) -> Option<(i32, i32)> {
    (0..WORLD_PERIOD_CHUNKS / 16)
        .flat_map(|z| (0..8).map(move |x| (x * 40, z * 16)))
        .find(|&(x, z)| worldgen_dominant_biome(x * 16 + 8, z * 16 + 8, seed) == biome)
}

/// Places with buildings, so doors, beds, barrels and work benches turn up in real chunks.
pub fn settlement(seed: u64) -> Option<(i32, i32)> {
    worldgen_settlement_near(0, 0, 1500, seed).map(|(_, x, z)| (x.div_euclid(16), z.div_euclid(16)))
}
