//! What each block id means to the mesher, and the measurements of every shaped block.

use crate::types::BlockId;

pub const OPAQUE: u8 = 1;
/// Water, or a plant standing in it. Only its top face is drawn.
pub const WET: u8 = 2;
pub const GLASS: u8 = 4;
pub const LEAF: u8 = 8;
/// Drawn by the shape pass.
pub const SHAPED: u8 = 16;
/// Air or water: glass shows a face against it.
pub const OPEN: u8 = 32;
pub const AIR: u8 = 64;

/// Class by block id. Everything from 64 up is an ordinary solid cube, entry 64.
const CLASS: [u8; 65] = {
    let mut t = [OPAQUE; 65];
    let mut i = 0;
    while i < 64 {
        t[i] = match i {
            0 => AIR | OPEN,
            9 => WET | OPEN,
            43 | 46 => WET,
            25 | 26 => GLASS,
            5 | 27 | 48 => LEAF,
            21 | 22 | 49 | 36..=47 => 0,
            12 | 31 | 32 | 33 | 50..=54 | 56..=63 => SHAPED,
            _ => OPAQUE,
        };
        i += 1;
    }
    t
};

/// How many cells away a face behind leaves looks for light, the last one leaf or not.
pub const LEAF_REACH: usize = 5;

#[inline(always)]
pub fn class_of(b: BlockId) -> u8 {
    CLASS[(b as usize).min(64)]
}

/// Corner order by winding and by which diagonal splits the quad.
pub const QUAD_ORDER: [[u32; 6]; 4] = [
    [0, 1, 2, 0, 2, 3],
    [0, 1, 3, 1, 2, 3],
    [0, 2, 1, 0, 3, 2],
    [0, 3, 1, 1, 3, 2],
];

/// x low, x high, y low, y high, z low, z high in sixteenths, then the material.
pub type Piece = [u8; 7];

pub const IRON_BARS: [Piece; 5] = [
    [1, 3, 0, 16, 6, 10, 53],
    [7, 9, 0, 16, 6, 10, 53],
    [13, 15, 0, 16, 6, 10, 53],
    [1, 15, 4, 6, 6, 10, 53],
    [1, 15, 10, 12, 6, 10, 53],
];
pub const RUBBLE: [Piece; 4] = [
    [1, 15, 0, 4, 1, 15, 10],
    [1, 8, 4, 11, 2, 10, 8],
    [8, 15, 4, 9, 6, 14, 29],
    [4, 9, 9, 15, 2, 7, 8],
];
/// Along x, y and z.
pub const BEAM: [Piece; 3] = [
    [0, 16, 3, 13, 3, 13, 21],
    [3, 13, 0, 16, 3, 13, 21],
    [3, 13, 3, 13, 0, 16, 21],
];
pub const CHOPPING: [Piece; 13] = [
    [3, 13, 0, 7, 3, 13, 21],
    [1, 5, 0, 3, 6, 10, 21],
    [11, 15, 0, 3, 6, 10, 21],
    [6, 10, 0, 3, 1, 5, 21],
    [6, 10, 0, 3, 11, 15, 21],
    [3, 13, 7, 8, 3, 13, 21],
    [4, 7, 8, 11, 3, 11, 21],
    [9, 12, 8, 10, 5, 13, 21],
    [5, 7, 10, 14, 1, 7, 53],
    [7, 10, 11, 14, 6, 10, 53],
    [8, 10, 12, 14, 8, 10, 4],
    [8, 10, 13, 15, 9, 11, 4],
    [8, 10, 14, 16, 11, 13, 4],
];
pub const MASON: [Piece; 12] = [
    [3, 6, 0, 6, 3, 6, 10],
    [3, 6, 0, 6, 10, 13, 10],
    [10, 13, 0, 6, 3, 6, 10],
    [10, 13, 0, 6, 10, 13, 10],
    [2, 14, 6, 8, 2, 14, 8],
    [8, 13, 8, 12, 3, 8, 3],
    [9, 14, 8, 11, 9, 14, 10],
    [2, 8, 8, 9, 11, 12, 53],
    [3, 7, 10, 12, 3, 6, 53],
    [5, 7, 8, 11, 6, 11, 4],
    [3, 5, 8, 9, 7, 11, 14],
    [7, 8, 8, 9, 7, 11, 14],
];
pub const BLACKSMITH: [Piece; 13] = [
    [7, 15, 0, 7, 2, 14, 8],
    [7, 15, 7, 10, 2, 4, 10],
    [7, 15, 7, 10, 12, 14, 10],
    [13, 15, 7, 14, 4, 12, 10],
    [9, 13, 7, 8, 4, 12, 7],
    [10, 12, 8, 9, 6, 8, 15],
    [9, 11, 8, 9, 9, 11, 15],
    [3, 7, 0, 6, 6, 10, 10],
    [2, 8, 5, 8, 5, 11, 53],
    [3, 7, 7, 9, 6, 10, 53],
    [1, 9, 9, 12, 4, 12, 53],
    [0, 3, 10, 11, 6, 10, 53],
    [7, 9, 10, 12, 3, 8, 53],
];
pub const HERBALIST: [Piece; 14] = [
    [3, 6, 0, 7, 3, 6, 21],
    [3, 6, 0, 7, 10, 13, 21],
    [11, 14, 0, 7, 3, 6, 21],
    [11, 14, 0, 7, 10, 13, 21],
    [4, 13, 3, 5, 4, 12, 4],
    [2, 15, 7, 9, 2, 14, 4],
    [4, 7, 9, 13, 4, 7, 14],
    [10, 13, 9, 12, 9, 12, 14],
    [4, 7, 9, 10, 9, 12, 14],
    [5, 6, 10, 15, 10, 11, 5],
    [9, 12, 9, 10, 3, 6, 14],
    [10, 11, 10, 14, 4, 5, 36],
    [13, 15, 9, 16, 2, 4, 21],
    [12, 14, 12, 15, 4, 7, 37],
];
pub const BUILDER: [Piece; 14] = [
    [3, 6, 0, 7, 3, 6, 21],
    [3, 6, 0, 7, 10, 13, 21],
    [10, 13, 0, 7, 3, 6, 21],
    [10, 13, 0, 7, 10, 13, 21],
    [2, 14, 4, 6, 3, 5, 21],
    [2, 14, 4, 6, 11, 13, 21],
    [2, 15, 7, 10, 5, 11, 4],
    [4, 15, 10, 12, 6, 10, 21],
    [1, 3, 9, 14, 4, 12, 53],
    [1, 4, 14, 16, 6, 10, 4],
    [1, 3, 8, 9, 4, 6, 53],
    [1, 3, 8, 9, 7, 9, 53],
    [1, 3, 8, 9, 10, 12, 53],
    [9, 14, 12, 13, 4, 6, 53],
];
pub const BENCH: [Piece; 12] = [
    [3, 6, 0, 6, 3, 6, 21],
    [3, 6, 0, 6, 10, 13, 21],
    [10, 13, 0, 6, 3, 6, 21],
    [10, 13, 0, 6, 10, 13, 21],
    [2, 14, 6, 9, 2, 14, 4],
    [14, 16, 8, 16, 2, 5, 21],
    [14, 16, 8, 16, 11, 14, 21],
    [12, 14, 10, 13, 3, 13, 4],
    [12, 14, 14, 16, 3, 13, 4],
    [3, 12, 9, 11, 2, 4, 4],
    [3, 12, 9, 11, 12, 14, 4],
    [3, 11, 9, 10, 4, 12, 28],
];
pub const BROOM: [Piece; 11] = [
    [6, 12, 0, 2, 4, 12, 4],
    [11, 14, 2, 16, 6, 10, 21],
    [8, 11, 13, 16, 4, 12, 4],
    [5, 8, 11, 14, 4, 6, 53],
    [5, 8, 11, 14, 10, 12, 53],
    [3, 5, 2, 7, 7, 9, 21],
    [4, 6, 7, 11, 7, 9, 21],
    [5, 7, 11, 15, 7, 9, 21],
    [1, 6, 0, 3, 5, 11, 6],
    [2, 6, 3, 5, 6, 10, 6],
    [7, 11, 2, 5, 2, 5, 14],
];
/// Material 7 is the glowing crest, drawn as iron when the barrel is empty.
pub const BARREL_PLATES: [Piece; 9] = [
    [6, 10, 6, 9, 0, 1, 53],
    [6, 10, 6, 9, 15, 16, 53],
    [0, 1, 6, 9, 6, 10, 53],
    [15, 16, 6, 9, 6, 10, 53],
    [7, 9, 11, 13, 0, 1, 7],
    [7, 9, 11, 13, 15, 16, 7],
    [0, 1, 11, 13, 7, 9, 7],
    [15, 16, 11, 13, 7, 9, 7],
    [6, 10, 15, 16, 6, 10, 7],
];

const NARROW: u8 = 0;
pub const INNER: u8 = 1;
const WIDE: u8 = 2;
const HOOP: u8 = 3;
/// Eight-sided outlines as x, z in sixteenths.
pub const RINGS: [[[u8; 2]; 8]; 4] = [
    [[5, 2], [11, 2], [14, 5], [14, 11], [11, 14], [5, 14], [2, 11], [2, 5]],
    [[6, 3], [10, 3], [13, 6], [13, 10], [10, 13], [6, 13], [3, 10], [3, 6]],
    [[4, 1], [12, 1], [15, 4], [15, 12], [12, 15], [4, 15], [1, 12], [1, 4]],
    [[4, 0], [12, 0], [16, 4], [16, 12], [12, 16], [4, 16], [0, 12], [0, 4]],
];

pub const CAP_BOTTOM: u8 = 1;
pub const CAP_TOP: u8 = 2;
/// The caps are rings around `INNER` instead of full lids.
pub const CAP_RING: u8 = 4;
/// Lower ring, upper ring, y low, y high, caps, material.
pub type Section = [u8; 6];
pub const BARREL: [Section; 9] = [
    [NARROW, WIDE, 0, 5, CAP_BOTTOM, 31],
    [WIDE, WIDE, 5, 11, 0, 31],
    [WIDE, NARROW, 11, 15, CAP_TOP, 31],
    [WIDE, HOOP, 2, 3, CAP_BOTTOM | CAP_RING, 53],
    [HOOP, WIDE, 3, 4, CAP_TOP | CAP_RING, 53],
    [WIDE, HOOP, 9, 10, CAP_BOTTOM | CAP_RING, 53],
    [HOOP, WIDE, 10, 11, CAP_TOP | CAP_RING, 53],
    [WIDE, HOOP, 13, 14, CAP_BOTTOM | CAP_RING, 53],
    [HOOP, NARROW, 14, 15, 0, 53],
];
