//! What two worlds tell each other when people play together (#359). Everything here that
//! reads bytes reads what somebody on the network sent.

use super::persistence::ByteReader;
use super::*;

/// How far up and down a block can be, seen from another player's game. Far more than
/// anyone builds.
const HEIGHTS: std::ops::Range<i32> = -256..4096;
/// Changed chunks a world takes in from others: about 20 times the biggest world so far.
const MOST_CHUNKS: usize = 100_000;
const MOST_VILLAGES: usize = 1024;

impl<'c> World<'c> {
    /// Is this the world of a friend?
    pub(crate) fn is_guest(&self) -> bool {
        self.guest
    }

    /// Is there room for a block or chunk of another player's here?
    pub(super) fn takes_from_others(&self, y: i32, cc: ChunkCoord) -> bool {
        HEIGHTS.contains(&y) && (self.edited.len() < MOST_CHUNKS || self.edited.contains(&cc))
    }

    /// A block another player changed. False when it can't be.
    pub fn apply_remote_edit(&mut self, w: IVec3, b: BlockId) -> bool {
        let ok = self.takes_from_others(w.y, Self::to_chunk(Self::canon_block(w)));
        if ok {
            self.set_block_remote(w, b, true);
        }
        ok
    }

    /// Every changed chunk there is, the ones nearest to a place last. None is home.
    pub(crate) fn changed_chunks(&self, near: Option<(f32, f32)>) -> Vec<ChunkCoord> {
        let mut chunks: Vec<ChunkCoord> = self.edited.iter().copied().collect();
        let (x, z) = near.unwrap_or((self.spawn.x, self.spawn.z));
        let place = Self::to_chunk(IVec3 { x: Self::ifloor(x), y: 0, z: Self::ifloor(z) });
        chunks.sort_by_key(|&cc| std::cmp::Reverse(Self::dist2(Self::canon_chunk(cc), Self::canon_chunk(place))));
        chunks
    }

    /// A chunk came from the host: put a block of ours back in it.
    pub(crate) fn keep_edit(&mut self, w: IVec3, b: BlockId) {
        if self.store.is_resident(Self::to_chunk(w)) && self.block_at(w) != b {
            self.set_block_remote(w, b, true);
        }
    }

    /// Make the host's world anew, as on joining, with the player where they are.
    pub(crate) fn enter_again(&mut self) {
        let (pos, yaw, pitch) = (self.pos, self.yaw, self.pitch);
        self.init_world(self.seed);
        self.guest = true;
        (self.pos, self.yaw, self.pitch) = (pos, yaw, pitch);
        self.last_center = Self::to_chunk(self.player_voxel());
        self.ensure_clear_spawn_at_pos();
        self.recompute_stream_set();
    }

    pub(crate) fn pack_chunk(&self, cc: ChunkCoord) -> Option<Vec<u8>> {
        self.store.get(cc).map(PaletteChunk::pack)
    }

    /// Put a chunk of the host's in the place of ours.
    pub(crate) fn take_chunk(&mut self, bytes: &[u8]) {
        let Some(ch) = PaletteChunk::unpack(bytes) else { return };
        let cc = ch.coord();
        if cc != Self::canon_chunk(cc) || !self.takes_from_others(cc.y.saturating_mul(KCHUNK_DIM), cc) {
            return;
        }
        // Back after a break most of the world is still here as it was.
        if self.edited.contains(&cc) && self.store.get(cc).is_some_and(|here| here.same_blocks(&ch)) {
            return;
        }
        self.edited.insert(cc);
        self.store.insert(ch);
        // Out of view it waits: coming into view gives an edited chunk its mesh.
        let near = |a: i32, b: i32| Self::wrap_signed_chunk(a - b).abs() <= self.stream_active_r;
        if self.meshes.contains_key(&cc) || (near(cc.x, self.last_center.x) && near(cc.z, self.last_center.z)) {
            self.dirty_chunk_and_resident_neighbours(cc);
            self.shadow.refill_cols.insert((cc.x, cc.z));
        }
        // Whoever stood where a wall is now is lifted out of it.
        let here = Self::to_chunk(self.player_voxel());
        if (cc.x, cc.z) == (here.x, here.z) && self.box_collides(self.pos) {
            self.ensure_clear_spawn_at_pos();
        }
    }

    /// How far each village has grown and which places were found. Roads and workshops
    /// follow from that, also in chunks nobody changed.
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
        }
        for &(ax, az) in &self.visited_villages {
            out.extend_from_slice(&ax.to_le_bytes());
            out.extend_from_slice(&az.to_le_bytes());
        }
        out
    }

    pub(crate) fn take_places(&mut self, bytes: &[u8]) {
        let mut r = ByteReader::new(bytes);
        let is_place = |x: i32, z: i32, seed: u64| {
            if Self::wrap_block(x) != x || Self::wrap_block(z) != z {
                return false;
            }
            let near = worldgen::worldgen_settlement_near(x, z, 1, seed);
            near.is_some_and(|(_, ax, az)| (Self::wrap_block(ax), Self::wrap_block(az)) == (x, z))
        };
        let mut villages = HashMap::new();
        for _ in 0..r.u32().unwrap_or(0).min(MOST_VILLAGES as u32) {
            let (Some(x), Some(z), Some(wood_cells), Some(progress)) = (r.i32(), r.i32(), r.i32(), r.i32()) else { return };
            let (Some(tier), Some(lights), Some(fortified)) = (r.u8(), r.u8(), r.u8()) else { return };
            if is_place(x, z, self.seed) {
                let tier = tier.min(3);
                villages.insert((x, z), VillageState { tier, lights, wood_cells, progress, fortified: fortified != 0 });
            }
        }
        let mut found = Vec::new();
        while let (Some(x), Some(z)) = (r.i32(), r.i32()) {
            if found.len() < map::MAP_MAX_VILLAGES && is_place(x, z, self.seed) && !found.contains(&(x, z)) {
                found.push((x, z));
            }
        }
        let grown: Vec<(i32, i32)> =
            villages.iter().filter(|(&(x, z), v)| v.tier > self.raw_village_tier(x, z)).map(|(&at, _)| at).collect();
        // Laying out the roads takes a tenth of a second, and a torch does not move them.
        let same_roads = grown.is_empty() && found == self.visited_villages;
        self.villages = villages;
        self.visited_villages = found;
        if same_roads {
            return;
        }
        self.rebuild_road_routes();
        self.refresh_resident_roads();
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
            assert!(!w.apply_remote_edit(IVec3 { x, y, z }, STONE));
        }
        assert!(w.apply_remote_edit(IVec3 { x: i32::MIN, y: 300, z: i32::MAX }, STONE), "far away is only around the corner");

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
        let start = std::time::Instant::now();
        (0..100).for_each(|_| w.take_places(&0u32.to_le_bytes()));
        assert!(start.elapsed().as_millis() < 500, "news without a change took {:?}", start.elapsed() / 100);

        for i in 0..MOST_CHUNKS as i32 + 500 {
            w.take_chunk(&flat(i % 2048, 3, i / 2048));
        }
        assert_eq!(w.edited.len(), MOST_CHUNKS);
    }
}
