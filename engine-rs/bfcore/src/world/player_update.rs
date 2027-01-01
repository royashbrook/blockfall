use super::*;

/// How fast the player goes, in blocks a second: walking and running, in Survival and in
/// Creative, where it is also how fast you fly. Nothing else says how fast (#371).
const SURVIVAL_WALK: f32 = 5.0;
const SURVIVAL_RUN: f32 = 8.5;
const CREATIVE_WALK: f32 = 8.0;
const CREATIVE_RUN: f32 = 42.5;

impl<'c> World<'c> {
    pub(super) fn player_speed(&self, run: bool) -> f32 {
        let creative = self.mode == bf_game_mode::BF_MODE_CREATIVE;
        match (creative, run) {
            (false, false) => SURVIVAL_WALK,
            (false, true) => SURVIVAL_RUN,
            (true, false) => CREATIVE_WALK,
            (true, true) => CREATIVE_RUN,
        }
    }

    pub(super) fn hurt_player(&mut self, dmg: f32) {
        if self.hurt_cd > 0.0 {
            return;
        }
        let dmg = self.absorb_armor_damage(dmg);
        self.health = (self.health - dmg).max(0.0);
        self.hurt_cd = 0.6;
        self.regen_cd = 5.0;
        let pv = self.player_voxel();
        self.fx(9, pv, 0);
    }

    pub(super) fn respawn(&mut self) {
        let top = self.surface_top(Self::ifloor(self.spawn.x), Self::ifloor(self.spawn.z));
        let y = if top != NO_FLOOR {
            top as f32 + 3.2
        } else {
            self.spawn.y
        };
        self.pos = self.start_again_on_the_way().unwrap_or(V3::new(self.spawn.x, y, self.spawn.z));
        self.vy = 0.0;
        self.health = 20.0;
        self.oxygen = 1.0;
        self.hurt_cd = 1.5;
        self.regen_cd = 0.0;
        self.drown_cd = 0.0;
        self.first_stream = true;
        self.stream_active_r = 2.min(self.stream_r);
        self.recompute_stream_set();
        let abandoned_sites = self
            .creatures
            .iter()
            .filter(|c| c.hostile && c.from_ruin)
            .map(|c| (c.home_x, c.home_z))
            .collect();
        self.creatures.retain(|c| !c.hostile);
        for creature in self.creatures.iter_mut().filter(|c| c.provoked) {
            creature.provoked = false;
            creature.atk_cd = 0.0;
            creature.ai = creature_ai::CreatureAi::default();
            creature.ai.heading = creature.yaw;
        }
        self.reconcile_danger_sites_after_cull(abandoned_sites);
        let pv = self.player_voxel();
        self.fx(6, pv, 0);
    }

    /// Show a message now, for as long as it takes a child to read it.
    pub(crate) fn toast(&mut self, msg: &str) {
        if msg.is_empty() {
            return;
        }
        self.ach_toast = msg.into();
        self.ach_toast_timer = 2.5 + msg.len() as f32 * 0.04;
    }

    /// Show a message once the one on screen has had its time.
    pub(super) fn toast_next(&mut self, msg: &str) {
        if self.ach_toast_timer > 0.0 {
            self.toasts_next.push_back(msg.into());
        } else {
            self.toast(msg);
        }
    }

    // ---- per-frame update ------------------------------------------------
    pub fn update(&mut self, input: &bf_frame_input, dt: f64) {
        // #260 dt=0 is the single-player pause contract. Do not run threshold-driven
        // maintenance or AI at all: several of those paths can mutate without time passing.
        if dt == 0.0 {
            return;
        }
        let mut dt = dt;
        if dt > 0.1 {
            dt = 0.1;
        }
        let dtf = dt as f32;
        self.player_action_timer = (self.player_action_timer - dtf).max(0.0);
        self.moving =
            (input.move_forward.abs() + input.move_strafe.abs() + (input.jump as f32).abs()) > 0.1;
        self.world_clock += dt;
        self.pay_what_is_owed();
        self.pave(2.0);
        // Hold the sun fixed when always-day / always-night is active (no-op in auto).
        self.apply_time_pin();
        self.hold_the_sun();
        self.spread_colour(dtf);
        if let Some(places) = self.places_waiting.take() {
            self.take_places(&places);
        }
        self.follow_villages();
        self.aim_sparks();
        if self.hurt_cd > 0.0 {
            self.hurt_cd -= dtf;
        }
        if self.regen_cd > 0.0 {
            self.regen_cd -= dtf;
        }
        if self.ach_toast_timer > 0.0 {
            self.ach_toast_timer -= dtf;
        } else if let Some(next) = self.toasts_next.pop_front() {
            self.toast(&next);
        }
        if self.regen_cd <= 0.0 && self.health < 20.0 {
            self.health = (self.health + 1.2 * dtf).min(20.0);
        }
        // Oxygen / drowning.
        let head_under = self.block_at(self.player_voxel()) == WATER;
        if head_under {
            self.oxygen = (self.oxygen - dtf / 16.0).max(0.0);
            if self.oxygen <= 0.0 {
                self.drown_cd -= dtf;
                if self.drown_cd <= 0.0 {
                    self.health = (self.health - 2.0).max(0.0);
                    let pv = self.player_voxel();
                    self.fx(9, pv, 0);
                    self.drown_cd = 1.0;
                    self.regen_cd = 4.0;
                }
            }
        } else {
            self.oxygen = (self.oxygen + dtf * 0.7).min(1.0);
            self.drown_cd = 0.0;
        }
        if self.health <= 0.0 {
            self.oxygen = 1.0;
            self.respawn();
        }
        if self.pos.y < -40.0 {
            self.oxygen = 1.0;
            self.vy = 0.0;
            self.respawn();
        }

        self.yaw += input.look_yaw_delta;
        self.pitch += input.look_pitch_delta;
        let lim = 1.5533;
        self.pitch = self.pitch.clamp(-lim, lim);

        let fwd = self.forward_dir();
        let flat = normalize(V3::new(fwd.x, 0.0, fwd.z));
        let right = normalize(cross(flat, V3::new(0.0, 1.0, 0.0)));
        // #184 hyperspeed: creative-only 100x sprint for circumnavigating the torus
        // (and stress-testing streaming). Applies whether or not sprint is held so
        // the toggle alone is enough.
        let hyper = if self.hyperspeed && self.mode == bf_game_mode::BF_MODE_CREATIVE {
            100.0
        } else {
            1.0
        };
        let speed = self.player_speed(input.sprint != 0) * hyper * dtf;
        let hmove = flat * (input.move_forward * speed) + right * (input.move_strafe * speed);
        if self.mode == bf_game_mode::BF_MODE_CREATIVE {
            self.pos = self.pos + hmove;
            if input.jump != 0 || input.fly_ascend != 0 {
                self.pos.y += speed;
            }
            if input.sneak != 0 || input.fly_descend != 0 {
                self.pos.y -= speed;
            }
            self.vy = 0.0;
        } else {
            self.pos.x += hmove.x;
            if self.box_collides(self.pos) {
                self.pos.x -= hmove.x;
            }
            self.pos.z += hmove.z;
            if self.box_collides(self.pos) {
                self.pos.z -= hmove.z;
            }
            let in_water = self.block_at(IVec3 {
                x: Self::ifloor(self.pos.x),
                y: Self::ifloor(self.pos.y - 0.8),
                z: Self::ifloor(self.pos.z),
            }) == WATER
                || self.block_at(IVec3 {
                    x: Self::ifloor(self.pos.x),
                    y: Self::ifloor(self.pos.y - 1.5),
                    z: Self::ifloor(self.pos.z),
                }) == WATER;
            if in_water {
                if input.jump != 0 {
                    self.vy = 5.2;
                } else if input.sneak != 0 {
                    self.vy = -4.6;
                } else {
                    self.vy = (self.vy - 6.0 * dtf).max(-2.0);
                }
            } else {
                if input.jump != 0 && self.on_ground {
                    self.vy = 8.4;
                    let pv = self.player_voxel();
                    self.fx(3, pv, 0);
                }
                self.vy = (self.vy - 28.0 * dtf).max(-64.0);
            }
            let dy = self.vy * dtf;
            self.pos.y += dy;
            self.on_ground = false;
            if self.box_collides(self.pos) {
                self.pos.y -= dy;
                if self.vy < 0.0 {
                    self.on_ground = true;
                }
                self.vy = 0.0;
            }
        }

        // #179 looping world: canonicalize the player onto the torus AFTER all
        // movement/collision for this tick (collision reads canonicalize block
        // coords themselves, so a transiently out-of-range pos is safe). From
        // here on every consumer (streaming, chunk math, saves) sees x/z in
        // [0, WORLD_PERIOD).
        self.pos.x = Self::wrap_pos_f(self.pos.x);
        self.pos.z = Self::wrap_pos_f(self.pos.z);

        // Stream as the player crosses chunk boundaries.
        let pc = Self::to_chunk(IVec3 {
            x: Self::ifloor(self.pos.x),
            y: Self::ifloor(self.pos.y),
            z: Self::ifloor(self.pos.z),
        });
        let stream_start = std::time::Instant::now();
        if pc != self.last_center || self.first_stream {
            self.last_center = pc;
            self.first_stream = false;
            self.recompute_stream_set();
            if self.region_sat(pc) < 0.99 {
                self.notify_quest("reach_location", "dim_barrens");
            }
            // #182 world map: crossing a chunk boundary reveals the map cells
            // around the player and checks for a nearby settlement to record
            // as visited. Both O(1) per crossing (a pure worldgen query).
            let px = Self::ifloor(self.pos.x);
            let pz = Self::ifloor(self.pos.z);
            // #191: reveal the full render-distance disc so the map keeps up with
            // how far the player can see. #233: swept along the travelled segment
            // so hyperspeed flight can't out-jump the disc and leave map holes.
            self.reveal_swept(px, pz);
            self.note_village_visits(px, pz);
        }
        self.stream_tick();
        self.maybe_expand_stream_radius();
        self.stream_spent = stream_start.elapsed();
        // #258: only the nearest loaded, intact road runs a physical caravan.
        // Far routes stay abstract and cost no creature/pathfinding work.
        self.update_route_caravan(dtf);

        self.raycast_target();
        if self.mining && self.has_target {
            let bt = self.break_time(self.block_at(self.target));
            self.mine_progress += dtf / bt;
            if self.mine_progress >= 1.0 {
                let t = self.target;
                self.break_block(t);
                self.damage_held_tool();
                self.mine_progress = 0.0;
                self.raycast_target();
            }
        } else {
            self.mine_progress = 0.0;
        }

        // View-bob + footsteps.
        let walking = self.mode == bf_game_mode::BF_MODE_SURVIVAL
            && self.on_ground
            && (input.move_forward.abs() + input.move_strafe.abs() > 0.1);
        if walking {
            self.bob_phase += dtf * 9.5;
            self.bob_amt = (self.bob_amt + dtf * 5.0).min(1.0);
            self.step_timer -= dtf;
            if self.step_timer <= 0.0 {
                self.step_timer = 0.45;
                let pv = self.player_voxel();
                let gy = self.floor_below(pv.x, pv.y + 1, pv.z);
                let fb = if gy != NO_FLOOR {
                    self.block_at(IVec3 {
                        x: pv.x,
                        y: gy - 1,
                        z: pv.z,
                    })
                } else {
                    GRASS
                };
                self.fx(2, pv, Self::footstep_class(fb));
                // #117 footprint: if the cell at the player's feet is fresh snow, compress
                // it into a trodden print. Bounded by construction (one cell per step, and
                // fresh snow only converts once), so there is no growing print buffer.
                if gy != NO_FLOOR {
                    self.stamp_footprint(IVec3 {
                        x: pv.x,
                        y: gy,
                        z: pv.z,
                    });
                }
            }
        } else {
            self.bob_amt = (self.bob_amt - dtf * 7.0).max(0.0);
        }

        self.maintain_creatures(dtf);
        self.maintain_danger_sites(dtf);
        self.maintain_villagers(dtf);
        self.maintain_regrowth(dtf);
        self.update_fortress_gate_animation(dtf);
        self.update_creatures(dtf);
        self.update_falling(dtf);
        self.update_debris(dtf);
    }
}
