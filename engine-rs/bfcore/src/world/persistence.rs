use super::save_files::{damaged, read_save, write_save, SaveFiles, JOURNAL};
use super::*;
use std::io;

/// Seconds of play between two saves.
const EVERY_SECONDS: f64 = 60.0;
/// And after a guest has moved things between their backpack and this world. If this game
/// crashes, the guest keeps what they have, so what is gone here must not come back.
const SOON_SECONDS: f64 = 3.0;

impl<'c> World<'c> {
    /// try_save, for callers that only need to know whether it worked.
    pub fn save(&mut self, dir: &str) -> bool {
        self.try_save(dir).is_ok()
    }

    /// try_load, for callers that only need to know whether it worked.
    pub fn load(&mut self, dir: &str) -> bool {
        self.try_load(dir).is_ok()
    }

    /// Save the world, all of it or nothing, and be done when this returns.
    // A guest has nothing to save: their own world was saved when they joined, and the
    // one on screen is the host's.
    pub fn try_save(&mut self, dir: &str) -> io::Result<()> {
        if self.guest {
            return Ok(());
        }
        // If an autosave just failed, its chunks are unsaved again and go in this one.
        let _ = self.finish_saving();
        self.finish_big_change();
        let chunks = self.take_unsaved(dir);
        let result = write_save(dir, &self.save_files(&chunks), &self.damaged);
        self.terminal.undos_unsaved = result.is_err();
        self.saves += 1;
        self.note_save(&result);
        match &result {
            Ok(()) => self.damaged.clear(),
            Err(e) => {
                self.unsaved.extend(chunks);
                self.tell_not_saved(e);
            }
        }
        result
    }

    fn tell_not_saved(&mut self, e: &io::Error) {
        self.toast(match e.kind() {
            io::ErrorKind::StorageFull => "The disk is full! Your world was not saved.",
            _ => "Your world could not be saved!",
        });
    }

    /// Save every minute of play. The files are put together here, which takes well
    /// under a millisecond, and written on their own thread, so no frame waits for the
    /// disk. Returns how a save went on the first frame after it is done.
    pub fn autosave(&mut self, dt: f64) -> Option<io::Result<()>> {
        self.since_autosave += dt;
        if self.saving.is_none() && self.since_autosave >= EVERY_SECONDS && !self.is_changing_blocks() {
            self.start_saving().ok()?;
        }
        self.look_after_saving()
    }

    /// Begin to write a save on its own thread. Returns its number, for how_was_save.
    pub(super) fn start_saving(&mut self) -> Result<u64, String> {
        debug_assert!(self.saving.is_none());
        self.since_autosave = 0.0;
        let dir = self.save_dir.clone().ok_or("this world has no folder to be saved in.")?;
        let chunks = self.take_unsaved(&dir);
        let files = self.save_files(&chunks);
        self.terminal.undos_unsaved = false;
        let damaged = self.damaged.clone();
        let thread = std::thread::spawn(move || write_save(&dir, &files, &damaged));
        self.saving = Some((thread, chunks));
        self.saves += 1;
        Ok(self.saves)
    }

    pub(super) fn is_saving(&self) -> bool {
        self.saving.is_some()
    }

    /// How a save went, once it is done.
    pub(super) fn look_after_saving(&mut self) -> Option<io::Result<()>> {
        if !self.saving.as_ref()?.0.is_finished() {
            return None;
        }
        let result = self.finish_saving();
        if let Err(e) = &result {
            self.tell_not_saved(e);
        }
        Some(result)
    }

    /// None: it is not done yet.
    pub(super) fn how_was_save(&self, number: u64) -> Option<Result<(), String>> {
        let (last, result) = &self.last_save;
        (*last >= number).then(|| result.clone())
    }

    fn note_save(&mut self, result: &io::Result<()>) {
        let why = |e: &io::Error| match e.kind() {
            io::ErrorKind::StorageFull => "the disk is full.".to_string(),
            _ => format!("{e}."),
        };
        self.last_save = (self.saves, result.as_ref().map(|_| ()).map_err(why));
        if result.is_ok() {
            self.numbers_are_saved();
        }
    }

    pub(super) fn save_soon(&mut self) {
        self.since_autosave = self.since_autosave.max(EVERY_SECONDS - SOON_SECONDS);
    }

    /// Wait for the save that is being written, if there is one.
    pub fn finish_saving(&mut self) -> io::Result<()> {
        let Some((thread, chunks)) = self.saving.take() else {
            return Ok(());
        };
        let result = thread
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("the save stopped halfway")));
        self.note_save(&result);
        match result {
            Ok(()) => self.damaged.clear(),
            Err(_) => {
                self.unsaved.extend(chunks);
                self.terminal.undos_unsaved = true;
            }
        }
        result
    }

    /// The edited chunks a save in `dir` has to write. All of them if this world was not
    /// kept there before, or the folder was emptied since.
    fn take_unsaved(&mut self, dir: &str) -> Vec<ChunkCoord> {
        if self.saved_in.as_deref() != Some(dir)
            || !std::path::Path::new(&format!("{dir}/world.meta")).exists()
        {
            self.unsaved = self.edited.clone();
            self.saved_in = Some(dir.to_string());
            self.terminal.undos_unsaved = true;
        }
        self.terminal.undos_in_save |= !self.terminal.undos.is_empty();
        self.catch_up_with_numbers();
        self.unsaved.drain().collect()
    }

    /// Load the world in `dir`, with everything in it that can be read. `lost` says what
    /// could not. NotFound: nothing was ever saved there. InvalidData: there is no telling
    /// which world it is, because world.meta is damaged. Any other error: the disk did not
    /// give us a file that may be fine. After an error no world is loaded.
    pub fn try_load(&mut self, dir: &str) -> io::Result<()> {
        let _ = self.finish_saving();
        let files = read_save(dir)?;
        self.clear_world();
        self.saved_in = Some(dir.to_string());
        let result = self.read_files(&files);
        if let Some(undo) = files.get(terminal::UNDO_FILE).filter(|_| result.is_ok()) {
            self.open_undo(undo);
        }
        if result.is_err() {
            self.clear_world();
        } else if !self.open_numbers(dir, files.get(terminal::NUMBERS_FILE)) {
            self.note_damage(terminal::NUMBERS_FILE, files.get(terminal::NUMBERS_FILE), "the numbers you changed");
        }
        result
    }

    /// What the last load could not bring back, in words for the player.
    pub fn lost(&self) -> &[&'static str] {
        &self.lost
    }

    /// A file was damaged, or is gone. What it held is kept, for the first save to put
    /// beside the file before it replaces it.
    fn note_damage(&mut self, name: &str, bytes: Option<&Vec<u8>>, held: &'static str) {
        if let Some(bytes) = bytes {
            self.damaged.push((name.to_string(), bytes.clone()));
        }
        if !self.lost.contains(&held) {
            self.lost.push(held);
        }
    }

    // Only player-EDITED chunks are persisted; pure-procedural chunks regen from seed.
    fn save_files(&self, chunks: &[ChunkCoord]) -> SaveFiles {
        let mut files = SaveFiles::new();
        {
            let mut buf: Vec<u8> = Vec::new();
            buf.extend_from_slice(b"BFWM");
            buf.extend_from_slice(&self.seed.to_le_bytes());
            let rc = self.region_sat.len() as u32;
            buf.extend_from_slice(&rc.to_le_bytes());
            for (k, v) in self.region_sat.iter() {
                buf.extend_from_slice(&k.x.to_le_bytes());
                buf.extend_from_slice(&k.z.to_le_bytes());
                buf.extend_from_slice(&v.to_le_bytes());
            }
            // #263: append instead of changing the legacy BFWM prefix/layout, so
            // old saves still load and new saves resume at the exact world time.
            buf.extend_from_slice(b"BFTM");
            buf.extend_from_slice(&self.world_clock.to_le_bytes());
            // #364: this world began grey, in this village. Or it did not, and says so, so that
            // a missing end of the file is noticed.
            let (x, z) = self.first_village.unwrap_or(BEGAN_IN_COLOUR);
            buf.extend_from_slice(b"BFGV");
            buf.extend_from_slice(&x.to_le_bytes());
            buf.extend_from_slice(&z.to_le_bytes());
            files.push(("world.meta".into(), buf));
        }
        {
            let mut buf: Vec<u8> = Vec::new();
            buf.extend_from_slice(b"BFPL");
            buf.extend_from_slice(&self.pos.x.to_le_bytes());
            buf.extend_from_slice(&self.pos.y.to_le_bytes());
            buf.extend_from_slice(&self.pos.z.to_le_bytes());
            buf.extend_from_slice(&self.yaw.to_le_bytes());
            buf.extend_from_slice(&self.pitch.to_le_bytes());
            buf.push(self.mode as i32 as u8);
            buf.extend_from_slice(&self.health.to_le_bytes());
            buf.extend_from_slice(&self.hunger.to_le_bytes());
            buf.push(self.selected);
            for i in 0..BF_INVENTORY_SLOTS {
                let s = self.inv.as_ref().map(|inv| inv.get(i)).unwrap_or_default();
                buf.extend_from_slice(&s.item.to_le_bytes());
                buf.extend_from_slice(&s.count.to_le_bytes());
                buf.extend_from_slice(&s.durability.to_le_bytes());
            }
            buf.extend_from_slice(b"BFQ1");
            buf.extend_from_slice(&(self.active_quest as u32).to_le_bytes());
            buf.extend_from_slice(&(self.quests_completed as u32).to_le_bytes());
            buf.push(if self.all_quests_done { 1 } else { 0 });
            buf.extend_from_slice(&(self.obj_progress.len() as u32).to_le_bytes());
            for &v in &self.obj_progress {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            buf.extend_from_slice(&(K_ACHIEVEMENT_COUNT as u32).to_le_bytes());
            for i in 0..K_ACHIEVEMENT_COUNT {
                buf.push(if self.ach_done[i] { 1 } else { 0 });
                buf.extend_from_slice(&self.ach_progress[i].to_le_bytes());
            }
            buf.extend_from_slice(b"BFSP");
            buf.extend_from_slice(&self.spawn.x.to_le_bytes());
            buf.extend_from_slice(&self.spawn.y.to_le_bytes());
            buf.extend_from_slice(&self.spawn.z.to_le_bytes());
            // #324 optional side-quest trailer. IDs, rather than content-array
            // indices, keep saves stable if quest files are reordered.
            buf.extend_from_slice(b"BFSQ");
            let active_side_id = self
                .active_side_quest
                .and_then(|i| self.extra.and_then(|x| x.quests().get(i)))
                .map(|q| q.id)
                .unwrap_or(0);
            buf.extend_from_slice(&active_side_id.to_le_bytes());
            buf.extend_from_slice(&self.side_quest_giver_npc.to_le_bytes());
            buf.extend_from_slice(&self.side_quest_home_x.to_le_bytes());
            buf.extend_from_slice(&self.side_quest_home_z.to_le_bytes());
            buf.extend_from_slice(&(self.side_obj_progress.len() as u32).to_le_bytes());
            for &v in &self.side_obj_progress {
                buf.extend_from_slice(&v.to_le_bytes());
            }
            buf.extend_from_slice(&(self.side_quests_done.len() as u32).to_le_bytes());
            let mut done: Vec<u32> = self.side_quests_done.iter().copied().collect();
            done.sort_unstable();
            for id in done {
                buf.extend_from_slice(&id.to_le_bytes());
            }
            // #325 optional equipment trailer: head, body, feet.
            buf.extend_from_slice(b"BFEQ");
            for slot in self.equipment {
                buf.extend_from_slice(&slot.item.to_le_bytes());
                buf.extend_from_slice(&slot.count.to_le_bytes());
                buf.extend_from_slice(&slot.durability.to_le_bytes());
            }
            // #364 what waits until there is room for it, like a reward.
            buf.extend_from_slice(b"BFOW");
            buf.extend_from_slice(&(self.owed.len() as u32).to_le_bytes());
            for stack in &self.owed {
                buf.extend_from_slice(&stack.item.to_le_bytes());
                buf.extend_from_slice(&stack.count.to_le_bytes());
                buf.extend_from_slice(&stack.durability.to_le_bytes());
            }
            files.push(("player.dat".into(), buf));
        }
        for &cc in chunks {
            if let Some(ch) = self.store.get(cc) {
                files.push((Self::chunk_file(cc), ch.serialize()));
            }
        }
        {
            let mut buf: Vec<u8> = Vec::new();
            buf.extend_from_slice(b"BFCH");
            let filled: Vec<(&(i32, i32, i32), &ChestData)> =
                self.chests.iter().filter(|(_, c)| c.filled).collect();
            buf.extend_from_slice(&(filled.len() as u32).to_le_bytes());
            buf.extend_from_slice(&(CHEST_SLOTS as u32).to_le_bytes());
            for (&(x, y, z), c) in filled {
                buf.extend_from_slice(&x.to_le_bytes());
                buf.extend_from_slice(&y.to_le_bytes());
                buf.extend_from_slice(&z.to_le_bytes());
                for s in &c.slots {
                    buf.extend_from_slice(&s.item.to_le_bytes());
                    buf.extend_from_slice(&s.count.to_le_bytes());
                    buf.extend_from_slice(&s.durability.to_le_bytes());
                }
            }
            files.push(("chests.dat".into(), buf));
        }
        {
            let mut buf: Vec<u8> = Vec::new();
            buf.extend_from_slice(b"BFV3");
            buf.extend_from_slice(&(self.villages.len() as u32).to_le_bytes());
            for (&(ax, az), v) in self.villages.iter() {
                buf.extend_from_slice(&ax.to_le_bytes());
                buf.extend_from_slice(&az.to_le_bytes());
                buf.push(v.tier);
                buf.push(v.lights);
                buf.extend_from_slice(&v.wood_cells.to_le_bytes());
                buf.extend_from_slice(&v.progress.to_le_bytes());
                buf.push(u8::from(v.fortified));
            }
            // #364: where the torches are. A game from before that stops reading above.
            buf.extend_from_slice(b"BFTO");
            let lit = self.villages.iter().filter(|(_, v)| !v.torches.is_empty());
            buf.extend_from_slice(&(lit.clone().count() as u32).to_le_bytes());
            for (&at, v) in lit {
                buf.extend_from_slice(&at.0.to_le_bytes());
                buf.extend_from_slice(&at.1.to_le_bytes());
                buf.extend_from_slice(&Self::pack_torches(at, &v.torches));
            }
            files.push(("villages.dat".into(), buf));
        }
        // #182 world map + warp totems: explored bits + markers.
        files.push(("map.dat".into(), self.map_dat()));
        // #368: changed numbers, and the player's own commands.
        if let Some(numbers) = self.numbers_dat() {
            files.push((terminal::NUMBERS_FILE.into(), numbers));
        }
        if let Some(undo) = self.undo_dat() {
            files.push((terminal::UNDO_FILE.into(), undo));
        }
        files
    }

    // A file that was cut short counts up to the cut, and the rest keeps its default.
    // 0.1.0 leaves such files when it is killed during a save, and it opened them. Chests,
    // villages and map came later than the first saves, so those files may be missing.
    fn read_files(&mut self, files: &HashMap<String, Vec<u8>>) -> io::Result<()> {
        let meta = files.get("world.meta").ok_or_else(|| damaged("world.meta"))?;
        let mut r = ByteReader::new(meta);
        r.magic(b"BFWM");
        self.seed = r.u64().ok_or_else(|| damaged("world.meta"))?;
        if let Some(g) = self.gen.as_mut() {
            g.seed(self.seed);
        }
        let rc = r.u32().unwrap_or(0);
        for _ in 0..rc {
            let x = r.i32();
            let z = r.i32();
            let v = r.f32();
            if let (Some(x), Some(z), Some(v)) = (x, z, v) {
                self.region_sat.insert(RegionKey { x, z }, v);
            } else {
                break; // #216: truncated/garbage region count must not spin to EOF
            }
        }
        let colours = r.whole();
        let (mut clock_read, mut began) = (false, None);
        // #263: BFTM is an optional trailer. Saves written before it simply keep
        // the fresh-world clock, while corrupt/non-finite clocks are ignored.
        if r.trailer(b"BFTM") {
            if let Some(clock) = r.f64().filter(|clock| clock.is_finite() && *clock >= 0.0) {
                self.world_clock = clock;
            }
            clock_read = r.whole();
            if r.trailer(b"BFGV") {
                began = r.i32().zip(r.i32());
            }
        }
        self.begin_at(began.filter(|&at| at != BEGAN_IN_COLOUR));
        if !r.whole() {
            let held = match (colours, clock_read) {
                (false, _) => "the colors you brought back",
                (_, false) => "the time of day",
                _ => HOW_IT_BEGAN,
            };
            self.note_damage("world.meta", Some(meta), held);
        }
        let mut quest_loaded = false;
        let mut saved_pos = None;
        let mut saved_spawn = None;
        {
            let pl = files.get("player.dat");
            let mut p = ByteReader::new(pl.map(Vec::as_slice).unwrap_or_default());
            if p.magic(b"BFPL") {
                if let (Some(x), Some(y), Some(z)) = (p.f32(), p.f32(), p.f32()) {
                    if x.is_finite() && y.is_finite() && z.is_finite() {
                        saved_pos = Some(V3::new(x, y, z));
                    }
                }
                self.yaw = p.f32().unwrap_or(self.yaw);
                self.pitch = p.f32().unwrap_or(self.pitch);
                let m = p.u8().unwrap_or(self.mode as i32 as u8);
                self.mode = if m == 1 {
                    bf_game_mode::BF_MODE_CREATIVE
                } else {
                    bf_game_mode::BF_MODE_SURVIVAL
                };
                self.health = p.f32().unwrap_or(self.health);
                self.hunger = p.f32().unwrap_or(self.hunger);
                self.selected = p.u8().unwrap_or(self.selected);
                for i in 0..BF_INVENTORY_SLOTS {
                    let item = p.u16().unwrap_or(0);
                    let count = p.u16().unwrap_or(0);
                    let durability = p.u16().unwrap_or(0xFFFF);
                    if let Some(inv) = self.inv.as_mut() {
                        inv.set(
                            i,
                            ItemStack {
                                item,
                                count,
                                durability,
                            },
                        );
                    }
                }
                if p.trailer(b"BFQ1") {
                    let aq = p.u32().unwrap_or(0);
                    let qc = p.u32().unwrap_or(0);
                    let aqd = p.u8().unwrap_or(0);
                    let opn = p.u32().unwrap_or(0);
                    self.start_quest(aq as usize);
                    // Read every saved value, even past a quest that has fewer steps now,
                    // or everything after this would be read from the wrong place.
                    for i in 0..opn {
                        let Some(v) = p.u32() else {
                            break; // #216: a garbage count must not spin
                        };
                        if let Some(slot) = self.obj_progress.get_mut(i as usize) {
                            *slot = v;
                        }
                    }
                    self.quests_completed = qc as i32;
                    self.all_quests_done = aqd != 0;
                    // Saves from before #324 could have automatically advanced
                    // into IDs 101+; those were never accepted side quests.
                    if self
                        .extra
                        .and_then(|x| x.quests().get(self.active_quest))
                        .map(|q| q.arc == "side")
                        .unwrap_or(false)
                    {
                        self.all_quests_done = true;
                        self.obj_progress.clear();
                    }
                    let an = p.u32().unwrap_or(0);
                    for i in 0..an {
                        let Some(dn) = p.u8() else {
                            break; // #216
                        };
                        let pr = p.i32().unwrap_or(0);
                        if (i as usize) < K_ACHIEVEMENT_COUNT {
                            self.ach_done[i as usize] = dn != 0;
                            self.ach_progress[i as usize] = pr;
                        }
                    }
                    self.ach_done_count = 0;
                    for i in 0..K_ACHIEVEMENT_COUNT {
                        if self.ach_done[i] {
                            self.ach_done_count += 1;
                        }
                    }
                    quest_loaded = true;
                    if p.trailer(b"BFSP") {
                        if let (Some(x), Some(y), Some(z)) = (p.f32(), p.f32(), p.f32()) {
                            if x.is_finite() && y.is_finite() && z.is_finite() {
                                saved_spawn = Some(V3::new(x, y, z));
                            }
                        }
                        if p.trailer(b"BFSQ") {
                            let active_id = p.u32().unwrap_or(0);
                            self.side_quest_giver_npc = p.i32().unwrap_or(0);
                            self.side_quest_home_x = p.i32().unwrap_or(0);
                            self.side_quest_home_z = p.i32().unwrap_or(0);
                            let progress_n = p.u32().unwrap_or(0).min(64);
                            let saved_progress: Vec<u32> =
                                (0..progress_n).map(|_| p.u32().unwrap_or(0)).collect();
                            self.active_side_quest = self.extra.and_then(|extra| {
                                extra
                                    .quests()
                                    .iter()
                                    .position(|q| q.id == active_id && q.arc == "side")
                            });
                            self.side_obj_progress = self
                                .active_side_quest
                                .and_then(|i| self.extra.and_then(|x| x.quests().get(i)))
                                .map(|q| {
                                    (0..q.objectives.len())
                                        .map(|i| saved_progress.get(i).copied().unwrap_or(0))
                                        .collect()
                                })
                                .unwrap_or_default();
                            let done_n = p.u32().unwrap_or(0).min(1024);
                            for _ in 0..done_n {
                                if let Some(id) = p.u32() {
                                    self.side_quests_done.insert(id);
                                }
                            }
                            if p.trailer(b"BFEQ") {
                                for i in 0..self.equipment.len() {
                                    let stack = ItemStack {
                                        item: p.u16().unwrap_or(0),
                                        count: p.u16().unwrap_or(0),
                                        durability: p.u16().unwrap_or(0xFFFF),
                                    };
                                    let valid = self
                                        .content
                                        .and_then(|c| c.item_by_id(stack.item))
                                        .is_some_and(|def| usize::from(def.armor_slot) == i + 1);
                                    self.equipment[i] = if valid {
                                        stack
                                    } else {
                                        ItemStack::default()
                                    };
                                }
                                if p.trailer(b"BFOW") {
                                    for _ in 0..p.u32().unwrap_or(0) {
                                        let (Some(item), Some(count), Some(durability)) = (p.u16(), p.u16(), p.u16()) else { break };
                                        let known = self.content.is_none_or(|c| c.item_by_id(item).is_some());
                                        self.owed.extend((item != 0 && count > 0 && known).then_some(ItemStack { item, count, durability }));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !p.whole() {
                self.note_damage("player.dat", pl, "your backpack, your quests and where you were");
            }
        }
        let quest = self.extra.and_then(|x| x.quests().get(self.active_quest));
        if began.is_none() || (self.first_village.is_none() && quest.is_some_and(|q| q.arc == wake::WAKE_ARC)) {
            self.find_out_how_it_began(meta, saved_spawn, files.get("villages.dat"));
        }
        self.spawn = saved_spawn.unwrap_or_else(|| {
            let start = self.first_village.and_then(|_| worldgen::worldgen_start_place(self.seed));
            let (x, z) = start.map_or_else(|| Self::home_column(self.seed), |s| s.at);
            V3::new(
                x as f32 + 0.5,
                worldgen::worldgen_surface_height(x, z, self.seed) as f32 + 3.2,
                z as f32 + 0.5,
            )
        });
        self.spawn.x = Self::wrap_pos_f(self.spawn.x);
        self.spawn.z = Self::wrap_pos_f(self.spawn.z);
        self.pos = saved_pos.unwrap_or(self.spawn);
        // #179: canonicalize loaded positions onto the torus (pre-wrap saves
        // with coords already in [0, WORLD_PERIOD) are untouched).
        self.pos.x = Self::wrap_pos_f(self.pos.x);
        self.pos.z = Self::wrap_pos_f(self.pos.z);
        if self.first_village.is_none() {
            self.restore_homeland(Self::ifloor(self.spawn.x), Self::ifloor(self.spawn.z));
        }
        // Whatever the terminal did to them (#368), here is a player who can play. A changed
        // health.most comes later than this, and they get well again.
        if !(0.0..=20.0).contains(&self.health) || self.health == 0.0 {
            self.health = 20.0;
        }
        self.pos.y = self.pos.y.clamp(-39.0, 4000.0);
        self.spawn.y = self.spawn.y.clamp(-39.0, 4000.0);
        if !self.yaw.is_finite() || !self.pitch.is_finite() {
            (self.yaw, self.pitch) = (0.0, 0.0);
        }
        self.yaw %= std::f32::consts::TAU * 1000.0;
        self.pitch = self.pitch.clamp(-1.5533, 1.5533);
        for (name, bytes) in files.iter().filter(|(name, _)| name.ends_with(".chunk")) {
            let Some(ch) = PaletteChunk::deserialize(bytes) else {
                // Left out, it is made again from the seed like any other place.
                self.note_damage(name, Some(bytes), "what you built");
                continue;
            };
            // #179: canonical key (old saves may hold negative coords). Such a chunk is
            // saved again under its canonical name, so if both are here that one is newer.
            let cc = Self::canon_chunk(ch.coord());
            if self.edited.contains(&cc) && *name != Self::chunk_file(cc) {
                continue;
            }
            // recompute_stream_set below meshes the ones in range.
            self.edited.insert(cc);
            self.store.insert(ch);
        }
        if let Some(b) = files.get("chests.dat") {
            let mut cr = ByteReader::new(b);
            if cr.magic(b"BFCH") {
                let n = cr.u32().unwrap_or(0);
                let slots = (cr.u32().unwrap_or(CHEST_SLOTS as u32) as usize).min(CHEST_SLOTS); // #216 cap
                for _ in 0..n {
                    let x = cr.i32();
                    let y = cr.i32();
                    let z = cr.i32();
                    let (x, y, z) = match (x, y, z) {
                        (Some(x), Some(y), Some(z)) => (x, y, z),
                        _ => break,
                    };
                    let mut data = ChestData {
                        slots: [ItemStack::default(); CHEST_SLOTS],
                        filled: true,
                    };
                    for i in 0..slots {
                        let item = cr.u16().unwrap_or(0);
                        let count = cr.u16().unwrap_or(0);
                        let durability = cr.u16().unwrap_or(0xFFFF);
                        if i < CHEST_SLOTS {
                            data.slots[i] = ItemStack {
                                item,
                                count,
                                durability,
                            };
                        }
                    }
                    self.chests
                        .insert((Self::wrap_block(x), y, Self::wrap_block(z)), data);
                }
            }
            if !cr.whole() {
                self.note_damage("chests.dat", Some(b), "what was in your barrels");
            }
        }
        let villages = files.get("villages.dat");
        if villages.is_none() && self.first_village.is_some() {
            self.note_damage("villages.dat", None, FOR_THE_VILLAGES); // such a world always has it
        }
        if let Some(b) = villages {
            let mut cr = ByteReader::new(b);
            let magic = cr.take(4);
            let known = magic == Some(b"BFVL") || magic == Some(b"BFV2") || magic == Some(b"BFV3");
            if known {
                let has_lights = magic == Some(b"BFV2") || magic == Some(b"BFV3");
                let has_fortress = magic == Some(b"BFV3");
                let n = cr.u32().unwrap_or(0);
                for _ in 0..n {
                    let ax = cr.i32();
                    let az = cr.i32();
                    let (ax, az) = match (ax, az) {
                        (Some(ax), Some(az)) => (ax, az),
                        _ => break,
                    };
                    let tier = cr.u8().unwrap_or(0);
                    let lights = if has_lights { cr.u8().unwrap_or(0) } else { 0 };
                    let wood_cells = cr.i32().unwrap_or(0);
                    let progress = cr.i32().unwrap_or(0);
                    let fortified = has_fortress && cr.u8().unwrap_or(0) != 0;
                    self.villages.insert(
                        (Self::wrap_block(ax), Self::wrap_block(az)),
                        VillageState {
                            tier,
                            lights,
                            wood_cells,
                            progress,
                            fortified,
                            torches: Vec::new(),
                        },
                    );
                }
                if cr.trailer(b"BFTO") {
                    for _ in 0..cr.u32().unwrap_or(0) {
                        let (Some(x), Some(z), Some(torches)) = (cr.i32(), cr.i32(), Self::read_torches(&mut cr)) else { break };
                        let at = (Self::wrap_block(x), Self::wrap_block(z));
                        if let Some(v) = self.villages.get_mut(&at) {
                            v.torches = Self::torches_around(at, &torches);
                        }
                    }
                }
            }
            if !known || !cr.whole() {
                self.note_damage("villages.dat", Some(b), FOR_THE_VILLAGES);
            }
        }
        self.the_first_one_is_awake(quest_loaded);
        let wards: Vec<(i32, i32)> = self
            .villages
            .iter()
            .filter_map(|(&(ax, az), v)| (v.lights >= 8).then_some((ax, az)))
            .collect();
        for (ax, az) in wards {
            self.restore_village_ward(ax, az);
        }
        self.add_patches(false);
        self.colour_here = self.colour_at(self.pos.x, self.pos.z);
        // #319: saves made before the raised portcullis fix have solid bars in
        // the only city exit. Move that exact legacy layout overhead on load.
        self.repair_legacy_city_gates();
        // #339: #327 fortresses used short walls and three-wide instant gates.
        self.repair_legacy_fortresses();
        // #256 growth is tier-derived. Fresh chunks receive it during generation;
        // resident old-save chunks are refreshed only when their column has no saved
        // edits, preserving player builds and legacy plot changes conservatively.
        self.refresh_all_resident_settlement_growth();
        // #182 map progress (explored bits + totems + visited villages).
        // Saves from before the map simply start with an empty one.
        if let Some(b) = files.get("map.dat") {
            if let Some(held) = self.load_map_dat(b) {
                self.note_damage("map.dat", Some(b), held);
            }
        }
        // The newest save is in there, whole, but the journal is not. The files are.
        if let Some(b) = files.get(JOURNAL) {
            self.note_damage(JOURNAL, Some(b), "the last things you did");
        }
        // #255/#256 road geometry is rebuilt from seed + effective settlement
        // class after map.dat is loaded, so discovered natural cities participate.
        self.rebuild_road_routes();
        {
            let px = Self::ifloor(self.pos.x);
            let pz = Self::ifloor(self.pos.z);
            self.reveal_render_radius(px, pz); // #191 reveal at render-distance scale on load
            // #241: HOME is always lit. Worlds saved before the home-clearing
            // feature (or before spawn moved to a settlement) have map.dat bits
            // with a dark spawn; re-reveal the clearing on every load.
            self.reveal_circle(
                Self::ifloor(self.spawn.x),
                Self::ifloor(self.spawn.z),
                crate::world::HOME_CLEARING_CELLS,
            );
        }
        // Whoever stopped inside a hill is lifted out of it. HOME stays where it was.
        self.ensure_clear_spawn_at_pos();
        self.refresh_resident_roads();
        self.last_center = Self::to_chunk(IVec3 {
            x: Self::ifloor(self.pos.x),
            y: Self::ifloor(self.pos.y),
            z: Self::ifloor(self.pos.z),
        });
        if !quest_loaded {
            self.start_quest(self.first_quest());
        }
        self.recompute_stream_set();
        Ok(())
    }

    /// world.meta does not say how this world began: it is from before #364, or an older game
    /// has saved it since, or the end of the file is gone. A quest that only a world that began
    /// grey has gives it away, and so does a home at the edge of that village.
    fn find_out_how_it_began(&mut self, meta: &Vec<u8>, home: Option<V3>, villages: Option<&Vec<u8>>) {
        let quests = self.extra.map(|x| x.quests()).unwrap_or_default();
        let waking = quests.get(self.active_quest).is_some_and(|q| q.arc == wake::WAKE_ARC);
        let home = home.map(|p| (Self::ifloor(p.x), Self::ifloor(p.z)));
        let in_a_village = home.and_then(|(x, z)| worldgen::worldgen_settlement_near(x, z, wake::TORCH_REACH, self.seed));
        if waking || in_a_village.is_some_and(|(typ, ..)| !worldgen::worldgen_is_city(typ)) {
            let start = worldgen::worldgen_start_place(self.seed).filter(|s| {
                let near = |a: i32, b: i32| Self::wrap_signed_block(a - b).abs() <= 8;
                waking || home.is_some_and(|(x, z)| near(x, s.at.0) && near(z, s.at.1))
            });
            self.begin_at(start.map(|s| s.village));
        }
        if waking && self.first_village.is_none() {
            self.start_quest(self.first_quest()); // a quest that nothing here can finish
        }
        // An older game leaves the end off both files. This one does that to neither.
        let by_this_game = villages.is_some_and(|b| b.windows(4).any(|w| w == b"BFTO"));
        if self.first_village.is_some() && by_this_game && self.lost.is_empty() {
            self.note_damage("world.meta", Some(meta), HOW_IT_BEGAN);
        }
    }

    /// Once the first village was awake it stays awake, also when villages.dat is gone or cut
    /// short: the quest after it tells, or else the colour of its land.
    fn the_first_one_is_awake(&mut self, quest_loaded: bool) {
        let Some(at) = self.first_village else { return };
        let past = quest_loaded && (self.all_quests_done || self.active_quest != self.first_quest());
        let land = self.region_sat(Self::to_chunk(IVec3 { x: at.0, y: 0, z: at.1 })) >= 1.0;
        if past || (land && self.lost.contains(&FOR_THE_VILLAGES)) {
            let village = self.villages.entry(at).or_default();
            village.lights = village.lights.max(Self::VILLAGE_WARD_LIGHTS);
        }
    }

    fn chunk_file(cc: ChunkCoord) -> String {
        format!("c_{}_{}_{}.chunk", cc.x, cc.y, cc.z)
    }
}

/// In place of the first village, in a world that began in colour.
const BEGAN_IN_COLOUR: (i32, i32) = (i32::MIN, i32::MIN);
const HOW_IT_BEGAN: &str = "how this world began";
const FOR_THE_VILLAGES: &str = "what you did for the villages";

/// Reads save files. When a file ends too early or is not the expected kind, nothing more
/// comes out of it, so a loader can go on with defaults and ask `whole` once at the end.
pub(super) struct ByteReader<'a> {
    buf: &'a [u8],
    pos: usize,
    bad: bool,
}

impl<'a> ByteReader<'a> {
    pub(super) fn new(buf: &'a [u8]) -> Self {
        ByteReader { buf, pos: 0, bad: false }
    }
    /// The four letters a file starts with. Anything else means it is damaged.
    pub(super) fn magic(&mut self, tag: &[u8; 4]) -> bool {
        let found = self.take(4) == Some(tag);
        self.bad |= !found;
        found
    }
    /// The four letters of a part added later. A file from before it just ends here.
    pub(super) fn trailer(&mut self, tag: &[u8; 4]) -> bool {
        self.pos < self.buf.len() && self.magic(tag)
    }
    pub(super) fn whole(&self) -> bool {
        !self.bad
    }
    pub(super) fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.take_up_to(n);
        (!self.bad).then_some(s)
    }
    /// What there is of the next `n` bytes.
    pub(super) fn take_up_to(&mut self, n: usize) -> &'a [u8] {
        let left = if self.bad { &[] } else { &self.buf[self.pos..] };
        self.bad |= n > left.len();
        let s = &left[..n.min(left.len())];
        self.pos += s.len();
        s
    }
    pub(super) fn u8(&mut self) -> Option<u8> {
        let b = self.take(1)?;
        Some(b[0])
    }
    pub(super) fn u16(&mut self) -> Option<u16> {
        let b = self.take(2)?;
        Some(u16::from_le_bytes([b[0], b[1]]))
    }
    pub(super) fn u32(&mut self) -> Option<u32> {
        let b = self.take(4)?;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub(super) fn i32(&mut self) -> Option<i32> {
        let b = self.take(4)?;
        Some(i32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub(super) fn u64(&mut self) -> Option<u64> {
        let b = self.take(8)?;
        Some(u64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
    pub(super) fn f32(&mut self) -> Option<f32> {
        let b = self.take(4)?;
        Some(f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    pub(super) fn f64(&mut self) -> Option<f64> {
        let b = self.take(8)?;
        Some(f64::from_le_bytes([
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
        ]))
    }
}
