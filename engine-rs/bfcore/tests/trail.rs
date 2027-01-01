//! The way to the next village (#364): something small to wake every hundred steps or so.
mod kid;
mod party;
use bfcore::abi::*;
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
