//! The flat input both the Blood mesher and its Rust twin read, and the code that fills it
//! from the engine's palette chunks. The engine would pay for this step on every mesh, so the
//! benchmark times it separately.

use bfcore::chunk::PaletteChunk;
use bfcore::mesher::ChunkStore;
use bfcore::types::ChunkCoord;

/// One cell of padding on each side of the 16-cell chunk.
pub const PAD: usize = 18;
pub const PAD_VOL: usize = PAD * PAD * PAD;
/// Six directions, four layers past the padding, 16x16 cells: light looks up to five cells out
/// through leaves, and a bed looks two cells along.
pub const FAR_VOL: usize = 6 * 4 * 256;
/// Door runs are followed into the chunk below and the one above, which is as far as the engine's
/// own snapshot reaches. One row past each end holds something that isn't a door.
pub const DOOR_Y: usize = 1 + 3 * 16 + 1;
/// Row of the chunk's own y = 0.
pub const DOOR_Y0: usize = 17;
pub const DOOR_VOL: usize = PAD * DOOR_Y * PAD;

const LEAVES: [u16; 3] = [5, 27, 48];
const BED: u16 = 52;
const CHEST: u16 = 31;
const DOORS: [u16; 2] = [33, 50];
/// Light of an unlit or missing cell: sky 15, block 0.
const OPEN_SKY: u8 = 0xF0;

#[repr(C)]
pub struct MeshInput {
    pub blocks: [u16; PAD_VOL],
    pub light: [u8; PAD_VOL],
    pub far_blocks: [u16; FAR_VOL],
    pub far_light: [u8; FAR_VOL],
    /// One bit per voxel: is the loot barrel there filled?
    pub filled: [u8; 512],
    pub cx: i32,
    pub cz: i32,
}

pub struct Flat {
    pub input: Box<MeshInput>,
    /// Empty unless the chunk holds a door.
    pub doors: Vec<u16>,
}

impl Default for Flat {
    fn default() -> Self {
        // All-zero is a valid MeshInput (integers only), and this keeps 45 KB off the stack.
        let input = unsafe { Box::<MeshInput>::new_zeroed().assume_init() };
        Flat { input, doors: Vec::new() }
    }
}

#[inline]
pub fn pad_index(x: usize, y: usize, z: usize) -> usize {
    x + PAD * (y + PAD * z)
}

/// Split a padded coordinate (0..18) into neighbour step + 1 and local coordinate.
#[inline]
fn split(p: usize) -> (usize, usize) {
    match p {
        0 => (0, 15),
        17 => (2, 0),
        _ => (1, p - 1),
    }
}

impl Flat {
    /// Fill from the store. False means there is nothing to mesh (missing or uniform air).
    pub fn fill<S: ChunkStore<Chunk = PaletteChunk>>(&mut self, c: ChunkCoord, store: &S) -> bool {
        let Some(centre) = store.get(c) else { return false };
        if centre.is_uniform() && centre.get(0, 0, 0) == 0 {
            return false;
        }
        let mut near: [Option<&PaletteChunk>; 27] = [None; 27];
        for dz in 0..3 {
            for dy in 0..3 {
                for dx in 0..3 {
                    near[dx + 3 * (dy + 3 * dz)] = store.get(ChunkCoord {
                        x: c.x + dx as i32 - 1,
                        y: c.y + dy as i32 - 1,
                        z: c.z + dz as i32 - 1,
                    });
                }
            }
        }

        let input = &mut *self.input;
        for pz in 0..PAD {
            let (cz, z) = split(pz);
            for py in 0..PAD {
                let (cy, y) = split(py);
                let missing = if cy == 0 { 1 } else { 0 };
                let at = pad_index(0, py, pz);
                let blocks: &mut [u16; PAD] = (&mut input.blocks[at..at + PAD]).try_into().unwrap();
                let light: &mut [u8; PAD] = (&mut input.light[at..at + PAD]).try_into().unwrap();
                let row = 3 * (cy + 3 * cz);
                for (px, cx, x) in [(0, 0, 15), (17, 2, 0)] {
                    match near[row + cx] {
                        Some(ch) => {
                            blocks[px] = ch.get(x, y, z);
                            light[px] = ch.light_row(y, z).map_or(OPEN_SKY, |r| r[x]);
                        }
                        None => {
                            blocks[px] = missing;
                            light[px] = OPEN_SKY;
                        }
                    }
                }
                let (mid_b, mid_l) = (&mut blocks[1..17], &mut light[1..17]);
                match near[row + 1] {
                    Some(ch) => {
                        ch.read_row(y, z, mid_b.try_into().unwrap());
                        match ch.light_row(y, z) {
                            Some(r) => mid_l.copy_from_slice(r),
                            None => mid_l.fill(OPEN_SKY),
                        }
                    }
                    None => {
                        mid_b.fill(missing);
                        mid_l.fill(OPEN_SKY);
                    }
                }
            }
        }
        input.cx = c.x;
        input.cz = c.z;

        self.fill_far(&near);
        self.fill_filled(c, centre, store);
        self.fill_doors(centre, &near);
        true
    }

    /// The layers past the padding are only read behind a leaf or a bed, so skip the rest.
    fn fill_far(&mut self, near: &[Option<&PaletteChunk>; 27]) {
        const STRIDE: [usize; 3] = [1, PAD, PAD * PAD];
        const TANGENT: [(usize, usize); 3] = [(1, 2), (0, 2), (0, 1)];
        const CENTRE: usize = 13;
        const CHUNK_STEP: [usize; 3] = [1, 3, 9];
        let input = &mut *self.input;
        for dir in 0..6 {
            let axis = dir / 2;
            let positive = dir % 2 == 0;
            let (ua, va) = TANGENT[axis];
            let base = STRIDE[ua] + STRIDE[va] + if positive { 17 * STRIDE[axis] } else { 0 };
            let mut wanted = false;
            for u in 0..16 {
                for v in 0..16 {
                    let b = input.blocks[base + u * STRIDE[ua] + v * STRIDE[va]];
                    wanted |= LEAVES.contains(&b) || b == BED;
                }
            }
            if !wanted {
                continue;
            }
            let step = CHUNK_STEP[axis];
            let ch = near[if positive { CENTRE + step } else { CENTRE - step }]
                .expect("a leaf or bed in the padding came from a loaded chunk");
            for layer in 0..4 {
                for u in 0..16 {
                    for v in 0..16 {
                        let mut p = [0usize; 3];
                        p[axis] = if positive { 1 + layer } else { 14 - layer };
                        p[ua] = u;
                        p[va] = v;
                        let i = ((dir * 4 + layer) * 16 + u) * 16 + v;
                        input.far_blocks[i] = ch.get(p[0], p[1], p[2]);
                        input.far_light[i] =
                            ch.sky_light(p[0], p[1], p[2]) << 4 | ch.block_light(p[0], p[1], p[2]);
                    }
                }
            }
        }
    }

    fn fill_filled<S: ChunkStore<Chunk = PaletteChunk>>(&mut self, c: ChunkCoord, centre: &PaletteChunk, store: &S) {
        if !centre.palette().contains(&CHEST) {
            return;
        }
        for i in 0..4096usize {
            let (x, y, z) = (i & 15, (i >> 4) & 15, i >> 8);
            if centre.get(x, y, z) == CHEST {
                let bit = 1u8 << (i & 7);
                if store.loot_barrel_filled(c, x, y, z) {
                    self.input.filled[i >> 3] |= bit;
                } else {
                    self.input.filled[i >> 3] &= !bit;
                }
            }
        }
    }

    fn fill_doors(&mut self, centre: &PaletteChunk, near: &[Option<&PaletteChunk>; 27]) {
        self.doors.clear();
        if !centre.palette().iter().any(|b| DOORS.contains(b)) {
            return;
        }
        self.doors.resize(DOOR_VOL, 0);
        for (i, row) in self.doors.chunks_exact_mut(PAD).enumerate() {
            let (cz, z) = split(i / DOOR_Y);
            let py = i % DOOR_Y;
            if py == 0 || py == DOOR_Y - 1 {
                continue;
            }
            let (cy, y) = ((py - 1) / 16, (py - 1) % 16);
            let missing = if cy == 0 { 1 } else { 0 };
            let at = 3 * (cy + 3 * cz);
            row[0] = near[at].map_or(missing, |ch| ch.get(15, y, z));
            row[17] = near[at + 2].map_or(missing, |ch| ch.get(0, y, z));
            let mid: &mut [u16; 16] = (&mut row[1..17]).try_into().unwrap();
            match near[at + 1] {
                Some(ch) => ch.read_row(y, z, mid),
                None => mid.fill(missing),
            }
        }
    }
}
