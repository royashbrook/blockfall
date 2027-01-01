use super::*;

/// Generated chunks one frame takes in at most, if STREAM_BUDGET allows, and how many may be
/// waiting on the workers. The second is a queue length, so a slower machine works through the
/// same queue in more frames. Moving gets the smaller pair: every worker busy at once makes the
/// slowest frames longer, and that shows most in motion (#361).
const GEN_STILL: (usize, usize) = (24, 48);
const GEN_MOVING: (usize, usize) = (16, 32);

impl<'c> World<'c> {
    pub(super) fn recompute_stream_set(&mut self) {
        self.gen_queue.clear();
        let c = self.last_center;
        let target_r = self.stream_active_r.clamp(2, self.stream_r);
        let near_r = full_stack_radius_chunks().min(target_r);
        let player_cy = Self::floordiv(Self::ifloor(self.pos.y), KCHUNK_DIM);
        for dx in -target_r..=target_r {
            for dz in -target_r..=target_r {
                // Surface-first everywhere: far columns stream only the band around the
                // surface (and down to the player when submerged); the near bubble keeps
                // the full stack so digging and caves always work. Creative used to force
                // FULL Y stacks for every column in radius, which burned most of the gen
                // budget on invisible underground and left visible holes while flying.
                let near = dx * dx + dz * dz <= near_r * near_r;
                // #191: a SQUARE load box, filled radiating outward (the gen_queue
                // sorts nearest-first below). An earlier round cull was reverted:
                // culling the corners de-rendered already-loaded chunks as the
                // player moved, so the round boundary thrashed in/out and left an
                // empty ring when moving fast. Keeping everything already loaded
                // (and accepting the square) is what the player actually wants.
                // #179: canonical column so the cache key (and the queued chunk
                // below) is unique on the torus even when the window straddles
                // the seam.
                let col_cx = (c.x + dx).rem_euclid(WRAP_CHUNKS);
                let col_cz = (c.z + dz).rem_euclid(WRAP_CHUNKS);
                let mut surf_cy = player_cy;
                if !near {
                    let key = (col_cx as i64) << 32 | (col_cz as u32 as i64);
                    if let Some(&v) = self.surf_cy_cache.get(&key) {
                        surf_cy = v;
                    } else {
                        let sy = worldgen::worldgen_surface_height(
                            col_cx * KCHUNK_DIM + KCHUNK_DIM / 2,
                            col_cz * KCHUNK_DIM + KCHUNK_DIM / 2,
                            self.seed,
                        );
                        surf_cy = Self::floordiv(sy, KCHUNK_DIM);
                        if self.surf_cy_cache.len() > 200000 {
                            self.surf_cy_cache.clear();
                        }
                        self.surf_cy_cache.insert(key, surf_cy);
                    }
                }
                // Flyover: a player strictly above the surface only needs the surface
                // chunk and the one above it; the below-surface layer (dig adjacency,
                // caves) queues once they are at or below surface level, and the near
                // bubble always carries the full stack for mining. This is what keeps
                // fly-around from generating visible underground at all.
                let lo = if player_cy > surf_cy {
                    surf_cy
                } else {
                    player_cy.min(surf_cy) - 1
                };
                let hi = surf_cy + 1;
                for cy in CY_MIN..=CY_MAX {
                    let want = near || (cy >= lo && cy <= hi);
                    if !want {
                        continue;
                    }
                    let cc = ChunkCoord {
                        x: col_cx,
                        y: cy,
                        z: col_cz,
                    };
                    if !self.store.is_resident(cc) {
                        self.gen_queue.push(cc);
                    }
                }
            }
        }
        self.gen_queue
            .sort_by(|a, b| Self::dist2(*b, c).cmp(&Self::dist2(*a, c)));
        self.evict_far();
        // An edited chunk that comes back into range is still in memory, so it never
        // passes through the generation queue. It only needs its mesh again.
        let back: Vec<ChunkCoord> = self
            .edited
            .iter()
            .copied()
            .filter(|cc| {
                Self::wrap_signed_chunk(cc.x - c.x).abs() <= target_r
                    && Self::wrap_signed_chunk(cc.z - c.z).abs() <= target_r
                    && !self.meshes.contains_key(cc)
                    && !self.dirty.contains(cc)
                    && !self.mesh_inflight.contains(cc)
            })
            .collect();
        for cc in back {
            self.mark_dirty(cc);
        }
    }

    /// Drop chunks outside the render box. An edited chunk only loses its mesh: the
    /// generator cannot rebuild what a player built.
    fn evict_far(&mut self) {
        let mut drop: Vec<ChunkCoord> = Vec::new();
        for (cc, _) in self.meshes.iter() {
            // #179: nearest-image distance so meshes just across the seam are
            // "near", not 32K blocks away. #191: SQUARE eviction (reverted the
            // round radius) so a chunk already loaded is never dropped until it is
            // truly outside the render box; the round version thrashed boundary
            // chunks and left an empty ring when moving fast.
            if Self::wrap_signed_chunk(cc.x - self.last_center.x).abs() > self.stream_r + 1
                || Self::wrap_signed_chunk(cc.z - self.last_center.z).abs() > self.stream_r + 1
            {
                drop.push(*cc);
            }
        }
        for cc in drop {
            if let Some(rec) = self.meshes.get(&cc) {
                if rec.has_buffers && self.has_alloc {
                    self.gpu_free(rec.vbuf.handle);
                    self.gpu_free(rec.ibuf.handle);
                }
            }
            self.meshes.remove(&cc);
            self.unlit_far_meshes.remove(&cc);
            self.mesh_versions.remove(&cc);
            self.mesh_inflight.remove(&cc);
            if !self.edited.contains(&cc) {
                self.store.evict(cc);
            }
        }
    }

    pub(super) fn stream_backlog(&self) -> usize {
        self.gen_queue.len()
            + self.gen_inflight.len()
            + self.pending_gen_results.len()
            + self.dirty.len()
            + self.mesh_inflight.len()
            + self.pending_mesh_results.len()
    }

    pub(super) fn maybe_expand_stream_radius(&mut self) {
        if self.stream_active_r >= self.stream_r {
            return;
        }
        // Gate on the GENERATION backlog only. The full stream_backlog() includes the
        // dirty set and mesh queues, which never drain in live play (shadow refills,
        // footprints, block edits keep them busy), so gating on it stalled the radius
        // at the starting bubble forever: the player saw a tiny loaded disc ahead and
        // a long trail of old chunks behind. Meshing continues in parallel; the radius
        // only needs the near terrain to be GENERATED before it widens.
        let gen_backlog =
            self.gen_queue.len() + self.gen_inflight.len() + self.pending_gen_results.len();
        if gen_backlog > 24 {
            return;
        }
        self.stream_active_r += 1;
        self.recompute_stream_set();
    }

    pub(super) fn mark_dirty(&mut self, cc: ChunkCoord) {
        // #179: dirty / mesh-version keys are canonical, matching store keys.
        let cc = Self::canon_chunk(cc);
        self.dirty.insert(cc);
        self.mesh_next_version = self.mesh_next_version.wrapping_add(1);
        if self.mesh_next_version == 0 {
            self.mesh_next_version = 1;
        }
        self.mesh_versions.insert(cc, self.mesh_next_version);
    }

    pub(super) fn mesh_version(&self, cc: ChunkCoord) -> u64 {
        self.mesh_versions.get(&cc).copied().unwrap_or(0)
    }

    pub(super) fn dirty_chunk_and_resident_neighbours(&mut self, cc: ChunkCoord) {
        self.mark_dirty(cc);
        let dirs = [
            ChunkCoord {
                x: cc.x + 1,
                y: cc.y,
                z: cc.z,
            },
            ChunkCoord {
                x: cc.x - 1,
                y: cc.y,
                z: cc.z,
            },
            ChunkCoord {
                x: cc.x,
                y: cc.y + 1,
                z: cc.z,
            },
            ChunkCoord {
                x: cc.x,
                y: cc.y - 1,
                z: cc.z,
            },
            ChunkCoord {
                x: cc.x,
                y: cc.y,
                z: cc.z + 1,
            },
            ChunkCoord {
                x: cc.x,
                y: cc.y,
                z: cc.z - 1,
            },
        ];
        for nc in dirs {
            // mark_dirty canonicalizes; is_resident wraps in the store.
            if self.store.is_resident(nc) {
                self.mark_dirty(nc);
            }
        }
    }

    pub(super) fn bulk_fill(&self) -> bool {
        // Edited chunks stay resident however far away they are, so they do not count.
        let near = self.store.resident_count().saturating_sub(self.edited.len());
        !self.moving && near < 128 && self.stream_backlog() > 384
    }

    pub(super) fn ensure_pool(&mut self) {
        if self.pool.is_some() {
            return;
        }
        self.pool = Some(crate::jobs::WorkerPool::new(
            crate::jobs::recommended_workers(),
        ));
        let (gtx, grx) = std::sync::mpsc::channel::<GenResult>();
        let (mtx, mrx) = std::sync::mpsc::channel::<MeshJobResult>();
        self.gen_tx = Some(gtx);
        self.gen_rx = Some(grx);
        self.mesh_tx = Some(mtx);
        self.mesh_rx = Some(mrx);
    }

    pub(super) fn stream_tick(&mut self) {
        if self.gen.is_none() {
            return;
        }
        if self.sync_stream {
            let mut made = 0;
            while !self.gen_queue.is_empty() && made < GEN_BUDGET {
                let cc = self.gen_queue.pop().unwrap();
                if self.store.is_resident(cc) {
                    continue;
                }
                let ch = match self.gen_chunk(cc) {
                    Some(c) => c,
                    None => continue,
                };
                if ch.is_uniform() && ch.get(0, 0, 0) == AIR {
                    made += 1;
                    continue;
                }
                self.store.insert(ch);
                self.dirty_chunk_and_resident_neighbours(cc);
                self.shadow.refill_cols.insert((cc.x, cc.z));
                made += 1;
            }
            return;
        }

        self.ensure_pool();
        let start = std::time::Instant::now();
        let (gen_collect, gen_inflight) = if self.moving { GEN_MOVING } else { GEN_STILL };
        let gen_drain = gen_collect * 4;
        if let Some(rx) = self.gen_rx.as_ref() {
            while self.pending_gen_results.len() < gen_drain {
                match rx.try_recv() {
                    Ok(r) => self.pending_gen_results.push(r),
                    Err(_) => break,
                }
            }
        }
        self.pending_gen_results.sort_by(|a, b| {
            Self::dist2(b.cc, self.last_center).cmp(&Self::dist2(a.cc, self.last_center))
        });
        let mut handled = 0;
        let mut later = Vec::new();
        while handled < gen_collect {
            let Some(r) = self.pending_gen_results.pop() else {
                break;
            };
            // Laying a road through a chunk can take milliseconds, and any other chunk takes next
            // to nothing. So once the time is up, only those with a road wait for the next frame.
            // The nearest chunk never waits. In motion all the others do, or road chunks would
            // come up in more frames and make the slowest ones slower.
            if handled > 0
                && start.elapsed() >= STREAM_BUDGET / 2
                && (self.moving || self.road_routes.iter().any(|road| road.may_touch_chunk(r.cc)))
            {
                later.push(r);
                continue;
            }
            handled += 1;
            self.gen_inflight.remove(&r.cc);
            if self.store.is_resident(r.cc) {
                continue;
            }
            let mut chunk = r.chunk;
            // Worker generation is seed-only; tier-derived growth and roads use the
            // current frame-thread state so a promotion racing a job cannot land a
            // stale chunk.
            self.apply_settlement_growth_to_chunk(r.cc, &mut chunk);
            self.apply_roads_to_chunk(r.cc, &mut chunk);
            if chunk.is_uniform() && chunk.get(0, 0, 0) == AIR {
                continue;
            }
            self.store.insert(chunk);
            self.dirty_chunk_and_resident_neighbours(r.cc);
            self.shadow.new_cols.insert((r.cc.x, r.cc.z));
        }
        self.pending_gen_results.append(&mut later);

        let (seed, village) = (self.seed, self.first_village);
        while !self.gen_queue.is_empty() && self.gen_inflight.len() < gen_inflight {
            let cc = self.gen_queue.pop().unwrap();
            if self.store.is_resident(cc) || self.gen_inflight.contains(&cc) {
                continue;
            }
            let tx = match self.gen_tx.as_ref() {
                Some(t) => t.clone(),
                None => break,
            };
            if self.pool.is_none() {
                break;
            }
            self.gen_inflight.insert(cc);
            let trail = self.trail.clone();
            let job = move || {
                let mut g = TerrainGen::new();
                g.seed(seed);
                let mut ch = PaletteChunk::new(cc, 0);
                g.generate(cc, &mut ch);
                if let Some(village) = village {
                    worldgen::worldgen_fill_holes(village, cc, &mut ch, seed);
                    worldgen::worldgen_lay_trail(&trail, cc, &mut ch, seed);
                }
                let _ = tx.send(GenResult { cc, chunk: ch });
            };
            self.pool.as_ref().unwrap().submit(job);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chunks with a road may wait, but only for the others. Standing still, every chunk without
    /// one is taken in as fast as a frame's limit allows. A frame always takes in something, and
    /// each chunk ends up the way it is made in one go.
    #[test]
    fn chunks_with_roads_wait_for_the_others_and_all_get_finished() {
        for moving in [false, true] {
            let mut world = World::new(Some(TerrainGen::new()));
            world.set_render_distance(24);
            world.init_world(4242);
            world.ensure_pool();
            world.moving = moving;

            // The surface chunks around the player, 40 that a road may touch and 40 others.
            let c = world.last_center;
            let (mut roads, mut plain) = (Vec::new(), Vec::new());
            for (x, z) in (-24..24).flat_map(|x| (-24..24).map(move |z| (x, z))) {
                let (x, z) = ((c.x + x).rem_euclid(WRAP_CHUNKS), (c.z + z).rem_euclid(WRAP_CHUNKS));
                let ground = worldgen::worldgen_surface_height(x * KCHUNK_DIM + 8, z * KCHUNK_DIM + 8, world.seed);
                let cc = ChunkCoord { x, y: World::floordiv(ground, KCHUNK_DIM), z };
                let road = world.road_routes.iter().any(|road| road.may_touch_chunk(cc));
                let kind = if road { &mut roads } else { &mut plain };
                if kind.len() < 40 && !world.store.is_resident(cc) {
                    kind.push(cc);
                }
            }
            assert_eq!((roads.len(), plain.len()), (40, 40), "chunks to test with");

            let mut want = Vec::new();
            for &cc in roads.iter().chain(&plain) {
                want.push(world.gen_chunk(cc).unwrap());
                let mut raw = PaletteChunk::new(cc, 0);
                let mut gen = TerrainGen::new();
                gen.seed(world.seed);
                gen.generate(cc, &mut raw);
                world.gen_inflight.insert(cc);
                world.pending_gen_results.push(GenResult { cc, chunk: raw });
            }

            let there = |world: &World, of: &[ChunkCoord]| of.iter().filter(|c| world.store.is_resident(**c)).count();
            let (mut frames, mut plain_done, mut log) = (0, 0, String::new());
            while !world.pending_gen_results.is_empty() {
                let before = there(&world, &roads) + there(&world, &plain);
                world.gen_queue.clear();
                world.stream_tick();
                frames += 1;
                let now = (there(&world, &roads), there(&world, &plain));
                log += &format!(" {}+{}", now.0, now.1);
                assert!(now.0 + now.1 > before, "a frame took in nothing:{log}");
                if plain_done == 0 && now.1 == plain.len() {
                    plain_done = frames;
                }
            }
            assert!(world.gen_inflight.is_empty());
            assert!(
                moving || plain_done <= 80usize.div_ceil(GEN_STILL.0),
                "chunks without a road waited {plain_done} frames, taken in with a road + without:{log}"
            );
            for want in &want {
                let got = world.store.get(want.coord()).unwrap();
                let same = (0..4096).all(|i| {
                    let (x, y, z) = (i % 16, i / 16 % 16, i / 256);
                    got.get(x, y, z) == want.get(x, y, z)
                });
                assert!(same, "{:?} came out different", want.coord());
            }
        }
    }
}
