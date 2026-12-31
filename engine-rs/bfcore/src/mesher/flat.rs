//! The mesher itself: flat arrays in, packed vertices and indices out. It knows nothing about
//! chunks or stores, so another mesher can take its place behind the same `MeshInput`.
//!
//! Visible faces are found a whole row of cells at a time with bit masks, then merged greedily
//! into quads. A quad merges only cells with the same material, light and corner AO.

use super::input::{MeshInput, PAD, PAD_VOL};
use super::shapes::mesh_shapes;
use super::tables::*;
use crate::types::BlockId;

pub struct Out<'a> {
    pub vtx: &'a mut [u32],
    pub idx: &'a mut [u32],
    /// Words written so far.
    pub vn: usize,
    pub xn: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Done {
    pub vertices: u32,
    pub indices: u32,
    /// The buffers ran out, so the mesh is cut short.
    pub full: bool,
}

struct Face {
    axis: usize,
    positive: bool,
    u: usize,
    v: usize,
    reverse: bool,
}

const FACES: [Face; 6] = [
    Face { axis: 0, positive: true, u: 1, v: 2, reverse: false },
    Face { axis: 0, positive: false, u: 1, v: 2, reverse: true },
    Face { axis: 1, positive: true, u: 0, v: 2, reverse: true },
    Face { axis: 1, positive: false, u: 0, v: 2, reverse: false },
    Face { axis: 2, positive: true, u: 0, v: 1, reverse: false },
    Face { axis: 2, positive: false, u: 0, v: 1, reverse: true },
];
const STRIDE: [usize; 3] = [1, PAD, PAD * PAD];
pub const ORIGIN: usize = 1 + PAD + PAD * PAD;

pub type Plane = [[u32; PAD]; PAD];

/// One bit per padded cell for every class the cube pass asks about, x in the bits, `[z][y]`.
#[derive(Default)]
struct Planes {
    solid: Plane,
    glass: Plane,
    open: Plane,
    wet: Plane,
    air: Plane,
}

/// Mesh one chunk into `vtx` (four words a vertex) and `idx`.
pub fn mesh(input: &MeshInput, doors: &[BlockId], vtx: &mut [u32], idx: &mut [u32]) -> Done {
    let mut out = Out { vtx, idx, vn: 0, xn: 0 };
    let mut cls = [0u8; PAD_VOL];
    let seen = classify(&input.blocks, &mut cls);
    let mut ok = mesh_cubes(input, &cls, seen & (WET | GLASS) != 0, &mut out);
    if ok && seen & SHAPED != 0 {
        ok = mesh_shapes(input, doors, &cls, &mut out);
    }
    Done { vertices: (out.vn / 4) as u32, indices: out.xn as u32, full: !ok }
}

/// Write the cells that have class `bit` into `plane`.
#[inline(always)]
pub fn fill_plane(cls: &[u8; PAD_VOL], bit: u8, plane: &mut Plane) {
    let shift = bit.trailing_zeros();
    for (z, rows) in plane.iter_mut().enumerate() {
        for (y, bits) in rows.iter_mut().enumerate() {
            let at = (z * PAD + y) * PAD;
            // The third word overlaps the second, because a row is 18 bytes.
            *bits = gather(cls, at, shift) | gather(cls, at + 8, shift) << 8 | gather(cls, at + 10, shift) << 10;
        }
    }
}

/// Bit `shift` of eight classes as eight bits.
#[inline(always)]
fn gather(cls: &[u8; PAD_VOL], at: usize, shift: u32) -> u32 {
    let w = u64::from_le_bytes(cls[at..at + 8].try_into().unwrap()) >> shift & 0x0101_0101_0101_0101;
    (w.wrapping_mul(0x0102_0408_1020_4080) >> 56) as u32
}

/// The row next to `(z, y)` in direction `f`, lined up so that each bit is that cell's neighbour.
#[inline(always)]
fn beside(p: &Plane, f: usize, z: usize, y: usize) -> u32 {
    match f {
        0 => p[z][y] >> 1,
        1 => p[z][y] << 1,
        2 => p[z][y + 1],
        3 => p[z][y - 1],
        4 => p[z + 1][y],
        _ => p[z - 1][y],
    }
}

fn mesh_cubes(input: &MeshInput, cls: &[u8; PAD_VOL], mixed: bool, out: &mut Out) -> bool {
    let mut p = Planes::default();
    fill_plane(cls, OPAQUE, &mut p.solid);
    if mixed {
        fill_plane(cls, GLASS, &mut p.glass);
        fill_plane(cls, OPEN, &mut p.open);
        fill_plane(cls, WET, &mut p.wet);
        fill_plane(cls, AIR, &mut p.air);
    }
    let mut keys = [0u32; 256];
    for (f, face) in FACES.iter().enumerate() {
        let mut faces = [[0u16; 16]; 16];
        if mixed {
            visible::<true>(&p, f, face.axis, &mut faces);
        } else {
            visible::<false>(&p, f, face.axis, &mut faces);
        }
        for (d, slice) in faces.iter_mut().enumerate() {
            if slice.iter().fold(0, |any, &bits| any | bits) == 0 {
                continue;
            }
            fill_keys(input, cls, f, face, d, slice, &mut keys);
            if !merge(&keys, slice, f, face, d, out) {
                return false;
            }
        }
    }
    true
}

/// Visible faces in direction `f`, by slice and u, v in the bits. `MIXED` when the chunk also
/// holds glass or water.
#[inline(always)]
fn visible<const MIXED: bool>(p: &Planes, f: usize, axis: usize, faces: &mut [[u16; 16]; 16]) {
    for z in 0..16 {
        for y in 0..16 {
            let (pz, py) = (z + 1, y + 1);
            let mut row = p.solid[pz][py] & !beside(&p.solid, f, pz, py);
            if MIXED {
                row |= p.glass[pz][py] & beside(&p.open, f, pz, py);
                if f == 2 {
                    row |= p.wet[pz][py] & p.air[pz][py + 1];
                }
            }
            row = row >> 1 & 0xFFFF;
            while row != 0 {
                let x = row.trailing_zeros() as usize & 15;
                row &= row - 1;
                match axis {
                    0 => faces[x][y] |= 1 << z,
                    1 => faces[y][x] |= 1 << z,
                    _ => faces[z][x] |= 1 << y,
                }
            }
        }
    }
}

/// Material, light and AO of every visible face in one slice.
#[inline(always)]
fn fill_keys(
    input: &MeshInput,
    cls: &[u8; PAD_VOL],
    f: usize,
    face: &Face,
    d: usize,
    slice: &[u16; 16],
    keys: &mut [u32; 256],
) {
    let a = STRIDE[face.axis];
    let n = if face.positive { a } else { a.wrapping_neg() };
    let (su, sv) = (STRIDE[face.u], STRIDE[face.v]);
    for (u, &bits) in slice.iter().enumerate() {
        let mut bits = bits;
        while bits != 0 {
            let v = bits.trailing_zeros() as usize & 15;
            bits &= bits - 1;
            let p = ORIGIN + d * a + u * su + v * sv;
            let q = p.wrapping_add(n);
            let light = if cls[q] & LEAF == 0 {
                input.light[q]
            } else {
                light_past_leaves(input, cls, f, p, n, d, u * 16 + v)
            };
            let mat = if cls[p] & WET != 0 { 9 } else { input.blocks[p] as u32 };
            keys[u * 16 + v] = mat | (light as u32) << 16 | face_ao(cls, q, su, sv) << 24;
        }
    }
}

/// Greedy merge: widest run in u, then as many equal rows in v. `left` holds the faces still to
/// draw, v in the bits.
#[inline(always)]
fn merge(keys: &[u32; 256], left: &mut [u16; 16], f: usize, face: &Face, d: usize, out: &mut Out) -> bool {
    for u in 0..16 {
        while left[u] != 0 {
            let v = left[u].trailing_zeros() as usize & 15;
            let key = keys[u * 16 + v];
            let mut w = 1;
            while u + w < 16 && left[u + w] >> v & 1 != 0 && keys[(u + w) * 16 + v] == key {
                w += 1;
            }
            let mut h = 1;
            while v + h < 16
                && (u..u + w).all(|k| left[k] >> (v + h) & 1 != 0 && keys[k * 16 + v + h] == key)
            {
                h += 1;
            }
            let used = (((1u32 << h) - 1) << v) as u16;
            for row in &mut left[u..u + w] {
                *row &= !used;
            }
            if !quad(f, face, d, (u, v), (w, h), key, out) {
                return false;
            }
        }
    }
    true
}

#[inline(always)]
fn quad(f: usize, face: &Face, d: usize, at: (usize, usize), size: (usize, usize), key: u32, out: &mut Out) -> bool {
    if out.vtx.len() - out.vn < 16 || out.idx.len() - out.xn < 6 {
        return false;
    }
    let (u, v) = (at.0 as u32, at.1 as u32);
    let (w, h) = (size.0 as u32, size.1 as u32);
    let (ua, va) = (6 * face.u as u32, 6 * face.v as u32);
    let plane = (d as u32 + face.positive as u32) << (6 * face.axis as u32);
    let (p0, pw, ph) = (plane | u << ua | v << va, w << ua, h << va);
    let ao = [key >> 24 & 3, key >> 26 & 3, key >> 28 & 3, key >> 30];
    let f = f as u32;
    let mat = key & 0xFFFF | (key >> 20 & 15) << 16 | (key >> 16 & 15) << 24;
    let base = (out.vn / 4) as u32;
    let vtx: &mut [u32; 16] = (&mut out.vtx[out.vn..out.vn + 16]).try_into().unwrap();
    *vtx = [
        p0, f | ao[0] << 3, mat, 0,
        p0 + pw, f | ao[1] << 3 | w << 5, mat, 0,
        p0 + pw + ph, f | ao[2] << 3 | w << 5 | h << 13, mat, 0,
        p0 + ph, f | ao[3] << 3 | h << 13, mat, 0,
    ];
    let flip = ao[0] + ao[2] != ao[1] + ao[3];
    let order = &QUAD_ORDER[(face.reverse as usize) * 2 + flip as usize];
    let idx: &mut [u32; 6] = (&mut out.idx[out.xn..out.xn + 6]).try_into().unwrap();
    for (i, &k) in idx.iter_mut().zip(order) {
        *i = base + k;
    }
    out.vn += 16;
    out.xn += 6;
    true
}

/// Look up every cell's class. Returns all the classes seen, as one set.
#[inline(always)]
fn classify(blocks: &[u16; PAD_VOL], cls: &mut [u8; PAD_VOL]) -> u8 {
    let mut seen = 0;
    for (c, &b) in cls.iter_mut().zip(blocks) {
        *c = class_of(b);
        seen |= *c;
    }
    seen
}

/// Leaves store no light, so a face behind foliage takes the light of the first cell past it.
#[cold]
fn light_past_leaves(input: &MeshInput, cls: &[u8; PAD_VOL], f: usize, p: usize, n: usize, d: usize, uv: usize) -> u8 {
    let depth = if f & 1 == 0 { d } else { 15 - d };
    for step in 2..=LEAF_REACH {
        let reach = depth + step;
        let (light, leaf) = if reach <= 16 {
            let q = p.wrapping_add(n.wrapping_mul(step));
            (input.light[q], cls[q] & LEAF != 0)
        } else {
            let i = (f * 4 + reach - 17) * 256 + uv;
            (input.far_light[i], class_of(input.far_blocks[i]) & LEAF != 0)
        };
        if step == LEAF_REACH || !leaf {
            return light;
        }
    }
    unreachable!()
}

/// The four corner AO values, two bits each: -u-v, +u-v, +u+v, -u+v.
#[inline(always)]
fn face_ao(cls: &[u8; PAD_VOL], q: usize, su: usize, sv: usize) -> u32 {
    let solid = |i: usize| (cls[i] & OPAQUE) as u32;
    let (ul, uh) = (solid(q.wrapping_sub(su)), solid(q.wrapping_add(su)));
    let (vl, vh) = (solid(q.wrapping_sub(sv)), solid(q.wrapping_add(sv)));
    let corner = |s1: u32, s2: u32, i: usize| {
        if s1 & s2 != 0 { 0 } else { 3 - s1 - s2 - solid(i) }
    };
    let a0 = corner(ul, vl, q.wrapping_sub(su).wrapping_sub(sv));
    let a1 = corner(uh, vl, q.wrapping_add(su).wrapping_sub(sv));
    let a2 = corner(uh, vh, q.wrapping_add(su).wrapping_add(sv));
    let a3 = corner(ul, vh, q.wrapping_sub(su).wrapping_add(sv));
    a0 | a1 << 2 | a2 << 4 | a3 << 6
}
