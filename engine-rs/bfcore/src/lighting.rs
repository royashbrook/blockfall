//! Flood-fill sky + block light for one chunk, seeded from neighbours so light bleeds
//! across boundaries. Faithful port of engine/include/blockcore/lighting.hpp.
//!
//! Sky light falls straight down at 15 through air until an opaque block (hard shadow),
//! then spreads horizontally at -1 per step. Block light BFS-spreads from emitters.
//! Glass and thin props/furniture/trim (including trunks, doors, beams, beds, and
//! workstations and broken-stone profiles) pass light; leaves stay opaque.
//!
//! Where C++ uses raw pointers to read neighbours while writing the target chunk, this
//! port gathers every read (target blocks, old light, neighbour boundary light, column
//! openness) into owned locals first, then mutates the target. The borrow checker forces
//! that split, which also makes the read/write phases obvious.

use crate::mesher::{class_of, LEAF, LEAF_REACH, OPAQUE};
use crate::store::ChunkStore;
use crate::types::{BlockId, ChunkCoord, CHUNK_DIM, CHUNK_VOL};

const N: usize = CHUNK_DIM;

fn idx(x: usize, y: usize, z: usize) -> usize {
    x + N * (y + N * z)
}

pub fn light_plant(b: BlockId) -> bool {
    (b >= 36 && b <= 47) || b == 21 || b == 22 || b == 49 || b == 33 || b == 50
}
pub fn light_glass(b: BlockId) -> bool {
    b == 25 || b == 26
}
// #118 snow overlay: snow_layer (12) and trodden_snow (54) are a thin blanket, not a
// solid cube. They must not block sky light, so the snow cell itself receives the open
// sky light the mesher reads onto the blanket faces (an opaque snow cell would store
// sky=0 and the white slab would render near-black).
pub fn light_snow_overlay(b: BlockId) -> bool {
    b == 12 || b == 54
}
pub fn light_opaque(b: BlockId) -> bool {
    b != 0
        && b != 9
        && b != 31
        && b != 51
        && b != 52
        && b != 56
        && b != 57
        && !(58..=61).contains(&b)
        && !(62..=63).contains(&b)
        && !light_glass(b)
        && !light_plant(b)
        && !light_snow_overlay(b)
}
pub fn light_emit(b: BlockId) -> u8 {
    match b {
        7 => 14,  // glow_block
        32 => 14, // torch
        34 => 15, // beacon_block
        35 => 15, // crystal_lamp
        40 => 8,  // color_crystal
        59 => 9,  // blacksmith_forge embers
        _ => 0,
    }
}

/// The cell `depth` steps in from the border that faces direction `f`, at `(a, b)` along it.
fn at_depth(f: usize, depth: usize, a: usize, b: usize) -> usize {
    let p = if f % 2 == 0 { N - 1 - depth } else { depth };
    match f / 2 {
        0 => idx(p, a, b),
        1 => idx(a, p, b),
        _ => idx(a, b, p),
    }
}

// Is the world column above (x,z) of chunk cc clear of opaque blocks (open to sky)?
fn column_open(store: &ChunkStore, cc: ChunkCoord, x: usize, z: usize) -> bool {
    // saturating add: chunk-y is bounded by streaming in practice, but guard against a
    // debug overflow panic if a corrupt/extreme cc.y is ever passed in.
    for cy in cc.y.saturating_add(1)..=cc.y.saturating_add(8) {
        match store.get(ChunkCoord {
            x: cc.x,
            y: cy,
            z: cc.z,
        }) {
            None => return true, // nothing resident above -> sky
            Some(above) => {
                for y in 0..N {
                    if light_opaque(above.get(x, y, z)) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

// Increase-only BFS over a level grid, blocked by opaque blocks.
fn bfs(blocks: &[BlockId], lvl: &mut [u8], q: &mut Vec<usize>) {
    let steps: [(isize, isize, isize); 6] = [
        (1, 0, 0),
        (-1, 0, 0),
        (0, 1, 0),
        (0, -1, 0),
        (0, 0, 1),
        (0, 0, -1),
    ];
    let mut head = 0;
    while head < q.len() {
        let packed = q[head];
        head += 1;
        let x = packed % N;
        let y = (packed / N) % N;
        let z = packed / (N * N);
        let l = lvl[idx(x, y, z)];
        if l <= 1 {
            continue;
        }
        for (dx, dy, dz) in steps {
            let nx = x as isize + dx;
            let ny = y as isize + dy;
            let nz = z as isize + dz;
            if nx < 0
                || ny < 0
                || nz < 0
                || nx >= N as isize
                || ny >= N as isize
                || nz >= N as isize
            {
                continue;
            }
            let (nx, ny, nz) = (nx as usize, ny as usize, nz as usize);
            if light_opaque(blocks[idx(nx, ny, nz)]) {
                continue;
            }
            let ni = idx(nx, ny, nz);
            if lvl[ni] < l - 1 {
                lvl[ni] = l - 1;
                q.push(ni);
            }
        }
    }
}

/// Recompute light for resident chunk `cc`. Returns a 6-bit mask of which boundary faces
/// changed (bit order {+x,-x,+y,-y,+z,-z}) so the caller can re-dirty those neighbours. A face
/// counts as changed too if only light further in did, where the neighbour's mesh shows it: a
/// cube behind leaves takes the light of the first cell past them (#363).
///
/// A neighbour that has never been lit gives no light. It reads as open sky in every cell, solid
/// rock too, and taking that in put false light into caves that then had to fade a step at a
/// time, back and forth between chunks, with a remesh for every step (#361). When it is lit
/// later, the faces where it has light to give are reported as changed.
pub fn light_chunk(store: &mut ChunkStore, cc: ChunkCoord) -> u8 {
    if store.get(cc).is_none() {
        return 0;
    }

    // ---- Phase 1: gather every read into owned locals. ----------------------
    let mut blocks = vec![0u16; CHUNK_VOL];
    let mut old_sky = vec![0u8; CHUNK_VOL];
    let mut old_blk = vec![0u8; CHUNK_VOL];
    let mut first = false;
    {
        let ch = store.get(cc).unwrap();
        for (r, row) in blocks.chunks_exact_mut(N).enumerate() {
            ch.read_row(r % N, r / N, row.try_into().unwrap());
        }
        match ch.light() {
            Some(light) => {
                for (i, &l) in light.iter().enumerate() {
                    old_sky[i] = l >> 4;
                    old_blk[i] = l & 15;
                }
            }
            None => {
                old_sky.fill(15);
                first = true;
            }
        }
    }
    let mut col_open = vec![false; N * N];
    for x in 0..N {
        for z in 0..N {
            col_open[x * N + z] = column_open(store, cc, x, z);
        }
    }
    // Neighbour boundary seeds: for each of our boundary cells, the highest (nv-1)
    // from the adjacent neighbour cell. Computed for sky and block light separately.
    let dirs: [(i32, i32, i32); 6] = [
        (1, 0, 0),
        (-1, 0, 0),
        (0, 1, 0),
        (0, -1, 0),
        (0, 0, 1),
        (0, 0, -1),
    ];
    let mut seed_sky = vec![0u8; CHUNK_VOL];
    let mut seed_blk = vec![0u8; CHUNK_VOL];
    for (dx, dy, dz) in dirs {
        let nb = match store.get(ChunkCoord {
            x: cc.x + dx,
            y: cc.y + dy,
            z: cc.z + dz,
        }) {
            Some(nb) if nb.light().is_some() => nb,
            _ => continue,
        };
        for a in 0..N {
            for b in 0..N {
                // our boundary cell (x,y,z) + the neighbour's adjacent cell (nx,ny,nz)
                let (x, y, z, nx, ny, nz);
                if dx != 0 {
                    x = if dx > 0 { N - 1 } else { 0 };
                    nx = if dx > 0 { 0 } else { N - 1 };
                    y = a;
                    ny = a;
                    z = b;
                    nz = b;
                } else if dy != 0 {
                    y = if dy > 0 { N - 1 } else { 0 };
                    ny = if dy > 0 { 0 } else { N - 1 };
                    x = a;
                    nx = a;
                    z = b;
                    nz = b;
                } else {
                    z = if dz > 0 { N - 1 } else { 0 };
                    nz = if dz > 0 { 0 } else { N - 1 };
                    x = a;
                    nx = a;
                    y = b;
                    ny = b;
                }
                let i = idx(x, y, z);
                let svs = nb.sky_light(nx, ny, nz);
                if svs > 1 && svs - 1 > seed_sky[i] {
                    seed_sky[i] = svs - 1;
                }
                let svb = nb.block_light(nx, ny, nz);
                if svb > 1 && svb - 1 > seed_blk[i] {
                    seed_blk[i] = svb - 1;
                }
            }
        }
    }

    // ---- Phase 2: compute sky + block light on the gathered locals. ---------
    let mut sky = vec![0u8; CHUNK_VOL];
    let mut blk = vec![0u8; CHUNK_VOL];
    let mut q: Vec<usize> = Vec::with_capacity(512);

    // sky: direct vertical sunlight + hard shadow
    for x in 0..N {
        for z in 0..N {
            let mut s: u8 = if col_open[x * N + z] { 15 } else { 0 };
            for y in (0..N).rev() {
                let b = blocks[idx(x, y, z)];
                if light_opaque(b) {
                    s = 0;
                } else {
                    sky[idx(x, y, z)] = s;
                    if s > 1 {
                        q.push(idx(x, y, z));
                    }
                }
            }
        }
    }
    for i in 0..CHUNK_VOL {
        if seed_sky[i] > sky[i] {
            sky[i] = seed_sky[i];
            q.push(i);
        }
    }
    bfs(&blocks, &mut sky, &mut q);

    // block light: emitters + neighbour bleed
    q.clear();
    for i in 0..CHUNK_VOL {
        let e = light_emit(blocks[i]);
        if e > 0 {
            blk[i] = e;
            q.push(i);
        }
    }
    for i in 0..CHUNK_VOL {
        if seed_blk[i] > blk[i] {
            blk[i] = seed_blk[i];
            q.push(i);
        }
    }
    bfs(&blocks, &mut blk, &mut q);

    // ---- Phase 3: write back, detect boundary change. -----------------------
    let mut changed_faces: u8 = 0;
    for (f, (dx, dy, dz)) in dirs.into_iter().enumerate() {
        let nb = store.get(ChunkCoord {
            x: cc.x + dx,
            y: cc.y + dy,
            z: cc.z + dz,
        });
        let nb_light = nb.and_then(|nb| nb.light());
        // The cell `depth` steps in from this border, or from the neighbour's side of it.
        let inside = |depth: usize, a: usize, b: usize| at_depth(f, depth, a, b);
        let beyond = |depth: usize, a: usize, b: usize| at_depth(f ^ 1, depth, a, b);
        let differs = |i: usize| old_sky[i] != sky[i] || old_blk[i] != blk[i];
        let leaf = |id: BlockId| class_of(id) & LEAF != 0;
        let shows_past_leaves = |a: usize, b: usize| {
            if !leaf(blocks[inside(0, a, b)]) {
                return false;
            }
            let theirs = |depth: usize| {
                let i = beyond(depth, a, b);
                nb.map_or(0, |nb| nb.get(i % N, i / N % N, i / (N * N)))
            };
            // The neighbour's cube may have leaves of its own in front of it.
            let Some(cube) = (0..LEAF_REACH - 1).find(|&depth| !leaf(theirs(depth))) else {
                return false;
            };
            class_of(theirs(cube)) & OPAQUE != 0
                && (1..LEAF_REACH - cube)
                    .take_while(|&depth| leaf(blocks[inside(depth - 1, a, b)]))
                    .any(|depth| differs(inside(depth, a, b)))
        };
        let changed = (0..N * N).any(|k| {
            let (a, b) = (k / N, k % N);
            let (ours, theirs) = (inside(0, a, b), beyond(0, a, b));
            if differs(ours) || shows_past_leaves(a, b) {
                return true;
            }
            // The neighbour took nothing from us while we were unlit. Does it miss anything?
            first
                && nb_light.is_some_and(|l| {
                    sky[ours] > (l[theirs] >> 4) + 1 || blk[ours] > (l[theirs] & 15) + 1
                })
        });
        changed_faces |= (changed as u8) << f;
    }
    let packed = sky.iter().zip(&blk).map(|(s, b)| s << 4 | b).collect();
    store.get_mut(cc).unwrap().set_all_light(packed);
    changed_faces
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::PaletteChunk;

    #[test]
    fn open_column_is_sky_lit() {
        let mut store = ChunkStore::new();
        let cc = ChunkCoord { x: 0, y: 0, z: 0 };
        store.insert(PaletteChunk::new(cc, 0)); // all air, nothing above -> open
        light_chunk(&mut store, cc);
        let ch = store.get(cc).unwrap();
        assert_eq!(ch.sky_light(3, N - 1, 3), 15);
        assert_eq!(ch.sky_light(3, 0, 3), 15);
    }

    #[test]
    fn opaque_roof_casts_hard_shadow() {
        // A full opaque layer blocks sky for the whole space under it (no open column
        // beside it for light to flood in from), so it reads as a true hard shadow.
        let mut store = ChunkStore::new();
        let cc = ChunkCoord { x: 0, y: 0, z: 0 };
        let mut ch = PaletteChunk::new(cc, 0);
        for x in 0..N {
            for z in 0..N {
                ch.set(x, 10, z, 1); // opaque roof at y=10
            }
        }
        store.insert(ch);
        light_chunk(&mut store, cc);
        let ch = store.get(cc).unwrap();
        assert_eq!(ch.sky_light(5, 11, 5), 15); // above the roof: lit
        assert_eq!(ch.sky_light(5, 9, 5), 0); // under the roof: hard shadow
    }

    #[test]
    fn emitter_spreads_block_light() {
        let mut store = ChunkStore::new();
        let cc = ChunkCoord { x: 0, y: 0, z: 0 };
        let mut ch = PaletteChunk::new(cc, 0);
        ch.set(8, 8, 8, 35); // crystal_lamp, emits 15
        store.insert(ch);
        light_chunk(&mut store, cc);
        let ch = store.get(cc).unwrap();
        assert_eq!(ch.block_light(8, 8, 8), 15);
        assert_eq!(ch.block_light(8, 8, 9), 14); // one step out
        assert_eq!(ch.block_light(8, 8, 11), 12); // three steps out
    }

    #[test]
    fn bed_is_sky_light_pass_through() {
        let mut store = ChunkStore::new();
        let cc = ChunkCoord { x: 0, y: 0, z: 0 };
        let mut ch = PaletteChunk::new(cc, 0);
        ch.set(8, 8, 8, 52);
        store.insert(ch);

        light_chunk(&mut store, cc);
        let ch = store.get(cc).unwrap();
        assert_eq!(
            ch.sky_light(8, 8, 8),
            15,
            "bed mesh reads light from its cell"
        );
        assert_eq!(
            ch.sky_light(8, 7, 8),
            15,
            "low furniture must not cast a full-cube shadow"
        );
    }

    #[test]
    fn loot_barrel_is_sky_light_pass_through() {
        let mut store = ChunkStore::new();
        let cc = ChunkCoord { x: 0, y: 0, z: 0 };
        let mut ch = PaletteChunk::new(cc, 0);
        ch.set(8, 8, 8, 31);
        store.insert(ch);

        light_chunk(&mut store, cc);
        let ch = store.get(cc).unwrap();
        assert_eq!(ch.sky_light(8, 8, 8), 15, "barrel mesh reads cell light");
        assert_eq!(ch.sky_light(8, 7, 8), 15, "round barrel cast a cube shadow");
    }

    #[test]
    fn wood_beam_is_sky_light_pass_through() {
        let mut store = ChunkStore::new();
        let cc = ChunkCoord { x: 0, y: 0, z: 0 };
        let mut ch = PaletteChunk::new(cc, 0);
        ch.set(8, 8, 8, 51);
        store.insert(ch);

        light_chunk(&mut store, cc);
        let ch = store.get(cc).unwrap();
        assert_eq!(
            ch.sky_light(8, 8, 8),
            15,
            "shaped beam reads light from its cell"
        );
        assert_eq!(
            ch.sky_light(8, 7, 8),
            15,
            "inset timber must not cast a full-voxel shadow"
        );
    }

    #[test]
    fn chopping_block_is_sky_light_pass_through() {
        let mut store = ChunkStore::new();
        let cc = ChunkCoord { x: 0, y: 0, z: 0 };
        let mut ch = PaletteChunk::new(cc, 0);
        ch.set(8, 8, 8, 56);
        store.insert(ch);

        light_chunk(&mut store, cc);
        let ch = store.get(cc).unwrap();
        assert_eq!(
            ch.sky_light(8, 8, 8),
            15,
            "custom workstation mesh reads light from its cell"
        );
        assert_eq!(
            ch.sky_light(8, 7, 8),
            15,
            "shaped workstation must not cast a full-cube shadow"
        );
    }

    #[test]
    fn artisan_workstations_pass_sky_and_forge_emits() {
        for id in 58..=61 {
            let mut store = ChunkStore::new();
            let cc = ChunkCoord { x: 0, y: 0, z: 0 };
            let mut ch = PaletteChunk::new(cc, 0);
            ch.set(8, 8, 8, id);
            store.insert(ch);

            light_chunk(&mut store, cc);
            let ch = store.get(cc).unwrap();
            assert_eq!(ch.sky_light(8, 8, 8), 15, "station {id} reads cell light");
            assert_eq!(ch.sky_light(8, 7, 8), 15, "station {id} cast a cube shadow");
            assert_eq!(ch.block_light(8, 8, 8), if id == 59 { 9 } else { 0 });
        }
    }

    #[test]
    fn social_props_pass_sky_light() {
        for id in 62..=63 {
            let mut store = ChunkStore::new();
            let cc = ChunkCoord { x: 0, y: 0, z: 0 };
            let mut ch = PaletteChunk::new(cc, 0);
            ch.set(8, 8, 8, id);
            store.insert(ch);
            light_chunk(&mut store, cc);
            let ch = store.get(cc).unwrap();
            assert_eq!(ch.sky_light(8, 8, 8), 15);
            assert_eq!(ch.sky_light(8, 7, 8), 15);
        }
    }

    #[test]
    fn stone_rubble_is_sky_light_pass_through() {
        let mut store = ChunkStore::new();
        let cc = ChunkCoord { x: 0, y: 0, z: 0 };
        let mut ch = PaletteChunk::new(cc, 0);
        ch.set(8, 8, 8, 57);
        store.insert(ch);

        light_chunk(&mut store, cc);
        let ch = store.get(cc).unwrap();
        assert_eq!(ch.sky_light(8, 8, 8), 15, "rubble mesh reads cell light");
        assert_eq!(
            ch.sky_light(8, 7, 8),
            15,
            "broken profile must not cast a full-cube light shadow"
        );
    }

    /// Open air looks the same lit or not, so a neighbour that was lit first and got nothing
    /// from it has to be told.
    #[test]
    fn a_chunk_lit_late_tells_a_dark_neighbour() {
        let mut store = ChunkStore::new();
        let dark = ChunkCoord { x: 5, y: 0, z: 5 };
        let open = ChunkCoord { x: 6, y: 0, z: 5 };
        let mut ch = PaletteChunk::new(dark, 0);
        for i in 0..N * N {
            ch.set(i % N, 10, i / N, 1);
        }
        store.insert(ch);
        store.insert(PaletteChunk::new(open, 0));

        light_chunk(&mut store, dark);
        assert_eq!(store.get(dark).unwrap().sky_light(N - 1, 5, 5), 0, "no light from an unlit chunk");
        assert_eq!(light_chunk(&mut store, open), 1 << 1, "only the dark chunk at -x needs to know");
        light_chunk(&mut store, dark);
        let dark = store.get(dark).unwrap();
        assert_eq!(dark.sky_light(N - 1, 5, 5), 14);
        assert_eq!(dark.sky_light(0, 5, 5), 0, "it fades to nothing under the roof");
    }

    /// What the light should be: one flood over all the chunks at once, not chunk by
    /// chunk. Slow and simple on purpose.
    fn flood(store: &ChunkStore, chunks: &[ChunkCoord]) -> std::collections::HashMap<(i32, i32, i32), (u8, u8)> {
        let n = N as i32;
        let at = |x: i32, y: i32, z: i32| {
            let c = ChunkCoord { x: x.div_euclid(n), y: y.div_euclid(n), z: z.div_euclid(n) };
            chunks.contains(&c).then(|| {
                store.get(c).unwrap().get(
                    x.rem_euclid(n) as usize,
                    y.rem_euclid(n) as usize,
                    z.rem_euclid(n) as usize,
                )
            })
        };
        let mut light = std::collections::HashMap::new();
        let mut queue = std::collections::VecDeque::new();
        for c in chunks {
            for i in 0..CHUNK_VOL as i32 {
                let p = (c.x * n + i % n, c.y * n + i / n % n, c.z * n + i / (n * n));
                let b = at(p.0, p.1, p.2).unwrap();
                let open = !light_opaque(b)
                    && (1..).map_while(|up| at(p.0, p.1 + up, p.2)).all(|b| !light_opaque(b));
                light.insert(p, (if open { 15 } else { 0 }, light_emit(b)));
                queue.push_back(p);
            }
        }
        while let Some(p) = queue.pop_front() {
            let (sky, blk): (u8, u8) = light[&p];
            for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                let q = (p.0 + dx, p.1 + dy, p.2 + dz);
                // Across a chunk border light also enters a solid block, and goes on from there.
                // That is how light_chunk has always seeded its borders.
                let border = (p.0.div_euclid(n), p.1.div_euclid(n), p.2.div_euclid(n))
                    != (q.0.div_euclid(n), q.1.div_euclid(n), q.2.div_euclid(n));
                if at(q.0, q.1, q.2).is_none_or(|b| light_opaque(b) && !border) {
                    continue;
                }
                let old = light[&q];
                let new = (old.0.max(sky.saturating_sub(1)), old.1.max(blk.saturating_sub(1)));
                if new != old {
                    light.insert(q, new);
                    queue.push_back(q);
                }
            }
        }
        light
    }

    /// Light the chunks in random order, again wherever a neighbour changed, the way the engine
    /// does. Whatever the order, the light must settle to the flood, after edits too.
    #[test]
    fn light_settles_to_one_flood_whatever_the_order() {
        let mut passes = 0;
        for seed in 1..=12u64 {
            let mut r = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut below = |n: u64| {
                r ^= r << 13;
                r ^= r >> 7;
                r ^= r << 17;
                (r >> 16) % n
            };
            let mut store = ChunkStore::new();
            let mut chunks = Vec::new();
            for i in 0..27 {
                let c = ChunkCoord { x: 5 + i % 3, y: i / 3 % 3 - 1, z: 5 + i / 9 };
                let mut ch = PaletteChunk::new(c, 0);
                for i in 0..CHUNK_VOL {
                    let (x, y, z) = (i % N, i / N % N, i / (N * N));
                    let wy = c.y * N as i32 + y as i32;
                    // Ground with caves under an uneven surface, a few lamps, some leaves.
                    let solid = wy < 14 + (x as i32 * 3 + z as i32 * 5 + c.x * 7) % 9;
                    let cave = (x + 3 * c.x as usize) % 7 < 4 && wy.rem_euclid(9) < 4 && z % 6 < 5;
                    let id = match below(400) {
                        0 => 35,
                        1..=3 => 5,
                        _ if solid && !cave => 3,
                        _ => 0,
                    };
                    ch.set(x, y, z, id);
                }
                store.insert(ch);
                chunks.push(c);
            }
            let mut dirty = chunks.clone();
            for edits in 0..3 {
                while !dirty.is_empty() {
                    let c = dirty.swap_remove(below(dirty.len() as u64) as usize);
                    let faces = light_chunk(&mut store, c);
                    passes += 1;
                    for (f, (dx, dy, dz)) in
                        [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)].into_iter().enumerate()
                    {
                        let n = ChunkCoord { x: c.x + dx, y: c.y + dy, z: c.z + dz };
                        if faces & 1 << f != 0 && store.get(n).is_some() && !dirty.contains(&n) {
                            dirty.push(n);
                        }
                    }
                }
                let want = flood(&store, &chunks);
                for (&(x, y, z), &want) in &want {
                    let n = N as i32;
                    let c = ChunkCoord { x: x.div_euclid(n), y: y.div_euclid(n), z: z.div_euclid(n) };
                    let ch = store.get(c).unwrap();
                    let (x, y, z) = (x.rem_euclid(n) as usize, y.rem_euclid(n) as usize, z.rem_euclid(n) as usize);
                    let got = (ch.sky_light(x, y, z), ch.block_light(x, y, z));
                    assert_eq!(got, want, "seed {seed}, after {edits} edits, {c:?} {x} {y} {z}");
                }
                // Dig a shaft, put a lamp down, take blocks away.
                for _ in 0..200 {
                    let c = chunks[below(27) as usize];
                    let (x, y, z) = (below(16) as usize, below(16) as usize, below(16) as usize);
                    store.get_mut(c).unwrap().set(x, y, z, [0, 0, 0, 3, 35][below(5) as usize]);
                }
                dirty = chunks.clone();
            }
        }
        println!("LIGHT {passes} passes over {} chunks", 12 * 27);
    }
}
