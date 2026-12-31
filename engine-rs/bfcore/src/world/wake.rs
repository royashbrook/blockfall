//! Waking a grey village (#364). A new world begins at the edge of one. Each torch brings back
//! a patch of colour around it, the eighth wakes the whole village.
//!
//! What lasts is in VillageState: how many torches there are, and where they stand. The
//! patches and the wave here only show it, and are made from it again after loading or joining.

use super::*;

/// How far from the middle of a village a torch counts. Houses stand up to 41 blocks away,
/// and a new world begins between them.
pub(super) const TORCH_REACH: i32 = 48;
/// Nothing hostile comes this close to the middle of an awake village, or to home.
const SAFE_R: i32 = 56;
/// Where a patch ends, and how fast it spreads, in blocks and seconds.
const PATCH_R: f32 = 11.0;
const PATCH_SPEED: f32 = 8.0;
const PATCH_EDGE: f32 = 2.5;
/// By then the wave is over all of the village's land: 3 regions square.
const WAVE_END: f32 = 420.0;
const WAVE_EDGE: f32 = 6.0;
/// Whoever is farther from a village than this does not see its wave.
const WAVE_SEEN: i32 = 256;
const CHEER_SECONDS: f32 = 16.0;
/// Colour spreading in a circle, from a torch or, for a whole village, from the last one.
pub(super) struct Circle {
    village: (i32, i32),
    x: i32,
    z: i32,
    r: f32,
}

impl Circle {
    pub(super) fn is_of(&self, village: (i32, i32)) -> bool {
        self.village == village
    }
}

/// For a chunk that is drawn: is all of it one colour?
pub(super) enum Shade {
    Even(f32),
    Mixed,
}

impl<'c> World<'c> {
    pub(super) fn is_awake(&self, at: (i32, i32)) -> bool {
        self.villages.get(&at).is_some_and(|v| v.lights >= Self::VILLAGE_WARD_LIGHTS)
    }

    pub(crate) fn began_grey(&self) -> bool {
        self.first_village.is_some()
    }

    // ---- colour -----------------------------------------------------------

    fn blocks_away(x: f32, z: f32, c: &Circle) -> f32 {
        Self::wrap_signed_f(x - c.x as f32 - 0.5).hypot(Self::wrap_signed_f(z - c.z as f32 - 0.5))
    }

    /// How much of a circle's colour there is so far from its middle, 0 to 1.
    fn inside(r: f32, away: f32, edge: f32) -> f32 {
        ((r - away) / edge).clamp(0.0, 1.0)
    }

    /// The land that gets its colour back when a village wakes.
    fn ward_covers(village: (i32, i32), region: RegionKey) -> bool {
        let count = WRAP_CHUNKS / KREGION_CHUNKS;
        let home = Self::region_key(Self::to_chunk(IVec3 { x: village.0, y: 0, z: village.1 }));
        let near = |a: i32, b: i32| (a - b + 1).rem_euclid(count) <= 2;
        near(region.x, home.x) && near(region.z, home.z)
    }

    /// The colour of a place: DIM_SAT where all is grey, 1 where it is all there.
    pub(super) fn colour_at(&self, x: f32, z: f32) -> f32 {
        let cc = Self::to_chunk(IVec3 { x: Self::ifloor(x), y: 0, z: Self::ifloor(z) });
        let land = self.region_sat(cc);
        if land >= 1.0 {
            return land;
        }
        let patch = self.patches.iter().map(|c| Self::inside(c.r, Self::blocks_away(x, z, c), PATCH_EDGE));
        let wave = self
            .waves
            .iter()
            .filter(|w| Self::ward_covers(w.village, Self::region_key(cc)))
            .map(|w| Self::inside(w.r, Self::blocks_away(x, z, w), WAVE_EDGE));
        let back = patch.chain(wave).fold(0.0, f32::max);
        land + (1.0 - land) * back
    }

    pub(super) fn chunk_shade(&self, cc: ChunkCoord) -> Shade {
        let land = self.region_sat(cc);
        let mid = |v: i32| (v * KCHUNK_DIM + KCHUNK_DIM / 2) as f32;
        let touches = |c: &Circle| Self::blocks_away(mid(cc.x), mid(cc.z), c) < c.r + KCHUNK_DIM as f32 * 0.75;
        if land < 1.0 && self.patches.iter().chain(&self.waves).any(touches) {
            Shade::Mixed
        } else {
            Shade::Even(land)
        }
    }

    /// The colour at the corner of a chunk with the lowest x and z, for a look that blends the
    /// four corners and knows no circles. The wave stays a chunk behind the round one there,
    /// so that a look that does draw circles shows a sharp edge.
    pub(super) fn corner_colour(&self, cc: ChunkCoord) -> f32 {
        let land = self.region_sat(cc);
        if land >= 1.0 || self.waves.is_empty() {
            return land;
        }
        let (x, z) = ((cc.x * KCHUNK_DIM) as f32, (cc.z * KCHUNK_DIM) as f32);
        let back = self
            .waves
            .iter()
            .filter(|w| Self::ward_covers(w.village, Self::region_key(cc)))
            .map(|w| Self::inside(w.r - 23.0, Self::blocks_away(x, z, w), 16.0))
            .fold(0.0, f32::max);
        land + (1.0 - land) * back
    }

    /// Every circle of colour near the player, the nearest first: x and z near the camera,
    /// how far it is all there, and where it ends. Whatever draws the ground adds these to
    /// the colour of the corners.
    pub fn colour_circles(&self) -> Vec<[f32; 4]> {
        // Past the edge of its land a wave has no colour to bring.
        let ward_edge = |w: &Circle| {
            let side = KREGION_CHUNKS * KCHUNK_DIM;
            let in_region = |v: i32| Self::wrap_block(v) % side;
            let off = |v: i32, anchor: i32| Self::wrap_signed_block(v - anchor) + in_region(anchor) + side;
            let (x, z) = (off(w.x, w.village.0), off(w.z, w.village.1));
            x.min(z).min(side * 3 - x).min(side * 3 - z) as f32
        };
        let mut all: Vec<(f32, [f32; 4])> = self
            .patches
            .iter()
            .map(|c| (c, c.r, PATCH_EDGE))
            .chain(self.waves.iter().map(|w| (w, w.r.min(ward_edge(w)), WAVE_EDGE)))
            .map(|(c, r, edge)| {
                let away = Self::blocks_away(self.pos.x, self.pos.z, c) - r;
                let near = |v: i32, p: f32| p + Self::wrap_signed_f(v as f32 + 0.5 - p);
                (away, [near(c.x, self.pos.x), near(c.z, self.pos.z), (r - edge).max(0.0), r])
            })
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|(_, c)| c).collect()
    }

    /// Patches for the torches that have none, all there at once or spreading.
    pub(super) fn add_patches(&mut self, spreading: bool) {
        let (villages, waves) = (&self.villages, &self.waves);
        self.patches.retain(|c| {
            let there = villages.get(&c.village).is_some_and(|v| v.torches.contains(&(c.x, c.z)));
            let awake = villages.get(&c.village).is_some_and(|v| v.lights >= Self::VILLAGE_WARD_LIGHTS);
            there && (!awake || waves.iter().any(|w| w.village == c.village))
        });
        for (&village, v) in self.villages.iter().filter(|(_, v)| v.lights < Self::VILLAGE_WARD_LIGHTS) {
            for &(x, z) in &v.torches {
                if !self.patches.iter().any(|c| c.village == village && (c.x, c.z) == (x, z)) {
                    self.patches.push(Circle { village, x, z, r: if spreading { 0.0 } else { PATCH_R } });
                }
            }
        }
    }

    pub(super) fn spread_colour(&mut self, dt: f32) {
        for c in &mut self.patches {
            c.r = (c.r + PATCH_SPEED * dt).min(PATCH_R);
        }
        for w in &mut self.waves {
            // Slow enough at first to see it take the houses around you, then faster and faster.
            w.r += (7.0 + w.r * 0.55) * dt;
        }
        if self.waves.iter().any(|w| w.r >= WAVE_END) {
            let (done, going) = std::mem::take(&mut self.waves).into_iter().partition(|w| w.r >= WAVE_END);
            self.waves = going;
            let done: Vec<Circle> = done;
            for w in done {
                self.restore_village_ward(w.village.0, w.village.1);
            }
            self.add_patches(false);
        }
        let here = self.colour_at(self.pos.x, self.pos.z);
        self.colour_here += (here - self.colour_here) * (dt * 2.5).min(1.0);
    }

    // ---- a village wakes ---------------------------------------------------

    /// All eight torches are there, the last one at `from`. For every player in the world.
    pub(super) fn wake_village(&mut self, village: (i32, i32), from: (i32, i32)) {
        let away = |v: i32, p: f32| Self::wrap_signed_block(v - Self::ifloor(p)).abs();
        let sees = away(village.0, self.pos.x).max(away(village.1, self.pos.z)) <= WAVE_SEEN;
        let cc = Self::to_chunk(IVec3 { x: village.0, y: 0, z: village.1 });
        if !sees || self.region_sat(cc) >= 1.0 {
            // Nobody here to see it, or it had its colour already.
            self.restore_village_ward(village.0, village.1);
            self.add_patches(false);
            return;
        }
        self.waves.push(Circle { village, x: from.0, z: from.1, r: PATCH_R });
        let y = worldgen::worldgen_surface_height(from.0, from.1, self.seed) + 1;
        self.fx(21, IVec3 { x: from.0, y, z: from.1 }, 0);
        self.creatures.retain(|c| !c.hostile || !Self::within(village, c.pos, SAFE_R));
        self.come_out(village);
    }

    /// The villagers step out of their doors and run to whoever is there.
    fn come_out(&mut self, village: (i32, i32)) {
        let ground = |x: i32, z: i32| worldgen::worldgen_surface_height(x, z, self.seed);
        if !self.store.is_resident(Self::to_chunk(IVec3 { x: village.0, y: ground(village.0, village.1), z: village.1 })) {
            return;
        }
        let mut doors = worldgen::worldgen_village_doors(village.0, village.1, self.seed);
        // From the nearest doors, and first from those the player can see from here.
        let away = |&(x, z): &(i32, i32)| {
            let dx = Self::wrap_signed_block(x - Self::ifloor(self.pos.x));
            let dz = Self::wrap_signed_block(z - Self::ifloor(self.pos.z));
            let ahead = dx as f32 * self.yaw.sin() + dz as f32 * self.yaw.cos();
            (ahead < 0.7 * (dx as f32).hypot(dz as f32), dx * dx + dz * dz)
        };
        doors.sort_by_key(away);
        let y = ground(village.0, village.1);
        for _ in 0..8 {
            let here = |c: &Creature| c.model == 20 && (c.home_x, c.home_z) == village;
            let missing = Self::VILLAGE_VILLAGERS - self.creatures.iter().filter(|c| here(c)).count() as i32;
            if missing <= 0 || self.spawn_villager_at(village.0, y, village.1, missing) == 0 {
                break;
            }
        }
        let mut doors = doors.into_iter();
        for i in 0..self.creatures.len() {
            let c = &self.creatures[i];
            if c.model != 20 || (c.home_x, c.home_z) != village {
                continue;
            }
            let scale = c.scale;
            self.creatures[i].cheer = CHEER_SECONDS;
            let door = doors.by_ref().find_map(|(x, z)| {
                let feet = self.floor_below(x, worldgen::worldgen_surface_height(x, z, self.seed) + 4, z);
                let at = V3::new(x as f32 + 0.5, feet as f32, z as f32 + 0.5);
                (feet != NO_FLOOR && !self.creature_body_blocked(at.x, feet, at.z, scale)).then_some(at)
            });
            if let Some(at) = door {
                self.creatures[i].pos = at;
            }
        }
    }

    /// In a world that begins grey nobody is out in a grey village.
    pub(super) fn all_inside(&self, village: (i32, i32)) -> bool {
        self.first_village.is_some() && !self.is_awake(village)
    }

    // ---- fair for young players ---------------------------------------------

    /// Land has the opening of a cave every few steps, also between the houses of a village.
    /// In the first one nobody falls into a hole they can't climb out of: it is filled in, as
    /// if somebody had done that by hand.
    pub(super) fn fill_holes(&mut self) {
        let Some((ax, az)) = self.first_village else { return };
        const R: i32 = 50; // the houses, the start place and all between them
        for (dx, dz) in (-R..=R).flat_map(|dz| (-R..=R).map(move |dx| (dx, dz))) {
            let (x, z) = (Self::wrap_block(ax + dx), Self::wrap_block(az + dz));
            let depth = worldgen::worldgen_cave_entrance_depth(x, z, self.seed);
            if depth == 0 {
                continue;
            }
            let top = worldgen::worldgen_surface_height(x, z, self.seed);
            for y in top - depth + 1..=top {
                let at = IVec3 { x, y, z };
                if self.block_anywhere(at) == AIR {
                    self.set_block_remote(at, if y == top { GRASS } else if y > top - 4 { DIRT } else { STONE }, true);
                }
            }
        }
    }

    /// Standing on the ground there, or a few steps away if a tree or a rock is in that spot.
    /// The ground is where it will be once `fill_holes` is done, so a guest finds the same.
    pub(super) fn open_ground(&self, x: i32, z: i32) -> V3 {
        const R: i32 = 6;
        let mut spots: Vec<(i32, i32)> = (-R..=R).flat_map(|dz| (-R..=R).map(move |dx| (dx, dz))).collect();
        spots.sort_by_key(|(dx, dz)| dx * dx + dz * dz);
        let ground = |(dx, dz): (i32, i32)| worldgen::worldgen_surface_height(Self::wrap_block(x + dx), Self::wrap_block(z + dz), self.seed);
        let level = ground((0, 0));
        let blocked = |dx: i32, y: i32, dz: i32| {
            Self::in_the_way(self.block_anywhere(IVec3 { x: Self::wrap_block(x + dx), y, z: Self::wrap_block(z + dz) }))
        };
        // Room to stand, and to step off to any side.
        let open = |&(dx, dz): &(i32, i32)| {
            let top = ground((dx, dz));
            (top - level).abs() <= 1
                && !(1..=3).any(|up| blocked(dx, top + up, dz))
                && !(-1..=1).any(|a| (-1..=1).any(|b| (2..=3).any(|up| blocked(dx + a, top + up, dz + b))))
        };
        let (dx, dz) = spots.into_iter().find(|s| open(s)).unwrap_or((0, 0));
        V3::new(Self::wrap_block(x + dx) as f32 + 0.5, ground((dx, dz)) as f32 + 3.2, Self::wrap_block(z + dz) as f32 + 0.5)
    }

    fn within(middle: (i32, i32), p: V3, blocks: i32) -> bool {
        let far = |a: i32, v: f32| Self::wrap_signed_f(v - a as f32 - 0.5).abs() > blocks as f32;
        !far(middle.0, p.x) && !far(middle.1, p.z)
    }

    // ---- where the torches are, in saves and on the network ------------------------

    /// How many, and each as its distance to the middle of the village.
    pub(super) fn pack_torches(village: (i32, i32), torches: &[(i32, i32)]) -> Vec<u8> {
        let mut out = vec![torches.len() as u8];
        for &(x, z) in torches {
            out.push(Self::wrap_signed_block(x - village.0) as i8 as u8);
            out.push(Self::wrap_signed_block(z - village.1) as i8 as u8);
        }
        out
    }

    pub(super) fn read_torches(r: &mut persistence::ByteReader) -> Option<Vec<(i8, i8)>> {
        let n = r.u8()?;
        (0..n).map(|_| Some((r.u8()? as i8, r.u8()? as i8))).collect()
    }

    /// Back to where they are in the world. More than eight, or so far away, there never are.
    pub(super) fn torches_around(village: (i32, i32), torches: &[(i8, i8)]) -> Vec<(i32, i32)> {
        torches
            .iter()
            .map(|&(dx, dz)| (i32::from(dx), i32::from(dz)))
            .filter(|(dx, dz)| dx.abs().max(dz.abs()) <= TORCH_REACH)
            .take(usize::from(Self::VILLAGE_WARD_LIGHTS))
            .map(|(dx, dz)| (Self::wrap_block(village.0 + dx), Self::wrap_block(village.1 + dz)))
            .collect()
    }

    // ---- for tests ---------------------------------------------------------------

    pub fn debug_first_village(&self) -> Option<(i32, i32)> {
        self.first_village
    }
    pub fn debug_colour_at(&self, x: f32, z: f32) -> f32 {
        self.colour_at(x, z)
    }
    pub fn debug_torches(&self, village: (i32, i32)) -> Vec<(i32, i32)> {
        self.villages.get(&village).map(|v| v.torches.clone()).unwrap_or_default()
    }
    /// Is a wave of colour on its way?
    pub fn debug_waking(&self) -> bool {
        !self.waves.is_empty()
    }
}
