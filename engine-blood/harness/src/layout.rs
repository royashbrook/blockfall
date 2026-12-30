//! The flat chunk both meshers read. src/mesher.blood declares the same struct.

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
