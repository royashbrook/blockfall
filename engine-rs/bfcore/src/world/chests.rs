use super::*;

/// Chests a guest keeps in mind.
const MOST_CHESTS: usize = 100_000;

// #109 per-chest container state, keyed in the world by the chest block's world
// position. Contents roll lazily from seed+position, then persist through chests.dat.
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

/// What a player who is a guest wants done with a chest. The host does it, one request
/// after the other, so two people at one chest can't take the same thing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ChestWish {
    /// This much of what the guest saw in the slot.
    Take(u8, ItemStack),
    /// Out of the guest's backpack already.
    Put(ItemStack),
    /// The guest breaks it.
    Empty,
}

/// What the session has to hear about chests.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ChestNews {
    Changed(IVec3),
    Wish(IVec3, ChestWish),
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
        let table: &[(&str, u16, u16)] = if is_epic {
            &[
                ("iron_sword", 1, 1),
                ("iron_pickaxe", 1, 1),
                ("iron_ingot", 2, 5),
                ("crystal_shard", 2, 5),
                ("color_dust", 4, 8),
                ("glow_dust", 3, 6),
                ("honey_cake", 2, 4),
                ("crystal_lamp", 1, 2),
            ]
        } else if is_ruin {
            &[
                ("iron_ingot", 1, 2),
                ("crystal_shard", 1, 3),
                ("color_dust", 2, 5),
                ("glow_dust", 1, 3),
                ("honey_cake", 1, 2),
                ("torch", 4, 8),
                ("coal", 1, 3),
            ]
        } else {
            &[
                ("oak_planks", 4, 8),
                ("torch", 2, 6),
                ("berry_cluster", 2, 4),
                ("stick", 4, 8),
                ("coal", 1, 3),
                ("mushroom", 1, 2),
            ]
        };
        for slot in 0..CHEST_SLOTS {
            let h = Self::chest_hash(self.seed, w, slot as u64 + 1);
            if h % 3 == 0 {
                continue;
            }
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
            .unwrap_or_else(|| self.roll_chest_loot(w).iter().any(|slot| !slot.is_empty()))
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
            self.tell_about_chest(ChestNews::Wish(t, ChestWish::Empty));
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
            self.tell_about_chest(ChestNews::Changed(t));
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
                self.tell_about_chest(ChestNews::Wish(w, ChestWish::Take(slot as u8, part)));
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
            self.tell_about_chest(ChestNews::Changed(w));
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
                self.tell_about_chest(ChestNews::Wish(w, ChestWish::Put(part)));
            } else {
                self.dirty_chest_if_occupancy_changed(w, was_nonempty);
                self.tell_about_chest(ChestNews::Changed(w));
            }
        }
        moved
    }

    fn max_stack(&self, item: ItemId) -> u16 {
        self.content.map(|c| c.item_max_stack(item)).filter(|&m| m > 0).unwrap_or(64)
    }

    /// Returns how many did not fit.
    fn add_to(inv: &mut Inventory, stack: ItemStack) -> u16 {
        (0..stack.count).find(|_| !inv.add(ItemStack { count: 1, ..stack })).map_or(0, |n| stack.count - n)
    }

    // ---- playing together (#359) -----------------------------------------

    fn asks_the_host(&self) -> bool {
        self.guest && self.chest_cb.is_some()
    }

    fn tell_about_chest(&mut self, news: ChestNews) {
        if let Some(cb) = self.chest_cb.as_mut() {
            cb(news);
        }
    }

    pub fn set_chest_callback(&mut self, cb: ChestCb) {
        self.chest_cb = Some(cb);
    }

    /// As the host: do what a guest wishes. Returns what the guest gets, which for Put is
    /// what did not fit.
    pub(crate) fn grant_chest_wish(&mut self, w: IVec3, wish: ChestWish) -> Vec<ItemStack> {
        let w = Self::canon_block(w);
        let back = match wish {
            ChestWish::Put(stack) => vec![stack],
            _ => Vec::new(),
        };
        // The guest may be far away, where nothing is loaded here.
        let cc = Self::to_chunk(w);
        let [x, y, z] = [w.x, w.y, w.z].map(|v| Self::mod16(v) as usize);
        let block = match self.store.get(cc) {
            Some(ch) => ch.get(x, y, z),
            None if self.takes_from_others(w.y, cc) => self.gen_chunk(cc).map_or(AIR, |ch| ch.get(x, y, z)),
            None => AIR,
        };
        let max = match wish {
            ChestWish::Take(_, s) | ChestWish::Put(s) => self.max_stack(s.item),
            ChestWish::Empty => 0,
        };
        // A stack that no backpack can hold is not from one.
        let real = |s: ItemStack| s.count <= max && self.content.is_none_or(|c| c.item_by_id(s.item).is_some());
        if block != CHEST || !back.iter().all(|&s| real(s)) {
            return back;
        }
        self.ensure_chest(w);
        let was_nonempty = self.chest_has_contents(w);
        let c = self.chests.get_mut(&(w.x, w.y, w.z)).expect("chest present");
        let mut gets = match wish {
            ChestWish::Take(slot, seen) => match c.slots.get_mut(slot as usize) {
                Some(s) if s.item == seen.item && s.durability == seen.durability => {
                    let count = s.count.min(seen.count);
                    s.count -= count;
                    vec![ItemStack { count, ..seen }]
                }
                _ => return Vec::new(), // somebody was faster
            },
            ChestWish::Put(stack) => vec![ItemStack { count: c.put(stack, max), ..stack }],
            ChestWish::Empty => std::mem::take(&mut c.slots).to_vec(),
        };
        c.slots.iter_mut().filter(|s| s.is_empty()).for_each(|s| *s = ItemStack::default());
        gets.retain(|s| !s.is_empty());
        self.dirty_chest_if_occupancy_changed(w, was_nonempty);
        self.tell_about_chest(ChestNews::Changed(w));
        gets
    }

    /// As a guest: what the host gave us, or gave back.
    pub(crate) fn take_from_host(&mut self, wish: ChestWish, gets: Vec<ItemStack>) {
        for stack in gets {
            self.owed.push(stack);
            if !matches!(wish, ChestWish::Put(_)) {
                let name = self.item_name(stack.item);
                self.notify_quest("collect_item", &name);
            }
        }
        self.pay_what_is_owed();
    }

    /// Into the backpack with what had no room in it before.
    pub(super) fn pay_what_is_owed(&mut self) {
        if let Some(inv) = self.inv.as_mut() {
            for stack in self.owed.iter_mut() {
                stack.count = Self::add_to(inv, *stack);
            }
            self.owed.retain(|s| s.count > 0);
        }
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
