//! The Rust twin of the Blood mesher: the same algorithm over the same flat input, so timing
//! the two compares the languages and not the algorithms.

use crate::layout::{MeshInput, DOOR_Y, DOOR_Y0, PAD, PAD_VOL};
use crate::tables::*;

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
const ORIGIN: usize = 1 + PAD + PAD * PAD;

pub fn mesh(input: &MeshInput, doors: &[u16], vtx: &mut [u32], idx: &mut [u32]) -> Done {
    let mut out = Out { vtx, idx, vn: 0, xn: 0 };
    let mut cls = [0u8; PAD_VOL];
    let seen = classify(&input.blocks, &mut cls);
    let mut ok = mesh_cubes(input, &cls, &mut out);
    if ok && seen & SHAPED != 0 {
        ok = mesh_shapes(input, doors, &cls, &mut out);
    }
    Done { vertices: (out.vn / 4) as u32, indices: out.xn as u32, full: !ok }
}

/// Look up every cell's class. Returns all the classes seen, as one set.
#[cfg_attr(feature = "inlined", inline(always))]
#[cfg_attr(not(feature = "inlined"), inline(never))]
fn classify(blocks: &[u16; PAD_VOL], cls: &mut [u8; PAD_VOL]) -> u8 {
    let mut seen = 0;
    for (c, &b) in cls.iter_mut().zip(blocks) {
        *c = CLASS[(b as usize).min(64)];
        seen |= *c;
    }
    seen
}

fn mesh_cubes(input: &MeshInput, cls: &[u8; PAD_VOL], out: &mut Out) -> bool {
    for (f, face) in FACES.iter().enumerate() {
        let a = STRIDE[face.axis];
        let n = if face.positive { a } else { a.wrapping_neg() };
        let (su, sv) = (STRIDE[face.u], STRIDE[face.v]);
        for d in 0..16 {
            let mut mask = [0u32; 256];
            let mut any = 0;
            for u in 0..16 {
                for v in 0..16 {
                    let p = ORIGIN + d * a + u * su + v * sv;
                    let c = cls[p];
                    if c & CUBE == 0 {
                        continue;
                    }
                    let q = p.wrapping_add(n);
                    let nb = cls[q];
                    let emit = if c & OPAQUE != 0 {
                        nb & OPAQUE == 0
                    } else if c & WET != 0 {
                        f == 2 && nb & AIR != 0
                    } else {
                        nb & OPEN != 0
                    };
                    if !emit {
                        continue;
                    }
                    let light = if nb & LEAF == 0 {
                        input.light[q]
                    } else {
                        light_past_leaves(input, cls, f, p, n, d, u * 16 + v)
                    };
                    let ao = face_ao(cls, q, su, sv);
                    let mat = if c & WET != 0 { 9 } else { input.blocks[p] as u32 };
                    let key = mat | (light as u32) << 16 | ao << 24;
                    mask[u * 16 + v] = key;
                    any |= key;
                }
            }
            if any != 0 && !merge(&mut mask, f, face, d, out) {
                return false;
            }
        }
    }
    true
}

/// Leaves store no light, so a face behind foliage takes the light of the first cell past it.
#[cold]
fn light_past_leaves(input: &MeshInput, cls: &[u8; PAD_VOL], f: usize, p: usize, n: usize, d: usize, uv: usize) -> u8 {
    let depth = if f & 1 == 0 { d } else { 15 - d };
    for step in 2..=5usize {
        let reach = depth + step;
        let (light, leaf) = if reach <= 16 {
            let q = p.wrapping_add(n.wrapping_mul(step));
            (input.light[q], cls[q] & LEAF != 0)
        } else {
            let i = (f * 4 + reach - 17) * 256 + uv;
            (input.far_light[i], CLASS[(input.far_blocks[i] as usize).min(64)] & LEAF != 0)
        };
        if step == 5 || !leaf {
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

/// Greedy merge: widest run in u, then as many equal rows in v. Used cells are zeroed.
#[inline]
fn merge(mask: &mut [u32; 256], f: usize, face: &Face, d: usize, out: &mut Out) -> bool {
    for u in 0..16 {
        for v in 0..16 {
            let key = mask[u * 16 + v];
            if key == 0 {
                continue;
            }
            let mut w = 1;
            while u + w < 16 && mask[(u + w) * 16 + v] == key {
                w += 1;
            }
            let mut h = 1;
            while v + h < 16 && (0..w).all(|k| mask[(u + k) * 16 + v + h] == key) {
                h += 1;
            }
            for k in 0..w {
                for j in 0..h {
                    mask[(u + k) * 16 + v + j] = 0;
                }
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

// ---- shaped blocks ----------------------------------------------------------

/// Where a shaped block sits and how it is lit.
#[derive(Clone, Copy)]
struct Cell {
    pos: u32,
    /// Sky and block light, already in place for the vertex's third word.
    lit: u32,
}

fn mesh_shapes(input: &MeshInput, doors: &[u16], cls: &[u8; PAD_VOL], out: &mut Out) -> bool {
    for y in 0..16 {
        for x in 0..16 {
            for z in 0..16 {
                let p = ORIGIN + x + y * PAD + z * PAD * PAD;
                if cls[p] & SHAPED != 0 && !shape(input, doors, cls, p, (x, y, z), out) {
                    return false;
                }
            }
        }
    }
    true
}

// Kept out of the scan loop: inlined there, it pushes the loop's counters onto the stack.
#[inline(never)]
fn shape(input: &MeshInput, doors: &[u16], cls: &[u8; PAD_VOL], p: usize, at: (usize, usize, usize), out: &mut Out) -> bool {
    let (x, y, z) = at;
    let l = input.light[p] as u32;
    let c = Cell { pos: (x | y << 6 | z << 12) as u32, lit: (l >> 4) << 16 | (l & 15) << 24 };
    let b = &input.blocks;
    match b[p] {
        53 => pieces(&IRON_BARS, 0, 0, c, out),
        57 => {
            let wx = input.cx.wrapping_mul(16).wrapping_add(x as i32) as u32;
            let wz = input.cz.wrapping_mul(16).wrapping_add(z as i32) as u32;
            let mirror = wx.wrapping_mul(0x9E37_79B9) ^ wz.wrapping_mul(0x85EB_CA6B);
            pieces(&RUBBLE, 4, mirror & 3, c, out)
        }
        51 => {
            let beam = |i: usize| (b[i] == 51) as u32;
            let sx = beam(p - 1) + beam(p + 1);
            let sy = beam(p - PAD) + beam(p + PAD);
            let sz = beam(p - PAD * PAD) + beam(p + PAD * PAD);
            let axis = if sx > 0 && sx >= sy && sx >= sz {
                0
            } else if sz > 0 && sz >= sy {
                2
            } else {
                1
            };
            pieces(&BEAM[axis..axis + 1], 1, 0, c, out)
        }
        56 => pieces(&CHOPPING, 13, 0, c, out),
        58 => pieces(&MASON, 12, 0, c, out),
        59 => pieces(&BLACKSMITH, 13, 0, c, out),
        60 => pieces(&HERBALIST, 14, 0, c, out),
        61 => pieces(&BUILDER, 14, 0, c, out),
        62 => pieces(&BENCH, 12, 0, c, out),
        63 => pieces(&BROOM, 11, 0, c, out),
        31 => {
            let i = x + 16 * (y + 16 * z);
            barrel(c, input.filled[i >> 3] >> (i & 7) & 1 != 0, out)
        }
        52 => bed(input, cls, p, at, c, out),
        33 | 50 => door(doors, at, c, out),
        12 | 54 => {
            if cls[p - PAD] & OPAQUE == 0 {
                return true;
            }
            if !room(out, 224, 84) {
                return false;
            }
            if b[p] == 12 {
                cuboid(&[0, 16, 0, 6, 0, 16, 12], c, out);
            } else {
                bowl(c, out);
            }
            true
        }
        32 => torch(c, out),
        _ => true,
    }
}

#[inline]
fn room(out: &Out, vtx: usize, idx: usize) -> bool {
    out.vtx.len() - out.vn >= vtx && out.idx.len() - out.xn >= idx
}

/// `whole` is how many pieces must fit before the first is written; 0 checks one at a time.
fn pieces(list: &[Piece], whole: usize, mirror: u32, c: Cell, out: &mut Out) -> bool {
    if !room(out, whole * 96, whole * 36) {
        return false;
    }
    for piece in list {
        if !room(out, 96, 36) {
            return false;
        }
        let mut q = *piece;
        if mirror & 1 != 0 {
            (q[0], q[1]) = (16 - q[1], 16 - q[0]);
        }
        if mirror & 2 != 0 {
            (q[4], q[5]) = (16 - q[5], 16 - q[4]);
        }
        cuboid(&q, c, out);
    }
    true
}

/// One vertex of a shape. `x`, `y`, `z` are sixteenths of a cell and may run past 16.
#[inline(always)]
fn vert(c: Cell, x: u32, y: u32, z: u32, nuv: u32, mat: u32, out: &mut Out) {
    let v: &mut [u32; 4] = (&mut out.vtx[out.vn..out.vn + 4]).try_into().unwrap();
    let step = x >> 4 | (y >> 4) << 6 | (z >> 4) << 12;
    let frac = (x & 15) << 18 | (y & 15) << 22 | (z & 15) << 26;
    *v = [c.pos + step | frac, nuv | 3 << 3, mat | c.lit, 0];
    out.vn += 4;
}

#[inline(always)]
fn uv(u: u32, v: u32) -> u32 {
    u << 5 | v << 13
}

/// The six indices of a quad whose four vertices are about to be written.
#[inline(always)]
fn quad_idx(out: &mut Out) {
    let b = (out.vn / 4) as u32;
    let i: &mut [u32; 6] = (&mut out.idx[out.xn..out.xn + 6]).try_into().unwrap();
    *i = [b, b + 1, b + 2, b, b + 2, b + 3];
    out.xn += 6;
}

fn cuboid(q: &Piece, c: Cell, out: &mut Out) {
    let [x0, x1, y0, y1, z0, z1, mat] = q.map(u32::from);
    side_x(c, x1, y0, y1, z0, z1, 0, mat, out);
    side_x(c, x0, y0, y1, z1, z0, 1, mat, out);
    side_z(c, z1, y0, y1, x1, x0, 4, mat, out);
    side_z(c, z0, y0, y1, x0, x1, 5, mat, out);
    top(c, x0, x1, y1, z0, z1, mat, out);
    bottom(c, x0, x1, y0, z0, z1, mat, out);
}

/// A wall at fixed x, wound from `za` to `zb`.
#[allow(clippy::too_many_arguments)]
fn side_x(c: Cell, x: u32, y0: u32, y1: u32, za: u32, zb: u32, n: u32, mat: u32, out: &mut Out) {
    quad_idx(out);
    vert(c, x, y0, za, n, mat, out);
    vert(c, x, y1, za, n | uv(0, 1), mat, out);
    vert(c, x, y1, zb, n | uv(1, 1), mat, out);
    vert(c, x, y0, zb, n | uv(1, 0), mat, out);
}

/// A wall at fixed z, wound from `xa` to `xb`.
#[allow(clippy::too_many_arguments)]
fn side_z(c: Cell, z: u32, y0: u32, y1: u32, xa: u32, xb: u32, n: u32, mat: u32, out: &mut Out) {
    quad_idx(out);
    vert(c, xa, y0, z, n, mat, out);
    vert(c, xa, y1, z, n | uv(0, 1), mat, out);
    vert(c, xb, y1, z, n | uv(1, 1), mat, out);
    vert(c, xb, y0, z, n | uv(1, 0), mat, out);
}

#[allow(clippy::too_many_arguments)]
fn top(c: Cell, x0: u32, x1: u32, y: u32, z0: u32, z1: u32, mat: u32, out: &mut Out) {
    quad_idx(out);
    vert(c, x1, y, z0, 2, mat, out);
    vert(c, x0, y, z0, 2 | uv(1, 0), mat, out);
    vert(c, x0, y, z1, 2 | uv(1, 1), mat, out);
    vert(c, x1, y, z1, 2 | uv(0, 1), mat, out);
}

#[allow(clippy::too_many_arguments)]
fn bottom(c: Cell, x0: u32, x1: u32, y: u32, z0: u32, z1: u32, mat: u32, out: &mut Out) {
    quad_idx(out);
    vert(c, x0, y, z0, 3, mat, out);
    vert(c, x1, y, z0, 3 | uv(1, 0), mat, out);
    vert(c, x1, y, z1, 3 | uv(1, 1), mat, out);
    vert(c, x0, y, z1, 3 | uv(0, 1), mat, out);
}

fn torch(c: Cell, out: &mut Out) -> bool {
    if !room(out, 176, 66) {
        return false;
    }
    let sides = |lo: u32, hi: u32, y0: u32, y1: u32, out: &mut Out| {
        side_x(c, hi, y0, y1, lo, hi, 0, 32, out);
        side_x(c, lo, y0, y1, hi, lo, 1, 32, out);
        side_z(c, hi, y0, y1, hi, lo, 4, 32, out);
        side_z(c, lo, y0, y1, lo, hi, 5, 32, out);
    };
    sides(6, 10, 0, 7, out);
    bottom(c, 6, 10, 0, 6, 10, 32, out);
    sides(5, 11, 7, 11, out);
    bottom(c, 5, 11, 7, 5, 11, 32, out);
    top(c, 5, 11, 11, 5, 11, 32, out);
    true
}

/// Trodden snow: a raised rim around a sunken floor.
fn bowl(c: Cell, out: &mut Out) {
    side_x(c, 16, 0, 3, 0, 16, 0, 54, out);
    side_x(c, 0, 0, 3, 16, 0, 1, 54, out);
    side_z(c, 16, 0, 3, 16, 0, 4, 54, out);
    side_z(c, 0, 0, 3, 0, 16, 5, 54, out);
    bottom(c, 0, 16, 0, 0, 16, 54, out);
    top(c, 0, 16, 3, 0, 5, 54, out);
    top(c, 0, 16, 3, 11, 16, 54, out);
    top(c, 0, 5, 3, 5, 11, 54, out);
    top(c, 11, 16, 3, 5, 11, 54, out);
    side_x(c, 5, 1, 3, 5, 11, 0, 54, out);
    side_x(c, 11, 1, 3, 11, 5, 1, 54, out);
    side_z(c, 5, 1, 3, 11, 5, 4, 54, out);
    side_z(c, 11, 1, 3, 5, 11, 5, 54, out);
    top(c, 5, 11, 1, 5, 11, 54, out);
}

/// Two bed cells make one bed, drawn by the lower one. A lone cell draws a short bed.
fn bed(input: &MeshInput, cls: &[u8; PAD_VOL], p: usize, at: (usize, usize, usize), c: Cell, out: &mut Out) -> bool {
    const ZS: usize = PAD * PAD;
    let b = &input.blocks;
    let (along_z, len) = if b[p - 1] == 52 {
        return true;
    } else if b[p + 1] == 52 {
        (false, 32u8)
    } else if b[p - ZS] == 52 {
        return true;
    } else if b[p + ZS] == 52 {
        (true, 32)
    } else {
        (false, 16)
    };
    if !room(out, 12 * 96, 12 * 36) {
        return false;
    }
    let (x, y, z) = at;
    let s = if along_z { ZS } else { 1 };
    let low_wall = cls[p - s] & OPAQUE != 0;
    let high_wall = if len == 16 {
        cls[p + s] & OPAQUE != 0
    } else if (if along_z { z } else { x }) < 15 {
        cls[p + 2 * s] & OPAQUE != 0
    } else {
        let i = if along_z { 4 * 4 * 256 + x * 16 + y } else { y * 16 + z };
        CLASS[(input.far_blocks[i] as usize).min(64)] & OPAQUE != 0
    };
    let head = if low_wall || !high_wall {
        [1, 3, 3, 8, 8, len - 3]
    } else {
        [len - 3, len - 1, len - 8, len - 3, 3, len - 8]
    };
    // Length, then width, then height.
    let parts: [Piece; 12] = [
        [1, len - 1, 1, 3, 3, 6, 4],
        [1, len - 1, 13, 15, 3, 6, 4],
        [1, 3, 3, 13, 3, 6, 4],
        [len - 3, len - 1, 3, 13, 3, 6, 4],
        [1, 4, 1, 4, 0, 3, 4],
        [1, 4, 12, 15, 0, 3, 4],
        [len - 4, len - 1, 1, 4, 0, 3, 4],
        [len - 4, len - 1, 12, 15, 0, 3, 4],
        [head[0], head[1], 1, 15, 6, 15, 4],
        [3, len - 3, 3, 13, 6, 10, 28],
        [head[2], head[3], 4, 12, 10, 13, 28],
        [head[4], head[5], 3, 13, 10, 11, 52],
    ];
    for [l0, l1, w0, w1, y0, y1, mat] in parts {
        let q = if along_z { [w0, w1, y0, y1, l0, l1, mat] } else { [l0, l1, y0, y1, w0, w1, mat] };
        cuboid(&q, c, out);
    }
    true
}

/// A door takes its axis from the walls beside its whole vertical run, and its state from the
/// bottom cell of that run.
fn door(doors: &[u16], at: (usize, usize, usize), c: Cell, out: &mut Out) -> bool {
    if !room(out, 96, 36) {
        return false;
    }
    let is_door = |b: u16| b == 33 || b == 50;
    let frame = |i: usize| {
        let b = doors[i];
        (b == 51 || CLASS[(b as usize).min(64)] & OPAQUE != 0) as u32
    };
    let zs = PAD * DOOR_Y;
    let p = at.0 + 1 + PAD * (at.1 + DOOR_Y0) + zs * (at.2 + 1);
    let mut low = p;
    while is_door(doors[low - PAD]) {
        low -= PAD;
    }
    let mut high = p;
    while is_door(doors[high + PAD]) {
        high += PAD;
    }
    let (mut wall_x, mut wall_z) = (0, 0);
    let mut i = low;
    while i <= high {
        wall_x += frame(i - 1) + frame(i + 1);
        wall_z += frame(i - zs) + frame(i + zs);
        i += PAD;
    }
    let rotated = wall_z > wall_x;
    let open = doors[low] == 50;
    if open == rotated {
        cuboid(&[0, 16, 0, 16, 0, 3, 33], c, out);
    } else {
        cuboid(&[0, 3, 0, 16, 0, 16, 33], c, out);
    }
    true
}

fn barrel(c: Cell, filled: bool, out: &mut Out) -> bool {
    if !room(out, 712 * 4, 1044) {
        return false;
    }
    for s in &BARREL {
        frustum(c, s, out);
    }
    let dim = Cell { pos: c.pos, lit: if filled { c.lit & 0x00FF_FFFF | 15 << 24 } else { c.lit } };
    for q in &BARREL_PLATES {
        if q[6] == 7 {
            let mut q = *q;
            q[6] = if filled { 7 } else { 53 };
            cuboid(&q, dim, out);
        } else {
            cuboid(q, c, out);
        }
    }
    true
}

/// One eight-sided section of the barrel, with caps where the section asks for them.
fn frustum(c: Cell, s: &Section, out: &mut Out) {
    let [lower, upper, y0, y1, caps, mat] = *s;
    let (y0, y1, mat) = (y0 as u32, y1 as u32, mat as u32);
    let ring = |r: u8, i: usize| {
        let q = RINGS[r as usize][i & 7];
        (q[0] as u32, q[1] as u32)
    };
    for i in 0..8 {
        let (lx0, lz0) = ring(lower, i);
        let (lx1, lz1) = ring(lower, i + 1);
        let (ux0, uz0) = ring(upper, i);
        let (ux1, uz1) = ring(upper, i + 1);
        let dx = (lx0 + lx1 + ux0 + ux1) as i32 - 32;
        let dz = (lz0 + lz1 + uz0 + uz1) as i32 - 32;
        let n = if dx.abs() >= dz.abs() { (dx < 0) as u32 } else { 4 + (dz < 0) as u32 };
        quad_idx(out);
        vert(c, lx0, y0, lz0, n, mat, out);
        vert(c, ux0, y1, uz0, n | uv(0, 1), mat, out);
        vert(c, ux1, y1, uz1, n | uv(1, 1), mat, out);
        vert(c, lx1, y0, lz1, n | uv(1, 0), mat, out);
    }
    for (is_top, r, y, n) in [(false, lower, y0, 3), (true, upper, y1, 2)] {
        if caps & (if is_top { CAP_TOP } else { CAP_BOTTOM }) == 0 {
            continue;
        }
        for i in 0..8 {
            // The top is wound the other way round.
            let (i1, i2) = if is_top { (i + 1, i) } else { (i, i + 1) };
            let (ax, az) = ring(r, i1);
            let (bx, bz) = ring(r, i2);
            if caps & CAP_RING != 0 {
                let (cx, cz) = ring(INNER, i2);
                let (dx, dz) = ring(INNER, i1);
                quad_idx(out);
                vert(c, ax, y, az, n | uv(ax, az), mat, out);
                vert(c, bx, y, bz, n | uv(bx, bz), mat, out);
                vert(c, cx, y, cz, n | uv(cx, cz), mat, out);
                vert(c, dx, y, dz, n | uv(dx, dz), mat, out);
            } else {
                let base = (out.vn / 4) as u32;
                let t: &mut [u32; 3] = (&mut out.idx[out.xn..out.xn + 3]).try_into().unwrap();
                *t = [base, base + 1, base + 2];
                out.xn += 3;
                vert(c, 8, y, 8, n | uv(8, 8), mat, out);
                vert(c, ax, y, az, n | uv(ax, az), mat, out);
                vert(c, bx, y, bz, n | uv(bx, bz), mat, out);
            }
        }
    }
}

// ---- the same mesher with whole rows of faces culled at once ----------------

type Plane = [[u32; PAD]; PAD];

/// One bit per padded cell for every class the cube pass asks about, x in the bits, `[z][y]`.
struct Planes {
    solid: Plane,
    glass: Plane,
    open: Plane,
    wet: Plane,
    air: Plane,
}

pub fn mesh_rows(input: &MeshInput, doors: &[u16], vtx: &mut [u32], idx: &mut [u32]) -> Done {
    let mut out = Out { vtx, idx, vn: 0, xn: 0 };
    let mut cls = [0u8; PAD_VOL];
    let seen = classify(&input.blocks, &mut cls);
    let mut ok = mesh_cube_rows(input, &cls, seen & (WET | GLASS) != 0, &mut out);
    if ok && seen & SHAPED != 0 {
        ok = mesh_shape_rows(input, doors, &cls, &mut out);
    }
    Done { vertices: (out.vn / 4) as u32, indices: out.xn as u32, full: !ok }
}

#[cfg_attr(feature = "inlined", inline(always))]
#[cfg_attr(not(feature = "inlined"), inline(never))]
fn fill_plane(cls: &[u8; PAD_VOL], bit: u8, plane: &mut Plane) {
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

fn mesh_shape_rows(input: &MeshInput, doors: &[u16], cls: &[u8; PAD_VOL], out: &mut Out) -> bool {
    let mut plane: Plane = [[0; PAD]; PAD];
    fill_plane(cls, SHAPED, &mut plane);
    for y in 0..16 {
        // Shaped cells of this layer by x, z in the bits.
        let mut layer = [0u16; 16];
        for z in 0..16 {
            let mut row = plane[z + 1][y + 1] >> 1 & 0xFFFF;
            while row != 0 {
                layer[row.trailing_zeros() as usize & 15] |= 1 << z;
                row &= row - 1;
            }
        }
        for (x, &bits) in layer.iter().enumerate() {
            let mut bits = bits;
            while bits != 0 {
                let z = bits.trailing_zeros() as usize & 15;
                bits &= bits - 1;
                let p = ORIGIN + x + y * PAD + z * PAD * PAD;
                if !shape(input, doors, cls, p, (x, y, z), out) {
                    return false;
                }
            }
        }
    }
    true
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

fn mesh_cube_rows(input: &MeshInput, cls: &[u8; PAD_VOL], mixed: bool, out: &mut Out) -> bool {
    let empty: Plane = [[0; PAD]; PAD];
    let mut p = Planes { solid: empty, glass: empty, open: empty, wet: empty, air: empty };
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
            if !merge_rows(&keys, slice, f, face, d, out) {
                return false;
            }
        }
    }
    true
}

/// Visible faces in direction `f`, by slice and u, v in the bits. `MIXED` when the chunk also
/// holds glass or water.
#[cfg_attr(feature = "inlined", inline(always))]
#[cfg_attr(not(feature = "inlined"), inline(never))]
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
#[cfg_attr(feature = "inlined", inline(always))]
#[cfg_attr(not(feature = "inlined"), inline(never))]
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

/// `merge`, with the cells still to draw kept as bits in `left`.
#[cfg_attr(feature = "inlined", inline(always))]
#[cfg_attr(not(feature = "inlined"), inline)]
fn merge_rows(keys: &[u32; 256], left: &mut [u16; 16], f: usize, face: &Face, d: usize, out: &mut Out) -> bool {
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
