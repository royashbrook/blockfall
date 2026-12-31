//! The flat copy of a chunk and its borders that the mesher reads, and the code that fills it.
//! Everything the mesher needs is in here, so it never goes back to the chunks.

use super::{Chunk, ChunkStore, BED, CHEST, DOOR_CLOSED, DOOR_OPEN};
use crate::types::{BlockId, ChunkCoord};

/// One cell of padding on each side of the 16-cell chunk.
pub const PAD: usize = 18;
pub const PAD_VOL: usize = PAD * PAD * PAD;
/// Six directions, four layers past the padding, 16x16 cells: light looks up to five cells out
/// through leaves, and a bed looks two cells along.
pub const FAR_VOL: usize = 6 * 4 * 256;
/// How many cells a door run is followed up and down.
pub const DOOR_REACH: usize = 64;
/// Rows of the door slab: the chunk, the one below, the one above, and one row past each end.
const DOOR_ROWS: usize = 16 + 2 * 17;
/// The same for a run that goes on past the neighbour chunk.
const TALL_DOOR_ROWS: usize = 16 + 2 * (DOOR_REACH + 1);

const LEAVES: [BlockId; 3] = [5, 27, 48];
/// Light of an unlit or missing cell: sky 15, block 0.
pub const OPEN_SKY: u8 = 0xF0;

/// Padded arrays run x first, then y, then z. The layout is plain C, so a mesher written in
/// another language can read it as it is.
#[repr(C)]
pub struct MeshInput {
    pub blocks: [BlockId; PAD_VOL],
    /// Sky light in the high half, block light in the low half.
    pub light: [u8; PAD_VOL],
    /// By direction, layer and the two tangents. Filled only behind a leaf or a bed.
    pub far_blocks: [BlockId; FAR_VOL],
    pub far_light: [u8; FAR_VOL],
    /// One bit per voxel: is the loot barrel there filled?
    pub filled: [u8; 512],
    pub cx: i32,
    pub cz: i32,
}

pub struct Flat {
    pub input: Box<MeshInput>,
    /// 18 wide, 18 deep, as many rows as the runs need. Empty unless the chunk holds a door.
    pub doors: Vec<BlockId>,
}

type Near<'a, C> = [Option<&'a C>; 27];

impl Default for Flat {
    fn default() -> Self {
        Flat {
            input: Box::new(MeshInput {
                blocks: [0; PAD_VOL],
                light: [0; PAD_VOL],
                far_blocks: [0; FAR_VOL],
                far_light: [0; FAR_VOL],
                filled: [0; 512],
                cx: 0,
                cz: 0,
            }),
            doors: Vec::new(),
        }
    }
}

#[inline]
fn pad_index(x: usize, y: usize, z: usize) -> usize {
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
    pub fn fill<S: ChunkStore>(&mut self, c: ChunkCoord, store: &S) -> bool {
        let Some(centre) = store.get(c) else {
            return false;
        };
        if centre.is_uniform() && centre.get(0, 0, 0) == 0 {
            return false;
        }
        let mut near: [Option<&S::Chunk>; 27] = [None; 27];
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
                            light[px] = ch.packed_light(x, y, z);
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
                        ch.read_light_row(y, z, mid_l.try_into().unwrap());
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
    fn fill_far<C: Chunk>(&mut self, near: &Near<C>) {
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
                        input.far_light[i] = ch.packed_light(p[0], p[1], p[2]);
                    }
                }
            }
        }
    }

    fn fill_filled<S: ChunkStore>(&mut self, c: ChunkCoord, centre: &S::Chunk, store: &S) {
        if !centre.may_hold(CHEST) {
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

    fn fill_doors<C: Chunk>(&mut self, centre: &C, near: &Near<C>) {
        self.doors.clear();
        if !centre.may_hold(DOOR_CLOSED) && !centre.may_hold(DOOR_OPEN) {
            return;
        }
        self.fill_door_rows(near, DOOR_ROWS);
        // Row 1 is the lowest cell of the chunk below, the row before last the top of the one
        // above. A door in either may belong to a run that goes further.
        let row = PAD * DOOR_ROWS;
        let is_door = |b: &BlockId| *b == DOOR_CLOSED || *b == DOOR_OPEN;
        let far = self.doors.chunks_exact(row).any(|slab| {
            slab[PAD..2 * PAD].iter().any(is_door)
                || slab[row - 2 * PAD..row - PAD].iter().any(is_door)
        });
        if far {
            self.fill_door_rows(near, TALL_DOOR_ROWS);
        }
    }

    fn fill_door_rows<C: Chunk>(&mut self, near: &Near<C>, rows: usize) {
        self.doors.resize(PAD * PAD * rows, 0);
        for (i, row) in self.doors.chunks_exact_mut(PAD).enumerate() {
            let (cz, z) = split(i / rows);
            let y = (i % rows) as i32 - (rows as i32 - 16) / 2;
            let (cy, local) = match y {
                ..=-1 => (0, y + 16),
                16.. => (2, y - 16),
                _ => (1, y),
            };
            for (px, cell) in row.iter_mut().enumerate() {
                let (cx, x) = split(px);
                *cell = match near[cx + 3 * (cy + 3 * cz)] {
                    Some(ch) => door_cell(ch, x, local, z),
                    None => (cy == 0) as BlockId,
                };
            }
        }
    }
}

/// A cell of a door run. `y` is local to a neighbour chunk but a very long run takes it past
/// that chunk's end, and there the engine has always read the cell `y` lands on in the chunk's
/// flat array, one z over, instead of going on to the next chunk (`sample_block` in
/// mesher/reference.rs). A door that tall may face the wrong way because of it. This reads the
/// same cells so that the mesh stays the same (#361). Where that array had no such cell (z = 0 going
/// down, z = 15 going up) the engine panicked; here the run ends.
fn door_cell<C: Chunk>(ch: &C, x: usize, y: i32, z: usize) -> BlockId {
    if ch.is_uniform() {
        return ch.get(0, 0, 0);
    }
    let i = x as i32 + 16 * (y + 16 * z as i32);
    match usize::try_from(i) {
        Ok(i) if i < 4096 => ch.get(i & 15, (i >> 4) & 15, i >> 8),
        _ => 0,
    }
}
