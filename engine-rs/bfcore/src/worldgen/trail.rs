// ===========================================================================
// The way from the first village to the next one (#364): every hundred steps or so something
// small that fell asleep too. Pure functions of the seed, and only in worlds that begin grey.
// ===========================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TrailThing {
    Lamp,
    Well,
    Tree,
    Bridge,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrailStop {
    /// Where the torch goes, canonical: in front of the thing for whoever comes along.
    pub at: (i32, i32),
    /// The middle of the thing.
    pub middle: (i32, i32),
    /// The land there, which is level.
    pub ground: i32,
    pub thing: TrailThing,
    /// The bridge goes along x, and the water under it along z.
    along_x: bool,
}

/// Blocks from one to the next.
const TRAIL_STEP: f32 = 125.0;
/// So far to both sides of the way there is no hole to fall into, for who runs about a bit.
const TRAIL_WIDE: f32 = 48.0;
/// None stands closer to a village than this, so also not in the chunk a world begins in.
const TRAIL_CLEAR: i32 = 84;

/// The way between two villages. Finding the places takes too long for a frame, so whoever
/// needs them first does that: a worker, when it makes land far enough from the village.
#[derive(Default)]
pub struct Trail {
    ends: Option<((i32, i32), (i32, i32), u64)>,
    stops: std::sync::OnceLock<Vec<TrailStop>>,
    /// A worker has been asked for it.
    pub asked: std::sync::atomic::AtomicBool,
}

impl Trail {
    pub fn new(from: (i32, i32), to: (i32, i32), seed: u64) -> Self {
        Trail { ends: Some((from, to, seed)), ..Default::default() }
    }

    /// Without working anything out.
    pub fn stops_if_known(&self) -> Option<&[TrailStop]> {
        if self.ends.is_none() { Some(&[]) } else { self.stops.get().map(|s| s.as_slice()) }
    }

    pub fn stops(&self) -> &[TrailStop] {
        self.stops.get_or_init(|| self.ends.map_or(Vec::new(), |(from, to, seed)| worldgen_trail(from, to, seed)))
    }

    /// Could something stand in this chunk?
    pub fn reaches(&self, cc: ChunkCoord) -> bool {
        let Some((from, to, _)) = self.ends else { return false };
        let signed = |v: i32| (v + WORLD_PERIOD / 2).rem_euclid(WORLD_PERIOD) - WORLD_PERIOD / 2;
        let from_here = |p: (i32, i32)| (signed(cc.x * K_CHUNK_DIM + 8 - p.0) as f32, signed(cc.z * K_CHUNK_DIM + 8 - p.1) as f32);
        let ((ax, az), (bx, bz)) = (from_here(from), from_here(to));
        // Not beside the way, and not in the villages at its ends.
        let (dx, dz) = (ax - bx, az - bz);
        let t = ((ax * dx + az * dz) / (dx * dx + dz * dz).max(1.0)).clamp(0.0, 1.0);
        let beside = (ax - dx * t).hypot(az - dz * t);
        beside < 140.0 && ax.hypot(az) >= (TRAIL_CLEAR - 24) as f32
    }

    /// How far a column is from the way, which goes from one thing to the next.
    fn beside(&self, x: i32, z: i32) -> f32 {
        let Some((from, to, _)) = self.ends else { return f32::MAX };
        let signed = |v: i32| ((v + WORLD_PERIOD / 2).rem_euclid(WORLD_PERIOD) - WORLD_PERIOD / 2) as f32;
        let from_here = |p: (i32, i32)| (signed(p.0 - x), signed(p.1 - z));
        let mut last = from_here(from);
        let mut least = f32::MAX;
        for p in self.stops().iter().map(|s| s.middle).chain([to]) {
            let next = from_here(p);
            let (dx, dz) = (next.0 - last.0, next.1 - last.1);
            let t = (-(last.0 * dx + last.1 * dz) / (dx * dx + dz * dz).max(1.0)).clamp(0.0, 1.0);
            least = least.min((last.0 + dx * t).hypot(last.1 + dz * t));
            last = next;
        }
        least
    }
}

/// The things between two villages, in order. Where no level place is near, there is none.
pub fn worldgen_trail(from: (i32, i32), to: (i32, i32), seed: u64) -> Vec<TrailStop> {
    use TrailThing::*;
    let signed = |v: i32| (v + WORLD_PERIOD / 2).rem_euclid(WORLD_PERIOD) - WORLD_PERIOD / 2;
    let (dx, dz) = (signed(to.0 - from.0) as f32, signed(to.1 - from.1) as f32);
    let far = dx.hypot(dz);
    let n = (far / TRAIL_STEP).round() as i32 - 1;
    let ahead = (dx / far, dz / far);
    let back = |v: f32| (v * -4.0).round() as i32;
    let mut around: Vec<(i32, i32)> = (-14..=14).flat_map(|z| (-14..=14).map(move |x| (x * 4, z * 4))).collect();
    around.sort_by_key(|(x, z)| x * x + z * z);
    let mut stops: Vec<TrailStop> = Vec::new();
    for i in 1..=n {
        let t = far * i as f32 / (n + 1) as f32;
        let (x, z) = (from.0 + (ahead.0 * t) as i32, from.1 + (ahead.1 * t) as i32);
        // Always farther on than the one before.
        let last = stops.last().map_or(from, |s| s.middle);
        let found = around.iter().find_map(|(ox, oz)| {
            let middle = (x + ox, z + oz);
            let on = signed(middle.0 - last.0) as f32 * ahead.0 + signed(middle.1 - last.1) as f32 * ahead.1;
            let at = (middle.0 + back(ahead.0), middle.1 + back(ahead.1));
            let ground = (on >= TRAIL_STEP / 2.0).then(|| level_place(middle, at, seed)).flatten()?;
            Some(TrailStop {
                at: (wrap_world(at.0), wrap_world(at.1)),
                middle: (wrap_world(middle.0), wrap_world(middle.1)),
                ground,
                thing: [Lamp, Well, Tree, Bridge][stops.len() % 4],
                along_x: dx.abs() > dz.abs(),
            })
        });
        stops.extend(found);
    }
    stops
}

/// The height of a dry, nearly level, open place, away from everything that stands there
/// already. The last step up or down is taken out when the thing is put there.
fn level_place(middle: (i32, i32), at: (i32, i32), seed: u64) -> Option<i32> {
    let ground = surface_height(middle.0, middle.1, seed);
    let level = |x: i32, z: i32, off: i32| (surface_height(x, z, seed) - ground).abs() <= off;
    let square = |r: i32| (-r..=r).flat_map(move |z| (-r..=r).map(move |x| (x, z)));
    if ground <= SEA_LEVEL
        || !square(3).all(|(x, z)| level(at.0 + x, at.1 + z, 1))
        || !square(4).all(|(x, z)| level(middle.0 + x, middle.1 + z, 1))
    {
        return None;
    }
    let trees = square(1).any(|(x, z)| {
        let (cx, cz) = tree_cell(middle.0 + x * TREE_CELL_SIZE, middle.1 + z * TREE_CELL_SIZE);
        tree_for_cell(cx, cz, seed).present
    });
    let taken = worldgen_settlement_near(middle.0, middle.1, TRAIL_CLEAR, seed).is_some()
        || worldgen_dangerous_site_typed_near(middle.0, middle.1, 48, seed).is_some();
    (!trees && !taken).then_some(ground)
}

impl TrailStop {
    /// Every block of it: where, what it is once it is awake, and what until then. Asleep all of
    /// it is drained and grey, so it shows in land that has its colour too.
    pub fn blocks(&self, seed: u64) -> Vec<((i32, i32, i32), BlockId, BlockId)> {
        let dry = matches!(voronoi_biome(self.middle.0, self.middle.1, seed), Biome::Desert | Biome::Beach);
        let land = (-3..=3).flat_map(|z| (-3..=3).map(move |x| (x, 0, z, if dry { SAND } else { GRASS })));
        let mut all = std::collections::BTreeMap::new();
        for (x, y, z, awake) in land.chain(self.shape()) {
            let at = (wrap_world(self.middle.0 + x), self.ground + y, wrap_world(self.middle.1 + z));
            all.insert(at, (awake, if y > 0 { DIM_STONE } else { DIM_DIRT }));
        }
        all.into_iter().map(|(at, (awake, asleep))| (at, awake, asleep)).collect()
    }

    /// The thing itself, from the land up: 0 is the top block of the land.
    fn shape(&self) -> Vec<(i32, i32, i32, BlockId)> {
        let mut out = Vec::new();
        let mut put = |x: i32, y: i32, z: i32, b: BlockId| out.push(if self.along_x { (x, y, z, b) } else { (z, y, x, b) });
        let square = |r: i32| (-r..=r).flat_map(move |z| (-r..=r).map(move |x| (x, z)));
        match self.thing {
            TrailThing::Lamp => {
                (1..=5).for_each(|y| put(0, y, 0, OAK_LOG));
                put(-1, 5, 0, OAK_LOG);
                put(-2, 5, 0, OAK_LOG);
                put(-2, 4, 0, CRYSTAL_LAMP);
            }
            TrailThing::Well => {
                square(1).for_each(|(x, z)| put(x, 1, z, if (x, z) == (0, 0) { WATER } else { COBBLESTONE }));
                for (x, z) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
                    put(x, 2, z, OAK_LOG);
                    put(x, 3, z, OAK_LOG);
                }
                square(1).for_each(|(x, z)| put(x, 4, z, OAK_PLANKS));
                put(0, 5, 0, OAK_PLANKS);
            }
            TrailThing::Tree => {
                for y in 4..=7 {
                    let r = if y < 6 { 2 } else { 1 };
                    square(r).filter(|(x, z)| y == 5 || x.abs() + z.abs() < 2 * r).for_each(|(x, z)| put(x, y, z, OAK_LEAVES));
                }
                (1..=5).for_each(|y| put(0, y, 0, OAK_LOG));
            }
            TrailThing::Bridge => {
                for (x, z) in square(3).filter(|(x, _)| x.abs() <= 1) {
                    put(x, 0, z, WATER);
                    put(x, -1, z, SAND);
                }
                for (x, z) in square(2).filter(|(_, z)| z.abs() <= 1) {
                    put(x, 1, z, OAK_PLANKS);
                }
                for (x, z) in [(-2, -1), (2, -1), (-2, 1), (2, 1)] {
                    put(x, 2, z, OAK_LOG);
                }
            }
        }
        out
    }
}

/// Put the things that reach into a chunk there, with firm ground and nothing in the way.
pub fn worldgen_lay_trail<C: Chunk>(trail: &Trail, cc: ChunkCoord, chunk: &mut C, seed: u64) {
    if !trail.reaches(cc) {
        return;
    }
    let signed = |v: i32| (v + WORLD_PERIOD / 2).rem_euclid(WORLD_PERIOD) - WORLD_PERIOD / 2;
    let (x0, y0, z0) = (cc.x * K_CHUNK_DIM, cc.y * K_CHUNK_DIM, cc.z * K_CHUNK_DIM);
    // Firm ground all the way, and in the village at its end like in the first one.
    if let Some((_, to, _)) = trail.ends {
        if trail.beside(x0 + 8, z0 + 8) < TRAIL_WIDE + 12.0 {
            fill_holes_where(cc, chunk, seed, |x, z| trail.beside(x, z) < TRAIL_WIDE);
        }
        worldgen_fill_holes(to, cc, chunk, seed);
    }
    for stop in trail.stops() {
        // The middle and the place for the torch as this chunk counts.
        let (mx, mz) = (signed(stop.middle.0 - x0), signed(stop.middle.1 - z0));
        if [mx, mz].iter().any(|v| !(-12..K_CHUNK_DIM + 12).contains(v)) {
            continue;
        }
        let (tx, tz) = (signed(stop.at.0 - x0), signed(stop.at.1 - z0));
        let mut set = |x: i32, y: i32, z: i32, b: BlockId| {
            let y = stop.ground + y - y0;
            if [x, y, z].iter().all(|v| (0..K_CHUNK_DIM).contains(v)) {
                chunk.set(x, y, z, b);
            }
        };
        let dry = matches!(voronoi_biome(stop.middle.0, stop.middle.1, seed), Biome::Desert | Biome::Beach);
        let top = if dry { SAND } else { GRASS };
        let mut level = |x: i32, z: i32, up: i32| {
            set(x, -1, z, if dry { SAND } else { DIRT });
            set(x, 0, z, top);
            (1..=up).for_each(|y| set(x, y, z, AIR));
        };
        // Nothing stands before it either, where the torch goes.
        for (x, z) in (-3..=3).flat_map(|z| (-3..=3).map(move |x| (x, z))) {
            level(mx + x, mz + z, 8);
            level(tx + x, tz + z, 5);
        }
        for ((x, y, z), _, asleep) in stop.blocks(seed) {
            set(signed(x - x0), y - stop.ground, signed(z - z0), asleep);
        }
    }
}
