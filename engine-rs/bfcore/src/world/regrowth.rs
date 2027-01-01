use super::*;

impl<'c> World<'c> {
    /// Highest solid block in an already-loaded column. Regrowth is ambient
    /// maintenance and must never invoke procedural generation on the frame thread.
    fn resident_surface_top(&self, wx: i32, wz: i32) -> i32 {
        let wx = Self::wrap_block(wx);
        let wz = Self::wrap_block(wz);
        let lx = Self::mod16(wx) as usize;
        let lz = Self::mod16(wz) as usize;
        for cy in (CY_MIN..=CY_MAX).rev() {
            let cc = Self::to_chunk(IVec3 { x: wx, y: cy * KCHUNK_DIM, z: wz });
            let Some(chunk) = self.store.get(cc) else { continue };
            for ly in (0..KCHUNK_DIM).rev() {
                if Self::solid_block(chunk.get(lx, ly as usize, lz)) {
                    return cy * KCHUNK_DIM + ly;
                }
            }
        }
        NO_FLOOR
    }

    /// May a tree with its leaves be here? See may_change_by_itself.
    fn tree_may_grow(&self, wx: i32, surf: i32, wz: i32) -> bool {
        let corner = |x: i32, y: i32, z: i32| Self::to_chunk(IVec3 { x: wx + x, y: surf + y, z: wz + z });
        let (low, high) = (corner(0, 1, 0).y, corner(0, self.numbers.tree_height + 4, 0).y);
        [(-2, -2), (-2, 2), (2, -2), (2, 2)].iter().all(|&(x, z)| {
            (low..=high).all(|y| self.may_change_by_itself(ChunkCoord { y, ..corner(x, 1, z) }))
        })
    }

    pub(super) fn grow_small_tree(&mut self, wx: i32, surf: i32, wz: i32) {
        const LOG: BlockId = 21;
        const LEAFB: BlockId = 5;
        let h = self.numbers.tree_height + (self.rand01() * 2.0) as i32;
        let top = surf + h;
        for y in (surf + 1)..=top {
            self.set_block_internal(IVec3 { x: wx, y, z: wz }, LOG);
        }
        for dy in -1..=2 {
            for dz in -2..=2 {
                for dx in -2..=2 {
                    if dx * dx + dz * dz + dy * dy * 2 > 5 {
                        continue;
                    }
                    if dx == 0 && dz == 0 && dy <= 0 {
                        continue;
                    }
                    let p = IVec3 {
                        x: wx + dx,
                        y: top + dy,
                        z: wz + dz,
                    };
                    if self.block_at(p) == AIR {
                        self.set_block_internal(p, LEAFB);
                    }
                }
            }
        }
    }

    pub(super) fn maintain_regrowth(&mut self, dt: f32) {
        // What a friend's land does by itself it does in the friend's game.
        if self.gen.is_none() || self.guest {
            return;
        }
        self.regrow_timer -= dt;
        if self.regrow_timer > 0.0 {
            return;
        }
        self.regrow_timer = self.numbers.trees_every;
        let px = Self::ifloor(self.pos.x);
        let pz = Self::ifloor(self.pos.z);
        let mut grew = 0;
        let mut attempt = 0;
        let area = self.numbers.trees_area;
        while attempt < self.numbers.trees_tries && grew < self.numbers.trees_many {
            attempt += 1;
            let wx = px + (self.rand01() * area) as i32 - (area * 0.5) as i32;
            let wz = pz + (self.rand01() * area) as i32 - (area * 0.5) as i32;
            if self.region_sat(Self::to_chunk(IVec3 { x: wx, y: 0, z: wz })) < 0.5 {
                continue;
            }
            let surf = self.resident_surface_top(wx, wz);
            if surf == NO_FLOOR {
                continue;
            }
            if self.block_at(IVec3 {
                x: wx,
                y: surf,
                z: wz,
            }) != 1
            {
                continue;
            }
            let above = self.block_at(IVec3 {
                x: wx,
                y: surf + 1,
                z: wz,
            });
            if above != AIR && !Self::is_plant(above) {
                continue;
            }
            let mut near_tree = false;
            'outer: for dz in -3..=3 {
                for dx in -3..=3 {
                    for y in (surf + 1)..=(surf + 6) {
                        if Self::is_tree_block(self.block_at(IVec3 {
                            x: wx + dx,
                            y,
                            z: wz + dz,
                        })) {
                            near_tree = true;
                            break 'outer;
                        }
                    }
                }
            }
            if near_tree || !self.tree_may_grow(wx, surf, wz) {
                continue;
            }
            self.grow_small_tree(wx, surf, wz);
            grew += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resident_surface_query_never_generates_missing_columns() {
        let mut world = World::new(None);
        world.set_block_internal(IVec3 { x: 4, y: 37, z: 6 }, GRASS);
        let resident_before = world.store.resident_count();
        assert_eq!(world.resident_surface_top(4, 6), 37);
        assert_eq!(world.resident_surface_top(400, 600), NO_FLOOR);
        assert_eq!(world.store.resident_count(), resident_before);
    }
}
