//! What two worlds tell each other when people play together (#359). Everything here that
//! reads bytes reads what somebody on the network sent.

use super::persistence::ByteReader;
use super::*;

/// Something a guest did. In their own game it has happened. The host does it in the real
/// world, or does not, and answers. `at` is canonical.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Deed {
    /// What was there for them, what they made of it, and the item they paid for that, or 0.
    Edit { at: IVec3, was: BlockId, now: BlockId, paid: ItemId },
    /// Out of a chest, this much of what they saw in the slot.
    Take { at: IVec3, slot: u8, stack: ItemStack },
    /// Into a chest. It has left the slot of their backpack already.
    Put { at: IVec3, slot: u8, stack: ItemStack },
    /// They break the chest, and get what is in it.
    Break { at: IVec3 },
    /// For a villager of the village at `at`, by trade. Has left the backpack too.
    Give { at: IVec3, slot: u8, npc: u8, stack: ItemStack },
    /// They have found the village at `at`.
    Find { at: IVec3 },
}

/// What came of it.
#[derive(Default)]
pub struct Answer {
    /// For an edit, or a broken chest: the block that is there now.
    pub block: Option<BlockId>,
    /// Is that because of this deed?
    pub changed: bool,
    /// For the backpack: what they take out, or get back.
    pub stacks: Vec<ItemStack>,
    /// To show on their screen.
    pub text: String,
}

/// What the session has to hear from a world.
pub enum News {
    /// This player did something, standing at a place. For a host also what the land and the
    /// villages do by themselves: that is the host's business alone.
    Deed(IVec3, Deed),
    /// Something is different in a chest of the host's.
    Chest(IVec3),
    /// So much of a chunk of the host's is different that it is sent whole.
    Chunk(ChunkCoord),
}
pub(super) type NewsCb = Box<dyn FnMut(News)>;

/// From where they stand a player reaches 128 blocks. A tree falls, and sand, a bit further.
const REACH: i32 = 160;
/// How far up and down a block can be, seen from another player's game. Far more than
/// anyone builds.
const HEIGHTS: std::ops::Range<i32> = -256..4096;
/// Changed chunks a world takes in from others: about 20 times the biggest world so far.
const MOST_CHUNKS: usize = 100_000;
const MOST_VILLAGES: usize = 1024;
/// Regions with colour that fit in the message with those: more than 1000 villages have.
const MOST_COLOURED: usize = 12_000;

impl<'c> World<'c> {
    /// Is this the world of a friend?
    pub(crate) fn is_guest(&self) -> bool {
        self.guest
    }

    /// Is there room for a block or chunk of another player's here?
    fn takes_from_others(&self, y: i32, cc: ChunkCoord) -> bool {
        HEIGHTS.contains(&y) && (self.edited.len() < MOST_CHUNKS || self.edited.contains(&cc))
    }

    pub fn set_news_callback(&mut self, cb: NewsCb) {
        self.news_cb = Some(cb);
    }

    /// Nobody listens any more: playing together is over, and everything here is ours to do.
    pub fn clear_news_callback(&mut self) {
        self.news_cb = None;
    }

    pub(super) fn tell(&mut self, news: News) {
        if let Some(cb) = self.news_cb.as_mut() {
            cb(news);
        }
    }

    /// A guest with a host. Chests and villages are the host's, so they ask.
    pub(super) fn asks_the_host(&self) -> bool {
        self.guest && self.news_cb.is_some()
    }

    pub(super) fn did(&mut self, deed: Deed) {
        let from = self.player_voxel();
        self.tell(News::Deed(from, deed));
    }

    /// As a guest: a block is different in the host's world.
    pub fn apply_remote_edit(&mut self, w: IVec3, b: BlockId) {
        if self.takes_from_others(w.y, Self::to_chunk(Self::canon_block(w))) {
            self.set_from_others(w, b);
        }
    }

    /// Somebody else built this. Whoever stands there is lifted out of it.
    fn set_from_others(&mut self, w: IVec3, b: BlockId) {
        self.set_block_remote(w, b, true);
        if Self::solid_block(b) && self.voxel_in_player_box(w) {
            self.ensure_clear_spawn_at_pos();
        }
    }

    /// As the host: do what a guest did, if they could. `new_chunks` is how many chunks that
    /// nobody has changed yet guests may still change now.
    pub(crate) fn do_for_guest(&mut self, from: IVec3, deed: Deed, new_chunks: &mut f64) -> Answer {
        let from = Self::canon_block(from);
        let reaches = |at: IVec3| {
            Self::wrap_signed_block(at.x - from.x).abs() <= REACH && Self::wrap_signed_block(at.z - from.z).abs() <= REACH
        };
        let stacks = |stacks| Answer { stacks, ..Answer::default() };
        if !matches!(deed, Deed::Edit { .. } | Deed::Find { .. }) {
            self.save_soon();
        }
        match deed {
            Deed::Edit { at, was, now, .. } => {
                let near = reaches(at) && at.y.abs_diff(from.y) <= REACH as u32;
                self.edit_for_guest(at, was, now, near, new_chunks)
            }
            Deed::Take { at, slot, stack } if reaches(at) => stacks(self.take_for_guest(at, slot, stack)),
            Deed::Put { at, stack, .. } if reaches(at) => stacks(self.put_for_guest(at, stack)),
            Deed::Break { at } => match reaches(at).then(|| self.break_for_guest(at)).flatten() {
                Some(found) => Answer { block: Some(AIR), changed: true, ..stacks(found) },
                None => Answer { block: Some(self.block_anywhere(at)), ..Answer::default() },
            },
            Deed::Give { at, npc, stack, .. } if reaches(at) && self.is_real(stack) && self.is_village(at.x, at.z) => {
                let (used, text) = self.give_to_village(at.x, at.z, i32::from(npc), stack);
                let back = ItemStack { count: stack.count - used, ..stack };
                Answer { text, ..stacks(vec![back]) }
            }
            Deed::Find { at } if reaches(at) && self.is_village(at.x, at.z) => {
                self.found_village((at.x, at.z));
                Answer::default()
            }
            Deed::Put { stack, .. } | Deed::Give { stack, .. } => stacks(vec![stack]),
            _ => Answer::default(),
        }
    }

    fn edit_for_guest(&mut self, at: IVec3, was: BlockId, now: BlockId, near: bool, new_chunks: &mut f64) -> Answer {
        let here = self.block_anywhere(at);
        // They built on what they saw. If something else is there by now, that stays, except
        // that what grows by itself makes way for what a player builds.
        let fits = here == was || (Self::solid_block(now) && Self::makes_way(here));
        let cc = Self::to_chunk(at);
        let new = !self.edited.contains(&cc);
        let full = here == CHEST && self.chest_has_contents(at);
        if here == now || !near || !fits || full || !self.takes_from_others(at.y, cc) || (new && *new_chunks < 1.0) {
            let too_much = here != now && new && *new_chunks < 1.0;
            let text = if too_much { "That was a lot at once! Wait a little, then go on." } else { "" };
            return Answer { block: Some(here), text: text.into(), ..Answer::default() };
        }
        if new {
            *new_chunks -= 1.0;
        }
        self.set_from_others(at, now);
        if now == WARP_TOTEM {
            self.note_totem_placed(at);
        } else if here == WARP_TOTEM {
            self.note_totem_broken(at);
        }
        let mut text = String::new();
        if self.block_name(now) == "torch" {
            text = self.count_village_torch(at).1;
        } else if self.lights_up_land(now) {
            self.restore_region(cc);
        }
        Answer { block: Some(now), changed: true, text, ..Answer::default() }
    }

    /// The block at a place that may be far from here, where nothing is loaded.
    pub(super) fn block_anywhere(&self, w: IVec3) -> BlockId {
        let cc = Self::to_chunk(w);
        if self.store.is_resident(cc) || !HEIGHTS.contains(&w.y) {
            return self.block_at(w);
        }
        let [x, y, z] = [w.x, w.y, w.z].map(|v| Self::mod16(v) as usize);
        self.gen_chunk(cc).map_or(AIR, |ch| ch.get(x, y, z))
    }

    /// A stack that a backpack can hold.
    pub(super) fn is_real(&self, s: ItemStack) -> bool {
        s.count <= self.max_stack(s.item) && self.content.is_none_or(|c| c.item_by_id(s.item).is_some())
    }

    /// Is this exactly where a village is? Then x and z are canonical too.
    fn is_village(&self, x: i32, z: i32) -> bool {
        if Self::wrap_block(x) != x || Self::wrap_block(z) != z {
            return false;
        }
        let near = worldgen::worldgen_settlement_near(x, z, 1, self.seed);
        near.is_some_and(|(_, ax, az)| (Self::wrap_block(ax), Self::wrap_block(az)) == (x, z))
    }

    /// As a guest: what came of something we did.
    pub(crate) fn take_answer(&mut self, deed: Deed, answer: Answer) {
        match deed {
            Deed::Take { .. } | Deed::Break { .. } => {
                for stack in &answer.stacks {
                    let name = self.item_name(stack.item);
                    self.notify_quest("collect_item", &name);
                }
                self.owed.extend(answer.stacks);
            }
            Deed::Put { slot, stack, .. } | Deed::Give { slot, stack, .. } => {
                let back = answer.stacks.first().copied().unwrap_or_default();
                if matches!(deed, Deed::Give { .. }) && back.count < stack.count {
                    let here = self.player_voxel();
                    self.fx(1, here, 0);
                }
                // To where it came from, unless something else is there by now.
                match self.inv.as_mut() {
                    Some(inv) if inv.get(slot as usize).is_empty() => drop(inv.set(slot as usize, back)),
                    _ => self.owed.push(back),
                }
            }
            // Somebody was faster, or it was not possible: they have the block back.
            Deed::Edit { paid, .. } if paid != 0 && !answer.changed => {
                self.owed.push(ItemStack { item: paid, count: 1, durability: 0xFFFF });
            }
            Deed::Edit { .. } | Deed::Find { .. } => {}
        }
        if !answer.text.is_empty() {
            self.toast(&answer.text);
        }
        self.pay_what_is_owed();
    }

    /// Into the backpack with what had no room in it before.
    pub(super) fn pay_what_is_owed(&mut self) {
        if let Some(inv) = self.inv.as_mut() {
            for stack in self.owed.iter_mut() {
                stack.count = Self::add_to(inv, *stack);
            }
            self.owed.retain(|s| !s.is_empty());
        }
    }

    /// Every changed chunk there is, the ones nearest to a place last. None is home.
    pub(crate) fn changed_chunks(&self, near: Option<(f32, f32)>) -> Vec<ChunkCoord> {
        let mut chunks: Vec<ChunkCoord> = self.edited.iter().copied().collect();
        let (x, z) = near.unwrap_or((self.spawn.x, self.spawn.z));
        let place = Self::to_chunk(IVec3 { x: Self::ifloor(x), y: 0, z: Self::ifloor(z) });
        chunks.sort_by_key(|&cc| std::cmp::Reverse(Self::dist2(Self::canon_chunk(cc), Self::canon_chunk(place))));
        chunks
    }

    /// This is what is there, says the host, or we have just built it. Also where no land is
    /// loaded: it is made from the seed, and so is what we know of it.
    pub(crate) fn keep_edit(&mut self, w: IVec3, b: BlockId) {
        if self.block_anywhere(w) != b {
            self.set_from_others(w, b);
        }
    }

    /// Make the host's world anew, as on joining, with the player where they are, and what
    /// still waits for room in their backpack.
    pub(crate) fn enter_again(&mut self) {
        let (pos, yaw, pitch) = (self.pos, self.yaw, self.pitch);
        let owed = std::mem::take(&mut self.owed);
        self.make_world(self.seed, self.first_village.is_some());
        self.guest = true;
        self.owed = owed;
        (self.pos, self.yaw, self.pitch) = (pos, yaw, pitch);
        self.last_center = Self::to_chunk(self.player_voxel());
        self.ensure_clear_spawn_at_pos();
        self.recompute_stream_set();
    }

    pub(crate) fn pack_chunk(&self, cc: ChunkCoord) -> Option<Vec<u8>> {
        self.store.get(cc).map(PaletteChunk::pack)
    }

    /// Put a chunk of the host's in the place of ours. None: it is no chunk of this world.
    pub(crate) fn take_chunk(&mut self, bytes: &[u8]) -> Option<ChunkCoord> {
        let ch = PaletteChunk::unpack(bytes)?;
        let cc = ch.coord();
        if cc != Self::canon_chunk(cc) || !self.takes_from_others(cc.y.saturating_mul(KCHUNK_DIM), cc) {
            return None;
        }
        // Back after a break most of the world is still here as it was.
        if self.edited.contains(&cc) && self.store.get(cc).is_some_and(|here| here.same_blocks(&ch)) {
            return Some(cc);
        }
        self.edited.insert(cc);
        self.store.insert(ch);
        // Out of view it waits: coming into view gives an edited chunk its mesh.
        if self.meshes.contains_key(&cc) || self.is_near(cc) {
            self.dirty_chunk_and_resident_neighbours(cc);
            self.shadow.refill_cols.insert((cc.x, cc.z));
        }
        // Whoever stood where a wall is now is lifted out of it.
        let here = Self::to_chunk(self.player_voxel());
        if (cc.x, cc.z) == (here.x, here.z) && self.box_collides(self.pos) {
            self.ensure_clear_spawn_at_pos();
        }
        Some(cc)
    }

    /// How far each village has grown and where its torches are, which places were found, and
    /// the land that has its colour. Roads and workshops follow from that, also in chunks
    /// nobody changed.
    pub(crate) fn pack_places(&self) -> Vec<u8> {
        let mut villages: Vec<_> = self.villages.iter().collect();
        villages.sort_by_key(|(&at, _)| at);
        villages.truncate(MOST_VILLAGES);
        let mut out = (villages.len() as u32).to_le_bytes().to_vec();
        for (&(ax, az), v) in villages {
            for n in [ax, az, v.wood_cells, v.progress] {
                out.extend_from_slice(&n.to_le_bytes());
            }
            out.extend_from_slice(&[v.tier, v.lights, u8::from(v.fortified)]);
            out.extend_from_slice(&Self::pack_torches((ax, az), &v.torches));
        }
        out.extend_from_slice(&(self.visited_villages.len() as u32).to_le_bytes());
        for &(ax, az) in &self.visited_villages {
            out.extend_from_slice(&ax.to_le_bytes());
            out.extend_from_slice(&az.to_le_bytes());
        }
        let mut land: Vec<[u8; 2]> = self.region_sat.iter().filter(|(_, &sat)| sat >= 1.0).map(|(k, _)| [k.x as u8, k.z as u8]).collect();
        land.sort_unstable();
        land.truncate(MOST_COLOURED);
        out.extend(land.into_iter().flatten());
        out
    }

    pub(crate) fn take_places(&mut self, bytes: &[u8]) {
        self.places_waiting = None;
        let mut r = ByteReader::new(bytes);
        let mut villages = HashMap::new();
        for _ in 0..r.u32().unwrap_or(0).min(MOST_VILLAGES as u32) {
            let (Some(x), Some(z), Some(wood_cells), Some(progress)) = (r.i32(), r.i32(), r.i32(), r.i32()) else { return };
            let (Some(tier), Some(lights), Some(fortified)) = (r.u8(), r.u8(), r.u8()) else { return };
            let Some(torches) = Self::read_torches(&mut r) else { return };
            let (tier, torches) = (tier.min(3), Self::torches_around((x, z), &torches));
            let state = VillageState { tier, lights, wood_cells, progress, fortified: fortified != 0, torches };
            let on_the_way = || Self::is_a_thing((x, z), &state) && self.trail.reaches(Self::to_chunk(IVec3 { x, y: 0, z }));
            if !self.is_village(x, z) {
                if !on_the_way() {
                    continue;
                }
                let Some(way) = self.the_way() else {
                    // Once a worker has found the way we know whether there is such a thing.
                    self.places_waiting = Some(bytes.to_vec());
                    return;
                };
                if !way.iter().any(|stop| stop.at == (x, z)) {
                    continue;
                }
            }
            villages.insert((x, z), state);
        }
        let Some(count) = r.u32() else { return };
        let mut found = Vec::new();
        for _ in 0..count {
            let (Some(x), Some(z)) = (r.i32(), r.i32()) else { return };
            if found.len() < map::MAP_MAX_VILLAGES && self.is_village(x, z) && !found.contains(&(x, z)) {
                found.push((x, z));
            }
        }
        // The colour of the land is the host's too, also where theirs is grey.
        let regions = WRAP_CHUNKS / KREGION_CHUNKS;
        self.region_sat.clear();
        while let Some((x, z)) = r.u8().zip(r.u8()) {
            if i32::from(x) < regions && i32::from(z) < regions {
                self.region_sat.insert(RegionKey { x: x.into(), z: z.into() }, 1.0);
            }
        }
        let grown: Vec<(i32, i32)> =
            villages.iter().filter(|(&(x, z), v)| v.tier > self.raw_village_tier(x, z)).map(|(&at, _)| at).collect();
        // Laying out the roads takes a tenth of a second, and a torch does not move them.
        let same_roads = grown.is_empty() && found == self.visited_villages;
        let lit = |v: &VillageState| v.lights >= Self::VILLAGE_WARD_LIGHTS;
        let shining: Vec<(i32, i32)> =
            villages.iter().filter(|(at, v)| lit(v) && !self.villages.get(at).is_some_and(lit)).map(|(&at, _)| at).collect();
        let before = std::mem::replace(&mut self.villages, villages);
        self.visited_villages = found;
        // What was there when we came is there at once. What comes later we see happen.
        let news = std::mem::replace(&mut self.host_told, true);
        self.add_patches(news);
        if !news {
            self.skip_what_is_done();
        }
        for at in self.villages.keys().copied().collect::<Vec<_>>() {
            // The host's own wave may still be on its way when ours is done.
            if self.is_awake(at) && !shining.contains(&at) && !self.waves.iter().any(|w| w.is_of(at)) {
                self.restore_village_ward(at.0, at.1);
            }
        }
        for at in shining {
            let known = before.get(&at).map(|v| v.torches.as_slice()).unwrap_or_default();
            let last = self.villages[&at].torches.iter().find(|t| !known.contains(t)).copied();
            if news {
                self.wake_village(at, last.unwrap_or(at));
            } else {
                self.restore_village_ward(at.0, at.1);
            }
        }
        if same_roads {
            return;
        }
        self.rebuild_road_routes();
        self.refresh_roads_soon();
        for (ax, az) in grown {
            self.materialize_resident_settlement_growth(ax, az, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(x: i32, y: i32, z: i32) -> Vec<u8> {
        PaletteChunk::new(ChunkCoord { x, y, z }, STONE).pack()
    }

    #[test]
    fn a_chunk_survives_packing() {
        let mut ch = PaletteChunk::new(ChunkCoord { x: 5, y: -1, z: 2047 }, AIR);
        for n in 0..4096usize {
            // Layers, then noise with more kinds of blocks than fit a byte.
            let b = if n < 2048 { (n / 256) as BlockId } else { (n * 7919 % 3000) as BlockId };
            ch.set(n % 16, n / 256, n / 16 % 16, b);
        }
        let back = PaletteChunk::unpack(&ch.pack()).unwrap();
        assert_eq!(back.coord(), ch.coord());
        for n in 0..4096usize {
            let at = (n % 16, n / 256, n / 16 % 16);
            assert_eq!(back.get(at.0, at.1, at.2), ch.get(at.0, at.1, at.2), "{at:?}");
        }
        assert!(flat(0, 0, 0).len() < 100, "a chunk of one kind is small");
    }

    /// A guest hears of a thing that was woken on the way. Whether there is such a thing takes up
    /// to seconds to find out, so that waits for a worker, and the news is not lost.
    #[test]
    fn a_guest_never_waits_for_the_way() {
        let mut w = World::new(Some(TerrainGen::new()));
        w.new_world(24);
        let stop = worldgen::worldgen_trail(w.first_village.unwrap(), w.next_village.flatten().unwrap(), 24)[0];
        let told = |at: (i32, i32)| {
            let mut b = 1u32.to_le_bytes().to_vec();
            [at.0, at.1, 0, 0].iter().for_each(|n| b.extend_from_slice(&n.to_le_bytes()));
            b.extend_from_slice(&[0, 1, 0, 1, 0, 0]); // one torch, right there
            b.extend_from_slice(&0u32.to_le_bytes());
            b
        };
        w.take_places(&told(stop.at));
        assert!(w.trail.stops_if_known().is_none() && w.villages.is_empty(), "not worked out here");
        let began = std::time::Instant::now();
        while w.villages.is_empty() {
            assert!(began.elapsed().as_secs() < 120, "the news got lost");
            w.update(&unsafe { std::mem::zeroed() }, 0.016);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(w.villages[&stop.at].torches, [stop.at]);
        w.take_places(&told((stop.at.0 + 1, stop.at.1)));
        assert!(w.villages.is_empty() && w.places_waiting.is_none(), "there is no such thing");
    }

    /// Whatever a host sends, a guest's game goes on and does not fill up.
    #[test]
    fn a_strange_host_can_neither_crash_nor_fill_a_guest() {
        let mut w = World::new(Some(TerrainGen::new()));
        w.init_world(4242);
        let before = w.edited.len();
        let whole = flat(3, 2, 3);
        for n in 0..whole.len() {
            w.take_chunk(&whole[..n]); // cut short
        }
        w.take_chunk(&[whole.clone(), vec![1, 0, 0]].concat()); // a run too many
        for (x, y, z) in [(-1, 0, 0), (2048, 0, 0), (0, i32::MAX, 0), (0, i32::MIN, 0), (i32::MIN, 0, i32::MAX), (0, 256, 0)] {
            w.take_chunk(&flat(x, y, z));
        }
        assert_eq!(w.edited.len(), before, "none of these is a chunk of this world");
        for (x, y, z) in [(5, i32::MAX, 5), (5, i32::MIN, 5), (5, 5000, 5)] {
            w.apply_remote_edit(IVec3 { x, y, z }, STONE);
        }
        assert_eq!(w.edited.len(), before);
        w.apply_remote_edit(IVec3 { x: i32::MIN, y: 300, z: i32::MAX }, STONE);
        assert_eq!(w.edited.len(), before + 1, "far away is only around the corner");

        let mut dice = 88172645463325252u64;
        let mut noise = |len: usize| -> Vec<u8> {
            (0..len).map(|_| {
                dice ^= dice << 13;
                dice ^= dice >> 7;
                dice ^= dice << 17;
                dice as u8
            }).collect()
        };
        for len in 0..400 {
            let junk = noise(len);
            w.take_chunk(&junk);
            w.take_places(&junk);
            w.take_places(&[u32::MAX.to_le_bytes().to_vec(), junk].concat());
        }
        assert!(w.villages.is_empty() && w.visited_villages.is_empty(), "no village is at a random place");
        // A real village, with far too many torches in impossible places (#364).
        let (_, ax, az) = worldgen::worldgen_settlement_near(500, 500, 4000, 4242).unwrap();
        let mut places = 1u32.to_le_bytes().to_vec();
        for n in [ax, az, i32::MAX, i32::MIN] {
            places.extend_from_slice(&n.to_le_bytes());
        }
        places.extend_from_slice(&[9, 7, 1, 255]);
        places.extend(noise(510));
        places.extend_from_slice(&0u32.to_le_bytes());
        places.extend(noise(40_001)); // land in colour, and half a region
        w.take_places(&places);
        let torches = &w.villages[&(ax, az)].torches;
        assert!(torches.len() <= 8 && torches.iter().all(|t| (t.0 - ax).abs().max((t.1 - az).abs()) <= 48), "{torches:?}");
        assert!(w.region_sat.iter().all(|(k, _)| (0..256).contains(&k.x) && (0..256).contains(&k.z)));
        w.spread_colour(0.1);
        assert!(w.colour_circles().iter().flatten().all(|v| v.is_finite()));
        let whole = std::mem::take(&mut w.villages);
        for n in 0..places.len().min(700) {
            w.take_places(&places[..n]); // cut short anywhere
        }
        w.villages = whole;
        w.take_places(&0u32.to_le_bytes().repeat(2));
        assert!(w.villages.is_empty() && w.region_sat.is_empty());
        let start = std::time::Instant::now();
        (0..100).for_each(|_| w.take_places(&0u32.to_le_bytes().repeat(2)));
        assert!(start.elapsed().as_millis() < 500, "news without a change took {:?}", start.elapsed() / 100);

        for i in 0..MOST_CHUNKS as i32 + 500 {
            w.take_chunk(&flat(i % 2048, 3, i / 2048));
        }
        assert_eq!(w.edited.len(), MOST_CHUNKS);
    }
}
