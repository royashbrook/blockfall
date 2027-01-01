//! The way to the next village (#364): something small to wake every hundred steps or so.
mod kid;
mod party;
use bfcore::abi::*;
use bfcore::world::{BRICK, WATER};
use bfcore::worldgen::*;
use kid::*;
use party::*;

fn signed(a: i32, b: i32) -> f32 { ((a - b + 16384).rem_euclid(32768) - 16384) as f32 }
fn seeds() -> Vec<u64> {
    let worlds: u64 = std::env::var("BF_WORLDS").ok().and_then(|n| n.parse().ok()).unwrap_or(40);
    (1..=worlds).map(|i| if i % 2 == 0 { i } else { i.wrapping_mul(0x9E37_79B9_7F4A_7C15) }).collect()
}

/// In every world the things stand on level ground in the open, not too far from each other.
#[test]
fn there_is_something_on_the_way_in_every_world() {
    let (mut gaps, mut wide, mut slowest) = (Vec::new(), Vec::new(), 0);
    for seed in seeds() {
        let from = worldgen_start_place(seed).unwrap().village;
        let to = [1000, 2000, 4000].into_iter().find_map(|r| worldgen_village_near(from.0, from.1, r, seed, |at| at == from)).unwrap();
        let t = std::time::Instant::now();
        let trail = worldgen_trail(from, to, seed);
        slowest = slowest.max(t.elapsed().as_millis());
        for stop in &trail {
            let h = |x: i32, z: i32| worldgen_surface_height(x & 32767, z & 32767, seed);
            assert!((-3..=3).all(|d| (h(stop.middle.0 + d, stop.middle.1) - stop.ground).abs() <= 1 && (h(stop.middle.0, stop.middle.1 + d) - stop.ground).abs() <= 1), "seed {seed}: {stop:?}");
            assert!(worldgen_settlement_near(stop.at.0, stop.at.1, 48, seed).is_none(), "seed {seed}: in a village");
        }
        let places: Vec<(i32, i32)> = [from].into_iter().chain(trail.iter().map(|s| s.at)).chain([to]).collect();
        for p in places.windows(2) {
            let gap = signed(p[1].0, p[0].0).hypot(signed(p[1].1, p[0].1));
            gaps.push(gap as i32);
            if gap > 260.0 { wide.push((seed, gap as i32)); }
        }
    }
    gaps.sort();
    println!("{} gaps: smallest {}, middle {}, nine of ten {}, widest {}; {} of more than 260: {wide:?}; the slowest trail took {slowest} ms",
        gaps.len(), gaps[0], gaps[gaps.len() / 2], gaps[gaps.len() * 9 / 10], gaps[gaps.len() - 1], wide.len());
    assert!(gaps[0] >= 50, "two of them are {} blocks apart", gaps[0]);
    assert!((90..=160).contains(&gaps[gaps.len() / 2]) && wide.len() * 12 <= gaps.len(), "{} of {} are too wide", wide.len(), gaps.len());
}

/// A child who dawdles goes all the way: everything it lights stays lit, and it is there with
/// eight torches.
#[test]
fn a_child_gets_to_the_next_village_with_eight_torches() {
    let worlds: Vec<u64> = seeds().into_iter().take(if std::env::var("BF_WORLDS").is_ok() { 1000 } else { 8 }).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let all = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| for _ in 0..4 { s.spawn(|| while let Some(&seed) = worlds.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
        let mut kid = Kid::new_world(&format!("trail-{seed}"), seed);
        kid.dawdles = true;
        let w = kid.game.w();
        let start = |kid: &Kid| kid.quest().0;
        while start(&kid) == 201 && kid.seconds < 900.0 { kid.play(); }
        let trail = w.debug_trail();
        let (began, mut least, mut lit) = (kid.seconds, 99, 0);
        let torch = w.debug_item_id("torch");
        while !kid.quest().1.contains("sparks") && kid.quest().0 == 202 && kid.seconds < began + 1800.0 {
            kid.play();
            if kid.seconds > began + 15.0 { least = least.min(w.debug_item_count(torch) + w.debug_owed(torch)); }
            let now = trail.iter().filter(|s| w.debug_village_lights(s.at.0, s.at.1) > 0).count();
            if now > lit {
                lit = now;
                assert!(kid.message().contains("has its color back! You keep your torch."), "it says so: {}", kid.message());
            }
        }
        for s in trail.iter().filter(|s| w.debug_village_lights(s.at.0, s.at.1) > 0) {
            assert!(w.debug_colour_at(s.at.0 as f32, s.at.1 as f32) > 0.9, "seed {seed}: a patch of colour stays");
        }
        let there = kid.quest().1.contains("sparks");
        all.lock().unwrap().push((if there { (kid.seconds - began) / 60.0 } else { f64::INFINITY }, seed, lit, trail.len(), least));
        kid.close();
    }); });
    let mut all = all.into_inner().unwrap();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    for r in &all { println!("world {}: {:.1} minutes on the way, {} of {} lit, never fewer than {} torches", r.1, r.0, r.2, r.3, r.4); }
    println!("the way: {} worlds, middle {:.1}, slowest {:.1} minutes", all.len(), all[all.len() / 2].0, all[all.len() - 1].0);
    assert!(all.iter().all(|r| r.0.is_finite() && r.4 >= 8), "somebody got lost or lost torches");
    assert!(all.iter().map(|r| r.2).sum::<usize>() * 10 >= all.iter().map(|r| r.3).sum::<usize>() * 8, "most of the things were lit");
}

/// Whoever dies on the way does not have to walk it all again, and does not die there again.
#[test]
fn whoever_dies_on_the_way_starts_again_there() {
    let g = Game::open(&scratch("trail-die"), bf_game_mode::BF_MODE_SURVIVAL, 4);
    assert_eq!(unsafe { bfcore::ffi::bf_world_new(g.e, 24) }, bf_result::BF_OK);
    let w = g.w();
    w.debug_set_sync_streaming(true);
    let idle: bf_frame_input = unsafe { std::mem::zeroed() };
    let v = w.debug_first_village().unwrap();
    let (hx, _, hz) = g.home();
    for n in 0..8 { w.debug_place_torch(v.0 - 20 + n * 6, worldgen_surface_height(v.0, v.1, 24) + 1, v.1 + if n % 2 == 0 { 12 } else { -12 }); }
    for _ in 0..280 { w.update(&idle, 0.05); }
    let die = |x: i32, z: i32| {
        let w = g.w();
        w.debug_set_camera(x as f32 + 0.5, -45.0, z as f32 + 0.5, 0.0, 0.0);
        w.update(&idle, 0.05);
        let (x, _, z, _) = w.get_player();
        (x, z)
    };
    let s = w.debug_trail()[1];
    let near = |p: (f32, f32), x: i32, z: i32| signed(p.0 as i32, x).hypot(signed(p.1 as i32, z)) < 6.0;
    assert!(near(die(s.at.0 + 30, s.at.1), hx, hz), "nothing is awake there yet, so at home");
    w.debug_place_torch(s.at.0, s.ground + 1, s.at.1);
    assert!(near(die(s.at.0 + 30, s.at.1), s.at.0, s.at.1), "beside what was woken");
    for _ in 0..100 { w.update(&idle, 0.05); }
    assert!(!w.debug_player_collides() && near((w.get_player().0, w.get_player().2), s.at.0, s.at.1));
    assert!(w.debug_is_safe(s.at.0 + 10, s.at.1) && !w.debug_is_safe(s.at.0 + 30, s.at.1), "a few steps around it are safe");
    assert!(near(die(hx + 5, hz), hx, hz), "and near home, at home");
    let dir = g.dir.clone();
    g.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// The player has built at the torch where they would start again. They never come back inside a
/// wall or under water: a few steps farther on, and when there is no room at all, at home.
#[test]
fn whoever_built_there_starts_again_where_there_is_room() {
    let idle: bf_frame_input = unsafe { std::mem::zeroed() };
    // What, how far around, from where to where above the ground, and whether that leaves room.
    let cases = [("a low hut", 3, 3, 3, BRICK, true), ("a block of bricks", 4, 1, 8, BRICK, true), ("a pond", 4, -6, 0, WATER, true),
        ("low rooms everywhere", 9, 3, 3, BRICK, false), ("bricks everywhere", 9, 1, 6, BRICK, false), ("a lake", 9, 1, 6, WATER, false), ("a deep lake", 9, -12, 0, WATER, false)];
    for (what, r, low, high, block, room) in cases {
        let g = Game::open(&scratch("trail-hut"), bf_game_mode::BF_MODE_SURVIVAL, 4);
        assert_eq!(unsafe { bfcore::ffi::bf_world_new(g.e, 24) }, bf_result::BF_OK);
        let w = g.w();
        w.debug_set_sync_streaming(true);
        let v = w.debug_first_village().unwrap();
        let (hx, _, hz) = g.home();
        for n in 0..8 { w.debug_place_torch(v.0 - 20 + n * 6, worldgen_surface_height(v.0, v.1, 24) + 1, v.1 + if n % 2 == 0 { 12 } else { -12 }); }
        for _ in 0..280 { w.update(&idle, 0.05); }
        let s = w.debug_trail()[1];
        w.debug_set_camera(s.at.0 as f32 + 0.5, s.ground as f32 + 20.0, s.at.1 as f32 + 0.5, 0.0, 0.0);
        for _ in 0..40 { w.update(&idle, 0.05); }
        w.debug_place_torch(s.at.0, s.ground + 1, s.at.1);
        for (x, z) in (-r..=r).flat_map(|z| (-r..=r).map(move |x| (x, z))) {
            for y in low..=high { if (x, y, z) != (0, 1, 0) { w.debug_edit((s.at.0 + x) & 32767, s.ground + y, (s.at.1 + z) & 32767, block); } }
        }
        w.debug_set_camera(s.at.0 as f32 + 30.0, -45.0, s.at.1 as f32, 0.0, 0.0);
        w.update(&idle, 0.05);
        for wait in [1, 100] {
            for _ in 0..wait { w.update(&idle, 0.05); }
            let (x, y, z, _) = w.get_player();
            let far = |to: (i32, i32)| signed(x as i32, to.0).hypot(signed(z as i32, to.1));
            assert!(!w.debug_player_collides(), "{what}: inside a wall");
            assert!((0..3).all(|d| w.debug_block_at(x as i32, y as i32 - d, z as i32) != WATER), "{what}: in the water");
            assert!(if room { far(s.at) < 10.0 } else { far((hx, hz)) < 10.0 }, "{what}: {} from the torch, {} from home", far(s.at), far((hx, hz)));
        }
        let dir = g.dir.clone();
        g.close();
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Somebody has built at a lamp, a well, a tree or a bridge before it wakes. Not one block of
/// theirs changes, and what is missing stays missing.
#[test]
fn what_somebody_built_there_stays() {
    let g = Game::open(&scratch("trail-built"), bf_game_mode::BF_MODE_SURVIVAL, 4);
    assert_eq!(unsafe { bfcore::ffi::bf_world_new(g.e, 24) }, bf_result::BF_OK);
    let w = g.w();
    w.debug_set_sync_streaming(true);
    for s in w.debug_trail() {
        w.debug_set_camera(s.at.0 as f32 + 0.5, s.ground as f32 + 20.0, s.at.1 as f32 + 0.5, 0.0, 0.0);
        for _ in 0..60 { w.update(&unsafe { std::mem::zeroed() }, 0.05); }
        let blocks = s.blocks(24);
        let here = |at: (i32, i32, i32)| g.w().debug_block_at(at.0, at.1, at.2);
        for (i, (at, _, _)) in blocks.iter().enumerate() {
            match i % 3 { 0 => w.debug_edit(at.0, at.1, at.2, BRICK), 1 => w.debug_edit(at.0, at.1, at.2, 0), _ => {} }
        }
        let was: Vec<u16> = blocks.iter().map(|b| here(b.0)).collect();
        w.debug_place_torch(s.at.0, s.ground + 1, s.at.1);
        assert_eq!(w.debug_village_lights(s.at.0, s.at.1), 1);
        for ((at, awake, asleep), was) in blocks.into_iter().zip(was) {
            assert_eq!(here(at), if was == asleep { awake } else { was }, "{:?}: {at:?} was {was}", s.thing);
        }
    }
    let dir = g.dir.clone();
    g.close();
    let _ = std::fs::remove_dir_all(dir);
}

/// A column where a cave would open, and it does.
fn a_hole(w: &bfcore::world::World, x: i32, z: i32, seed: u64) -> bool {
    let top = worldgen_surface_height(x, z, seed);
    (0..2).all(|d| !w.debug_collide_solid(x, top - d, z))
}

/// The game itself makes land on other threads. That land has no holes either: not in the first
/// village, not on the way, not in the next village. And it is the land one makes alone.
#[test]
fn land_made_by_the_workers_has_no_holes() {
    let mut filled = [0; 3];
    for seed in [24u64, 42, 1001] {
        let mut g = Game::open(&scratch(&format!("trail-work-{seed}")), bf_game_mode::BF_MODE_CREATIVE, 6);
        assert_eq!(unsafe { bfcore::ffi::bf_world_new(g.e, seed) }, bf_result::BF_OK);
        let from = g.w().debug_first_village().unwrap();
        let to = [1000, 2000, 4000].into_iter().find_map(|r| worldgen_village_near(from.0, from.1, r, seed, |at| at == from)).unwrap();
        let trail = g.w().debug_trail();
        let halfway = |a: (i32, i32), b: (i32, i32)| ((a.0 + signed(b.0, a.0) as i32 / 2) & 32767, (a.1 + signed(b.1, a.1) as i32 / 2) & 32767);
        let middles: Vec<(i32, i32)> = [from].into_iter().chain(trail.iter().map(|s| s.middle)).collect();
        let places = [(0, from), (2, to)].into_iter().chain(middles.windows(2).take(4).map(|p| (1, halfway(p[0], p[1]))));
        for (kind, at) in places {
            g.w().debug_set_camera(at.0 as f32 + 0.5, worldgen_surface_height(at.0, at.1, seed) as f32 + 3.0, at.1 as f32 + 0.5, 0.0, 0.0);
            let reach = if kind == 1 { 20 } else { 60 };
            let columns: Vec<(i32, i32)> = (-reach..=reach).flat_map(|z| (-reach..=reach).map(move |x| ((at.0 + x) & 32767, (at.1 + z) & 32767))).collect();
            // Deep below the player, land far away is left out on purpose.
            let there = |g: &Game| -> Vec<(i32, i32)> {
                let there = g.w().debug_resident();
                let here = |x: i32, z: i32| [0, 1].iter().all(|d| there.contains_key(&(x >> 4, (worldgen_surface_height(x, z, seed) - d) >> 4, z >> 4)));
                columns.iter().copied().filter(|&(x, z)| here(x, z)).collect()
            };
            let began = std::time::Instant::now();
            while there(&g).len() * 10 < columns.len() * 9 {
                assert!(began.elapsed().as_secs() < 240, "seed {seed}: the land at {at:?} does not come");
                for _ in 0..30 { g.frame(); std::thread::sleep(std::time::Duration::from_millis(2)); }
            }
            for (x, z) in there(&g).into_iter().filter(|&(x, z)| worldgen_cave_entrance_depth(x, z, seed) > 1) {
                filled[kind] += 1;
                assert!(!a_hole(g.w(), x, z, seed), "seed {seed}: a hole {} {} from {at:?}, kind {kind}", signed(x, at.0), signed(z, at.1));
            }
            let edited = g.w().debug_edited();
            for (cc, bytes) in g.w().debug_resident().into_iter().filter(|(cc, _)| !edited.contains_key(cc)).step_by(7) {
                assert!(g.w().debug_generate(cc.0, cc.1, cc.2) == Some(bytes), "seed {seed}: {cc:?} is another chunk when made alone");
            }
        }
        let dir = g.dir.clone();
        g.close();
        let _ = std::fs::remove_dir_all(dir);
    }
    println!("filled columns in the first village, on the way, in the next one: {filled:?}");
    assert!(filled.iter().all(|&n| n > 0), "there was something to fill everywhere: {filled:?}");
}

/// Where the first village ends and the way begins, no strip is left with open holes: in chunks
/// so near that they don't ask for the way, everything towards the next village is filled.
#[test]
fn no_strip_of_holes_between_the_village_and_the_way() {
    let worlds: Vec<u64> = (1..=200u64).map(|i| i.wrapping_mul(0x9E37_79B9_7F4A_7C15)).collect();
    let (next, looked) = (std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0));
    let bad = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| for _ in 0..4 { s.spawn(|| while let Some(&seed) = worlds.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
        let Some(from) = worldgen_start_place(seed).map(|p| p.village) else { continue };
        let Some(to) = [1000, 2000, 4000].into_iter().find_map(|r| worldgen_village_near(from.0, from.1, r, seed, |at| at == from)) else { continue };
        let (dx, dz) = (signed(to.0, from.0), signed(to.1, from.1));
        let mut game = None;
        for (x, z) in (-68i32..=68).flat_map(|z| (-68i32..=68).map(move |x| (x, z))).filter(|(x, z)| x.abs().max(z.abs()) > 62) {
            let (gx, gz) = ((from.0 + x) & 32767, (from.1 + z) & 32767);
            let chunk = signed((gx & !15) + 8, from.0).hypot(signed((gz & !15) + 8, from.1));
            let ahead = x as f32 * dx + z as f32 * dz > 0.0;
            let beside = (x as f32 * dz - z as f32 * dx).abs() / dx.hypot(dz);
            if chunk >= 60.0 || !ahead || beside > 46.0 || worldgen_cave_entrance_depth(gx, gz, seed) < 2 { continue; }
            let g = game.get_or_insert_with(|| {
                let g = Game::open(&scratch(&format!("trail-strip-{seed}")), bf_game_mode::BF_MODE_SURVIVAL, 4);
                assert_eq!(unsafe { bfcore::ffi::bf_world_new(g.e, seed) }, bf_result::BF_OK);
                g
            });
            let top = worldgen_surface_height(gx, gz, seed);
            for y in [top - 1, top] { g.w().debug_generate_chunk_at(gx, y, gz); }
            looked.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if a_hole(g.w(), gx, gz, seed) { bad.lock().unwrap().push((seed, x, z)); }
        }
        if let Some(g) = game {
            let dir = g.dir.clone();
            g.close();
            let _ = std::fs::remove_dir_all(dir);
        }
    }); });
    let (bad, looked) = (bad.into_inner().unwrap(), looked.into_inner());
    println!("{looked} columns with a cave under them at the edge of {} villages", worlds.len());
    assert!(looked > 50 && bad.is_empty(), "{} of {looked} are open: {:?}", bad.len(), &bad[..bad.len().min(9)]);
}

/// Quit and come back: what was woken stays awake. A world from before has no such things.
#[test]
fn what_was_woken_on_the_way_stays_awake() {
    let g = Game::open(&scratch("trail-save"), bf_game_mode::BF_MODE_SURVIVAL, 4);
    assert_eq!(unsafe { bfcore::ffi::bf_world_new(g.e, 24) }, bf_result::BF_OK);
    let trail = g.w().debug_trail();
    assert!(trail.len() >= 2, "{trail:?}");
    let s = trail[0];
    let asleep = |w: &bfcore::world::World| s.blocks(24).iter().filter(|b| w.debug_block_at(b.0 .0, b.0 .1, b.0 .2) == b.2).count();
    g.w().debug_set_camera(s.at.0 as f32 + 0.5, s.ground as f32 + 12.0, s.at.1 as f32 + 0.5, 0.0, 0.0);
    g.w().debug_set_sync_streaming(true);
    for _ in 0..200 { g.w().update(&unsafe { std::mem::zeroed() }, 0.05); }
    assert_eq!(asleep(g.w()), s.blocks(24).len(), "all of it is grey");
    let near = |w: &bfcore::world::World| w.debug_colour_at(s.middle.0 as f32, s.middle.1 as f32);
    assert!(near(g.w()) < 0.1);
    g.w().debug_place_torch(s.at.0, s.ground + 1, s.at.1);
    for _ in 0..100 { g.w().update(&unsafe { std::mem::zeroed() }, 0.05); }
    assert!(near(g.w()) > 0.9);
    assert_eq!(asleep(g.w()), 0, "and none once it is awake");
    assert!(g.w().village_view_nearest().is_none_or(|v| (v.0, v.1) != s.at), "a lamp is no village");
    assert_eq!(g.save(), bf_result::BF_OK);
    let dir = g.dir.clone();
    g.close();
    let mut g = Game::load(&dir);
    assert_eq!(g.w().debug_trail(), trail);
    assert!(near(g.w()) > 0.9 && g.w().debug_village_lights(s.at.0, s.at.1) == 1);
    for _ in 0..200 { g.frame(); std::thread::sleep(std::time::Duration::from_millis(2)); }
    assert!(s.blocks(24).iter().all(|b| g.w().debug_block_at(b.0 .0, b.0 .1, b.0 .2) == b.1), "it is awake after loading, block by block");
    assert!(g.w().debug_villages().iter().all(|v| (v.0, v.1) != trail[1].at), "and the others still sleep");
    g.w().init_world(24);
    assert!(g.w().debug_trail().is_empty(), "nothing new in a world of the old kind");
    g.close();
    let _ = std::fs::remove_dir_all(dir);
}
