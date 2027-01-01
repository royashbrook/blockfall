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
/// (the number safe.near), a few steps from something woken on the way (safe.things), and no boss
/// wanders as close as boss.far.
/// A patch ends at torch.color and spreads at torch.speed. This wide is its edge.
const PATCH_EDGE: f32 = 2.5;
/// This close to its middle the player has come to a village.
const NEAR_R: i32 = 56;
/// By then the wave is over all of the village's land: 3 regions square.
const WAVE_END: f32 = 420.0;
const WAVE_EDGE: f32 = 6.0;
/// Whoever is farther from a village than this does not see its wave.
const WAVE_SEEN: i32 = 256;
/// How high the sparks rise, and from how close the screen says how to put a torch there. From
/// how far that works is the number sparks.reach.
const SPARKS_HIGH: f32 = 5.0;
const SPARKS_NEAR: f32 = 32.0;
/// Until the first village is awake the sun stops here, in the afternoon.
const LATEST_PHASE: f32 = 0.40;
/// The arc of the quests that only a world that begins grey has.
pub(super) const WAKE_ARC: &str = "wake";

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
    pub(super) fn ward_covers(village: (i32, i32), region: RegionKey) -> bool {
        let count = WRAP_CHUNKS / KREGION_CHUNKS;
        let home = Self::region_key(Self::to_chunk(IVec3 { x: village.0, y: 0, z: village.1 }));
        let near = |a: i32, b: i32| (a - b + 1).rem_euclid(count) <= 2;
        near(region.x, home.x) && near(region.z, home.z)
    }

    /// The colour of a place: hardly any where all is grey, 1 where it is all there.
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
        let end = self.numbers.torch_colour;
        self.patches.retain(|c| {
            let there = villages.get(&c.village).is_some_and(|v| v.torches.contains(&(c.x, c.z)));
            let awake = villages.get(&c.village).is_some_and(|v| v.lights >= Self::VILLAGE_WARD_LIGHTS);
            there && (!awake || waves.iter().any(|w| w.village == c.village))
        });
        for (&village, v) in self.villages.iter().filter(|(_, v)| v.lights < Self::VILLAGE_WARD_LIGHTS) {
            for &(x, z) in &v.torches {
                if !self.patches.iter().any(|c| c.village == village && (c.x, c.z) == (x, z)) {
                    self.patches.push(Circle { village, x, z, r: if spreading { 0.0 } else { end } });
                }
            }
        }
    }

    pub(super) fn spread_colour(&mut self, dt: f32) {
        self.sparkle = (self.sparkle + dt) % 3600.0;
        for c in &mut self.patches {
            c.r = (c.r + self.numbers.torch_speed * dt).min(self.numbers.torch_colour);
        }
        for w in &mut self.waves {
            // Slow enough at first to see it take the houses around you, then faster and faster.
            w.r += (7.0 + w.r * self.numbers.wave_speed) * dt;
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
        self.waves.push(Circle { village, x: from.0, z: from.1, r: self.numbers.torch_colour });
        let y = worldgen::worldgen_surface_height(from.0, from.1, self.seed) + 1;
        self.fx(21, IVec3 { x: from.0, y, z: from.1 }, 0);
        let safe = self.numbers.safe_near;
        self.creatures.retain(|c| !c.hostile || !Self::within(village, c.pos, safe));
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
            let missing = self.numbers.village_people - self.creatures.iter().filter(|c| here(c)).count() as i32;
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
            self.creatures[i].cheer = self.numbers.cheer_time;
            // Whoever finds no door stays where they are, but on the ground.
            let door = doors.by_ref().find_map(|(x, z)| self.ground_to_stand_on(x, z, scale));
            let now = self.creatures[i].pos;
            if let Some(at) = door.or_else(|| self.ground_to_stand_on(Self::ifloor(now.x), Self::ifloor(now.z), scale)) {
                self.creatures[i].pos = at;
            }
        }
    }

    /// The nearest place for a villager on the land itself or one step above it, like a path or a
    /// doorstep, and never on a roof, whatever reaches over it.
    fn ground_to_stand_on(&self, x: i32, z: i32, scale: f32) -> Option<V3> {
        const R: i32 = 7;
        let mut spots: Vec<(i32, i32)> = (-R..=R).flat_map(|dz| (-R..=R).map(move |dx| (dx, dz))).collect();
        spots.sort_by_key(|(dx, dz)| dx * dx + dz * dz);
        spots.into_iter().find_map(|(dx, dz)| {
            let (x, z) = (Self::wrap_block(x + dx), Self::wrap_block(z + dz));
            let land = worldgen::worldgen_surface_height(x, z, self.seed);
            let at = |y: i32| self.block_at(IVec3 { x, y, z });
            let feet = [land + 1, land + 2, land].into_iter().find(|&feet| {
                let dry = at(feet - 1) != WATER && at(feet) != WATER;
                let room = !self.collide_solid(x, feet, z) && !self.collide_solid(x, feet + 1, z);
                dry && room && self.collide_solid(x, feet - 1, z) && !self.creature_body_blocked(x as f32 + 0.5, feet, z as f32 + 0.5, scale)
            })?;
            Some(V3::new(x as f32 + 0.5, feet as f32, z as f32 + 0.5))
        })
    }

    /// In a world that begins grey nobody is out in a grey village.
    pub(super) fn all_inside(&self, village: (i32, i32)) -> bool {
        self.first_village.is_some() && !self.is_awake(village)
    }

    // ---- fair for young players ---------------------------------------------

    /// Standing on the ground there, or a few steps away if a tree or a rock is in that spot or
    /// right in front of it.
    pub(super) fn open_ground(&self, x: i32, z: i32, yaw: f32) -> V3 {
        const R: i32 = 6;
        let mut spots: Vec<(i32, i32)> = (-R..=R).flat_map(|dz| (-R..=R).map(move |dx| (dx, dz))).collect();
        spots.sort_by_key(|(dx, dz)| dx * dx + dz * dz);
        let ground = |(dx, dz): (i32, i32)| worldgen::worldgen_surface_height(Self::wrap_block(x + dx), Self::wrap_block(z + dz), self.seed);
        let level = ground((0, 0));
        // Hardly any land is there yet. Each chunk that is needed is made once.
        let made = std::cell::RefCell::new(HashMap::new());
        let blocked = |dx: i32, y: i32, dz: i32| {
            Self::in_the_way(self.block_made_once(&made, IVec3 { x: Self::wrap_block(x + dx), y, z: Self::wrap_block(z + dz) }))
        };
        // Nothing lies across the view, like a trunk.
        let clear_ahead = |dx: i32, dz: i32| {
            (2..=8).all(|step| {
                let far = step as f32 * 0.5;
                [-0.45f32, -0.2, 0.0, 0.2, 0.45].iter().all(|turn| {
                    let (a, b) = (dx + ((yaw + turn).sin() * far).round() as i32, dz + ((yaw + turn).cos() * far).round() as i32);
                    let top = ground((a, b));
                    !(1..=3).any(|up| blocked(a, top + up, b))
                })
            })
        };
        // Room to stand, and to step off to any side.
        let open = |&(dx, dz): &(i32, i32)| {
            let top = ground((dx, dz));
            (top - level).abs() <= 1
                && !(1..=3).any(|up| blocked(dx, top + up, dz))
                && !(-1..=1).any(|a| (-1..=1).any(|b| (2..=3).any(|up| blocked(dx + a, top + up, dz + b))))
        };
        let best = spots.iter().find(|s| open(s) && clear_ahead(s.0, s.1)).or_else(|| spots.iter().find(|s| open(s)));
        let (dx, dz) = best.copied().unwrap_or((0, 0));
        V3::new(Self::wrap_block(x + dx) as f32 + 0.5, ground((dx, dz)) as f32 + 3.2, Self::wrap_block(z + dz) as f32 + 0.5)
    }

    fn within(middle: (i32, i32), p: V3, blocks: i32) -> bool {
        let far = |a: i32, v: f32| Self::wrap_signed_f(v - a as f32 - 0.5).abs() > blocks as f32;
        !far(middle.0, p.x) && !far(middle.1, p.z)
    }

    fn near_a_safe_place(&self, p: V3, blocks: i32) -> bool {
        let home = (Self::ifloor(self.spawn.x), Self::ifloor(self.spawn.z));
        // Around something woken on the way it is safe for a few steps.
        Self::within(home, p, blocks)
            || self.woken_things().any(|at| Self::within(at, p, blocks.min(self.numbers.safe_things)))
            || self.villages.iter().any(|(&at, v)| v.lights >= Self::VILLAGE_WARD_LIGHTS && Self::within(at, p, blocks))
    }

    /// At home and in an awake village nothing hostile appears, and nothing comes in.
    pub(super) fn is_safe(&self, x: i32, z: i32) -> bool {
        self.near_a_safe_place(V3::new(x as f32 + 0.5, 0.0, z as f32 + 0.5), self.numbers.safe_near)
    }

    pub(super) fn boss_may_come(&self) -> bool {
        !self.near_a_safe_place(self.pos, self.numbers.boss_far)
    }

    /// It does until the first village is awake, while that is the quest.
    pub(super) fn sun_is_waiting(&self) -> bool {
        self.numbers.sun_waits != 0 && self.first_village.is_some_and(|at| !self.is_awake(at)) && self.active_quest == self.first_quest()
    }

    /// No night before the first village is awake: the sun waits.
    pub(super) fn hold_the_sun(&mut self) {
        if self.sun_is_waiting() && self.time_mode == 0 {
            self.world_clock = self.world_clock.min(Self::clock_for_phase(LATEST_PHASE));
        }
    }

    // ---- on the way to the next village ---------------------------------------------

    /// This world began at that village, or at none. What follows from that is worked out once.
    pub(super) fn begin_at(&mut self, village: Option<(i32, i32)>) {
        self.first_village = village;
        self.trail = Default::default();
        self.next_village = None;
        if let Some(at) = village {
            let next = self.find_the_next_village(at);
            self.next_village = Some(next);
            self.trail = std::sync::Arc::new(next.map_or(Default::default(), |to| worldgen::Trail::new(at, to, self.seed)));
        }
    }

    fn find_the_next_village(&self, first: (i32, i32)) -> Option<(i32, i32)> {
        let skip = |at| at == first || self.is_awake(at);
        let look = |far| worldgen::worldgen_village_near(first.0, first.1, far, self.seed, skip);
        [1000, 2000, 4000].into_iter().find_map(look)
    }

    /// What was woken on the way is kept like a village with one torch, so it is saved, seen by
    /// everyone and has its patch of colour like one.
    pub(super) fn is_a_thing(at: (i32, i32), v: &VillageState) -> bool {
        v.lights == 1 && v.torches == [at]
    }

    /// The things on the way, for what happens in every frame. It can take seconds to find them,
    /// so until a worker has done that it is None and the picture goes on.
    pub(super) fn the_way(&self) -> Option<&[worldgen::TrailStop]> {
        if self.sync_stream {
            return Some(self.trail.stops());
        }
        let known = self.trail.stops_if_known();
        if let (None, Some(pool)) = (known, self.pool.as_ref()) {
            if !self.trail.asked.swap(true, std::sync::atomic::Ordering::Relaxed) {
                let trail = self.trail.clone();
                pool.submit(move || {
                    trail.stops();
                });
            }
        }
        known
    }

    fn woken_things(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.villages.iter().filter(|(&at, v)| Self::is_a_thing(at, v)).map(|(&at, _)| at)
    }

    /// Whoever dies on the way to the next village starts again at the last thing they woke, if
    /// that is nearer than home and there is room.
    pub(super) fn start_again_on_the_way(&self) -> Option<V3> {
        let away = |x: f32, z: f32| Self::wrap_signed_f(x - self.pos.x).hypot(Self::wrap_signed_f(z - self.pos.z));
        let things = self.woken_things().filter(|_| self.village_to_wake().is_some());
        let (far, at) = things.map(|at| (away(at.0 as f32, at.1 as f32), at)).min_by(|a, b| a.0.total_cmp(&b.0))?;
        let stop = self.trail.stops().iter().find(|s| s.at == at && far < away(self.spawn.x, self.spawn.z))?;
        self.open_ground_near(at, stop.ground)
    }

    /// A few steps beside the torch there, on firm, dry ground with room to stand. None when the
    /// player has built it all over, dug it away or put it under water.
    fn open_ground_near(&self, at: (i32, i32), ground: i32) -> Option<V3> {
        const R: i32 = 6;
        let made = std::cell::RefCell::new(HashMap::new());
        let block = |dx: i32, y: i32, dz: i32| self.block_made_once(&made, IVec3 { x: Self::wrap_block(at.0 + dx), y: ground + y, z: Self::wrap_block(at.1 + dz) });
        let mut steps: Vec<(i32, i32)> = (-R..=R).flat_map(|dz| (-R..=R).map(move |dx| (dx, dz))).filter(|(dx, dz)| dx.abs().max(dz.abs()) >= 2).collect();
        steps.sort_by_key(|(dx, dz)| dx * dx + dz * dz);
        let (dx, dz) = steps.into_iter().find(|&(dx, dz)| {
            let free = |b: BlockId| b != WATER && !Self::in_the_way(b);
            Self::in_the_way(block(dx, 0, dz)) && (1..=3).all(|y| free(block(dx, y, dz)))
        })?;
        Some(V3::new(Self::wrap_block(at.0 + dx) as f32 + 0.5, ground as f32 + 3.2, Self::wrap_block(at.1 + dz) as f32 + 0.5))
    }

    /// A block, loaded or not. Each chunk that is not there is made once for as long as `made`
    /// lives.
    fn block_made_once(&self, made: &std::cell::RefCell<HashMap<ChunkCoord, Option<PaletteChunk>>>, at: IVec3) -> BlockId {
        let cc = Self::to_chunk(at);
        if self.store.is_resident(cc) {
            return self.block_at(at);
        }
        let mut made = made.borrow_mut();
        let chunk = made.entry(cc).or_insert_with(|| self.gen_chunk(cc));
        let [x, y, z] = [at.x, at.y, at.z].map(|v| Self::mod16(v) as usize);
        chunk.as_ref().map_or(AIR, |ch| ch.get(x, y, z))
    }

    fn still_sleeps(&self, stop: &worldgen::TrailStop) -> bool {
        self.villages.get(&stop.at).is_none_or(|v| v.lights == 0)
    }

    /// What a torch at this place wakes on the way.
    pub(super) fn sleeping_thing(&self, place: IVec3) -> Option<&worldgen::TrailStop> {
        // Nothing stands near the village a world begins at, so a torch there never waits.
        if !self.trail.reaches(Self::to_chunk(place)) {
            return None;
        }
        let near = |a: i32, b: i32| Self::wrap_signed_block(a - b).abs() <= 8;
        self.trail.stops().iter().find(|stop| near(stop.at.0, place.x) && near(stop.at.1, place.z) && self.still_sleeps(stop))
    }

    pub(super) fn wake_a_thing(&mut self, place: IVec3) -> Option<&'static str> {
        let stop = *self.sleeping_thing(place)?;
        let woken = self.villages.entry(stop.at).or_default();
        (woken.lights, woken.torches) = (1, vec![stop.at]);
        self.add_patches(true);
        for ((x, y, z), awake, asleep) in stop.blocks(self.seed) {
            // What somebody built there meanwhile stays.
            let at = IVec3 { x, y, z };
            if self.block_anywhere(at) == asleep {
                self.set_block_internal(at, awake);
            }
        }
        self.fx(22, place, 9);
        Some(match stop.thing {
            worldgen::TrailThing::Lamp => "The lamp has its color back! You keep your torch.",
            worldgen::TrailThing::Well => "The well has its color back! You keep your torch.",
            worldgen::TrailThing::Tree => "The tree has its color back! You keep your torch.",
            worldgen::TrailThing::Bridge => "The bridge has its color back! You keep your torch.",
        })
    }

    /// The next thing to wake on the way, never one that lies behind the player.
    fn next_thing(&self) -> Option<&worldgen::TrailStop> {
        let (from, to) = (self.first_village?, self.village_to_wake()?);
        if to == from {
            return None;
        }
        let away = |v: f32, a: i32| Self::wrap_signed_f(v - a as f32);
        let way = (away(to.0 as f32, from.0), away(to.1 as f32, from.1));
        let along = |x: f32, z: f32| (away(x, from.0) * way.0 + away(z, from.1) * way.1) / way.0.hypot(way.1);
        let here = along(self.pos.x, self.pos.z);
        // Beside the way, or on the way to another village than the first one after home, it
        // still is no detour as long as it lies ahead.
        self.the_way()?.iter().find(|stop| {
            let there = along(stop.at.0 as f32, stop.at.1 as f32);
            self.still_sleeps(stop) && there > here - 40.0 && there < way.0.hypot(way.1)
        })
    }

    // ---- what to do next -----------------------------------------------------

    /// The village the player is to wake now, while that is what the quest asks.
    pub(super) fn village_to_wake(&self) -> Option<(i32, i32)> {
        let quest = self.extra?.quests().get(self.active_quest).filter(|q| q.arc == WAKE_ARC && !self.all_quests_done)?;
        if quest.objectives.len() == 1 {
            return self.first_village;
        }
        self.next_village.flatten()
    }

    /// The quests of the first village and the next one follow the villages, so they are right
    /// for everyone in the world, whoever placed the torches.
    pub(super) fn follow_villages(&mut self) {
        let Some(first) = self.first_village else { return };
        // Not in the middle of a wave: looking far takes longer than a frame.
        if self.next_village.flatten().is_none_or(|at| self.is_awake(at)) && self.next_village != Some(None) && self.waves.is_empty() {
            self.next_village = Some(self.find_the_next_village(first));
        }
        let Some(quest) = self.extra.and_then(|x| x.quests().get(self.active_quest)) else { return };
        if quest.arc != WAKE_ARC || self.all_quests_done || self.obj_progress.len() != quest.objectives.len() {
            return;
        }
        let finding = quest.objectives.len() > 1;
        // Any other village will do. It may be the one that was just taken off the list.
        let other = self.villages.keys().any(|&at| at != first && self.is_awake(at));
        let done = if finding { other || self.next_village == Some(None) } else { self.is_awake(first) };
        if done {
            self.obj_progress = quest.objectives.iter().map(|o| o.count).collect();
            self.quest_is_done();
            return;
        }
        let Some(at) = self.village_to_wake() else { return };
        let lights = self.villages.get(&at).map_or(0, |v| u32::from(v.lights));
        *self.obj_progress.last_mut().unwrap() = lights;
        if finding && (lights > 0 || Self::within(at, self.pos, NEAR_R)) {
            self.obj_progress[0] = 1;
        }
    }

    /// A guest who comes, or comes back, to a world where villages are awake already: that was
    /// done before, so there is no reward for it now.
    pub(super) fn skip_what_is_done(&mut self) {
        let Some(first) = self.first_village else { return };
        let other = self.villages.keys().any(|&at| at != first && self.is_awake(at));
        for awake in [self.is_awake(first), other] {
            let waking = self.extra.and_then(|x| x.quests().get(self.active_quest)).is_some_and(|q| q.arc == WAKE_ARC);
            if !awake || !waking {
                return;
            }
            self.next_quest();
        }
    }

    /// Eight good places for the torches, all around the village, where a player can walk.
    fn torch_places(&self, village: (i32, i32)) -> Vec<IVec3> {
        let start = self.spawn;
        let toward = Self::wrap_signed_f(start.z - village.1 as f32).atan2(Self::wrap_signed_f(start.x - village.0 as f32));
        let toward = if Some(village) == self.first_village { toward } else { 0.0 };
        let mut places: Vec<IVec3> = Vec::new();
        for i in 0..8 {
            let angle = toward + i as f32 * std::f32::consts::TAU / 8.0;
            let rings: [i32; 6] = if i % 2 == 0 { [22, 24, 19, 26, 16, 13] } else { [13, 15, 11, 17, 19, 22] };
            let found = rings.iter().find_map(|&r| {
                let x = Self::wrap_block(village.0 + (angle.cos() * r as f32).round() as i32);
                let z = Self::wrap_block(village.1 + (angle.sin() * r as f32).round() as i32);
                let y = worldgen::worldgen_surface_height(x, z, self.seed) + 1;
                // Open to the sky, so not in a house, and with room to stand all around.
                let open = |dx: i32, dz: i32| {
                    let free = |b| b == AIR || Self::is_plant(b);
                    (y..y + 6).all(|y| free(self.block_at(IVec3 { x: x + dx, y, z: z + dz })))
                };
                let ground = Self::solid_block(self.block_at(IVec3 { x, y: y - 1, z }));
                (ground && open(0, 0) && open(1, 0) && open(-1, 0) && open(0, 1) && open(0, -1)).then_some(IVec3 { x, y, z })
            });
            places.extend(found);
        }
        places
    }

    /// Where the gold sparks are: the nearest good place that has no torch near it yet. It
    /// stays there until a torch stands there, however the player walks.
    pub(super) fn aim_sparks(&mut self) {
        if let Some(stop) = self.next_thing() {
            self.sparks_at = Some(IVec3 { x: stop.at.0, y: stop.ground + 1, z: stop.at.1 });
            return;
        }
        let Some(village) = self.village_to_wake().filter(|&at| Self::within(at, self.pos, NEAR_R + 24)) else {
            self.sparks_at = None;
            return;
        };
        let lit = |w: &World, p: IVec3| {
            let torches = w.villages.get(&village).map(|v| v.torches.as_slice()).unwrap_or_default();
            torches.iter().any(|&(x, z)| Self::wrap_signed_block(x - p.x).pow(2) + Self::wrap_signed_block(z - p.z).pow(2) < 49)
        };
        if self.sparks_at.is_some_and(|p| !lit(self, p) && Self::within(village, V3::new(p.x as f32, 0.0, p.z as f32), NEAR_R)) {
            return;
        }
        let ground = worldgen::worldgen_surface_height(village.0, village.1, self.seed);
        if !self.store.is_resident(Self::to_chunk(IVec3 { x: village.0, y: ground, z: village.1 })) {
            return;
        }
        let places = self.torch_places(village);
        let away = |p: &IVec3| {
            Self::wrap_signed_f(p.x as f32 + 0.5 - self.pos.x).hypot(Self::wrap_signed_f(p.z as f32 + 0.5 - self.pos.z))
        };
        let next = |free: bool| places.iter().filter(|&&p| !free || !lit(self, p)).min_by(|a, b| away(a).total_cmp(&away(b))).copied();
        self.sparks_at = next(true).or_else(|| next(false));
    }

    /// From far away the sparks are bigger, so they show where to go from one thing to the next.
    fn sparks_size(away: f32) -> f32 {
        (away / 30.0).clamp(1.0, 5.0)
    }

    /// Where a torch goes that is aimed at the sparks themselves, however high: to the ground
    /// below them. Not through a wall or a hill.
    pub(super) fn sparks_in_view(&self) -> Option<IVec3> {
        let p = self.sparks_at?;
        let there = self.block_at(p);
        if there != AIR && !Self::is_plant(there) {
            return None;
        }
        let d = self.interaction_dir();
        let (x, z) = (Self::wrap_signed_f(p.x as f32 + 0.5 - self.pos.x), Self::wrap_signed_f(p.z as f32 + 0.5 - self.pos.z));
        // Where the view comes closest to them.
        let t = (x * d.x + z * d.z) / (d.x * d.x + d.z * d.z).max(1e-6);
        let up = self.pos.y + d.y * t - p.y as f32;
        let beside = (d.x * t - x).hypot(d.z * t - z);
        if !(0.0..=self.numbers.sparks_reach).contains(&t) || beside > 1.0 + t * 0.03 || !(-0.5..=SPARKS_HIGH * Self::sparks_size(t) + 1.0).contains(&up) {
            return None;
        }
        let wall = |c: IVec3| {
            let to = |a: i32, b: f32| Self::wrap_signed_f(a as f32 + 0.5 - b);
            to(c.x, self.pos.x) * d.x + (c.y as f32 + 0.5 - self.pos.y) * d.y + to(c.z, self.pos.z) * d.z
        };
        (!self.has_target || wall(self.target) > t - 1.5).then_some(p)
    }

    /// What to say instead when a torch that a sleeping village still needs is about to go where
    /// it does not help. Nobody runs out of torches that way. Whoever has more than that can put
    /// them anywhere, and so can everyone once the villages are awake.
    pub(super) fn keep_this_torch(&self, place: IVec3) -> Option<&'static str> {
        let village = self.village_to_wake().filter(|_| self.mode == bf_game_mode::BF_MODE_SURVIVAL)?;
        if self.torch_helps(place) {
            return None;
        }
        let lights = self.villages.get(&village).map_or(0, |v| v.lights);
        let needed = i32::from(Self::VILLAGE_WARD_LIGHTS.saturating_sub(lights));
        let have = self.inv.as_ref().map_or(0, |inv| i32::from(inv.count_item(self.item_id_by_name("torch"))));
        (have <= needed).then_some(if self.sparks_at.is_some() {
            "Not there! Put your torch where the gold sparks fly."
        } else {
            "Keep your torches for the next village!"
        })
    }

    /// Does a torch at this place bring back colour?
    fn torch_helps(&self, place: IVec3) -> bool {
        if self.sleeping_thing(place).is_some() {
            return true;
        }
        let near = worldgen::worldgen_settlement_near(place.x, place.z, TORCH_REACH, self.seed);
        near.is_some_and(|(_, ax, az)| !self.is_awake((Self::wrap_block(ax), Self::wrap_block(az))))
    }

    /// A torch does not go into the player. Whoever stands in the sparks puts it beside them.
    pub(super) fn beside_the_player(&self, place: IVec3) -> Option<IVec3> {
        let d = self.interaction_dir();
        let mut around = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)];
        let ahead = |&(x, z): &(i32, i32)| -(x as f32 * d.x + z as f32 * d.z) / (x as f32).hypot(z as f32);
        around.sort_by(|a, b| ahead(a).total_cmp(&ahead(b)));
        around.into_iter().flat_map(|(x, z)| [0, 1, -1].map(|y| Self::canon_block(IVec3 { x: place.x + x, y: place.y + y, z: place.z + z }))).find(|&p| {
            let here = self.block_at(p);
            (here == AIR || Self::is_plant(here)) && Self::solid_block(self.block_at(IVec3 { y: p.y - 1, ..p })) && !self.voxel_in_player_box(p)
        })
    }

    /// 0: the quest is another one. 2: the next torch goes to sparks close by. 3: they are
    /// still a walk away.
    pub(crate) fn wake_step(&self) -> u8 {
        let near = |p: IVec3| {
            Self::wrap_signed_f(p.x as f32 - self.pos.x).hypot(Self::wrap_signed_f(p.z as f32 - self.pos.z)) < SPARKS_NEAR
        };
        match self.village_to_wake() {
            None => 0,
            Some(_) if self.sparks_at.is_some_and(near) => 2,
            Some(_) => 3,
        }
    }

    /// The gold marker: at the sparks, or from far away at the village, loaded or not.
    pub(super) fn fill_wake_target(&self, out: &mut bf_quest_target) -> bool {
        let Some(village) = self.village_to_wake() else { return false };
        let (at, label) = match self.sparks_at {
            Some(p) => {
                let thing = self.next_thing().filter(|_| self.wake_step() == 3).map(|stop| match stop.thing {
                    worldgen::TrailThing::Lamp => "Lamp",
                    worldgen::TrailThing::Well => "Well",
                    worldgen::TrailThing::Tree => "Tree",
                    worldgen::TrailThing::Bridge => "Bridge",
                });
                (V3::new(p.x as f32 + 0.5, p.y as f32, p.z as f32 + 0.5), thing.unwrap_or("Torch"))
            }
            None => {
                let y = worldgen::worldgen_surface_height(village.0, village.1, self.seed) + 4;
                (V3::new(village.0 as f32 + 0.5, y as f32, village.1 as f32 + 0.5), "Village")
            }
        };
        let d = V3::new(Self::wrap_signed_f(at.x - self.pos.x), at.y - self.pos.y, Self::wrap_signed_f(at.z - self.pos.z));
        out.active = 1;
        out.position = bf_vec3 { x: self.pos.x + d.x, y: at.y, z: self.pos.z + d.z };
        out.distance = dot(d, d).sqrt();
        Self::cstr_copy(&mut out.label, label);
        true
    }

    // ---- sparks: what shows in the world itself ---------------------------------

    /// Glowing bits, drawn like the pieces of a broken block: rising from the place for the
    /// next torch, floating ahead on the way to a far village, and dancing along the wave.
    pub(super) fn push_sparks(&mut self) {
        let cam = self.pos;
        // Not the world's clock: that one waits for the first village.
        let t = self.sparkle;
        let gold = V3::new(1.0, 0.78, 0.22);
        let mut bits: Vec<(V3, V3, f32)> = Vec::new();
        if let Some(p) = self.sparks_at {
            let away = Self::wrap_signed_f(p.x as f32 - cam.x).hypot(Self::wrap_signed_f(p.z as f32 - cam.z));
            let size = Self::sparks_size(away);
            for i in 0..14 {
                let up = (t * 0.45 + i as f32 / 14.0).fract();
                let turn = i as f32 * 2.4 + t * 1.6;
                let wide = 0.45 * size * (1.0 - up * 0.6);
                let at = V3::new(p.x as f32 + 0.5 + turn.cos() * wide, p.y as f32 + up * SPARKS_HIGH * size, p.z as f32 + 0.5 + turn.sin() * wide);
                bits.push((at, gold, 0.17 * size * (1.0 - up * 0.7)));
            }
        }
        if let Some(v) = self.village_to_wake().filter(|_| self.wake_step() == 3) {
            let v = self.sparks_at.map_or(v, |p| (p.x, p.z));
            let (dx, dz) = (Self::wrap_signed_f(v.0 as f32 - cam.x), Self::wrap_signed_f(v.1 as f32 - cam.z));
            let far = dx.hypot(dz).max(0.01);
            for i in 0..5 {
                let ahead = 4.0 + i as f32 * 1.6 + (t * 1.2).fract() * 1.6;
                let at = V3::new(cam.x + dx / far * ahead, cam.y - 0.5 + (t * 2.0 + i as f32).sin() * 0.15, cam.z + dz / far * ahead);
                bits.push((at, gold, 0.11));
            }
        }
        for c in self.patches.iter().filter(|c| c.r < self.numbers.torch_colour).chain(&self.waves).filter(|c| c.r < 90.0) {
            // As dense near the player on a wide ring as on a small one.
            let to_player = Self::wrap_signed_f(cam.z - c.z as f32).atan2(Self::wrap_signed_f(cam.x - c.x as f32));
            let span = std::f32::consts::PI.min(30.0 / c.r.max(1.0));
            for i in 0..26 {
                let a = to_player + (i as f32 / 25.0 * 2.0 - 1.0) * span;
                let (x, z) = (c.x as f32 + 0.5 + a.cos() * c.r, c.z as f32 + 0.5 + a.sin() * c.r);
                let ground = self.floor_below(Self::ifloor(x), Self::ifloor(cam.y) + 8, Self::ifloor(z));
                if ground == NO_FLOOR {
                    continue;
                }
                let hop = ((i * 7 % 13) as f32 / 13.0 + t * 1.3).fract();
                bits.push((V3::new(x, ground as f32 + 0.2 + hop * 2.6, z), Self::hue_rgb(i as f32 / 26.0), 0.20 * (1.0 - hop * 0.6)));
            }
        }
        for (i, (p, colour, scale)) in bits.into_iter().enumerate() {
            self.entities.push(bf_entity_draw {
                position: bf_vec3 { x: cam.x + Self::wrap_signed_f(p.x - cam.x), y: p.y, z: cam.z + Self::wrap_signed_f(p.z - cam.z) },
                yaw: t * 2.0 + i as f32,
                color: bf_vec3 { x: colour.x, y: colour.y, z: colour.z },
                scale,
                kind: 22,
                sat: -1.0, // it glows
                _pad: 0,
            });
            self.entity_role_actions.push(bf_entity_role_action::default());
            self.entity_appearances.push(bf_player_appearance::default());
        }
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
    /// Has anybody worked out the way to the next village yet?
    pub fn debug_way_known(&self) -> bool {
        self.trail.stops_if_known().is_some()
    }
    pub fn debug_trail(&self) -> Vec<worldgen::TrailStop> {
        self.trail.stops().to_vec()
    }
    pub fn debug_colour_at(&self, x: f32, z: f32) -> f32 {
        self.colour_at(x, z)
    }
    pub fn debug_torches(&self, village: (i32, i32)) -> Vec<(i32, i32)> {
        self.villages.get(&village).map(|v| v.torches.clone()).unwrap_or_default()
    }
    pub fn debug_is_safe(&self, x: i32, z: i32) -> bool {
        self.is_safe(x, z)
    }
    /// Where a creature is, if it is a hostile one.
    pub fn debug_hostile_at(&self, i: i32) -> Option<(f32, f32)> {
        self.creatures.get(i as usize).filter(|c| c.hostile).map(|c| (c.pos.x, c.pos.z))
    }
    /// Is a wave of colour on its way?
    pub fn debug_waking(&self) -> bool {
        !self.waves.is_empty()
    }
}
