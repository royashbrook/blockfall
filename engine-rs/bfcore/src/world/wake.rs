//! Waking a grey village (#364). A new world begins at the edge of one. Each torch brings back
//! a patch of colour around it, the eighth wakes the whole village.
//!
//! What lasts is in VillageState: how many torches there are, and where they stand. The
//! patches and the wave here only show it, and are made from it again after loading or joining.

use super::*;

impl<'c> World<'c> {
    pub(crate) fn began_grey(&self) -> bool {
        self.first_village.is_some()
    }

    // ---- fair for young players ---------------------------------------------

    /// Land has the opening of a cave every few steps, also between the houses of a village.
    /// In the first one nobody falls into a hole they can't climb out of: it is filled in, as
    /// if somebody had done that by hand.
    pub(super) fn fill_holes(&mut self) {
        let Some((ax, az)) = self.first_village else { return };
        const R: i32 = 50; // the houses, the start place and all between them
        for (dx, dz) in (-R..=R).flat_map(|dz| (-R..=R).map(move |dx| (dx, dz))) {
            let (x, z) = (Self::wrap_block(ax + dx), Self::wrap_block(az + dz));
            let depth = worldgen::worldgen_cave_entrance_depth(x, z, self.seed);
            if depth == 0 {
                continue;
            }
            let top = worldgen::worldgen_surface_height(x, z, self.seed);
            for y in top - depth + 1..=top {
                let at = IVec3 { x, y, z };
                if self.block_anywhere(at) == AIR {
                    self.set_block_remote(at, if y == top { GRASS } else if y > top - 4 { DIRT } else { STONE }, true);
                }
            }
        }
    }

    /// Standing on the ground there, or a few steps away if a tree or a rock is in that spot.
    /// The ground is where it will be once `fill_holes` is done, so a guest finds the same.
    pub(super) fn open_ground(&self, x: i32, z: i32) -> V3 {
        const R: i32 = 6;
        let mut spots: Vec<(i32, i32)> = (-R..=R).flat_map(|dz| (-R..=R).map(move |dx| (dx, dz))).collect();
        spots.sort_by_key(|(dx, dz)| dx * dx + dz * dz);
        let ground = |(dx, dz): (i32, i32)| worldgen::worldgen_surface_height(Self::wrap_block(x + dx), Self::wrap_block(z + dz), self.seed);
        let level = ground((0, 0));
        let blocked = |dx: i32, y: i32, dz: i32| {
            Self::in_the_way(self.block_anywhere(IVec3 { x: Self::wrap_block(x + dx), y, z: Self::wrap_block(z + dz) }))
        };
        // Room to stand, and to step off to any side.
        let open = |&(dx, dz): &(i32, i32)| {
            let top = ground((dx, dz));
            (top - level).abs() <= 1
                && !(1..=3).any(|up| blocked(dx, top + up, dz))
                && !(-1..=1).any(|a| (-1..=1).any(|b| (2..=3).any(|up| blocked(dx + a, top + up, dz + b))))
        };
        let (dx, dz) = spots.into_iter().find(|s| open(s)).unwrap_or((0, 0));
        V3::new(Self::wrap_block(x + dx) as f32 + 0.5, ground((dx, dz)) as f32 + 3.2, Self::wrap_block(z + dz) as f32 + 0.5)
    }

    // ---- for tests ---------------------------------------------------------------

    pub fn debug_first_village(&self) -> Option<(i32, i32)> {
        self.first_village
    }
}
