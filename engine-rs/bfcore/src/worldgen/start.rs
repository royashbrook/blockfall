// ===========================================================================
// Where a new world begins (#364): at the edge of a small village, looking in.
// Pure functions of the seed, like everything here, and nothing in the land depends on them.
// ===========================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartPlace {
    /// The anchor of the village, canonical.
    pub village: (i32, i32),
    /// The column to stand on, canonical too.
    pub at: (i32, i32),
    /// Looking at the middle of the village.
    pub yaw: f32,
}

/// Houses stand 20 to 41 blocks from the middle, and no tree within 51.
const START_NEAREST: i32 = 34;
const START_FARTHEST: i32 = 46;
/// How far out to look, in structure cells: 6 km.
const START_RINGS: i32 = 96;

/// What makes a village good to begin at. Each step asks for less, so there always is one.
#[derive(Clone, Copy)]
struct StartWishes {
    /// So many blocks away at most, or 0 for anywhere.
    next_village: i32,
    water_and_trees: bool,
    level: i32,
    /// Of 8 places at the edge, how many are meadow or wood.
    green: usize,
}
const START_WISHES: [StartWishes; 4] = [
    StartWishes { next_village: 1000, water_and_trees: true, level: 7, green: 7 },
    StartWishes { next_village: 1600, water_and_trees: true, level: 8, green: 7 },
    StartWishes { next_village: 0, water_and_trees: true, level: 10, green: 5 },
    StartWishes { next_village: 0, water_and_trees: false, level: 16, green: 0 },
];

/// struct_for_cell when only villages matter: it rules out most cells without a look at the
/// land there.
fn village_in_cell(scx: i32, scz: i32, seed: u64) -> Option<StructDesc> {
    let sd = raw_settlement_for_cell(scx, scz, seed);
    (sd.present && sd.typ == STRUCT_VILLAGE && !settlement_rejected_by_spacing(&sd, scx, scz, seed)).then_some(sd)
}

/// The nearest village to the middle of the map that is good to begin at. This may never give
/// another place for a seed: a guest finds the host's home with it.
pub fn worldgen_start_place(seed: u64) -> Option<StartPlace> {
    // Ring by ring, so mostly only a small part of the map is looked at.
    let mut seen: Vec<StructDesc> = Vec::new();
    for ring in 0..=START_RINGS {
        for scz in -ring..=ring {
            // The top and bottom row whole, of the others the two ends.
            let step = if scz.abs() == ring { 1 } else { (2 * ring).max(1) as usize };
            for scx in (-ring..=ring).step_by(step) {
                let Some(sd) = village_in_cell(scx, scz, seed) else { continue };
                if let Some(place) = start_at(&sd, START_WISHES[0], seed) {
                    return Some(place);
                }
                seen.push(sd);
            }
        }
    }
    START_WISHES[1..].iter().find_map(|&wishes| seen.iter().find_map(|sd| start_at(sd, wishes, seed)))
}

/// The nearest village to a place that `skip` does not rule out. Cities are no villages.
pub fn worldgen_village_near(x: i32, z: i32, radius: i32, seed: u64, skip: impl Fn((i32, i32)) -> bool) -> Option<(i32, i32)> {
    let cell = |v: i32| struct_floordiv(v, STRUCT_CELL_SIZE);
    let mut best: Option<(i64, (i32, i32))> = None;
    for scz in cell(z - radius)..=cell(z + radius) {
        for scx in cell(x - radius)..=cell(x + radius) {
            let Some(sd) = village_in_cell(scx, scz, seed) else { continue };
            let at = (wrap_world(sd.anchor_wx), wrap_world(sd.anchor_wz));
            let d2 = ((sd.anchor_wx - x) as i64).pow(2) + ((sd.anchor_wz - z) as i64).pow(2);
            if d2 <= (radius as i64).pow(2) && best.is_none_or(|(b, _)| d2 < b) && !skip(at) {
                best = Some((d2, at));
            }
        }
    }
    best.map(|(_, at)| at)
}

/// In front of the doors of a village, where whoever comes out stands. Canonical columns.
pub fn worldgen_village_doors(ax: i32, az: i32, seed: u64) -> Vec<(i32, i32)> {
    let cell = |v: i32| struct_floordiv(v, STRUCT_CELL_SIZE);
    let Some(sd) = village_in_cell(cell(ax), cell(az), seed) else { return Vec::new() };
    let (sites, n) = village_sites(sd.cell_hash);
    sites[..n]
        .iter()
        .enumerate()
        .filter_map(|(i, &site)| settlement_home_entrance(ax, az, site, village_home_hash(sd.cell_hash, i), seed))
        .map(|e| (wrap_world(ax + e.approach_dx), wrap_world(az + e.approach_dz)))
        .collect()
}

fn start_at(sd: &StructDesc, wishes: StartWishes, seed: u64) -> Option<StartPlace> {
    let (ax, az) = (sd.anchor_wx, sd.anchor_wz);
    let height = |dx: i32, dz: i32| surface_height(ax + dx, az + dz, seed);
    let around = |r: i32, step: usize| {
        (-r..=r).step_by(step).flat_map(move |dz| (-r..=r).step_by(step).map(move |dx| (dx, dz)))
    };
    let out = |(dx, dz): (i32, i32)| i32::max(dx.abs(), dz.abs());
    // It is a village of meadows and woods, so there is no desert or snow around it.
    let green = |&(dx, dz): &(i32, i32)| matches!(voronoi_biome(ax + dx, az + dz, seed), Biome::Plains | Biome::Forest);
    if !around(24, 24).all(|at| green(&at)) || around(48, 48).filter(|&at| out(at) == 48).filter(green).count() < wishes.green {
        return None;
    }
    // On level ground, and dry where people walk.
    let middle = height(0, 0);
    if !around(24, 6).all(|(dx, dz)| height(dx, dz) > SEA_LEVEL && (height(dx, dz) - middle).abs() <= wishes.level) {
        return None;
    }
    if worldgen_dangerous_site_typed_near(ax, az, 128, seed).is_some() {
        return None;
    }
    if wishes.water_and_trees {
        if !around(112, 8).any(|(dx, dz)| height(dx, dz) < SEA_LEVEL) {
            return None;
        }
        let trees = around(88, TREE_CELL_SIZE as usize)
            .filter(|&at| out(at) > struct_footprint_reach(STRUCT_VILLAGE) + STRUCT_TREE_CLEARANCE)
            .filter(|&(dx, dz)| {
                let (cx, cz) = tree_cell(ax + dx, az + dz);
                tree_for_cell(cx, cz, seed).present
            });
        if trees.count() < 6 {
            return None;
        }
    }

    // The spot with the smoothest way in. A house in the way costs more than any slope.
    let (sites, n) = village_sites(sd.cell_hash);
    let mut best: Option<(i32, (i32, i32))> = None;
    for step in 0..32 {
        let angle = step as f32 * std::f32::consts::TAU / 32.0;
        for r in (START_NEAREST..=START_FARTHEST).step_by(3) {
            let (dx, dz) = ((angle.cos() * r as f32).round() as i32, (angle.sin() * r as f32).round() as i32);
            let Some(bumps) = way_in((dx, dz), &sites[..n], height) else { continue };
            // As close as it can be, so the houses fill the view.
            let score = bumps * 4 + (r - START_NEAREST);
            if best.is_none_or(|(b, _)| score < b) {
                best = Some((score, (dx, dz)));
            }
        }
    }
    let (_, (dx, dz)) = best?;
    let village = (wrap_world(ax), wrap_world(az));
    if wishes.next_village > 0 {
        worldgen_village_near(ax, az, wishes.next_village, seed, |at| at == village)?;
    }
    Some(StartPlace {
        village,
        at: (wrap_world(ax + dx), wrap_world(az + dz)),
        yaw: (-dx as f32).atan2(-dz as f32),
    })
}

/// How bumpy the straight way from a spot to the village square is. None: not walkable.
fn way_in(from: (i32, i32), houses: &[SettlementSite], height: impl Fn(i32, i32) -> i32) -> Option<i32> {
    let far = |x: i32, z: i32, blocks: i32| {
        houses.iter().all(|s| i32::max((s.dx - x).abs(), (s.dz - z).abs()) > blocks)
    };
    if !far(from.0, from.1, 7) {
        return None;
    }
    let here = height(from.0, from.1);
    for (x, z) in (-2..=2).flat_map(|z| (-2..=2).map(move |x| (from.0 + x, from.1 + z))) {
        let h = height(x, z);
        if h <= SEA_LEVEL || (h - here).abs() > 1 {
            return None;
        }
    }
    let steps = i32::max(from.0.abs(), from.1.abs());
    let (mut last, mut bumps) = (here, 0);
    // The square itself has workbenches on it, so the way ends in front of it.
    for i in 1..=steps - 8 {
        let at = |v: i32| (v as f32 * (1.0 - i as f32 / steps as f32)).round() as i32;
        let (x, z) = (at(from.0), at(from.1));
        let h = height(x, z);
        if h <= SEA_LEVEL || (h - last).abs() > 1 || !far(x, z, 5) {
            return None;
        }
        bumps += (h - last).abs();
        last = h;
    }
    Some(bumps)
}
