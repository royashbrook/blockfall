//! Big changes to blocks (#368): made a chunk at a time, limited, and taken back by `undo`.

use super::*;
use words::count;

/// Blocks one command may change. 100 by 100 by 100.
pub(in crate::world) const MOST_BLOCKS: i64 = 1_000_000;
/// And the chunks they may be spread over: each is a file in the save, and somebody may quit
/// right after this.
const MOST_CHUNKS_AT_ONCE: usize = 500;
/// Changed chunks in a world, after which the terminal changes no new ones. A save stays
/// under a hundred megabytes that way.
pub(in crate::world) const MOST_CHUNKS: usize = 20_000;
const TOO_BIG: &str = "So much of this world has been changed already that its save would get too big. You can still change the same places again.";
/// What `undo` remembers: commands, and chunks in all of them.
const MOST_UNDOS: usize = 20;
const MOST_UNDO_CHUNKS: usize = 4000;
/// Between the bottom of the world and a good way up into the sky.
pub(in crate::world) const LOWEST: i32 = WORLD_Y_MIN_BLOCK;
pub(in crate::world) const HIGHEST: i32 = 255;

/// A piece of the world to put down somewhere else.
#[derive(Clone)]
pub(in crate::world) struct Copied {
    pub(super) size: IVec3,
    blocks: Vec<BlockId>,
}

/// What the blocks in a box turn into.
#[derive(Clone)]
pub(in crate::world) enum Paint {
    All(BlockId),
    /// Each one another block out of these.
    AnyOf(Vec<BlockId>),
    /// Only within so many blocks of the middle of the box.
    Ball(BlockId, f32),
    Only { from: BlockId, to: BlockId },
    Paste(Copied),
}

pub(in crate::world) struct BigChange {
    what: String,
    work: Work,
    chunks: Vec<ChunkCoord>, // to do, the last one next
    changed: u64,
    undo: Undo,
}

enum Work {
    Paint { low: IVec3, high: IVec3, paint: Paint },
    /// Taking a change back: the chunks before and after it.
    Back(Vec<(PaletteChunk, PaletteChunk)>, Found),
}

/// What there was to see where a change was taken back. The player hears of it.
#[derive(Default)]
struct Found {
    /// Chests that stay, because somebody keeps things in them.
    chests: u64,
    /// A hole that the command had made is full again. And: there was something in it.
    filled: bool,
    built_in: bool,
    /// The player has helped a village on since then. What it built stays.
    grown: bool,
}

impl Found {
    fn in_words(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.grown {
            out.push("The village has grown since then, so what it built stays.".to_string());
        }
        match self.chests {
            0 => {}
            1 => out.push("One chest stays. Somebody keeps things in it.".into()),
            n => out.push(format!("{} chests stay. Somebody keeps things in them.", count(n))),
        }
        if self.filled && self.built_in {
            out.push("Careful, the hole is full again, also around what was built in it.".into());
        }
        out
    }
}

/// What a command did. To take it back is to take back the difference: what the player did
/// after it stays.
#[derive(Default)]
pub(in crate::world) struct Undo {
    pub(super) what: String,
    /// Each chunk before and after.
    pub(super) chunks: Vec<(ChunkCoord, PaletteChunk, PaletteChunk)>,
    /// Chunks that no save needs: only the land and its villages made them.
    pub(super) natural: HashSet<ChunkCoord>,
    /// Villages before and after.
    pub(super) villages: Vec<((i32, i32), VillageState, VillageState)>,
    pub(super) colours: Vec<Coloured>,
    /// Totems that were painted over.
    pub(super) totems: Vec<TotemMark>,
}

/// A region with another colour.
pub(super) struct Coloured {
    pub(super) at: RegionKey,
    pub(super) before: Option<f32>,
    pub(super) after: Option<f32>,
    /// It comes from a village that woke, maybe a while after the command, with its wave.
    pub(super) ward: bool,
}

/// Has the player helped a village on since a command, if only with one stone? Then its walls
/// are not the command's, and nothing that was given gets lost.
fn has_grown(now: &VillageState, after: &VillageState) -> bool {
    (now.tier, now.fortified) != (after.tier, after.fortified) || now.progress > after.progress
}

/// A village without what a command did to it.
fn without(now: VillageState, before: &VillageState, after: &VillageState) -> VillageState {
    let built_on = has_grown(&now, after);
    let back = |now: i32, before: i32, after: i32| now.saturating_sub(after).saturating_add(before).max(0);
    let lights = back(now.lights.into(), before.lights.into(), after.lights.into());
    let mut torches = now.torches;
    torches.retain(|t| !after.torches.contains(t) || before.torches.contains(t));
    let lost = before.torches.iter().filter(|t| !after.torches.contains(t) && !torches.contains(t)).copied().collect::<Vec<_>>();
    torches.extend(lost);
    torches.truncate(World::VILLAGE_WARD_LIGHTS.into());
    VillageState {
        tier: if built_on { now.tier } else { before.tier },
        fortified: if built_on { now.fortified } else { before.fortified },
        wood_cells: if built_on { now.wood_cells } else { back(now.wood_cells, before.wood_cells, after.wood_cells) },
        progress: if built_on { now.progress } else { back(now.progress, before.progress, after.progress) },
        lights: lights.min(World::VILLAGE_WARD_LIGHTS.max(now.lights).into()) as u8,
        torches,
    }
}

impl<'c> World<'c> {
    /// Paint everything from `low` to `high`. The work is done in the next frames. Err: that
    /// would be too much.
    pub(super) fn start_big_change(&mut self, what: &str, a: IVec3, b: IVec3, paint: Paint) -> Result<(), String> {
        let low = IVec3 { x: a.x.min(b.x), y: a.y.min(b.y).max(LOWEST), z: a.z.min(b.z) };
        let high = IVec3 { x: a.x.max(b.x), y: a.y.max(b.y).min(HIGHEST), z: a.z.max(b.z) };
        if low.y > high.y {
            return Err(format!("Nothing can be built there. The world goes from {LOWEST} up to {HIGHEST}."));
        }
        let long = |a: i32, b: i32| i64::from(b) - i64::from(a) + 1;
        let blocks = long(low.x, high.x).saturating_mul(long(low.y, high.y)).saturating_mul(long(low.z, high.z));
        if blocks > MOST_BLOCKS {
            return Err(format!("That is {} blocks. I can carry {} at once.", count(blocks as u64), count(MOST_BLOCKS as u64)));
        }
        let mut chunks = Vec::new();
        let (from, to) = (Self::to_chunk(low), Self::to_chunk(high));
        for (x, y, z) in (from.x..=to.x).flat_map(|x| (from.y..=to.y).flat_map(move |y| (from.z..=to.z).map(move |z| (x, y, z)))) {
            chunks.push(ChunkCoord { x, y, z });
        }
        if chunks.len() > MOST_CHUNKS_AT_ONCE {
            return Err("That is spread out too far. Try something smaller, or do it in pieces.".into());
        }
        let new = chunks.iter().filter(|cc| !self.edited.contains(&Self::canon_chunk(**cc))).count();
        if new > 0 {
            self.room_for_more(new)?;
        }
        // From the player outwards, so there is something to see at once.
        let here = Self::to_chunk(self.player_voxel());
        chunks.sort_by_key(|cc| std::cmp::Reverse((i64::from(cc.x - here.x).pow(2) + i64::from(cc.z - here.z).pow(2), -cc.y)));
        self.terminal.big = Some(BigChange {
            what: what.to_string(),
            work: Work::Paint { low, high, paint },
            chunks,
            changed: 0,
            undo: Undo { what: what.to_string(), ..Undo::default() },
        });
        Ok(())
    }

    /// May the terminal change so many chunks more?
    pub(super) fn room_for_more(&self, chunks: usize) -> Result<(), String> {
        if self.edited.len() + chunks > MOST_CHUNKS { Err(TOO_BIG.into()) } else { Ok(()) }
    }

    /// May the world change this chunk, without a player who does it? With wild numbers forests
    /// grow in minutes and somebody leaves footprints all around the world, and each chunk is a
    /// file in the save. So they stop where the commands stop. Normal numbers have no limit.
    pub(in crate::world) fn may_change_by_itself(&self, cc: ChunkCoord) -> bool {
        self.edited.len() < MOST_CHUNKS || !self.anything_goes() || self.edited.contains(&Self::canon_chunk(cc))
    }

    /// Some more of it, for about that long. True when all is done.
    pub(super) fn go_on_with_big_change(&mut self, patience: std::time::Duration) -> bool {
        let start = std::time::Instant::now();
        let Some(mut big) = self.terminal.big.take() else { return true };
        while let Some(at) = big.chunks.pop() {
            let cc = Self::canon_chunk(at);
            // Land on the way to the next village can only be made once a worker has found out
            // what stands there. That can take seconds, and only a save waits for it.
            if patience < std::time::Duration::MAX && self.trail.reaches(cc) && !self.store.is_resident(cc) && self.the_way().is_none() {
                big.chunks.push(at);
                self.terminal.big = Some(big);
                return false;
            }
            if let Some((old, new, changed)) = self.change_chunk(&mut big, at) {
                big.changed += changed;
                if matches!(big.work, Work::Paint { .. }) {
                    big.undo.chunks.push((cc, old, new));
                }
            }
            if start.elapsed() >= patience && !big.chunks.is_empty() {
                self.terminal.big = Some(big);
                return false;
            }
        }
        self.big_change_is_done(big);
        true
    }

    /// All of it now, whatever it takes: the world is about to be saved, and a save holds
    /// either all of a change or nothing of it.
    pub(in crate::world) fn finish_big_change(&mut self) {
        while !self.go_on_with_big_change(std::time::Duration::MAX) {}
    }

    /// What is done stays, and `undo` takes that back.
    pub(super) fn stop_big_change(&mut self) {
        if let Some(mut big) = self.terminal.big.take() {
            big.chunks.clear();
            self.big_change_is_done(big);
        }
    }

    pub(in crate::world) fn is_changing_blocks(&self) -> bool {
        self.terminal.big.is_some()
    }

    /// This chunk is about to change. If that is the work of a command, `undo` needs it.
    #[inline]
    pub(in crate::world) fn terminal_remembers(&mut self, cc: ChunkCoord) {
        if let Some(before) = self.terminal.before.as_mut() {
            let now = || self.store.get(cc).cloned().unwrap_or_else(|| PaletteChunk::new(cc, AIR));
            before.entry(cc).or_insert_with(now);
        }
    }

    /// Nobody gets stuck in a wall, however thick it is.
    pub(super) fn out_of_walls(&mut self) {
        if !self.box_collides(self.pos) {
            return;
        }
        self.ensure_clear_spawn_at_pos();
        while self.box_collides(self.pos) && self.pos.y < HIGHEST as f32 + 10.0 {
            self.pos.y += 1.0;
        }
        self.vy = 0.0;
    }

    fn big_change_is_done(&mut self, mut big: BigChange) {
        self.out_of_walls();
        let blocks = if big.changed == 1 { "1 block".to_string() } else { format!("{} blocks", count(big.changed)) };
        let painted = matches!(big.work, Work::Paint { .. });
        let found = if let Work::Back(_, found) = &big.work { found.in_words() } else { Vec::new() };
        let mut text = match big.changed {
            0 if painted => "Nothing had to change.".to_string(),
            0 if !found.is_empty() => String::new(),
            0 => format!("It is all as it was before `{}`.", big.what),
            _ if painted => format!("{blocks} changed. `undo` puts them back."),
            _ => format!("{blocks} put back as they were before `{}`.", big.what),
        };
        for more in found {
            text += if text.is_empty() { "" } else { " " };
            text += &more;
        }
        if painted && big.changed > 0 {
            big.undo.totems = self.totems_follow_blocks();
            self.remember(big.undo);
        } else if !painted {
            self.totems_back(big.undo.totems);
        }
        self.answer(&text);
    }

    /// Before, after, and how many blocks are different. None: nothing.
    fn change_chunk(&mut self, big: &mut BigChange, at: ChunkCoord) -> Option<(PaletteChunk, PaletteChunk, u64)> {
        let cc = Self::canon_chunk(at);
        let old = self.chunk_or_make(cc);
        let mut new = old.clone();
        let mut changed = 0;
        let mut chests = Vec::new(); // that go
        let origin = IVec3 { x: at.x * KCHUNK_DIM, y: at.y * KCHUNK_DIM, z: at.z * KCHUNK_DIM };
        let mut put = |x: i32, y: i32, z: i32, b: BlockId| {
            let [x, y, z] = [x - origin.x, y - origin.y, z - origin.z].map(|v| v as usize);
            if new.get(x, y, z) != b {
                new.set(x, y, z, b);
                changed += 1;
            }
        };
        match &mut big.work {
            Work::Paint { low, high, paint } => {
                let part = |low: i32, high: i32, from: i32| low.max(from)..=high.min(from + KCHUNK_DIM - 1);
                for z in part(low.z, high.z, origin.z) {
                    for y in part(low.y, high.y, origin.y) {
                        for x in part(low.x, high.x, origin.x) {
                            let here = old.get((x - origin.x) as usize, (y - origin.y) as usize, (z - origin.z) as usize);
                            let b = match paint {
                                Paint::All(b) => Some(*b),
                                Paint::AnyOf(all) => Some(all[self.terminal.dice.below(all.len())]),
                                Paint::Ball(b, r) => {
                                    let off = |v: i32, a: i32, b: i32| v as f32 - (a as f32 + b as f32) * 0.5;
                                    let (dx, dy, dz) = (off(x, low.x, high.x), off(y, low.y, high.y), off(z, low.z, high.z));
                                    (dx * dx + dy * dy + dz * dz <= *r * *r).then_some(*b)
                                }
                                Paint::Only { from, to } => (here == *from).then_some(*to),
                                Paint::Paste(c) => Some(c.at(x - low.x, y - low.y, z - low.z)),
                            };
                            if let Some(b) = b {
                                put(x, y, z, b);
                            }
                        }
                    }
                }
            }
            Work::Back(chunks, found) => {
                let (before, after) = chunks.iter().find(|c| c.0.coord() == cc)?;
                // What the player did there since stays as it is.
                for (x, y, z) in (0..16).flat_map(|z| (0..16).flat_map(move |y| (0..16).map(move |x| (x, y, z)))) {
                    let (was, made, now) = (before.get(x, y, z), after.get(x, y, z), old.get(x, y, z));
                    if was == made {
                        continue;
                    }
                    if now != made {
                        found.built_in |= made == AIR && now != WATER;
                        continue;
                    }
                    let w = IVec3 { x: origin.x + x as i32, y: origin.y + y as i32, z: origin.z + z as i32 };
                    if made == CHEST {
                        if self.is_somebodys_chest(w) {
                            found.chests += 1;
                            continue;
                        }
                        chests.push(w);
                    }
                    found.filled |= made == AIR;
                    put(w.x, w.y, w.z, was);
                }
            }
        }
        if changed == 0 {
            return None;
        }
        self.put_chunk(new.clone());
        chests.into_iter().for_each(|w| self.forget_chest(w));
        Some((old, new, changed))
    }

    /// The chunk as it is, or as the land makes it.
    fn chunk_or_make(&mut self, cc: ChunkCoord) -> PaletteChunk {
        self.pave_first(cc);
        if let Some(ch) = self.store.get(cc) {
            return ch.clone();
        }
        self.gen_chunk(cc).unwrap_or_else(|| PaletteChunk::new(cc, AIR))
    }

    /// A chunk that is different now. It is saved, painted and told to the others.
    fn put_chunk(&mut self, chunk: PaletteChunk) {
        let cc = chunk.coord();
        self.store.insert(chunk);
        self.edited.insert(cc);
        self.unsaved.insert(cc);
        self.dirty_chunk_and_resident_neighbours(cc);
        self.shadow.refill_cols.insert((cc.x, cc.z));
        self.tell(News::Chunk(cc));
    }

    // ---- undo ------------------------------------------------------------------------

    fn remember(&mut self, undo: Undo) {
        self.terminal.undos_unsaved = true;
        let undos = &mut self.terminal.undos;
        undos.push(undo);
        while undos.len() > MOST_UNDOS || (undos.len() > 1 && undos.iter().map(|u| u.chunks.len()).sum::<usize>() > MOST_UNDO_CHUNKS) {
            undos.remove(0);
        }
    }

    /// Do something to the world with the game's own means, and be able to take it back.
    pub(super) fn undoable<T>(&mut self, what: &str, f: impl FnOnce(&mut Self) -> T) -> T {
        let mut undo = Undo { what: what.to_string(), ..Undo::default() };
        let (villages, colours) = (self.villages.clone(), self.region_sat.clone());
        self.terminal.before = Some(HashMap::new());
        let out = f(self);
        undo.totems = self.totems_follow_blocks();
        let all = self.villages.keys().chain(villages.keys()).collect::<HashSet<_>>();
        let state = |all: &HashMap<(i32, i32), VillageState>, at| all.get(at).cloned().unwrap_or_default();
        undo.villages = all.into_iter().map(|at| (*at, state(&villages, at), state(&self.villages, at))).filter(|(_, a, b)| a != b).collect();
        let changed = self.region_sat.keys().chain(colours.keys()).filter(|k| self.region_sat.get(k) != colours.get(k));
        let mut land: HashMap<RegionKey, Option<f32>> = changed.map(|k| (*k, self.region_sat.get(k).copied())).collect();
        // The colour of a village that wakes comes with a wave, a while after this.
        let awake = |v: &VillageState| v.lights >= Self::VILLAGE_WARD_LIGHTS;
        let mut wards = HashSet::new();
        for (at, ..) in undo.villages.iter().filter(|(_, before, after)| !awake(before) && awake(after)) {
            let cc = Self::to_chunk(IVec3 { x: at.0, y: 0, z: at.1 });
            for (dx, dz) in (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx, dz))) {
                wards.insert(Self::region_key(ChunkCoord { x: cc.x + dx * KREGION_CHUNKS, y: 0, z: cc.z + dz * KREGION_CHUNKS }));
            }
        }
        land.extend(wards.iter().filter(|k| colours.get(k) != Some(&1.0)).map(|k| (*k, Some(1.0))));
        undo.colours = land.into_iter().map(|(at, after)| Coloured { at, before: colours.get(&at).copied(), after, ward: wards.contains(&at) }).collect();
        for (cc, before) in self.terminal.before.take().unwrap_or_default() {
            if let Some(after) = self.store.get(cc).filter(|after| !after.same_blocks(&before)) {
                undo.chunks.push((cc, before, after.clone()));
                if !self.edited.contains(&cc) {
                    undo.natural.insert(cc);
                }
            }
        }
        self.remember(undo);
        out
    }

    pub(super) fn undo(&mut self) -> Result<String, String> {
        let Some(undo) = self.terminal.undos.pop() else {
            return Err("There is nothing to undo.".into());
        };
        self.terminal.undos_unsaved = true;
        let grown = undo.villages.iter().any(|(at, before, after)| {
            has_grown(before, after) && self.villages.get(at).is_some_and(|now| has_grown(now, after))
        });
        self.villages_back(&undo.villages);
        for c in undo.colours {
            let awake = |v: &((i32, i32), &VillageState)| v.1.lights >= Self::VILLAGE_WARD_LIGHTS;
            let still = c.ward && self.villages.iter().map(|(at, v)| (*at, v)).filter(awake).any(|(at, _)| Self::ward_covers(at, c.at));
            if still || self.region_sat.get(&c.at).copied() != c.after {
                continue;
            }
            match c.before {
                Some(v) => drop(self.region_sat.insert(c.at, v)),
                None => drop(self.region_sat.remove(&c.at)),
            }
        }
        // What nobody built is made anew, and the save never hears of it.
        let (mut chunks, natural) = (undo.chunks, undo.natural);
        if grown {
            chunks.clear();
        }
        chunks.retain(|(cc, ..)| {
            let anew = natural.contains(cc) && !self.edited.contains(cc);
            if let Some(ch) = anew.then(|| self.gen_chunk(*cc)).flatten() {
                self.store.insert(ch);
                self.dirty_chunk_and_resident_neighbours(*cc);
                self.shadow.refill_cols.insert((cc.x, cc.z));
            }
            !anew
        });
        self.terminal.big = Some(BigChange {
            what: undo.what.clone(),
            chunks: chunks.iter().map(|c| c.0).collect(),
            work: Work::Back(chunks.into_iter().map(|(_, a, b)| (a, b)).collect(), Found { grown, ..Found::default() }),
            changed: 0,
            undo: Undo { totems: undo.totems, ..Undo::default() },
        });
        Ok(String::new()) // it says so when it is done
    }

    fn villages_back(&mut self, changes: &[((i32, i32), VillageState, VillageState)]) {
        let mut other = false;
        for (at, before, after) in changes {
            let now = self.villages.remove(at).unwrap_or_default();
            let tier = now.tier;
            let new = without(now, before, after);
            other |= new.tier != tier;
            if new != VillageState::default() {
                self.villages.insert(*at, new);
            }
            if !self.is_awake(*at) {
                self.waves.retain(|w| !w.is_of(*at));
            }
        }
        self.add_patches(false);
        if other {
            self.rebuild_road_routes();
        }
    }

    /// Totems that were painted over are off the map. Returns them.
    fn totems_follow_blocks(&mut self) -> Vec<TotemMark> {
        let gone: Vec<TotemMark> = self.totems.iter().filter(|t| self.block_anywhere(t.pos) != WARP_TOTEM).copied().collect();
        gone.iter().for_each(|t| self.note_totem_broken(t.pos));
        gone
    }

    /// And on it again where they stand again, with the names they had.
    fn totems_back(&mut self, totems: Vec<TotemMark>) {
        for t in totems {
            if self.totem_cap_free() && self.block_anywhere(t.pos) == WARP_TOTEM && !self.totems.iter().any(|o| o.pos == t.pos) {
                self.totems.push(t);
            }
        }
        self.totems.sort_by_key(|t| t.num);
    }

    // ---- copy ------------------------------------------------------------------------

    pub(super) fn copy_blocks(&self, a: IVec3, b: IVec3) -> Result<Copied, String> {
        let low = IVec3 { x: a.x.min(b.x), y: a.y.min(b.y).max(LOWEST), z: a.z.min(b.z) };
        let high = IVec3 { x: a.x.max(b.x), y: a.y.max(b.y).min(HIGHEST), z: a.z.max(b.z) };
        let long = |a: i32, b: i32| i64::from(b) - i64::from(a) + 1;
        let (w, h, d) = (long(low.x, high.x), long(low.y, high.y), long(low.z, high.z));
        if h < 1 || w.saturating_mul(h).saturating_mul(d) > MOST_BLOCKS {
            return Err(format!("I can copy {} blocks at once.", count(MOST_BLOCKS as u64)));
        }
        let mut made: Option<PaletteChunk> = None; // land that is not loaded, one chunk at a time
        let mut blocks = Vec::with_capacity((w * h * d) as usize);
        for (z, y, x) in (low.z..=high.z).flat_map(|z| (low.y..=high.y).flat_map(move |y| (low.x..=high.x).map(move |x| (z, y, x)))) {
            let at = Self::canon_block(IVec3 { x, y, z });
            let cc = Self::to_chunk(at);
            if self.store.is_resident(cc) {
                blocks.push(self.block_at(at));
                continue;
            }
            if made.as_ref().is_none_or(|m| m.coord() != cc) {
                made = Some(self.gen_chunk(cc).unwrap_or_else(|| PaletteChunk::new(cc, AIR)));
            }
            let [x, y, z] = [at.x, at.y, at.z].map(|v| Self::mod16(v) as usize);
            blocks.push(made.as_ref().map_or(AIR, |m| m.get(x, y, z)));
        }
        // A totem has a name and a place on the map, and there is only one of each.
        blocks.iter_mut().filter(|b| **b == WARP_TOTEM).for_each(|b| *b = AIR);
        Ok(Copied { size: IVec3 { x: w as i32, y: h as i32, z: d as i32 }, blocks })
    }
}


impl Copied {
    fn at(&self, x: i32, y: i32, z: i32) -> BlockId {
        self.blocks[(x + self.size.x * (y + self.size.y * z)) as usize]
    }
    pub(super) fn how_many(&self) -> u64 {
        self.blocks.len() as u64
    }
}
