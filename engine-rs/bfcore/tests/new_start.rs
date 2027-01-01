//! Where a new world begins (#364): at the edge of a small grey village, torches in hand.
mod party;
use bfcore::abi::*;
use bfcore::world::WATER;
use bfcore::worldgen::*;
use party::*;

const COBBLE: u16 = 10;

/// Seeds small and big, like the ones the menu makes.
fn seeds(n: u64) -> impl Iterator<Item = u64> {
    (1..=n).map(|i| if i % 2 == 0 { i } else { i.wrapping_mul(0x9E37_79B9_7F4A_7C15) })
}

fn round(a: i32, b: i32) -> i32 {
    (a - b + 16384).rem_euclid(32768) - 16384
}

fn survival(name: &str, seed: u64) -> Game {
    let g = Game::open(&scratch(name), bf_game_mode::BF_MODE_SURVIVAL, 4);
    assert_eq!(unsafe { bfcore::ffi::bf_world_new(g.e, seed) }, bf_result::BF_OK);
    g
}

/// What is wrong with the start of this world, if anything.
fn problems(seed: u64) -> Vec<String> {
    let g = survival(&format!("start-{seed}"), seed);
    let mut bad = Vec::new();
    let w = g.w();
    let hud = {
        let mut f: bf_render_frame = unsafe { std::mem::zeroed() };
        unsafe {
            bfcore::ffi::bf_frame_acquire_render(g.e, &mut f);
            bfcore::ffi::bf_frame_end(g.e);
        }
        f.hud
    };
    let held = hud.hotbar[hud.selected_slot as usize];
    if (held.item, held.count) != (w.debug_item_id("torch"), 8) {
        bad.push(format!("holds {}x item {}", held.count, held.item));
    }
    let (x, z) = (g.home().0, g.home().2);
    let Some((typ, ax, az)) = worldgen_settlement_near(x, z, 60, seed) else {
        bad.push("no village".into());
        return finish(g, bad);
    };
    if worldgen_is_city(typ) {
        bad.push("a city".into());
    }
    if w.debug_region_sat(ax >> 4, az >> 4) > 0.5 || w.debug_region_sat(x >> 4, z >> 4) > 0.5 {
        bad.push("not grey".into());
    }
    if !matches!(worldgen_biome_at(ax, az, seed), 0 | 1) {
        bad.push("a village in the wrong land".into());
    }
    // The land between here and the village, without waiting for the rest.
    for i in 0..=4 {
        let (px, pz) = (x + round(ax, x) * i / 4, z + round(az, z) * i / 4);
        for (dx, dz) in (-1..=1).flat_map(|dz| (-1..=1).map(move |dx| (dx * 16, dz * 16))) {
            for y in [0, 16, 32, 48] {
                w.debug_generate_chunk_at((px + dx) & 32767, y, (pz + dz) & 32767);
            }
        }
    }
    // No hole to fall into, wherever the player walks in the village.
    for (dx, dz) in (-28..=28).flat_map(|dz| (-28..=28).map(move |dx| (dx, dz))) {
        let (gx, gz) = ((ax + dx) & 32767, (az + dz) & 32767);
        let top = worldgen_surface_height(gx, gz, seed);
        for y in [top - 1, top] {
            w.debug_generate_chunk_at(gx, y, gz);
        }
        if (0..2).all(|d| !w.debug_collide_solid(gx, top - d, gz)) {
            bad.push(format!("a hole {dx} {dz} from the middle"));
            break;
        }
    }
    // Let the player fall on their feet.
    for _ in 0..10 {
        w.update(&unsafe { std::mem::zeroed() }, 0.1);
    }
    let (px, py, pz, yaw) = w.get_player();
    let (bx, bz) = (px.floor() as i32, pz.floor() as i32);
    if w.debug_player_collides() {
        bad.push("in a wall".into());
    }
    if (0..3).any(|d| w.debug_block_at(bx, py as i32 - d, bz) == WATER) {
        bad.push("in water".into());
    }
    let floor = |x: i32, z: i32| worldgen_surface_height(x, z, seed);
    if (py - 1.62 - 1.0 - floor(bx, bz) as f32).abs() > 1.5 {
        bad.push(format!("stands at {py}, the ground is at {}", floor(bx, bz)));
    }
    if (-3..=3).any(|d| (floor(bx + d, bz) - floor(bx, bz)).abs() > 3 || (floor(bx, bz + d) - floor(bx, bz)).abs() > 3) {
        bad.push("a cliff".into());
    }
    let (dx, dz) = (round(ax, bx) as f32, round(az, bz) as f32);
    let off = (dx.atan2(dz) - yaw + 9.42478).rem_euclid(6.28319) - 3.14159;
    if off.abs() > 0.9 {
        bad.push(format!("looks {off:.1} away from the village"));
    }
    // What the eyes see, a fan of rays: something of the village, and nothing in the face.
    let (px, py, pz, yaw) = w.get_player();
    let (mut houses, mut close, mut rays) = (0, 0, 0);
    for (v, h) in (-14..=14).step_by(2).flat_map(|v| (-22..=22).step_by(2).map(move |h| (v, h))) {
        let (a, p) = (yaw + h as f32 * 0.035, -0.25 + v as f32 * 0.035);
        rays += 1;
        for s in 1..300 {
            let s = s as f32 * 0.25;
            let at = |v: f32| v.floor() as i32;
            let (x, y, z) = (at(px + a.sin() * p.cos() * s) & 32767, at(py + p.sin() * s), at(pz + a.cos() * p.cos() * s) & 32767);
            if w.debug_collide_solid(x, y, z) {
                let up = y > worldgen_surface_height(x, z, seed);
                houses += i32::from(up && ![21, 22, 49].contains(&w.debug_block_at(x, y, z)));
                close += i32::from(up && s < 2.5);
                break;
            }
        }
    }
    if houses * 100 < rays {
        bad.push(format!("sees nothing of the village: {houses} of {rays} looks"));
    }
    if close * 4 > rays {
        bad.push("something right in the face".into());
    }
    // The middle of the picture is free for the first steps: no trunk or rock across the village.
    for (a, s) in (-4..=4).flat_map(|h| (4..=14).map(move |s| (yaw + h as f32 * 0.1, s as f32 * 0.25))) {
        let (x, z) = (((px + a.sin() * s).floor() as i32) & 32767, ((pz + a.cos() * s).floor() as i32) & 32767);
        let top = worldgen_surface_height(x, z, seed);
        if (1..=3).any(|up| w.debug_collide_solid(x, top + up, z)) {
            bad.push(format!("something stands {s} blocks ahead"));
            break;
        }
    }
    // Trees, water and a path close by.
    let mut near = [false; 3];
    let mut around: Vec<(i32, i32)> = (-7..=7).flat_map(|z| (-7..=7).map(move |x| (x, z))).collect();
    around.sort_by_key(|(x, z)| x * x + z * z);
    for (cx, cz) in around {
        for y in 0..3 {
            if near == [true; 3] {
                break;
            }
            let (gx, gz) = ((bx >> 4) + cx, (bz >> 4) + cz);
            let Some(bytes) = w.debug_generate(gx.rem_euclid(2048), y, gz.rem_euclid(2048)) else { continue };
            let ch = bfcore::chunk::PaletteChunk::unpack(&bytes).unwrap();
            near[0] |= [21, 22, 49].iter().any(|b| ch.palette().contains(b));
            near[1] |= ch.palette().contains(&WATER);
            near[2] |= cx.abs().max(cz.abs()) <= 2 && ch.palette().contains(&COBBLE);
        }
    }
    for (there, what) in near.into_iter().zip(["trees", "water", "path"]) {
        if !there {
            bad.push(format!("no {what}"));
        }
    }
    // And the way in can be walked, without a jump off anything or a wall to climb.
    let mut input: bf_frame_input = unsafe { std::mem::zeroed() };
    input.move_forward = 1.0;
    for _ in 0..400 {
        let before = w.get_player();
        // Straight to the middle, wherever the player looks at first.
        let to = (round(ax, before.0 as i32) as f32).atan2(round(az, before.2 as i32) as f32);
        input.look_yaw_delta = (to - before.3 + 9.42478).rem_euclid(6.28319) - 3.14159;
        w.update(&input, 0.05);
        let now = w.get_player();
        input.jump = u8::from((now.0 - before.0).hypot(now.2 - before.2) < 0.1);
        if (round(ax, now.0 as i32) as f32).hypot(round(az, now.2 as i32) as f32) < 12.0 {
            break;
        }
    }
    let (px, _, pz, _) = w.get_player();
    let left = (round(ax, px as i32) as f32).hypot(round(az, pz as i32) as f32);
    if left > 14.0 {
        bad.push(format!("got stuck {left:.0} blocks from the middle"));
    }
    finish(g, bad)
}

fn finish(g: Game, bad: Vec<String>) -> Vec<String> {
    let dir = g.dir.clone();
    g.close();
    let _ = std::fs::remove_dir_all(dir);
    bad
}

#[test]
fn every_new_world_begins_well() {
    let worlds = std::env::var("BF_WORLDS").ok().and_then(|n| n.parse().ok()).unwrap_or(300);
    let all: Vec<u64> = seeds(worlds).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let bad = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| while let Some(&seed) = all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                let p = problems(seed);
                if !p.is_empty() {
                    bad.lock().unwrap().push(format!("{seed}: {}", p.join(", ")));
                }
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(bad.is_empty(), "{} of {} worlds:\n{}", bad.len(), all.len(), bad.join("\n"));
}
