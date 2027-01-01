use super::*;

/// Chests a host opens for others.
const MOST_CHESTS_FOR_OTHERS: usize = 10_000;
/// Chests a guest keeps in mind.
const MOST_CHESTS: usize = 100_000;

// #109 per-chest container state, keyed in the world by the chest block's world
// position. Contents roll lazily from seed+position, then persist through chests.dat.
/// What can be in a chest: name, the fewest and the most.
type Loot = &'static [(&'static str, u16, u16)];
const EPIC_LOOT: Loot = &[
    ("iron_sword", 1, 1),
    ("iron_pickaxe", 1, 1),
    ("iron_ingot", 2, 5),
    ("crystal_shard", 2, 5),
    ("color_dust", 4, 8),
    ("glow_dust", 3, 6),
    ("honey_cake", 2, 4),
    ("crystal_lamp", 1, 2),
];
const RUIN_LOOT: Loot = &[
    ("iron_ingot", 1, 2),
    ("crystal_shard", 1, 3),
    ("color_dust", 2, 5),
    ("glow_dust", 1, 3),
    ("honey_cake", 1, 2),
    ("torch", 4, 8),
    ("coal", 1, 3),
];
const COMMON_LOOT: Loot = &[
    ("oak_planks", 4, 8),
    ("torch", 2, 6),
    ("berry_cluster", 2, 4),
    ("stick", 4, 8),
    ("coal", 1, 3),
    ("mushroom", 1, 2),
];

#[derive(Clone)]
pub(super) struct ChestData {
    pub(super) slots: [ItemStack; CHEST_SLOTS],
    pub(super) filled: bool,
}

impl Default for ChestData {
    fn default() -> ChestData {
        ChestData {
            slots: [ItemStack::default(); CHEST_SLOTS],
            filled: false,
        }
    }
}

impl ChestData {
    /// Onto stacks of the same item first, then into empty slots. Returns how many are left.
    fn put(&mut self, stack: ItemStack, max: u16) -> u16 {
        let mut left = stack.count;
        for s in self.slots.iter_mut().filter(|s| !s.is_empty() && s.item == stack.item && s.count < max) {
            let take = left.min(max - s.count);
            s.count += take;
            left -= take;
        }
        for s in self.slots.iter_mut().filter(|s| s.is_empty()) {
            let take = left.min(max);
            if take > 0 {
                *s = ItemStack { count: take, ..stack };
                left -= take;
            }
        }
        left
    }

    fn has_contents(&self) -> bool {
        self.slots.iter().any(|slot| !slot.is_empty())
    }
}

impl<'c> World<'c> {
    // splitmix64 finaliser: a stable, seed+position-derived hash for deterministic
    // loot. Self-contained so it does not perturb self.rng.
    fn chest_hash(seed: u64, w: IVec3, salt: u64) -> u64 {
        let mut z = seed
            ^ (w.x as i64 as u64).wrapping_mul(0x9E3779B97F4A7C15)
            ^ (w.y as i64 as u64).wrapping_mul(0xC2B2AE3D27D4EB4F)
            ^ (w.z as i64 as u64).wrapping_mul(0x165667B19E3779F9)
            ^ salt.wrapping_mul(0xD6E8FEB86659FD93);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    fn roll_chest_loot(&self, w: IVec3) -> [ItemStack; CHEST_SLOTS] {
        let mut out = [ItemStack::default(); CHEST_SLOTS];
        let is_epic = worldgen::worldgen_epic_landmark_near(w.x, w.z, 16, self.seed)
            .map(|(_, ax, _ay, az)| {
                Self::wrap_signed_block(ax - w.x).abs() <= 12
                    && Self::wrap_signed_block(az - w.z).abs() <= 12
            })
            .unwrap_or(false);
        let is_ruin = worldgen::worldgen_dangerous_site_near(w.x, w.z, 8, self.seed)
            // #179: nearest-image so a ruin whose footprint straddles the seam is
            // still recognized (raw ax - w.x would be ~32764 and the chest would
            // roll common village loot instead of ruin loot).
            .map(|(ax, _ay, az)| {
                Self::wrap_signed_block(ax - w.x).abs() <= 6
                    && Self::wrap_signed_block(az - w.z).abs() <= 6
            })
            .unwrap_or(false);
        let table = if is_epic { EPIC_LOOT } else if is_ruin { RUIN_LOOT } else { COMMON_LOOT };
        for slot in 0..CHEST_SLOTS {
            let Some(h) = self.chest_slot_roll(w, slot) else { continue };
            let (name, lo, hi) = table[(h >> 8) as usize % table.len()];
            let id = self.item_id_by_name(name);
            if id == 0 {
                continue;
            }
            let span = (hi - lo + 1) as u64;
            let count = lo + ((h >> 24) % span) as u16;
            out[slot] = ItemStack {
                item: id,
                count,
                durability: 0xFFFF,
            };
        }
        out
    }

    /// The dice for one slot of a chest. None: it stays empty.
    fn chest_slot_roll(&self, w: IVec3, slot: usize) -> Option<u64> {
        Some(Self::chest_hash(self.seed, w, slot as u64 + 1)).filter(|h| h % 3 != 0)
    }

    pub(super) fn loot_exists(&self) -> bool {
        [EPIC_LOOT, RUIN_LOOT, COMMON_LOOT].iter().flat_map(|t| t.iter()).all(|l| self.item_id_by_name(l.0) != 0)
    }

    /// Is there anything in a chest that nobody has opened? What it is depends on where the
    /// chest stands, and finding that out takes long. That there is something does not.
    fn unopened_has_contents(&self, w: IVec3) -> bool {
        if self.all_loot_exists {
            return (0..CHEST_SLOTS).any(|slot| self.chest_slot_roll(w, slot).is_some());
        }
        self.roll_chest_loot(w).iter().any(|slot| !slot.is_empty())
    }

    pub(super) fn ensure_chest(&mut self, w: IVec3) {
        let key = (w.x, w.y, w.z);
        let needs_fill = match self.chests.get(&key) {
            Some(c) => !c.filled,
            None => true,
        };
        if needs_fill {
            let slots = self.roll_chest_loot(w);
            self.chests.insert(
                key,
                ChestData {
                    slots,
                    filled: true,
                },
            );
        }
    }

    // Meshing can answer this without materializing unopened chest state: untouched
    // barrels use the same deterministic roll they will receive on first open.
    pub(super) fn chest_has_contents(&self, w: IVec3) -> bool {
        let w = Self::canon_block(w);
        self.chests
            .get(&(w.x, w.y, w.z))
            .filter(|data| data.filled)
            .map(ChestData::has_contents)
            .unwrap_or_else(|| self.unopened_has_contents(w))
    }

    /// Does somebody keep things in this chest, or other ones than it was born with?
    pub(super) fn is_somebodys_chest(&self, w: IVec3) -> bool {
        let same = |a: &ItemStack, b: &ItemStack| (a.item, a.count) == (b.item, b.count);
        self.chests.get(&(w.x, w.y, w.z)).filter(|c| c.filled && c.has_contents())
            .is_some_and(|c| !c.slots.iter().zip(&self.roll_chest_loot(w)).all(|(a, b)| same(a, b)))
    }

    /// A chest went with its block.
    pub(super) fn forget_chest(&mut self, w: IVec3) {
        if self.chests.remove(&(w.x, w.y, w.z)).is_some() {
            self.tell(News::Chest(w));
        }
    }

    fn dirty_chest_if_occupancy_changed(&mut self, w: IVec3, was_nonempty: bool) {
        let w = Self::canon_block(w);
        if self.chest_has_contents(w) == was_nonempty {
            return;
        }
        let cc = Self::canon_chunk(Self::to_chunk(w));
        self.mark_dirty(cc);
        self.urgent_dirty.insert(cc);
    }

    pub(super) fn spill_chest_on_break(&mut self, t: IVec3) {
        if self.last_chest_open == Some(t) {
            self.last_chest_open = None;
        }
        if self.asks_the_host() {
            self.did(Deed::Break { at: t });
            return;
        }
        self.ensure_chest(t);
        if let Some(data) = self.chests.get(&(t.x, t.y, t.z)).cloned() {
            let mut leftover = ChestData::default();
            leftover.filled = true;
            let mut any_left = false;
            for (i, s) in data.slots.iter().enumerate() {
                if s.is_empty() {
                    continue;
                }
                let mut remaining = s.count;
                while remaining > 0 {
                    let one = ItemStack {
                        item: s.item,
                        count: 1,
                        durability: s.durability,
                    };
                    let placed = self.inv.as_mut().map(|inv| inv.add(one)).unwrap_or(false);
                    if !placed {
                        break;
                    }
                    remaining -= 1;
                }
                if remaining > 0 {
                    leftover.slots[i] = ItemStack {
                        item: s.item,
                        count: remaining,
                        durability: s.durability,
                    };
                    any_left = true;
                }
            }
            if any_left {
                self.chests.insert((t.x, t.y, t.z), leftover);
            } else {
                self.chests.remove(&(t.x, t.y, t.z));
            }
            self.tell(News::Chest(t));
        }
    }

    pub(super) fn toggle_chest_open(&mut self, target: IVec3) {
        if self.last_chest_open == Some(target) {
            self.last_chest_open = None;
        } else {
            self.ensure_chest(target);
            self.last_chest_open = Some(target);
            self.fx(1, target, 0);
        }
    }

    pub fn chest_slots(&mut self, w: IVec3) -> Option<[ItemStack; CHEST_SLOTS]> {
        if self.block_at(w) != CHEST {
            return None;
        }
        self.ensure_chest(w);
        self.chests.get(&(w.x, w.y, w.z)).map(|c| c.slots)
    }

    pub fn chest_take(&mut self, w: IVec3, slot: usize) -> bool {
        if slot >= CHEST_SLOTS || self.block_at(w) != CHEST {
            return false;
        }
        self.ensure_chest(w);
        let key = (w.x, w.y, w.z);
        let was_nonempty = self.chest_has_contents(w);
        let src = match self.chests.get(&key) {
            Some(c) => c.slots[slot],
            None => return false,
        };
        if src.is_empty() {
            return false;
        }
        if self.asks_the_host() {
            // Only what there is room for now, the rest stays where it is.
            let room = self.inv.clone().map_or(0, |mut inv| src.count - Self::add_to(&mut inv, src));
            if room > 0 {
                let part = ItemStack { count: room, ..src };
                self.did(Deed::Take { at: w, slot: slot as u8, stack: part });
            }
            return room > 0;
        }
        let Some(inv) = self.inv.as_mut() else { return false };
        let remaining = Self::add_to(inv, src);
        let moved = remaining != src.count;
        if moved {
            let c = self.chests.get_mut(&key).expect("chest present");
            if remaining == 0 {
                c.slots[slot] = ItemStack::default();
            } else {
                c.slots[slot].count = remaining;
            }
            let nm = self.item_name(src.item);
            self.notify_quest("collect_item", &nm);
            self.dirty_chest_if_occupancy_changed(w, was_nonempty);
            self.tell(News::Chest(w));
        }
        moved
    }

    pub fn chest_deposit(&mut self, w: IVec3, inv_slot: usize) -> bool {
        if inv_slot >= BF_INVENTORY_SLOTS || self.block_at(w) != CHEST {
            return false;
        }
        self.ensure_chest(w);
        let key = (w.x, w.y, w.z);
        let was_nonempty = self.chest_has_contents(w);
        let held = match self.inv.as_ref() {
            Some(i) => i.get(inv_slot),
            None => return false,
        };
        if held.is_empty() {
            return false;
        }
        let max = self.max_stack(held.item);
        let asks = self.asks_the_host();
        let c = self.chests.get_mut(&key).expect("chest present");
        // A guest only tries whether it fits. The host puts it in.
        let remaining = if asks { c.clone().put(held, max) } else { c.put(held, max) };
        let moved = remaining != held.count;
        if moved {
            if let Some(inv) = self.inv.as_mut() {
                if remaining == 0 {
                    inv.set(inv_slot, ItemStack::default());
                } else {
                    let mut s = held;
                    s.count = remaining;
                    inv.set(inv_slot, s);
                }
            }
            if asks {
                let part = ItemStack { count: held.count - remaining, ..held };
                self.did(Deed::Put { at: w, slot: inv_slot as u8, stack: part });
            } else {
                self.dirty_chest_if_occupancy_changed(w, was_nonempty);
                self.tell(News::Chest(w));
            }
        }
        moved
    }

    pub(super) fn max_stack(&self, item: ItemId) -> u16 {
        self.content.map(|c| c.item_max_stack(item)).filter(|&m| m > 0).unwrap_or(64)
    }

    /// Returns how many did not fit.
    pub(super) fn add_to(inv: &mut Inventory, stack: ItemStack) -> u16 {
        (0..stack.count).find(|_| !inv.add(ItemStack { count: 1, ..stack })).map_or(0, |n| stack.count - n)
    }

    // ---- playing together (#359) -----------------------------------------

    /// For a guest, unless somebody took it first.
    pub(super) fn take_for_guest(&mut self, w: IVec3, slot: u8, seen: ItemStack) -> Vec<ItemStack> {
        let gets = self.at_chest(w, |c| match c.slots.get_mut(slot as usize) {
            Some(s) if s.item == seen.item && s.durability == seen.durability => {
                let count = s.count.min(seen.count);
                s.count -= count;
                vec![ItemStack { count, ..seen }]
            }
            _ => Vec::new(),
        });
        gets.unwrap_or_default()
    }

    /// Returns what does not fit.
    pub(super) fn put_for_guest(&mut self, w: IVec3, stack: ItemStack) -> Vec<ItemStack> {
        let max = self.max_stack(stack.item);
        if !self.is_real(stack) {
            return vec![stack];
        }
        let left = self.at_chest(w, |c| ItemStack { count: c.put(stack, max), ..stack });
        vec![left.unwrap_or(stack)]
    }

    /// All at once, so nobody can put something in between.
    pub(super) fn break_for_guest(&mut self, w: IVec3) -> Option<Vec<ItemStack>> {
        let found = self.at_chest(w, |c| std::mem::take(&mut c.slots).to_vec())?;
        self.set_block_remote(w, AIR, true);
        Some(found)
    }

    /// None when there is no chest, or guests have opened more than enough of them.
    fn at_chest<T>(&mut self, w: IVec3, f: impl FnOnce(&mut ChestData) -> T) -> Option<T> {
        let known = self.chests.contains_key(&(w.x, w.y, w.z));
        if self.block_anywhere(w) != CHEST || (!known && self.chests.len() >= MOST_CHESTS_FOR_OTHERS) {
            return None;
        }
        self.ensure_chest(w);
        let was_nonempty = self.chest_has_contents(w);
        let c = self.chests.get_mut(&(w.x, w.y, w.z)).expect("chest present");
        let out = f(c);
        c.slots.iter_mut().filter(|s| s.is_empty()).for_each(|s| *s = ItemStack::default());
        self.dirty_chest_if_occupancy_changed(w, was_nonempty);
        self.tell(News::Chest(w));
        Some(out)
    }

    /// Everything anyone has opened, and what is in it.
    pub(crate) fn known_chests(&self) -> Vec<IVec3> {
        self.chests.iter().filter(|(_, c)| c.filled).map(|(&(x, y, z), _)| IVec3 { x, y, z }).collect()
    }

    /// What is in a chest, None when it is as nobody has touched it.
    pub(crate) fn chest_contents(&self, w: IVec3) -> Option<[ItemStack; CHEST_SLOTS]> {
        self.chests.get(&(w.x, w.y, w.z)).filter(|c| c.filled).map(|c| c.slots)
    }

    pub(crate) fn set_chest_contents(&mut self, w: IVec3, slots: Option<[ItemStack; CHEST_SLOTS]>) {
        let key = (w.x, w.y, w.z);
        if Self::canon_block(w) != w || (self.chests.len() >= MOST_CHESTS && !self.chests.contains_key(&key)) {
            return;
        }
        let was_nonempty = self.chest_has_contents(w);
        match slots {
            Some(slots) => drop(self.chests.insert(key, ChestData { slots, filled: true })),
            None => drop(self.chests.remove(&key)),
        }
        self.dirty_chest_if_occupancy_changed(w, was_nonempty);
    }

    pub fn chest_open_pos(&mut self) -> Option<IVec3> {
        if let Some(p) = self.last_chest_open {
            if self.block_at(p) != CHEST {
                self.last_chest_open = None;
            }
        }
        self.last_chest_open
    }

    pub fn close_chest(&mut self) {
        self.last_chest_open = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content");

    #[test]
    fn chest_mesh_dirties_only_when_empty_state_changes() {
        let mut content = ContentRegistry::new();
        assert!(content.load(CONTENT));
        let mut world = World::new(None);
        world.set_content(&content);
        let pos = IVec3 { x: 8, y: 8, z: 8 };
        world.set_block_internal(pos, CHEST);
        let item = world.item_id_by_name("dirt");
        assert_ne!(item, 0);

        let mut data = ChestData {
            slots: [ItemStack::default(); CHEST_SLOTS],
            filled: true,
        };
        data.slots[0] = ItemStack {
            item,
            count: 1,
            durability: 0xFFFF,
        };
        data.slots[1] = data.slots[0];
        world.chests.insert((pos.x, pos.y, pos.z), data);
        let cc = World::to_chunk(pos);

        world.dirty.clear();
        world.urgent_dirty.clear();
        assert!(world.chest_take(pos, 0));
        assert!(!world.dirty.contains(&cc), "still-filled barrel does not remesh");

        assert!(world.chest_take(pos, 1));
        assert!(world.dirty.contains(&cc));
        assert!(world.urgent_dirty.contains(&cc));

        world.dirty.clear();
        world.urgent_dirty.clear();
        let inv_slot = (0..BF_INVENTORY_SLOTS)
            .find(|&slot| world.inv.as_ref().unwrap().get(slot).item == item)
            .expect("taken item is in inventory");
        assert!(world.chest_deposit(pos, inv_slot));
        assert!(world.dirty.contains(&cc), "first deposit lights an empty barrel");

        world.dirty.clear();
        world.urgent_dirty.clear();
        world.debug_give(item, 1);
        let inv_slot = (0..BF_INVENTORY_SLOTS)
            .find(|&slot| world.inv.as_ref().unwrap().get(slot).item == item)
            .expect("given item is in inventory");
        assert!(world.chest_deposit(pos, inv_slot));
        assert!(!world.dirty.contains(&cc), "filled-to-filled deposit does not remesh");
    }

    /// A player can put a million chests into a world (#368), and the mesher asks each of them.
    #[test]
    fn a_hundred_thousand_chests_are_asked_in_no_time() {
        let mut content = ContentRegistry::new();
        assert!(content.load(CONTENT));
        let mut world = World::new(None);
        world.set_content(&content);
        world.seed = 11;
        // The same answer as the loot itself gives, also beside ruins and boss places.
        let boss = (-12..12).flat_map(|x| (-12..12).map(move |z| IVec3 { x: 6621 + x, y: 18, z: 30886 + z }));
        let mut empty = 0;
        for w in boss.chain((0..1500).map(|i| IVec3 { x: i * 37 % 32768, y: i % 90, z: i * 101 % 32768 })) {
            let full = world.roll_chest_loot(w).iter().any(|slot| !slot.is_empty());
            assert_eq!(world.chest_has_contents(w), full, "{w:?}");
            empty += usize::from(!full);
        }
        println!("{empty} of them are empty");
        let start = std::time::Instant::now();
        let full = (0..100_000).filter(|i| world.chest_has_contents(IVec3 { x: i % 100, y: i / 10_000, z: i / 100 % 100 })).count();
        assert!(full > 90_000);
        assert!(start.elapsed() < std::time::Duration::from_millis(500), "it takes {:?}", start.elapsed());
        // Without the items there is no loot to be had.
        assert!(!World::new(None).chest_has_contents(IVec3 { x: 1, y: 2, z: 3 }));
    }

    #[test]
    fn unopened_seed11_boss_barrel_reports_contents_before_materializing() {
        let mut content = ContentRegistry::new();
        assert!(content.load(CONTENT));
        let mut world = World::new(None);
        world.set_content(&content);
        world.seed = 11;
        let pos = IVec3 {
            x: 6621,
            y: 18,
            z: 30886,
        };
        assert!(world.chest_has_contents(pos));
        assert!(!world.chests.contains_key(&(pos.x, pos.y, pos.z)));
        world.ensure_chest(pos);
        assert!(world.chest_has_contents(pos));
    }
}
