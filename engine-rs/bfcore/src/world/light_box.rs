use super::*;

/// Light around a place, for everything the looks draw there: land, people, plants, the hand (#362).
pub const LIGHT_BOX_XZ: i32 = 64;
pub const LIGHT_BOX_Y: i32 = 32;
pub const LIGHT_BOX_BYTES: usize = (LIGHT_BOX_XZ * LIGHT_BOX_XZ * LIGHT_BOX_Y * 2) as usize;

impl<'c> World<'c> {
    /// Two bytes for every cell from `origin` up, light from the sky and from lamps, each 0 to
    /// 255. x runs first, then y, then z. A cell without any light, mostly the inside of a
    /// block, gets a little less than its brightest neighbour, so that light read between two
    /// cells does not fade to black at every wall. Reads only.
    pub fn fill_light_box(&self, origin: IVec3, out: &mut [u8]) {
        assert!(out.len() >= LIGHT_BOX_BYTES);
        let (nx, ny, nz) = (LIGHT_BOX_XZ, LIGHT_BOX_Y, LIGHT_BOX_XZ);
        let at = |x: i32, y: i32, z: i32| ((z * ny + y) * nx + x) as usize * 2;
        let next = |from: i32, end: i32| ((Self::floordiv(from, KCHUNK_DIM) + 1) * KCHUNK_DIM).min(end);
        let mut wz = origin.z;
        while wz < origin.z + nz {
            let ez = next(wz, origin.z + nz);
            let mut wy = origin.y;
            while wy < origin.y + ny {
                let ey = next(wy, origin.y + ny);
                let mut wx = origin.x;
                while wx < origin.x + nx {
                    let ex = next(wx, origin.x + nx);
                    let cc = Self::canon_chunk(Self::to_chunk(IVec3 { x: wx, y: wy, z: wz }));
                    let chunk = self.store.get(cc);
                    for z in wz..ez {
                        for y in wy..ey {
                            for x in wx..ex {
                                let l = (Self::mod16(x) as usize, Self::mod16(y) as usize, Self::mod16(z) as usize);
                                let (sky, lamp) = chunk
                                    .map_or((15, 0), |c| (c.sky_light(l.0, l.1, l.2), c.block_light(l.0, l.1, l.2)));
                                let i = at(x - origin.x, y - origin.y, z - origin.z);
                                out[i] = sky * 17;
                                out[i + 1] = lamp * 17;
                            }
                        }
                    }
                    wx = ex;
                }
                wy = ey;
            }
            wz = ez;
        }
        let read = out[..LIGHT_BOX_BYTES].to_vec();
        for z in 1..nz - 1 {
            for y in 1..ny - 1 {
                for x in 1..nx - 1 {
                    let i = at(x, y, z);
                    if read[i] != 0 || read[i + 1] != 0 {
                        continue;
                    }
                    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)] {
                        let j = at(x + dx, y + dy, z + dz);
                        out[i] = out[i].max(read[j].saturating_sub(17));
                        out[i + 1] = out[i + 1].max(read[j + 1].saturating_sub(17));
                    }
                }
            }
        }
    }
}
