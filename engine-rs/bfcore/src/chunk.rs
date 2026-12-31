//! Palette-compressed chunk storage: faithful port of engine/include/blockcore/chunk.hpp.
//! A 16^3 chunk kept as a palette of distinct block ids plus a bit-packed index array
//! (widths 1/2/4/8/16). Uniform chunks store only the palette entry. The BFCK
//! serialization is little-endian and dimension-aware through `CHUNK_VOL`.

use crate::types::{BlockId, ChunkCoord, CHUNK_DIM, CHUNK_VOL};

#[derive(Clone)]
pub struct PaletteChunk {
    coord: ChunkCoord,
    palette: Vec<BlockId>,
    data: Vec<u64>, // empty when uniform
    light: Vec<u8>, // empty until lit; (sky << 4) | block
    bits: u8,       // 0 = uniform, else one of {1,2,4,8,16}
    revision: u32,
}

impl PaletteChunk {
    pub fn new(coord: ChunkCoord, fill: BlockId) -> Self {
        Self {
            coord,
            palette: vec![fill],
            data: Vec::new(),
            light: Vec::new(),
            bits: 0,
            revision: 0,
        }
    }

    fn voxel(lx: usize, ly: usize, lz: usize) -> usize {
        lx + CHUNK_DIM * (ly + CHUNK_DIM * lz)
    }

    pub fn get(&self, lx: usize, ly: usize, lz: usize) -> BlockId {
        if self.bits == 0 {
            return self.palette[0];
        }
        self.palette[self.read_index(Self::voxel(lx, ly, lz)) as usize]
    }

    pub fn set(&mut self, lx: usize, ly: usize, lz: usize, b: BlockId) {
        let pi = self.palette_index_for(b);
        if self.bits == 0 {
            if pi == 0 {
                self.revision += 1;
                return;
            }
            self.grow_bits(1);
        }
        self.write_index(Self::voxel(lx, ly, lz), pi);
        self.revision += 1;
    }

    pub fn is_uniform(&self) -> bool {
        self.bits == 0
    }

    /// Every id the chunk has held. It may name some that are gone.
    pub fn palette(&self) -> &[BlockId] {
        &self.palette
    }

    /// Unpack the 16 blocks along x at (y, z). Cheaper than 16 calls to `get`.
    #[inline]
    pub fn read_row(&self, ly: usize, lz: usize, out: &mut [BlockId; CHUNK_DIM]) {
        if self.bits == 0 {
            out.fill(self.palette[0]);
            return;
        }
        let bits = self.bits as usize;
        let per_word = 64 / bits;
        let mask = (1u64 << bits) - 1;
        let start = Self::voxel(0, ly, lz);
        for (k, part) in out.chunks_mut(per_word).enumerate() {
            let n = start + k * per_word;
            let mut w = self.data[n / per_word] >> ((n % per_word) * bits);
            for b in part {
                *b = self.palette[(w & mask) as usize];
                w >>= bits;
            }
        }
    }

    /// Packed light (sky << 4 | block) along x at (y, z), or None while the chunk is unlit.
    #[inline]
    pub fn light_row(&self, ly: usize, lz: usize) -> Option<&[u8; CHUNK_DIM]> {
        if self.light.is_empty() {
            return None;
        }
        let at = Self::voxel(0, ly, lz);
        self.light[at..at + CHUNK_DIM].try_into().ok()
    }
    pub fn revision(&self) -> u32 {
        self.revision
    }
    pub fn coord(&self) -> ChunkCoord {
        self.coord
    }
    pub fn bits_per_index(&self) -> u8 {
        self.bits
    }

    pub fn sky_light(&self, lx: usize, ly: usize, lz: usize) -> u8 {
        if self.light.is_empty() {
            return 15;
        }
        self.light[Self::voxel(lx, ly, lz)] >> 4
    }
    pub fn block_light(&self, lx: usize, ly: usize, lz: usize) -> u8 {
        if self.light.is_empty() {
            return 0;
        }
        self.light[Self::voxel(lx, ly, lz)] & 0x0F
    }
    pub fn set_light(&mut self, lx: usize, ly: usize, lz: usize, sky: u8, block: u8) {
        if self.light.is_empty() {
            self.light = vec![0u8; CHUNK_VOL];
        }
        self.light[Self::voxel(lx, ly, lz)] = (sky << 4) | (block & 0x0F);
    }

    /// Packed light of every cell (sky << 4 | block, x first), or None while the chunk is unlit.
    pub fn light(&self) -> Option<&[u8]> {
        (!self.light.is_empty()).then_some(&self.light[..])
    }

    /// Replace the light of every cell, packed like `light`.
    pub fn set_all_light(&mut self, light: Vec<u8>) {
        assert_eq!(light.len(), CHUNK_VOL);
        self.light = light;
    }

    fn palette_index_for(&mut self, b: BlockId) -> u32 {
        if let Some(i) = self.palette.iter().position(|&p| p == b) {
            return i as u32;
        }
        self.palette.push(b);
        let needed = self.palette.len();
        let mut want = if self.bits != 0 { self.bits } else { 1 };
        while (1usize << want) < needed {
            want *= 2;
        }
        if want != self.bits && self.bits != 0 {
            self.grow_bits(want);
        }
        (self.palette.len() - 1) as u32
    }

    fn ensure_storage(&mut self) {
        let per_word = 64 / self.bits as usize;
        let words = (CHUNK_VOL + per_word - 1) / per_word;
        if self.data.len() < words {
            self.data = vec![0u64; words];
        }
    }

    fn grow_bits(&mut self, new_bits: u8) {
        let mut old = vec![0u32; CHUNK_VOL];
        for n in 0..CHUNK_VOL {
            old[n] = if self.bits != 0 {
                self.read_index(n)
            } else {
                0
            };
        }
        self.bits = new_bits;
        self.data.clear();
        self.ensure_storage();
        for n in 0..CHUNK_VOL {
            self.write_index(n, old[n]);
        }
    }

    fn read_index(&self, n: usize) -> u32 {
        let per_word = 64 / self.bits as usize;
        let w = n / per_word;
        let off = (n % per_word) * self.bits as usize;
        let mask = if self.bits == 64 {
            u64::MAX
        } else {
            (1u64 << self.bits) - 1
        };
        ((self.data[w] >> off) & mask) as u32
    }

    fn write_index(&mut self, n: usize, value: u32) {
        self.ensure_storage();
        let per_word = 64 / self.bits as usize;
        let w = n / per_word;
        let off = (n % per_word) * self.bits as usize;
        let mask = ((1u64 << self.bits) - 1) << off;
        self.data[w] = (self.data[w] & !mask) | (((value as u64) << off) & mask);
    }

    // BFCK blob: magic, u16 ver=1, u16 flags(bit0 uniform), i32 cx,cy,cz, u32 revision,
    // u16 palette_count, u8 bits, u8 pad, palette[u16*count],
    // if !uniform: u32 word_count, words[u64*word_count].
    pub fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"BFCK");
        out.extend_from_slice(&1u16.to_le_bytes());
        let flags: u16 = if self.bits == 0 { 1 } else { 0 };
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&self.coord.x.to_le_bytes());
        out.extend_from_slice(&self.coord.y.to_le_bytes());
        out.extend_from_slice(&self.coord.z.to_le_bytes());
        out.extend_from_slice(&self.revision.to_le_bytes());
        out.extend_from_slice(&(self.palette.len() as u16).to_le_bytes());
        out.push(self.bits);
        out.push(0u8);
        for &b in &self.palette {
            out.extend_from_slice(&b.to_le_bytes());
        }
        if self.bits != 0 {
            out.extend_from_slice(&(self.data.len() as u32).to_le_bytes());
            for &w in &self.data {
                out.extend_from_slice(&w.to_le_bytes());
            }
        }
        out
    }

    /// The blocks alone, small enough to send by the thousand: x, y, z, then runs of
    /// (u16 block, u8 length - 1), layer by layer from the bottom, as land mostly is.
    pub fn pack(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for v in [self.coord.x, self.coord.y, self.coord.z] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        let mut run: Option<(BlockId, u8)> = None;
        for n in 0..CHUNK_VOL {
            let b = self.get(n % CHUNK_DIM, n / (CHUNK_DIM * CHUNK_DIM), n / CHUNK_DIM % CHUNK_DIM);
            run = match run {
                Some((same, more)) if same == b && more < u8::MAX => Some((b, more + 1)),
                other => {
                    other.into_iter().for_each(|r| Self::put_run(&mut out, r));
                    Some((b, 0))
                }
            };
        }
        run.into_iter().for_each(|r| Self::put_run(&mut out, r));
        out
    }

    pub fn same_blocks(&self, other: &PaletteChunk) -> bool {
        (0..CHUNK_VOL).all(|n| {
            let (x, y, z) = (n % CHUNK_DIM, n / CHUNK_DIM % CHUNK_DIM, n / (CHUNK_DIM * CHUNK_DIM));
            self.get(x, y, z) == other.get(x, y, z)
        })
    }

    fn put_run(out: &mut Vec<u8>, (b, more): (BlockId, u8)) {
        out.extend_from_slice(&b.to_le_bytes());
        out.push(more);
    }

    /// None unless it is exactly one chunk.
    pub fn unpack(input: &[u8]) -> Option<PaletteChunk> {
        let mut r = Reader::new(input);
        let coord = ChunkCoord { x: r.i32()?, y: r.i32()?, z: r.i32()? };
        let mut ch: Option<PaletteChunk> = None;
        let mut n = 0;
        while n < CHUNK_VOL {
            let (b, len) = (r.u16()?, r.u8()? as usize + 1);
            if n + len > CHUNK_VOL {
                return None;
            }
            let ch = ch.get_or_insert_with(|| PaletteChunk::new(coord, b));
            for n in n..n + len {
                ch.set(n % CHUNK_DIM, n / (CHUNK_DIM * CHUNK_DIM), n / CHUNK_DIM % CHUNK_DIM, b);
            }
            n += len;
        }
        ch.filter(|_| r.pos == input.len())
    }

    pub fn deserialize(input: &[u8]) -> Option<PaletteChunk> {
        let mut r = Reader::new(input);
        if r.take(4)? != b"BFCK" {
            return None;
        }
        let ver = r.u16()?;
        let _flags = r.u16()?;
        if ver != 1 {
            return None;
        }
        let coord = ChunkCoord {
            x: r.i32()?,
            y: r.i32()?,
            z: r.i32()?,
        };
        let rev = r.u32()?;
        let pc = r.u16()?;
        let bits = r.u8()?;
        let _pad = r.u8()?;
        if ![0u8, 1, 2, 4, 8, 16].contains(&bits) {
            return None;
        }
        if pc == 0 || pc as usize > CHUNK_VOL {
            return None;
        }
        let mut ch = PaletteChunk::new(coord, 0);
        ch.palette = (0..pc).map(|_| r.u16()).collect::<Option<Vec<_>>>()?;
        ch.bits = bits;
        if bits != 0 {
            let wc = r.u32()? as usize;
            let per_word = 64 / bits as usize;
            let required = (CHUNK_VOL + per_word - 1) / per_word;
            if wc != required {
                return None;
            }
            ch.data = (0..wc).map(|_| r.u64()).collect::<Option<Vec<_>>>()?;
            for n in 0..CHUNK_VOL {
                if ch.read_index(n) as usize >= pc as usize {
                    return None;
                }
            }
        }
        ch.revision = rev;
        Some(ch)
    }
}

/// Bounds-checked little-endian cursor; every read returns Option so a truncated or
/// corrupt blob can never read past the end.
struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.buf.get(self.pos..self.pos + n)?;
        self.pos += n;
        Some(s)
    }
    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_then_set() {
        let mut c = PaletteChunk::new(ChunkCoord { x: 0, y: 0, z: 0 }, 0);
        assert!(c.is_uniform());
        assert_eq!(c.get(8, 0, 8), 0);
        c.set(8, 0, 8, 3);
        assert!(!c.is_uniform());
        assert_eq!(c.get(8, 0, 8), 3);
        assert_eq!(c.get(0, 0, 0), 0);
    }

    #[test]
    fn serialize_round_trip() {
        let mut c = PaletteChunk::new(ChunkCoord { x: 1, y: -2, z: 3 }, 0);
        c.set(8, 0, 8, 3);
        for i in 0..16 {
            c.set(i, 1, 0, (i as BlockId) + 10);
        }
        assert!(c.bits_per_index() >= 4);
        let bytes = c.serialize();
        let c2 = PaletteChunk::deserialize(&bytes).expect("round trip");
        assert_eq!(c2.coord(), c.coord());
        assert_eq!(c2.revision(), c.revision());
        for z in 0..CHUNK_DIM {
            for y in 0..CHUNK_DIM {
                for x in 0..CHUNK_DIM {
                    assert_eq!(c2.get(x, y, z), c.get(x, y, z));
                }
            }
        }
    }

    #[test]
    fn serialization_layout_is_stable() {
        let mut c = PaletteChunk::new(ChunkCoord { x: 1, y: -2, z: 3 }, 0);
        c.set(8, 0, 8, 3);
        for i in 0..16 {
            c.set(i, 1, 0, (i as BlockId) + 10);
        }

        let bytes = c.serialize();
        let u16_at = |off: usize| u16::from_le_bytes(bytes[off..off + 2].try_into().unwrap());
        let u32_at = |off: usize| u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());
        let i32_at = |off: usize| i32::from_le_bytes(bytes[off..off + 4].try_into().unwrap());

        assert_eq!(&bytes[0..4], b"BFCK");
        assert_eq!(u16_at(4), 1);
        assert_eq!(u16_at(6), 0);
        assert_eq!(i32_at(8), 1);
        assert_eq!(i32_at(12), -2);
        assert_eq!(i32_at(16), 3);
        assert_eq!(u32_at(20), c.revision());

        let palette_count = u16_at(24) as usize;
        let bits = bytes[26] as usize;
        let word_count_offset = 28 + palette_count * 2;
        let word_count = u32_at(word_count_offset) as usize;
        let per_word = 64 / bits;

        assert_eq!(palette_count, c.palette.len());
        assert_eq!(bytes[27], 0);
        assert_eq!(word_count, (CHUNK_VOL + per_word - 1) / per_word);
        assert_eq!(bytes.len(), word_count_offset + 4 + word_count * 8);
        assert_eq!(PaletteChunk::deserialize(&bytes).unwrap().get(8, 0, 8), 3);
    }

    #[test]
    fn corrupt_input_rejected() {
        let mut c = PaletteChunk::new(ChunkCoord::default(), 0);
        c.set(0, 0, 0, 5);
        let bytes = c.serialize();
        assert!(PaletteChunk::deserialize(&bytes[..bytes.len() / 2]).is_none());
        assert!(PaletteChunk::deserialize(b"XXXX").is_none());
        assert!(PaletteChunk::deserialize(b"").is_none());
    }
}
