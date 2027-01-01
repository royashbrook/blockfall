use super::*;

impl<'c> World<'c> {
    pub(super) fn spawn_ring_creature(&mut self, boss: bool, rmin: f32, rmax: f32) -> bool {
        let ang = self.rand01() * 6.2831853;
        let r = rmin + self.rand01() * (rmax - rmin);
        let cx = Self::wrap_pos_f(self.pos.x + ang.cos() * r);
        let cz = Self::wrap_pos_f(self.pos.z + ang.sin() * r);
        let gy = self.floor_below(Self::ifloor(cx), self.pos.y as i32 + 30, Self::ifloor(cz));
        if gy == NO_FLOOR {
            return false;
        }
        if self.block_at(IVec3 {
            x: Self::ifloor(cx),
            y: gy + 1,
            z: Self::ifloor(cz),
        }) == WATER
        {
            return false;
        }
        if boss && !self.boss_may_come() {
            return false;
        }
        // #232: never spawn a body inside blocks (a hut interior, a wall line) —
        // a big animal placed there can only stand trapped. The maintain tick
        // simply retries somewhere else next round.
        let scale = if boss { 2.0 } else { 0.8 };
        if self.creature_body_blocked(cx, gy, cz, scale) {
            return false;
        }
        let mut c = Creature::default();
        c.pos = V3::new(cx, gy as f32, cz);
        c.yaw = self.rand01() * 6.2831853;
        c.wander = 1.0 + self.rand01() * 2.0;
        c.is_boss = boss;
        let have_extra = self
            .extra
            .map(|x| !x.creatures().is_empty())
            .unwrap_or(false);
        if have_extra {
            let bk = self.biome_key();
            // Build the pool (immutable borrow of extra) collecting cloned defs.
            let pool: Vec<CreatureDefX> = {
                let x = self.extra.unwrap();
                let mut p: Vec<CreatureDefX> = Vec::new();
                for d in x.creatures() {
                    if (d.disposition == "boss") != boss {
                        continue;
                    }
                    if d.model == 20 {
                        continue;
                    }
                    if !boss && (d.disposition == "hostile" || d.disposition == "aquatic") {
                        continue;
                    }
                    if !(d.biome.is_empty() || d.biome == "any" || d.biome == bk) {
                        continue;
                    }
                    p.push(d.clone());
                }
                if p.is_empty() {
                    for d in x.creatures() {
                        if (d.disposition == "boss") != boss {
                            continue;
                        }
                        if d.model == 20 {
                            continue;
                        }
                        if !boss && (d.disposition == "hostile" || d.disposition == "aquatic") {
                            continue;
                        }
                        p.push(d.clone());
                    }
                }
                p
            };
            if !pool.is_empty() {
                let Some(pick) = self.pick_kind(&pool) else { return false };
                let d = &pool[pick];
                c.name = d.name.clone();
                c.color = Self::color_for(if boss { "boss" } else { &d.disposition }, d.id);
                c.speed = if boss {
                    d.move_speed * 0.7
                } else {
                    d.move_speed
                };
                c.shape = (d.id % 8) as i32;
                c.model = d.model;
                c.skittish = d.disposition == "skittish";
                c.hp = if d.max_health > 0 {
                    d.max_health as i32
                } else if boss {
                    10
                } else {
                    5
                };
            } else {
                c.hp = if boss { 10 } else { 5 };
            }
        } else {
            c.color = Self::color_for(
                if boss { "boss" } else { "passive" },
                (self.creatures.len() + 1) as u16,
            );
            c.speed = if boss { 1.2 } else { 1.6 };
            c.name = if boss {
                "guardian".into()
            } else {
                "critter".into()
            };
            c.shape = (self.creatures.len() % 8) as i32;
            c.hp = if boss { 10 } else { 5 };
        }
        c.scale = scale;
        self.add_creature(c);
        true
    }

    pub(super) fn spawn_hostile(&mut self, rmin: f32, rmax: f32) -> bool {
        let ang = self.rand01() * 6.2831853;
        let r = rmin + self.rand01() * (rmax - rmin);
        let cx = Self::wrap_pos_f(self.pos.x + ang.cos() * r);
        let cz = Self::wrap_pos_f(self.pos.z + ang.sin() * r);
        // #232: find a floor the BODY actually fits on. The old first-floor scan
        // happily returned a cell inside solid rock underground (the hostile
        // spawned embedded in the cave wall), so descend through solid runs to
        // an actual air pocket near the player's level before giving up.
        let sx = Self::ifloor(cx);
        let sz = Self::ifloor(cz);
        let top = self.pos.y as i32 + 3;
        let mut gy = NO_FLOOR;
        let mut y = top;
        while y > top - 30 {
            if !self.collide_solid(sx, y, sz) && !self.collide_solid(sx, y + 1, sz) {
                let f = self.floor_below(sx, y, sz);
                if f == NO_FLOOR {
                    break;
                }
                if !self.creature_body_blocked(cx, f, cz, 1.0) {
                    gy = f;
                    break;
                }
                y = f - 2; // below this pocket's floor: keep descending
            } else {
                y -= 1;
            }
        }
        if gy == NO_FLOOR {
            return false;
        }
        // Never spawn in lit areas (torches make a safe zone).
        {
            let lc = Self::to_chunk(IVec3 {
                x: Self::ifloor(cx),
                y: gy,
                z: Self::ifloor(cz),
            });
            if let Some(lch) = self.store.get(lc) {
                let bl = lch.block_light(
                    Self::mod16(Self::ifloor(cx)) as usize,
                    Self::mod16(gy) as usize,
                    Self::mod16(Self::ifloor(cz)) as usize,
                );
                if i32::from(bl) >= self.numbers.monsters_light {
                    return false;
                }
            }
        }
        // #95 walls keep monsters out: never spawn a hostile inside a walled village's
        // protected interior. Nor at home or in an awake village (#364).
        if self
            .village_protects(Self::ifloor(cx), Self::ifloor(cz))
            .is_some()
            || self.is_safe(Self::ifloor(cx), Self::ifloor(cz))
        {
            return false;
        }
        let mut c = Creature::default();
        c.pos = V3::new(cx, gy as f32, cz);
        c.yaw = self.rand01() * 6.2831853;
        c.hostile = true;
        c.scale = 1.0;
        // #200: hostiles are per-biome now, same filter rule as the passive pool
        // (empty or "any" spawns everywhere; otherwise the biome key must match).
        let bk = self.biome_key();
        let pool: Vec<CreatureDefX> = self
            .extra
            .map(|x| {
                x.creatures()
                    .iter()
                    .filter(|d| d.disposition == "hostile")
                    // Grey assault roles are composed explicitly at settlements;
                    // they do not dilute environmental night/ruin pools.
                    .filter(|d| {
                        !matches!(
                            d.name.as_str(),
                            "smudgeling" | "hollow" | "crooked_herald"
                        )
                    })
                    .filter(|d| d.biome.is_empty() || d.biome == "any" || d.biome == bk)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        if !pool.is_empty() {
            let Some(pick) = self.pick_kind(&pool) else { return false };
            let d = &pool[pick];
            c.name = d.name.clone();
            c.model = d.model;
            c.speed = if d.move_speed > 0.0 {
                d.move_speed
            } else {
                2.6
            };
            c.hp = if d.max_health > 0 {
                d.max_health as i32
            } else {
                6
            };
            c.color = Self::color_for("hostile", d.id);
        } else {
            c.speed = 2.6;
            c.hp = 6;
            c.shape = if self.rand01() < 0.5 { 1 } else { 0 };
            c.color = if c.shape == 1 {
                V3::new(0.16, 0.13, 0.20)
            } else {
                V3::new(0.12, 0.10, 0.16)
            };
            c.name = if c.shape == 1 {
                "lurker".into()
            } else {
                "monster".into()
            };
        }
        self.add_creature(c);
        true
    }

    pub(super) fn configure_hostile_named(&mut self, index: usize, name: &str) -> bool {
        let Some(d) = self
            .extra
            .and_then(|x| x.creatures().iter().find(|d| d.name == name))
            .cloned()
        else {
            return false;
        };
        let c = &mut self.creatures[index];
        c.name = d.name;
        c.model = d.model;
        c.speed = d.move_speed.max(0.8);
        c.hp = i32::from(d.max_health).max(1);
        c.color = Self::color_for("hostile", d.id);
        true
    }

    fn smudgeling_objective(&self, from: V3, ax: i32, az: i32) -> (IVec3, bool) {
        if self.city_is_fortified(ax, az) {
            let x = Self::wrap_block(ax + 1);
            let z = Self::wrap_block(az + Self::FORTRESS_R);
            let y = worldgen::worldgen_surface_height(x, z, self.seed) + 1;
            return (IVec3 { x, y, z }, false);
        }
        let torch = self.block_id_by_name("torch");
        let lamp = self.block_id_by_name("crystal_lamp");
        let glow = self.block_id_by_name("glow_block");
        let door = self.block_id_by_name("oak_door");
        let open_door = self.block_id_by_name("oak_door_open");
        let iron_gate = self.block_id_by_name("iron_bars");
        let ward_charged = self
            .villages
            .get(&(Self::wrap_block(ax), Self::wrap_block(az)))
            .map(|v| v.lights > 0)
            .unwrap_or(false);
        let base_y = worldgen::worldgen_surface_height(ax, az, self.seed);
        let mut best: Option<(i32, IVec3, bool)> = None;
        for dz in -Self::PALISADE_R..=Self::PALISADE_R {
            for dx in -Self::PALISADE_R..=Self::PALISADE_R {
                let x = Self::wrap_block(ax + dx);
                let z = Self::wrap_block(az + dz);
                for y in (base_y - 2)..=(base_y + 10) {
                    let p = IVec3 { x, y, z };
                    let b = self.block_at(p);
                    let is_light = ward_charged
                        && b != AIR
                        && (b == torch || b == lamp || b == glow);
                    let is_gate = b != AIR && (b == door || b == open_door || b == iron_gate);
                    if !is_light && !is_gate {
                        continue;
                    }
                    // Assault creatures cannot enter the protected interior. Only
                    // choose props they can actually reach on or outside the wall.
                    if self.village_protects(x, z).is_some() {
                        continue;
                    }
                    let dx = Self::wrap_signed_f(x as f32 + 0.5 - from.x);
                    let dz = Self::wrap_signed_f(z as f32 + 0.5 - from.z);
                    // Lights beat gates, then nearest wins. Integer score keeps the
                    // choice deterministic when several identical lamps exist.
                    let score = (if is_light { 0 } else { 100_000 })
                        + ((dx * dx + dz * dz) * 100.0) as i32;
                    if best.map(|b| score < b.0).unwrap_or(true) {
                        best = Some((score, p, is_light));
                    }
                }
            }
        }
        best.map(|(_, p, light)| (p, light)).unwrap_or_else(|| {
            let x = Self::wrap_block(ax + 1);
            let z = Self::wrap_block(az + Self::PALISADE_R);
            let y = worldgen::worldgen_surface_height(x, z, self.seed) + 1;
            (IVec3 { x, y, z }, false)
        })
    }

    /// Start one readable night assault around the settlement containing the player.
    /// Compose a bounded Grey wave whose roles scale with settlement tier.
    pub(super) fn settlement_assault_size(&self, ax: i32, az: i32, tier: u8) -> i32 {
        let anchor = (Self::wrap_block(ax), Self::wrap_block(az));
        let ward_lit = self
            .villages
            .get(&anchor)
            .map(|v| v.lights >= 8)
            .unwrap_or(false);
        let hard_bonus = if self.difficulty == 2 { 2 } else { 0 };
        let ward_reduction = if ward_lit { 1 } else { 0 };
        let least = self.numbers.attack_size;
        (least + tier as i32 + hard_bonus - ward_reduction).max(least)
    }

    pub(super) fn spawn_settlement_assault(&mut self, ax: i32, az: i32, tier: u8) -> i32 {
        let anchor = (Self::wrap_block(ax), Self::wrap_block(az));
        let wanted = self.settlement_assault_size(ax, az, tier);
        let siege_wave = tier >= 3 && self.assault_wave_serial % 3 == 0;
        self.assault_wave_serial = self.assault_wave_serial.wrapping_add(1);
        let mut spawned = 0;
        let mut attempts = 0;
        let fortified = self.city_is_fortified(ax, az);
        while spawned < wanted && attempts < wanted * 8 {
            attempts += 1;
            let (rmin, rmax) = if fortified {
                (Self::FORTRESS_R as f32 + 6.0, Self::FORTRESS_R as f32 + 18.0)
            } else {
                (11.0, 19.0)
            };
            if !self.spawn_hostile(rmin, rmax) {
                continue;
            }
            let index = self.creatures.len() - 1;
            let is_ramlord = siege_wave && spawned == wanted - 1;
            let is_herald = tier >= 3 && spawned == wanted - 1 - i32::from(siege_wave);
            let hollow_slots = if tier >= 2 {
                (wanted - i32::from(tier >= 3) - i32::from(siege_wave)) / 2
            } else {
                0
            };
            let is_hollow = !is_herald
                && !is_ramlord
                && spawned
                    >= wanted
                        - i32::from(tier >= 3)
                        - i32::from(siege_wave)
                        - hollow_slots;
            let _ = self.configure_hostile_named(
                index,
                if is_ramlord {
                    "dim_ramlord"
                } else if is_herald {
                    "crooked_herald"
                } else if is_hollow {
                    "hollow"
                } else {
                    "smudgeling"
                },
            );
            let from = self.creatures[index].pos;
            let (goal, goal_is_light) = if is_hollow || is_herald || is_ramlord {
                let x = Self::wrap_block(ax + 1 + (spawned % 3 - 1));
                let z = Self::wrap_block(az + self.settlement_defense_radius(ax, az));
                let y = worldgen::worldgen_surface_height(x, z, self.seed) + 1;
                (IVec3 { x, y, z }, false)
            } else {
                self.smudgeling_objective(from, ax, az)
            };
            let c = &mut self.creatures[index];
            c.from_assault = true;
            c.home_x = anchor.0;
            c.home_z = anchor.1;
            c.assault_goal = goal;
            c.assault_goal_is_light = goal_is_light;
            c.scale = if is_ramlord {
                2.0
            } else if is_herald {
                1.05
            } else if is_hollow {
                1.05
            } else {
                0.68
            };
            if is_hollow {
                c.hp += i32::from(tier.saturating_sub(2)) * 2;
            }
            if is_herald {
                c.uncanny_cycle = (spawned as f32 * 0.37) % 2.4;
            }
            if is_ramlord {
                c.is_boss = true;
                c.color = Self::color_for("boss", 11);
                c.speed *= 0.8;
            }
            c.atk_cd = 0.8 + spawned as f32 * 0.25;
            self.adapt(index);
            spawned += 1;
        }
        if spawned > 0 {
            self.toast(if siege_wave {
                "Look out! A Dim Ramlord is coming!"
            } else if tier >= 3 {
                "Look out! A Crooked Herald and its helpers are coming!"
            } else {
                "Look out! Smudgelings want to take the lights!"
            });
        }
        spawned
    }

    pub(super) fn spawn_fish(&mut self, rmin: f32, rmax: f32) -> bool {
        let pool: Vec<CreatureDefX> = match self.extra {
            Some(x) => x
                .creatures()
                .iter()
                .filter(|d| d.disposition == "aquatic")
                .cloned()
                .collect(),
            None => return false,
        };
        if pool.is_empty() {
            return false;
        }
        let ang = self.rand01() * 6.2831853;
        let r = rmin + self.rand01() * (rmax - rmin);
        let wx = Self::wrap_block(Self::ifloor(self.pos.x + ang.cos() * r));
        let wz = Self::wrap_block(Self::ifloor(self.pos.z + ang.sin() * r));
        let mut wy = NO_FLOOR;
        let mut y = Self::ifloor(self.pos.y) + 4;
        while y > Self::ifloor(self.pos.y) - 20 {
            if self.block_at(IVec3 { x: wx, y, z: wz }) == WATER {
                wy = y;
                break;
            }
            y -= 1;
        }
        if wy == NO_FLOOR {
            return false;
        }
        let Some(pick) = self.pick_kind(&pool) else { return false };
        let d = &pool[pick];
        let mut c = Creature::default();
        c.pos = V3::new(wx as f32 + 0.5, wy as f32, wz as f32 + 0.5);
        c.yaw = self.rand01() * 6.2831853;
        c.aquatic = true;
        c.model = d.model;
        c.name = d.name.clone();
        c.speed = if d.move_speed > 0.0 {
            d.move_speed
        } else {
            2.0
        };
        c.hp = if d.max_health > 0 {
            d.max_health as i32
        } else {
            3
        };
        c.scale = 0.55;
        c.color = Self::color_for("aquatic", d.id);
        self.add_creature(c);
        true
    }

    /// #238 (v27): 0 easy, 1 normal, 2 hard. Out-of-range clamps to normal.
    pub fn set_difficulty(&mut self, d: i32) {
        self.difficulty = if (0..=2).contains(&d) { d } else { 1 };
    }

    /// Hostiles normally belong to survival; Hard also enables them in Creative
    /// as harmless observation subjects (hunting remains survival-only).
    pub(super) fn hostile_spawning_enabled(&self) -> bool {
        self.difficulty != 0
            && (self.mode == bf_game_mode::BF_MODE_SURVIVAL || self.difficulty == 2)
    }

    pub(super) fn maintain_creatures(&mut self, dt: f32) {
        if self.gen.is_none() || self.store.resident_count() < 20 {
            return;
        }
        self.assault_cooldown = (self.assault_cooldown - dt).max(0.0);
        self.creature_timer -= dt;
        if self.creature_timer > 0.0 {
            return;
        }
        let kdespawn2 = self.numbers.creatures_leave * self.numbers.creatures_leave;
        let px = self.pos.x;
        let pz = self.pos.z;
        let mut abandoned_sites = Vec::new();
        self.creatures.retain(|c| {
            let dx = Self::wrap_signed_f(c.pos.x - px);
            let dz = Self::wrap_signed_f(c.pos.z - pz);
            let keep = (dx * dx + dz * dz) <= kdespawn2;
            if !keep && c.from_ruin {
                abandoned_sites.push((c.home_x, c.home_z));
            }
            keep
        });
        let t = Self::day_time(self.world_clock);
        let spawn_hostiles = self.hostile_spawning_enabled();
        let night = spawn_hostiles && Self::is_night_phase(t);
        let dark_cave = spawn_hostiles
            && (worldgen::worldgen_surface_height(
                Self::ifloor(self.pos.x),
                Self::ifloor(self.pos.z),
                self.seed,
            ) - Self::ifloor(self.pos.y))
                > 6;
        // #238 difficulty: 0 easy = no bad guys at all, 1 normal = the tuning
        // below, 2 hard = more monsters, faster. Easy wins over every gate and
        // also removes ruin hostiles, which are otherwise active around the clock.
        let easy = self.difficulty == 0;
        let hard = self.difficulty == 2;
        let quest_unlocked = self.quests_completed > 0
            || (hard && self.mode == bf_game_mode::BF_MODE_CREATIVE);
        let always = self.numbers.monsters_always != 0 && spawn_hostiles;
        let monsters_active = !easy && (((night || dark_cave) && quest_unlocked) || always);
        if !night {
            // A new night gets a prompt first wave; the in-night cooldown only
            // prevents constant harassment after one group has been cleared.
            self.assault_cooldown = 0.0;
        }
        if easy || !spawn_hostiles {
            self.creatures.retain(|c| {
                if c.hostile && c.from_ruin {
                    abandoned_sites.push((c.home_x, c.home_z));
                }
                !c.hostile || c.called
            });
        } else if !monsters_active {
            // Cull gated (night/cave) hostiles when the gate is closed, but keep the
            // ruin "danger site" hostiles, which are dangerous around the clock.
            self.creatures.retain(|c| !c.hostile || c.from_ruin || c.called);
        }
        // Whatever was there already when a village woke (#364).
        let safe: Vec<bool> = self.creatures.iter()
            .map(|c| c.hostile && !c.called && self.is_safe(Self::ifloor(c.pos.x), Self::ifloor(c.pos.z)))
            .collect();
        let mut safe = safe.into_iter();
        self.creatures.retain(|c| {
            let gone = safe.next().unwrap_or(false);
            if gone && c.from_ruin {
                abandoned_sites.push((c.home_x, c.home_z));
            }
            !gone
        });
        self.reconcile_danger_sites_after_cull(abandoned_sites);
        let mut ambient = 0;
        let mut bosses = 0;
        let mut hostiles = 0;
        for c in self.creatures.iter().filter(|c| !c.called) {
            if c.hostile {
                // Ruin hostiles are managed by the danger-site pass, not the night
                // cap, so they do not block normal night spawns.
                if !c.from_ruin {
                    hostiles += 1;
                }
            } else if c.is_boss {
                bosses += 1;
            } else if c.model != 20 {
                ambient += 1;
            }
        }
        self.creature_timer = 1.0;
        if monsters_active {
            // Hard: twice the cap, checked more than twice as often.
            let every = self.numbers.monsters_every;
            self.creature_timer = if hard { every * 0.4 } else { every };
            // An awake village is left alone, except that a fortress is worth a siege outside.
            let settlement = if night {
                self.village_protects(Self::ifloor(self.pos.x), Self::ifloor(self.pos.z))
                    .filter(|&(ax, az)| self.city_is_fortified(ax, az) || !self.is_safe(ax, az))
            } else {
                None
            };
            let mut settlement_wave = false;
            if let Some((ax, az)) = settlement {
                settlement_wave = true;
                let active = self
                    .creatures
                    .iter()
                    .any(|c| c.hostile && c.from_assault && c.home_x == ax && c.home_z == az);
                if !active && self.assault_cooldown <= 0.0 {
                    let tier = self.effective_village_tier(ax, az).max(1);
                    let spawned = self.spawn_settlement_assault(ax, az, tier);
                    self.assault_cooldown = if spawned > 0 { self.numbers.attack_every } else { 5.0 };
                }
            }
            // While the player is inside a settlement, the bounded assault replaces
            // ambient trickle-spawns. This keeps the fight readable and the cap honest.
            let most = self.numbers.monsters_most;
            if !settlement_wave && hostiles < if hard { most * 2 } else { most } {
                self.spawn_hostile(self.numbers.monsters_near, self.numbers.monsters_far);
            }
        } else if ambient < self.numbers.animals_most {
            self.creature_timer = if ambient < 6 { 0.1 } else { 0.5 };
            self.spawn_ring_creature(false, self.numbers.animals_near, self.numbers.animals_far);
        } else if bosses < self.numbers.bosses_most {
            self.creature_timer = 1.0;
            self.spawn_ring_creature(true, 18.0, 40.0);
        }
        let fish = self.creatures.iter().filter(|c| c.aquatic && !c.called).count();
        if fish < self.numbers.fish_most as usize && self.rand01() < 0.5 {
            self.spawn_fish(6.0, 22.0);
        }
    }
}
