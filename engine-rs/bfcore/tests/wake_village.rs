//! The first village of a new world wakes (#364): colour that spreads from each torch, the wave,
//! the villagers, what to do next, and a night that is fair.
mod kid;
mod party;
use bfcore::abi::*;
use bfcore::ffi::*;
use bfcore::worldgen::*;
use kid::*;
use party::*;
use std::os::raw::c_void;
use std::sync::Mutex;

fn idle() -> bf_frame_input {
    unsafe { std::mem::zeroed() }
}

/// A new world with all land around the player there.
fn begin(name: &str, seed: u64) -> (Kid, (i32, i32)) {
    let mut kid = Kid::new_world(name, seed);
    for _ in 0..80 {
        kid.step(&idle());
    }
    let (x, _, z) = kid.game.home();
    let (_, ax, az) = worldgen_settlement_near(x, z, 60, seed).expect("a village");
    (kid, (ax, az))
}

/// Put a torch on the ground there, the way a player does: aim and click.
fn torch(kid: &mut Kid, x: i32, z: i32) {
    assert_eq!(put(kid, x, z), 1, "a torch went down at {x} {z}");
}

/// The same, and how many that took out of the hand.
fn put(kid: &mut Kid, x: i32, z: i32) -> i32 {
    let w = kid.game.w();
    let seed = w.world_seed();
    let y = worldgen_surface_height(x, z, seed);
    let had = kid.torches();
    let (px, py, pz, yaw) = w.get_player();
    w.debug_set_camera(x as f32 + 0.5, y as f32 + 5.0, z as f32 + 0.5, yaw, -1.55);
    kid.step(&idle());
    w.debug_set_camera(x as f32 + 0.5, y as f32 + 5.0, z as f32 + 0.5, yaw, -1.55);
    kid.step(&idle());
    kid.act(bf_action_kind::BF_ACT_PLACE, 0);
    w.debug_set_camera(px, py, pz, yaw, -0.2);
    kid.look();
    had - kid.torches()
}

/// Open spots around the middle of the village, far enough apart.
fn spots(kid: &Kid, village: (i32, i32)) -> Vec<(i32, i32)> {
    let w = kid.game.w();
    let mut out: Vec<(i32, i32)> = Vec::new();
    for r in [10, 14, 18, 22, 26] {
        for i in 0..12 {
            let a = i as f32 * std::f32::consts::TAU / 12.0;
            let (x, z) = (village.0 + (a.cos() * r as f32) as i32, village.1 + (a.sin() * r as f32) as i32);
            let y = worldgen_surface_height(x, z, w.world_seed());
            let open = (1..9).all(|d| !w.debug_collide_solid(x, y + d, z)) && w.debug_collide_solid(x, y, z);
            if open && out.iter().all(|&(ox, oz)| (ox - x).pow(2) + (oz - z).pow(2) > 30) {
                out.push((x, z));
            }
        }
    }
    assert!(out.len() >= 8);
    out
}

fn wake(kid: &mut Kid, village: (i32, i32)) {
    for (x, z) in spots(kid, village).into_iter().take(8) {
        torch(kid, x, z);
        for _ in 0..4 {
            kid.step(&idle());
        }
    }
}

extern "C" fn listen(user: *mut c_void, ev: *const bf_event) {
    let (heard, ev) = unsafe { (&*(user as *const Mutex<Vec<(i32, i32)>>), &*ev) };
    if ev.kind == bf_event_kind::BF_EVT_SFX {
        heard.lock().unwrap().push((ev.i, ev.j));
    }
}

fn listener(kid: &Kid) -> &'static Mutex<Vec<(i32, i32)>> {
    let heard: &'static Mutex<Vec<(i32, i32)>> = Box::leak(Box::default());
    unsafe { bf_set_event_callback(kid.game.e, Some(listen), heard as *const _ as *mut c_void) };
    heard
}

/// How grey the props of the frame are: least and most colourful, up to so far from a place.
fn props(kid: &Kid, at: (i32, i32), blocks: f32) -> (f32, f32) {
    unsafe {
        let mut f: bf_render_frame = std::mem::zeroed();
        bf_frame_acquire_render(kid.game.e, &mut f);
        let all = std::slice::from_raw_parts(f.prop_instances, f.prop_instance_count as usize);
        let near = all.iter().filter(|p| (p.position.x - at.0 as f32).hypot(p.position.z - at.1 as f32) < blocks).map(|p| p.sat);
        let out = near.fold((2.0f32, -1.0f32), |(a, b), s| (a.min(s), b.max(s)));
        bf_frame_end(kid.game.e);
        out
    }
}

#[test]
fn each_torch_brings_back_a_patch_that_spreads() {
    let (mut kid, village) = begin("patch", 24);
    assert!(kid.local_sat < 0.3, "it begins grey: {}", kid.local_sat);
    let w = kid.game.w();
    let (x, z) = spots(&kid, village)[0];
    let heard = listener(&kid);
    torch(&mut kid, x, z);
    kid.step(&idle());
    let colour = |r: i32| w.debug_colour_at((x + r) as f32, z as f32);
    let soon = (colour(1), colour(7), colour(16));
    for _ in 0..8 {
        kid.step(&idle());
    }
    let later = (colour(1), colour(7), colour(16));
    for _ in 0..40 {
        kid.step(&idle());
    }
    let end = (colour(1), colour(7), colour(16));
    assert!(soon.1 < 0.3 && later.0 > 0.9 && later.1 < 0.9 && end.1 > 0.99, "it spreads: {soon:?}, {later:?}, {end:?}");
    assert!(end.2 < 0.3, "and stays a patch: {end:?}");
    assert_eq!(heard.lock().unwrap().iter().filter(|e| e.0 == 22).collect::<Vec<_>>(), [&(22, 1)], "with one note");
    // Whoever stands in it sees the light and the air change too.
    assert!(kid.local_sat < 0.3);
    let y = worldgen_surface_height(x, z, 24) as f32 + 2.7;
    w.debug_set_camera(x as f32 + 1.5, y, z as f32 + 0.5, 0.0, 0.0);
    for _ in 0..40 {
        kid.step(&idle());
    }
    assert!(kid.local_sat > 0.9, "in the patch: {}", kid.local_sat);
    assert_eq!(kid.hud.in_dim, 0);
    kid.close();
}

#[test]
fn the_eighth_torch_sends_a_wave_through_the_village() {
    let (mut kid, village) = begin("wave", 24);
    let w = kid.game.w();
    let heard = listener(&kid);
    // Stand where the village and the trees behind it are in view.
    assert_eq!(w.debug_villager_count(), 0, "nobody is out in a grey village");
    let places = spots(&kid, village);
    for &(x, z) in &places[..7] {
        torch(&mut kid, x, z);
    }
    assert_eq!(w.debug_village_lights(village.0, village.1), 7);
    for _ in 0..40 {
        kid.step(&idle());
    }
    assert!(!w.debug_waking() && w.debug_colour_at((village.0 + 60) as f32, village.1 as f32) < 0.3);
    let last = places[7];
    torch(&mut kid, last.0, last.1);
    assert!(kid.message().contains("awake"), "{}", kid.message());
    let at = |r: i32| w.debug_colour_at((last.0 + r) as f32, last.1 as f32);
    let mut reached = Vec::new();
    let mut seen_half = false;
    for tick in 0..400 {
        kid.step(&idle());
        for r in [20, 40, 80] {
            if at(r) > 0.9 && !reached.iter().any(|&(d, _)| d == r) {
                reached.push((r, tick as f64 * TICK));
            }
        }
        // Trees and flowers change as it passes, not all at once.
        let (least, most) = props(&kid, last, 90.0);
        seen_half |= least < 0.3 && most > 0.95;
    }
    println!("the wave is at {reached:?}");
    assert_eq!(reached.len(), 3);
    assert!(reached[0].1 > 0.5 && reached[0].1 < reached[1].1 && reached[1].1 < reached[2].1 && reached[2].1 < 8.0, "{reached:?}");
    assert!(seen_half, "half of the trees are grey while it passes");
    assert!(props(&kid, last, 90.0).0 > 0.99, "and then every tree has its colour");
    assert!(!w.debug_waking());
    for (dx, dz) in [(0, 0), (8, 0), (-8, 8), (0, -8)] {
        assert_eq!(w.debug_region_sat((village.0 >> 4) + dx, (village.1 >> 4) + dz), 1.0);
    }
    // The villagers came out, to the player.
    assert_eq!(w.debug_villager_count(), 3);
    let heard = heard.lock().unwrap();
    assert_eq!(heard.iter().filter(|e| e.0 == 21).count(), 1, "the music of the village plays once");
    assert_eq!(heard.iter().filter(|e| e.0 == 22).map(|e| e.1).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6, 7]);
    drop(heard);
    kid.close();
}

#[test]
fn glad_villagers_run_to_the_player() {
    let (mut kid, village) = begin("glad", 24);
    wake(&mut kid, village);
    let (mut waves, mut nearest) = (false, 1e9f32);
    for _ in 0..300 {
        kid.step(&idle());
        unsafe {
            let mut f: bf_render_frame = std::mem::zeroed();
            bf_frame_acquire_render(kid.game.e, &mut f);
            let mut roles = bf_entity_role_action_view::default();
            bf_entity_role_actions(kid.game.e, &mut roles);
            let kinds = std::slice::from_raw_parts(f.entities, f.entity_count as usize);
            let roles = std::slice::from_raw_parts(roles.entries, roles.count as usize);
            waves |= kinds.iter().zip(roles).any(|(e, r)| e.kind == 20 && r.action == 7);
            let me = f.camera.position;
            for e in kinds.iter().filter(|e| e.kind == 20) {
                nearest = nearest.min((e.position.x - me.x).hypot(e.position.z - me.z));
            }
            bf_frame_end(kid.game.e);
        }
    }
    assert!(waves, "one of them waves");
    assert!(nearest < 7.0, "someone came: {nearest}");
    kid.close();
}

#[test]
fn colour_is_there_again_after_loading() {
    let (mut kid, village) = begin("load", 24);
    let places = spots(&kid, village);
    for &(x, z) in &places[..3] {
        torch(&mut kid, x, z);
    }
    let reload = |kid: Kid| {
        assert_eq!(kid.game.save(), bf_result::BF_OK);
        let dir = kid.game.dir.clone();
        kid.game.close();
        let g = Game::open(&dir, bf_game_mode::BF_MODE_SURVIVAL, 4);
        assert_eq!(unsafe { bf_world_load(g.e) }, bf_result::BF_OK);
        assert!(g.w().lost().is_empty());
        g
    };
    let quest = kid.quest();
    let g = reload(kid);
    let w = g.w();
    for &(x, z) in &places[..3] {
        assert!(w.debug_colour_at(x as f32 + 0.5, z as f32 + 0.5) > 0.99, "a patch is there at once");
    }
    assert!(w.debug_colour_at(village.0 as f32 + 60.0, village.1 as f32) < 0.3, "the rest is still grey");
    assert_eq!(w.debug_village_lights(village.0, village.1), 3);
    assert_eq!(w.debug_first_village(), Some(village));
    assert_eq!(w.debug_active_quest(), quest.0);
    // Five more. Then the game ends in the middle of the wave.
    for i in 3..8 {
        w.debug_place_torch(places[i].0, worldgen_surface_height(places[i].0, places[i].1, 24) + 1, places[i].1);
    }
    w.update(&idle(), 0.05);
    assert!(w.debug_waking());
    assert_eq!(g.save(), bf_result::BF_OK);
    let dir = g.dir.clone();
    g.close();
    let g = Game::open(&dir, bf_game_mode::BF_MODE_SURVIVAL, 4);
    assert_eq!(unsafe { bf_world_load(g.e) }, bf_result::BF_OK);
    assert_eq!(g.w().debug_region_sat(village.0 >> 4, village.1 >> 4), 1.0, "all of it is there");
    assert!(!g.w().debug_waking());
    g.close();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn there_is_always_one_next_thing_to_do() {
    let (mut kid, village) = begin("next", 24);
    let marker = kid.marker().expect("a marker from the start");
    let near = |t: &bf_quest_target, at: (i32, i32)| (t.position.x - at.0 as f32).hypot(t.position.z - at.1 as f32);
    assert!(near(&marker, village) < 40.0 && marker.distance < 40.0, "a place for the first torch, {} away", marker.distance);
    assert!(kid.quest().1.contains("torch"), "{:?}", kid.quest());
    // It moves on once a torch is there, and never points at one that stands already.
    for n in 1..=8 {
        let m = kid.marker().unwrap();
        let (x, z) = (m.position.x.floor() as i32, m.position.z.floor() as i32);
        torch(&mut kid, x, z);
        for _ in 0..30 {
            kid.step(&idle());
        }
        assert_eq!(kid.game.w().debug_village_lights(village.0, village.1), n);
    }
    // Awake. Now the next grey village, far out of the loaded land.
    let w = kid.game.w();
    for _ in 0..300 {
        kid.step(&idle());
    }
    // First to one small thing after the other, and each torch comes back.
    let trail = w.debug_trail();
    for (n, stop) in trail.iter().enumerate() {
        let m = kid.marker().expect("a marker on the way");
        assert!(near(&m, stop.at) < 1.0 && m.distance < 400.0, "thing {n}: {} away", m.distance);
        w.debug_set_camera(stop.at.0 as f32 + 5.5, stop.ground as f32 + 3.0, stop.at.1 as f32 + 0.5, 0.0, 0.0);
        for _ in 0..60 {
            kid.step(&idle());
        }
        assert_eq!(text(&kid.marker().unwrap().label), "Torch", "beside it");
        assert_eq!(put(&mut kid, stop.at.0, stop.at.1), 0, "the torch comes back");
        for _ in 0..40 {
            kid.step(&idle());
        }
        assert!(w.debug_colour_at(stop.middle.0 as f32, stop.middle.1 as f32) > 0.9, "thing {n} has its colour");
    }
    let next = kid.marker().expect("a marker to the next village");
    let (tx, tz) = (next.position.x as i32, next.position.z as i32);
    let (typ, nx, nz) = worldgen_settlement_near(tx & 32767, tz & 32767, 4, 24).expect("it points at a village");
    assert!(!worldgen_is_city(typ) && (nx, nz) != village && next.distance > 60.0 && next.distance < 1100.0, "{} away", next.distance);
    assert!(kid.torches() == 8, "with eight new torches in hand, not {}", kid.torches());
    assert!(kid.quest().1.contains("village"), "{:?}", kid.quest());
    // There, it is the same again.
    let y = worldgen_surface_height(nx, nz, 24);
    w.debug_set_camera(nx as f32 + 14.5, y as f32 + 12.0, nz as f32 + 0.5, 0.0, 0.0);
    for _ in 0..120 {
        kid.step(&idle());
    }
    assert!(kid.marker().is_some_and(|m| near(&m, (nx, nz)) < 40.0) && kid.quest().1.contains("torch"));
    wake(&mut kid, (nx, nz));
    for _ in 0..200 {
        kid.step(&idle());
    }
    assert_eq!(w.debug_region_sat(nx >> 4, nz >> 4), 1.0);
    assert_eq!(kid.quest().0, 1, "after that the quests go on");
    kid.close();
}

#[test]
fn a_reward_says_what_it_is() {
    let (mut kid, village) = begin("reward", 24);
    wake(&mut kid, village);
    let mut said = Vec::new();
    for _ in 0..300 {
        if said.last() != Some(&kid.message()) {
            said.push(kid.message());
        }
        kid.step(&idle());
    }
    assert!(said.iter().any(|m| m == "You got 8 torches and 4 berry clusters!"), "{said:?}");
    kid.close();
}

#[test]
fn no_night_comes_before_the_village_is_awake() {
    let (mut kid, village) = begin("night", 24);
    let w = kid.game.w();
    // An hour of play, in big steps.
    for _ in 0..36_000 {
        w.update(&idle(), 0.1);
    }
    let phase = w.debug_day_time();
    assert!(phase < 0.5, "the sun is still up: {phase}");
    assert_eq!(w.debug_health(), 20.0);
    wake(&mut kid, village);
    for _ in 0..12_000 {
        w.update(&idle(), 0.1);
    }
    assert!(w.debug_day_time() > 0.55 || w.debug_day_time() < 0.4, "now the day goes on: {}", w.debug_day_time());
    kid.close();
}

/// A whole night standing still, in the village and at the start place, and nothing happens.
#[test]
fn home_and_an_awake_village_are_safe_all_night() {
    let (mut kid, village) = begin("safe", 24);
    wake(&mut kid, village);
    let w = kid.game.w();
    unsafe { bf_set_difficulty(kid.game.e, 2) };
    w.debug_force_quest_done();
    let (hx, _, hz) = kid.game.home();
    for (x, z) in [(hx, hz), (village.0 + 9, village.1 + 9)] {
        let y = worldgen_surface_height(x, z, 24);
        w.debug_set_camera(x as f32 + 0.5, y as f32 + 3.0, z as f32 + 0.5, 0.0, 0.0);
        w.debug_set_day_time(0.55);
        // Some are here already, and some come running.
        for d in [8.0, 30.0, 70.0] {
            w.debug_spawn_hostile_at(x as f32 + d, y as f32 + 3.0, z as f32);
        }
        let (mut hurt, mut inside) = (false, 0);
        for tick in 0..6_000 {
            w.update(&idle(), 0.1);
            hurt |= w.debug_health() < 20.0;
            if tick > 20 {
                inside += (0..w.debug_creature_count())
                    .filter(|&i| w.debug_hostile_at(i).is_some_and(|(x, z)| w.debug_is_safe(x as i32, z as i32)))
                    .count();
            }
        }
        assert!(!hurt && inside == 0, "hurt: {hurt}, hostile ones inside: {inside}");
    }
    kid.close();
}

#[test]
fn no_boss_wanders_near_home() {
    for seed in [3, 24, 77] {
        let (kid, _) = begin(&format!("boss-{seed}"), seed);
        let w = kid.game.w();
        for _ in 0..3_000 {
            w.update(&idle(), 0.1);
            assert_eq!(w.debug_boss_count(), 0);
        }
        kid.close();
    }
}
