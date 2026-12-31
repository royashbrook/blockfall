use super::*;
use std::cell::RefCell;
use std::time::Instant;

thread_local! {
    // One mesher per worker thread, used again for every job. It goes when the thread does.
    static MESHER: RefCell<GreedyMesher> = RefCell::new(GreedyMesher::new());
}

/// Jobs handed out and not yet uploaded. Enough to keep every worker busy for a frame.
const MESH_INFLIGHT_CAP: usize = 64;
/// A chunk near enough to be lit first takes over 20 times as long to hand out as a far one, so
/// it counts as this many of STREAM_FLOOR.
const LIT_JOB: usize = 4;
/// Choosing the next chunks looks at every one that waits, thousands while the view fills. So it
/// chooses this many at once and uses them for a few frames. New land nearer by waits that long
/// at most.
const MESH_BATCH: usize = 2 * MESH_INFLIGHT_CAP;
const MESH_BATCH_FRAMES: u32 = 8;

impl<'c> World<'c> {
    pub(super) fn gpu_alloc(&self, bytes: u32) -> bf_gpu_buffer {
        match self.alloc.alloc {
            Some(f) => f(self.alloc.user, bytes),
            None => bf_gpu_buffer {
                handle: 0,
                contents: std::ptr::null_mut(),
                bytes: 0,
            },
        }
    }

    pub(super) fn gpu_free(&self, handle: bf_handle) {
        if let Some(f) = self.alloc.free_ {
            f(self.alloc.user, handle);
        }
    }

    fn scan_chunk_props(&self, cc: ChunkCoord) -> Vec<bf_prop_instance> {
        let mut props: Vec<bf_prop_instance> = Vec::new();
        let ch = match self.store.get(cc) {
            Some(c) => c,
            None => return props,
        };
        if !ch.palette().iter().any(|&b| Self::is_prop_block(b) || Self::is_tree_block(b)) {
            return props;
        }
        let sat = self.region_sat(cc);
        let bx = cc.x * KCHUNK_DIM;
        let by = cc.y * KCHUNK_DIM;
        let bz = cc.z * KCHUNK_DIM;
        for lz in 0..KCHUNK_DIM {
            for ly in 0..KCHUNK_DIM {
                for lx in 0..KCHUNK_DIM {
                    let id = ch.get(lx as usize, ly as usize, lz as usize);
                    let prop = Self::is_prop_block(id);
                    let tree = Self::is_tree_block(id);
                    if !prop && !tree {
                        continue;
                    }
                    if tree && (id == 5 || id == 27 || id == 48) {
                        let see_through = |ax: i32, ay: i32, az: i32| -> bool {
                            if ax < 0
                                || ay < 0
                                || az < 0
                                || ax >= KCHUNK_DIM
                                || ay >= KCHUNK_DIM
                                || az >= KCHUNK_DIM
                            {
                                return true;
                            }
                            let n = ch.get(ax as usize, ay as usize, az as usize);
                            n == 0 || n == 9
                        };
                        let exposed = see_through(lx + 1, ly, lz)
                            || see_through(lx - 1, ly, lz)
                            || see_through(lx, ly + 1, lz)
                            || see_through(lx, ly - 1, lz)
                            || see_through(lx, ly, lz + 1)
                            || see_through(lx, ly, lz - 1);
                        if !exposed {
                            continue;
                        }
                    }
                    let mut h = ((bx + lx).wrapping_mul(73856093)
                        ^ (by + ly).wrapping_mul(19349663)
                        ^ (bz + lz).wrapping_mul(83492791)) as u32;
                    if id == 21 || id == 22 || id == 49 {
                        let is_logf = |dx: i32, dy: i32, dz: i32| -> bool {
                            let b = self.block_at(IVec3 {
                                x: bx + lx + dx,
                                y: by + ly + dy,
                                z: bz + lz + dz,
                            });
                            b == 21 || b == 22 || b == 49
                        };
                        let above = is_logf(0, 1, 0);
                        let below = is_logf(0, -1, 0);
                        let xax = is_logf(1, 1, 0)
                            || is_logf(-1, 1, 0)
                            || is_logf(1, -1, 0)
                            || is_logf(-1, -1, 0)
                            || is_logf(1, 0, 0)
                            || is_logf(-1, 0, 0);
                        let zax = is_logf(0, 1, 1)
                            || is_logf(0, 1, -1)
                            || is_logf(0, -1, 1)
                            || is_logf(0, -1, -1)
                            || is_logf(0, 0, 1)
                            || is_logf(0, 0, -1);
                        if !above && !below && !xax && !zax {
                            h &= 0x001FFFFF;
                        } else if !above && !below {
                            let axis: u32 = if zax && !xax { 1 } else { 0 };
                            h = 0x80000000 | (axis << 30) | (h & 0x3FFFFFFF);
                        } else {
                            let mut level = 0;
                            for k in 1..=24 {
                                if !is_logf(0, -k, 0) {
                                    break;
                                }
                                level += 1;
                            }
                            if level > 127 {
                                level = 127;
                            }
                            let mut slant: u32 = 0;
                            let mut sdir: u32 = 0;
                            if !below {
                                if is_logf(1, -1, 0) {
                                    slant = 1;
                                    sdir = 0;
                                } else if is_logf(-1, -1, 0) {
                                    slant = 1;
                                    sdir = 1;
                                } else if is_logf(0, -1, 1) {
                                    slant = 1;
                                    sdir = 2;
                                } else if is_logf(0, -1, -1) {
                                    slant = 1;
                                    sdir = 3;
                                }
                            }
                            h = ((level as u32) << 24)
                                | (slant << 23)
                                | (sdir << 21)
                                | (h & 0x001FFFFF);
                        }
                    } else if id == 38 || id == 42 {
                        let same = |dx: i32, dz: i32| -> bool {
                            self.block_at(IVec3 {
                                x: bx + lx + dx,
                                y: by + ly,
                                z: bz + lz + dz,
                            }) == id
                        };
                        let mut dens: u32 = 0;
                        for dz2 in -1..=1 {
                            for dx2 in -1..=1 {
                                if (dx2 != 0 || dz2 != 0) && same(dx2, dz2) {
                                    dens += 1;
                                }
                            }
                        }
                        h = (h & 0x0FFFFFFF) | (dens << 28);
                    }
                    props.push(bf_prop_instance {
                        position: bf_vec3 {
                            x: (bx + lx) as f32,
                            y: (by + ly) as f32,
                            z: (bz + lz) as f32,
                        },
                        type_: id as u32,
                        seed: h,
                        sat,
                    });
                }
            }
        }
        props
    }

    fn chunk_has_water(&self, cc: ChunkCoord) -> bool {
        let ch = match self.store.get(cc) {
            Some(c) => c,
            None => return false,
        };
        if !ch.palette().contains(&WATER) {
            return false;
        }
        for lz in 0..KCHUNK_DIM {
            for ly in 0..KCHUNK_DIM {
                for lx in 0..KCHUNK_DIM {
                    if ch.get(lx as usize, ly as usize, lz as usize) == WATER {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub(super) fn remesh_dirty(&mut self) {
        if !self.has_alloc {
            return;
        }
        let async_mode = !self.sync_stream;
        if async_mode {
            self.ensure_pool();
        }
        let start = Instant::now();
        let budget = STREAM_BUDGET.saturating_sub(self.stream_spent);

        if async_mode {
            if let Some(rx) = self.mesh_rx.as_ref() {
                self.pending_mesh_results.extend(rx.try_iter());
            }
            self.pending_mesh_results.sort_by(|a, b| {
                Self::dist2(b.cc, self.last_center).cmp(&Self::dist2(a.cc, self.last_center))
            });
            // Half the time at most, so that the workers get their next jobs too.
            let mut shown = 0;
            while let Some(r) = self.pending_mesh_results.pop() {
                self.mesh_inflight.remove(&r.cc);
                shown += self.upload_mesh_result(r) as usize;
                if shown >= STREAM_FLOOR && start.elapsed() >= budget / 2 {
                    break;
                }
            }
        }

        // Player-edit remeshes first, outside the fresh-first scoring and the remesh
        // cap below. The main queue deliberately favors fresh meshes so streaming fill
        // wins, but with continuous streaming that starved edit remeshes: a broken
        // block stayed visible long after its voxel was air. Process this bounded lane
        // synchronously so a boundary edit cannot publish one chunk before the neighbour
        // that supplies its newly exposed face. An older worker result is harmless: the
        // edit bumped mesh_version, so upload_mesh_result rejects it when it arrives.
        if !self.urgent_dirty.is_empty() {
            let urgent: Vec<ChunkCoord> = self.urgent_dirty.drain().collect();
            let mut done_urgent = 0;
            for cc in urgent {
                if done_urgent >= 6 {
                    self.urgent_dirty.insert(cc); // remainder next tick
                    continue;
                }
                if !self.store.is_resident(cc) {
                    self.dirty.remove(&cc);
                    continue;
                }
                self.dirty.remove(&cc);
                done_urgent += 1;
                let faces = lighting::light_chunk(&mut self.store, cc);
                self.unlit_far_meshes.remove(&cc);
                if faces != 0 {
                    let dirs = [
                        IVec3 { x: 1, y: 0, z: 0 },
                        IVec3 { x: -1, y: 0, z: 0 },
                        IVec3 { x: 0, y: 1, z: 0 },
                        IVec3 { x: 0, y: -1, z: 0 },
                        IVec3 { x: 0, y: 0, z: 1 },
                        IVec3 { x: 0, y: 0, z: -1 },
                    ];
                    for f in 0..6 {
                        if faces & (1 << f) != 0 {
                            let nc = ChunkCoord {
                                x: cc.x + dirs[f].x,
                                y: cc.y + dirs[f].y,
                                z: cc.z + dirs[f].z,
                            };
                            if self.store.is_resident(nc) {
                                self.mark_dirty(nc);
                            }
                        }
                    }
                }
                self.remesh_one(cc);
            }
        }

        if self.dirty.is_empty() {
            return;
        }

        // Synchronous streaming (tests, tools) keeps fixed counts, so that it is repeatable.
        let kremesh_cap = if self.bulk_fill() { 6 } else { 3 };
        let mut order = if async_mode {
            self.take_mesh_batch()
        } else {
            self.choose_meshes(MESH_BUDGET * 4)
        };
        let mut done = 0;
        let mut handed_out = 0;
        let mut remeshes = 0;
        while let Some(cc) = order.pop() {
            if async_mode {
                if self.mesh_inflight.len() >= MESH_INFLIGHT_CAP
                    || (handed_out >= STREAM_FLOOR && start.elapsed() >= budget)
                {
                    order.push(cc);
                    break;
                }
                // Meshed for an edit, dropped, or on its way since the batch was chosen.
                if !self.dirty.contains(&cc) || self.mesh_inflight.contains(&cc) {
                    continue;
                }
            } else if done >= MESH_BUDGET {
                break;
            }
            let fresh = !self.meshes.contains_key(&cc);
            if !async_mode && !fresh && remeshes >= kremesh_cap {
                continue;
            }
            if !self.store.is_resident(cc) {
                self.dirty.remove(&cc);
                continue;
            }
            self.dirty.remove(&cc);
            if !fresh {
                remeshes += 1;
            }
            done += 1;
            let far_lod = self.chunk_center_distance_from(cc, self.pos) > 192.0;
            if async_mode && far_lod && (fresh || self.unlit_far_meshes.contains(&cc)) {
                self.unlit_far_meshes.insert(cc);
                self.submit_mesh_job(cc);
                handed_out += 1;
                continue;
            }
            handed_out += LIT_JOB;
            let faces = lighting::light_chunk(&mut self.store, cc);
            self.unlit_far_meshes.remove(&cc);
            if faces != 0 {
                let dirs = [
                    IVec3 { x: 1, y: 0, z: 0 },
                    IVec3 { x: -1, y: 0, z: 0 },
                    IVec3 { x: 0, y: 1, z: 0 },
                    IVec3 { x: 0, y: -1, z: 0 },
                    IVec3 { x: 0, y: 0, z: 1 },
                    IVec3 { x: 0, y: 0, z: -1 },
                ];
                for f in 0..6 {
                    if faces & (1 << f) != 0 {
                        let nc = ChunkCoord {
                            x: cc.x + dirs[f].x,
                            y: cc.y + dirs[f].y,
                            z: cc.z + dirs[f].z,
                        };
                        if self.store.is_resident(nc) {
                            self.mark_dirty(nc);
                        }
                    }
                }
            }
            if async_mode {
                self.submit_mesh_job(cc);
            } else {
                self.remesh_one(cc);
            }
        }
        if async_mode {
            self.mesh_batch = order;
        }
    }

    /// What is left of the chosen batch, or a new one when that has run out, is a few frames old,
    /// or was chosen for another place or direction: after a turn or a teleport the old one would
    /// send chunks nobody is looking at first.
    fn take_mesh_batch(&mut self) -> Vec<ChunkCoord> {
        let chunk = Self::to_chunk(self.player_voxel());
        let forward = self.forward_dir();
        let view = &mut self.mesh_batch_view;
        view.frames += 1;
        // The dot product is the cosine of the turn: 0.97 is about 14 degrees.
        if self.mesh_batch.is_empty()
            || view.frames > MESH_BATCH_FRAMES
            || view.chunk != chunk
            || dot(view.forward, forward) < 0.97
        {
            *view = MeshBatchView { chunk, forward, frames: 1 };
            self.mesh_batch = self.choose_meshes(MESH_BATCH);
        }
        std::mem::take(&mut self.mesh_batch)
    }

    /// The `count` waiting chunks to mesh first, best last: those with nothing on screen yet
    /// before the rest, then near ones and ones in front of the player.
    fn choose_meshes(&self, count: usize) -> Vec<ChunkCoord> {
        let cam_fwd = self.forward_dir();
        let pos = self.pos;
        let score = |a: ChunkCoord| -> f64 {
            let ctr = V3::new(
                (a.x as f32 + 0.5) * KCHUNK_DIM as f32,
                (a.y as f32 + 0.5) * KCHUNK_DIM as f32,
                (a.z as f32 + 0.5) * KCHUNK_DIM as f32,
            );
            let to = V3::new(
                Self::wrap_signed_f(ctr.x - pos.x),
                ctr.y - pos.y,
                Self::wrap_signed_f(ctr.z - pos.z),
            );
            let d2 = dot(to, to);
            let facing = dot(to, cam_fwd) / (d2.sqrt() + 0.001);
            let mut s = d2 as f64 * (if facing > 0.2 { 1.0 } else { 4.0 });
            if self.meshes.contains_key(&a) {
                s += 1e15;
            }
            s
        };
        // Score each chunk once, pick the best few, and only sort those.
        let mut all: Vec<(f64, ChunkCoord)> = self.dirty.iter().map(|&c| (score(c), c)).collect();
        if all.len() > count {
            all.select_nth_unstable_by(count - 1, |a, b| a.0.total_cmp(&b.0));
            all.truncate(count);
        }
        all.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        all.into_iter().map(|(_, c)| c).collect()
    }

    fn mesh_snapshot(&self, cc: ChunkCoord) -> SnapStore {
        let mut chunks: HashMap<ChunkCoord, PaletteChunk> = HashMap::new();
        let add = |w: &mut HashMap<ChunkCoord, PaletteChunk>, c: ChunkCoord| {
            if let Some(ch) = self.store.get(c) {
                w.insert(c, ch.clone());
            }
        };
        add(&mut chunks, cc);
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
        for d in dirs {
            add(&mut chunks, d);
        }
        let mut filled_loot_barrels = HashSet::new();
        if let Some(chunk) = chunks.get(&cc).filter(|ch| ch.palette().contains(&CHEST)) {
            for z in 0..KCHUNK_DIM as usize {
                for y in 0..KCHUNK_DIM as usize {
                    for x in 0..KCHUNK_DIM as usize {
                        if chunk.get(x, y, z) != CHEST {
                            continue;
                        }
                        let w = IVec3 {
                            x: cc.x * KCHUNK_DIM + x as i32,
                            y: cc.y * KCHUNK_DIM + y as i32,
                            z: cc.z * KCHUNK_DIM + z as i32,
                        };
                        if self.chest_has_contents(w) {
                            filled_loot_barrels.insert((w.x, w.y, w.z));
                        }
                    }
                }
            }
        }
        SnapStore {
            chunks,
            filled_loot_barrels,
        }
    }

    fn submit_mesh_job(&mut self, cc: ChunkCoord) {
        let snap = self.mesh_snapshot(cc);
        let tx = match self.mesh_tx.as_ref() {
            Some(t) => t.clone(),
            None => return,
        };
        if self.pool.is_none() {
            return;
        }
        let version = self.mesh_version(cc);
        self.mesh_inflight.insert(cc);
        let job = move || {
            let (mr, vbytes, ibytes) = MESHER.with_borrow_mut(|m| m.mesh(cc, &snap, false));
            let empty = mr.empty || mr.index_count == 0;
            let _ = tx.send(MeshJobResult {
                cc,
                version,
                vbytes: if empty { Vec::new() } else { vbytes },
                ibytes: if empty { Vec::new() } else { ibytes },
                index_count: mr.index_count,
                empty,
            });
        };
        self.pool.as_ref().unwrap().submit(job);
    }

    /// Put a finished mesh on screen. False when it was out of date and thrown away.
    fn upload_mesh_result(&mut self, r: MeshJobResult) -> bool {
        if !self.store.is_resident(r.cc) {
            return false;
        }
        if r.version != self.mesh_version(r.cc) {
            // Mostly a neighbour arrived meanwhile. Land that isn't on screen yet is worth
            // showing now, borders or not. Anything drawn since, a player's edit above all,
            // is newer than this.
            self.dirty.insert(r.cc);
            if self.meshes.contains_key(&r.cc) {
                return false;
            }
        }
        let props = self.scan_chunk_props(r.cc);
        let has_water = self.chunk_has_water(r.cc);
        if let Some(rec) = self.meshes.get(&r.cc) {
            if rec.has_buffers {
                self.gpu_free(rec.vbuf.handle);
                self.gpu_free(rec.ibuf.handle);
            }
        }
        let rec = self.meshes.entry(r.cc).or_default();
        rec.props = props;
        rec.has_water = has_water;
        rec.has_buffers = false;
        if r.empty {
            rec.index_count = 0;
            return true;
        }
        let vbytes_len = r.vbytes.len() as u32;
        let ibytes_len = r.ibytes.len() as u32;
        let vb = self.gpu_alloc(vbytes_len);
        let ib = self.gpu_alloc(ibytes_len);
        // #217: reject a null OR undersized buffer. copy_nonoverlapping below trusts
        // the returned allocation, so a caller allocator that hands back fewer bytes
        // than requested would corrupt memory. Free any real buffer we then drop.
        if vb.contents.is_null()
            || ib.contents.is_null()
            || vb.bytes < vbytes_len
            || ib.bytes < ibytes_len
        {
            if !vb.contents.is_null() {
                self.gpu_free(vb.handle);
            }
            if !ib.contents.is_null() {
                self.gpu_free(ib.handle);
            }
            let rec = self.meshes.get_mut(&r.cc).unwrap();
            rec.index_count = 0;
            return true;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(
                r.vbytes.as_ptr(),
                vb.contents as *mut u8,
                vbytes_len as usize,
            );
            std::ptr::copy_nonoverlapping(
                r.ibytes.as_ptr(),
                ib.contents as *mut u8,
                ibytes_len as usize,
            );
        }
        let rec = self.meshes.get_mut(&r.cc).unwrap();
        rec.vbuf = vb;
        rec.ibuf = ib;
        rec.index_count = r.index_count;
        rec.has_buffers = true;
        true
    }

    fn remesh_one(&mut self, cc: ChunkCoord) {
        let props = self.scan_chunk_props(cc);
        let has_water = self.chunk_has_water(cc);
        let snap = self.mesh_snapshot(cc);
        let (mr, vbytes, ibytes) = self.mesher.mesh(cc, &snap, false);
        if let Some(rec) = self.meshes.get(&cc) {
            if rec.has_buffers {
                self.gpu_free(rec.vbuf.handle);
                self.gpu_free(rec.ibuf.handle);
            }
        }
        let rec = self.meshes.entry(cc).or_default();
        rec.props = props;
        rec.has_water = has_water;
        rec.has_buffers = false;
        if mr.empty || mr.index_count == 0 {
            rec.index_count = 0;
            return;
        }
        let vb = self.gpu_alloc(mr.vertex_bytes);
        let ib = self.gpu_alloc(mr.index_bytes);
        if vb.contents.is_null() || ib.contents.is_null() {
            let rec = self.meshes.get_mut(&cc).unwrap();
            rec.index_count = 0;
            return;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(
                vbytes.as_ptr(),
                vb.contents as *mut u8,
                mr.vertex_bytes as usize,
            );
            std::ptr::copy_nonoverlapping(
                ibytes.as_ptr(),
                ib.contents as *mut u8,
                mr.index_bytes as usize,
            );
        }
        let rec = self.meshes.get_mut(&cc).unwrap();
        rec.vbuf = vb;
        rec.ibuf = ib;
        rec.index_count = mr.index_count;
        rec.has_buffers = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    extern "C" fn alloc(_user: *mut std::os::raw::c_void, bytes: u32) -> bf_gpu_buffer {
        let p = Box::leak(vec![0u8; bytes as usize].into_boxed_slice()).as_mut_ptr();
        bf_gpu_buffer { handle: p as bf_handle, contents: p.cast(), bytes }
    }

    /// A live world with one block in each of `n` chunks in a row.
    fn live_world(n: i32) -> World<'static> {
        let mut world = World::new(None);
        world.set_allocator(bf_gpu_allocator {
            user: std::ptr::null_mut(),
            alloc: Some(alloc),
            free_: None,
        });
        for x in 0..n {
            let cc = ChunkCoord { x, y: 0, z: 0 };
            world.store.get_or_create(cc).set(8, 7, 8, GRASS);
            world.mark_dirty(cc);
        }
        world
    }

    fn result(cc: ChunkCoord, version: u64, index_count: u32) -> MeshJobResult {
        MeshJobResult { cc, version, vbytes: vec![0; 64], ibytes: vec![0; 24], index_count, empty: false }
    }

    /// A live world with thousands of chunks waiting, all too far off to be lit first, and a
    /// frame that never has any time left.
    fn crowded_world() -> World<'static> {
        let mut world = live_world(0);
        let c = World::to_chunk(world.player_voxel());
        for x in -50..50 {
            for z in 14..94 {
                let cc = World::canon_chunk(ChunkCoord { x: c.x + x, y: c.y, z: c.z + z });
                world.store.get_or_create(cc).set(8, 7, 8, GRASS);
                world.mark_dirty(cc);
            }
        }
        world.stream_spent = STREAM_BUDGET * 100;
        world
    }

    /// One frame, and then every job it handed out is done. Returns the chunks it handed out.
    fn frame(world: &mut World) -> Vec<ChunkCoord> {
        let before = world.dirty.clone();
        world.remesh_dirty();
        let rx = world.mesh_rx.as_ref().unwrap();
        while world.pending_mesh_results.len() < world.mesh_inflight.len() {
            world.pending_mesh_results.push(rx.recv().unwrap());
        }
        before.difference(&world.dirty).copied().collect()
    }

    /// However many chunks wait and however slow the machine is, the workers get several jobs in
    /// every frame, and as many meshes are shown. It was one of each once choosing among the
    /// waiting chunks had used up the time, and a full view took minutes.
    #[test]
    fn thousands_waiting_do_not_starve_the_workers() {
        let mut world = crowded_world();
        assert_eq!(world.dirty.len(), 8000);
        let jobs: usize = (0..30).map(|_| frame(&mut world).len()).sum();
        assert!(jobs >= 30 * 6, "{jobs} jobs in 30 frames");
        assert!(world.meshes.len() >= 29 * 6, "{} meshes shown", world.meshes.len());
    }

    /// Looking at everything that waits is the cost that grows, so it happens once in a while.
    #[test]
    fn a_batch_is_chosen_once_for_several_frames() {
        let mut world = crowded_world();
        let mut chosen = 0;
        for _ in 0..3 * MESH_BATCH_FRAMES {
            frame(&mut world);
            chosen += (world.mesh_batch_view.frames == 1) as u32;
        }
        assert_eq!(chosen, 3);
    }

    #[test]
    fn a_turn_or_a_teleport_drops_the_batch() {
        let mut world = crowded_world();
        let far = |world: &World, c: &ChunkCoord| world.chunk_center_distance_from(*c, world.pos);
        let nearest = |world: &World| {
            world.dirty.iter().map(|c| far(world, c)).fold(f32::MAX, f32::min)
        };
        frame(&mut world);
        assert!(!world.mesh_batch.is_empty());

        // To the other end of the waiting land.
        world.pos.z += 100.0 * KCHUNK_DIM as f32;
        let near = nearest(&world);
        for c in frame(&mut world) {
            assert!(far(&world, &c) < near + 32.0, "{c:?} was chosen for the old place");
        }

        // To the middle of it, where there is land on every side, and then right round.
        world.pos.z -= 46.0 * KCHUNK_DIM as f32;
        for yaw in [0.0, std::f32::consts::PI] {
            world.yaw = yaw;
            world.pitch = 0.0;
            let forward = world.forward_dir();
            for c in frame(&mut world) {
                let dz = (c.z as f32 + 0.5) * KCHUNK_DIM as f32 - world.pos.z;
                let dx = (c.x as f32 + 0.5) * KCHUNK_DIM as f32 - world.pos.x;
                let ahead = World::wrap_signed_f(dx) * forward.x + World::wrap_signed_f(dz) * forward.z;
                assert!(ahead > -1.5 * KCHUNK_DIM as f32, "{c:?} is behind the player");
            }
        }
    }

    #[test]
    fn near_land_that_arrives_later_does_not_wait_for_the_queue() {
        let mut world = crowded_world();
        frame(&mut world);
        let c = World::to_chunk(world.player_voxel());
        let near = World::canon_chunk(ChunkCoord { x: c.x, y: c.y, z: c.z + 13 });
        world.store.get_or_create(near).set(8, 7, 8, GRASS);
        world.mark_dirty(near);
        let waited = (1..).take_while(|_| !frame(&mut world).contains(&near)).count() as u32;
        assert!(waited < MESH_BATCH_FRAMES, "{waited} frames");
    }

    #[test]
    fn a_frame_with_no_time_left_still_does_some_jobs_and_every_edit() {
        let mut world = live_world(12);
        let edited = [ChunkCoord { x: 9, y: 0, z: 0 }, ChunkCoord { x: 10, y: 0, z: 0 }];
        world.urgent_dirty.extend(edited);
        world.stream_spent = STREAM_BUDGET * 100;

        world.remesh_dirty();

        for cc in edited {
            assert!(world.meshes[&cc].has_buffers, "an edit is on screen the same frame");
        }
        assert_eq!(world.mesh_inflight.len(), STREAM_FLOOR / LIT_JOB, "and streaming still moves on");
    }

    #[test]
    fn an_out_of_date_mesh_is_shown_only_where_there_is_nothing_yet() {
        let mut world = live_world(1);
        let cc = ChunkCoord { x: 0, y: 0, z: 0 };
        world.dirty.clear();
        let old = world.mesh_version(cc);
        world.mark_dirty(cc); // a neighbour arrived while the job ran
        world.dirty.clear();

        assert!(world.upload_mesh_result(result(cc, old, 6)));
        assert_eq!(world.meshes[&cc].index_count, 6, "land shows as soon as there is a mesh");
        assert!(world.dirty.contains(&cc), "and is put right afterwards");

        // The player breaks a block: that mesh is drawn at once and nothing older replaces it.
        world.urgent_dirty.insert(cc);
        world.remesh_dirty();
        let edited = world.meshes[&cc].index_count;
        assert_ne!(edited, 6);
        assert!(!world.upload_mesh_result(result(cc, old, 6)));
        assert_eq!(world.meshes[&cc].index_count, edited);
    }

    #[test]
    fn urgent_remesh_does_not_wait_for_stale_inflight_job() {
        let mut world = World::new(None);
        world.set_allocator(bf_gpu_allocator {
            user: std::ptr::null_mut(),
            alloc: None,
            free_: None,
        });
        let cc = ChunkCoord { x: 0, y: 0, z: 0 };
        world.store.get_or_create(cc).set(8, 7, 8, GRASS);
        world.mark_dirty(cc);
        world.urgent_dirty.insert(cc);
        // Simulate an older snapshot still registered with the live worker pool.
        world.mesh_inflight.insert(cc);

        world.remesh_dirty();

        assert!(!world.urgent_dirty.contains(&cc));
        assert!(
            world.meshes.contains_key(&cc),
            "urgent remesh ran synchronously despite the stale worker"
        );
    }
}
