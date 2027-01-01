//! What a child must never run into while waking villages (#364): a torch that is gone for
//! nothing, a quest nobody can finish, a night that never comes.
mod kid;
mod party;
use bfcore::abi::*;
use bfcore::ffi::*;
use bfcore::world::World;
use bfcore::worldgen::*;
use kid::text;
use party::*;

const SEED: u64 = 0xBEEF_1234_5678;
/// In these a child who only follows the marker once lost a torch and never got on.
const LOST_A_TORCH: [u64; 3] = [36071, 36638, 11975042831595098017];

fn idle() -> bf_frame_input { unsafe { std::mem::zeroed() } }
fn play(g: &Game, seconds: f32) { for _ in 0..(seconds * 20.0) as i32 { g.w().update(&idle(), 0.05); } }
fn survival(name: &str, seed: u64) -> Game {
    let g = Game::open(&scratch(name), bf_game_mode::BF_MODE_SURVIVAL, 4);
    assert_eq!(unsafe { bf_world_new(g.e, seed) }, bf_result::BF_OK);
    g.w().debug_set_sync_streaming(true);
    play(&g, 4.0);
    g
}
fn end(g: Game) { let d = g.dir.clone(); g.close(); let _ = std::fs::remove_dir_all(d); }
fn village(g: &Game) -> (i32, i32) { g.w().debug_first_village().unwrap() }
fn lights(g: &Game) -> u8 { let v = village(g); g.w().debug_village_lights(v.0, v.1) }
fn torches(g: &Game) -> i32 { g.w().debug_item_count(g.w().debug_item_id("torch")) }
fn hold(g: &Game, name: &str, n: u16) {
    g.w().debug_clear_inventory();
    g.w().debug_give(g.w().debug_item_id(name), n);
    g.w().debug_set_selected(0);
}
/// The n-th torch in the village, without a player's hand.
fn torch(g: &Game, n: i32) {
    let v = village(g);
    let (x, z) = ((v.0 - 20 + n * 6) & 32767, (v.1 + if n % 2 == 0 { 12 } else { -12 }) & 32767);
    g.w().debug_place_torch(x, worldgen_surface_height(x, z, g.w().world_seed()) + 1, z);
}
fn wake(g: &Game) {
    for n in 0..8 { torch(g, n); }
    play(g, 14.0);
}
fn click(g: &Game, kind: bf_action_kind) {
    unsafe { bf_input_action(g.e, &bf_action { kind, arg_i: 0, arg_j: 0, arg_k: 0 }) };
}
/// Take away the torches that a click from here can have put down.
fn clean_up(g: &Game) {
    let w = g.w();
    let (x, y, z, yaw) = w.get_player();
    let pitch = frame(g, |f, _| f.camera.forward.y.asin());
    let torch = w.block_id_by_name("torch");
    let (mx, my, mz, _) = marker(g).unwrap_or((x, y, z, String::new()));
    let ray = (0..130).map(|s| {
        let s = s as f32;
        (x + yaw.sin() * pitch.cos() * s, y + pitch.sin() * s, z + yaw.cos() * pitch.cos() * s)
    });
    for (px, py, pz) in ray.chain([(mx, my, mz)]) {
        for (dx, dy, dz) in (-2..=2).flat_map(|a| (-3..=2).flat_map(move |b| (-2..=2).map(move |c| (a, b, c)))) {
            let at = ((px.floor() as i32 + dx) & 32767, py.floor() as i32 + dy, (pz.floor() as i32 + dz) & 32767);
            if w.debug_block_at(at.0, at.1, at.2) == torch { w.debug_edit(at.0, at.1, at.2, 0); }
        }
    }
}
fn marker(g: &Game) -> Option<(f32, f32, f32, String)> {
    unsafe {
        let mut t: bf_quest_target = std::mem::zeroed();
        (bf_quest_target_get(g.e, &mut t) == 1).then(|| (t.position.x, t.position.y, t.position.z, text(&t.label)))
    }
}
/// What the hint on the screen goes by.
fn step(g: &Game) -> u8 {
    unsafe {
        let mut v: bf_village_view = std::mem::zeroed();
        assert_eq!(bf_village_query(g.e, &mut v), bf_result::BF_OK);
        v.present
    }
}
fn frame<R>(g: &Game, look: impl Fn(&bf_render_frame, &[bf_entity_draw]) -> R) -> R {
    unsafe {
        let mut f: bf_render_frame = std::mem::zeroed();
        bf_frame_acquire_render(g.e, &mut f);
        let r = look(&f, std::slice::from_raw_parts(f.entities, f.entity_count as usize));
        bf_frame_end(g.e);
        r
    }
}
fn reopen(dir: &str) -> Game {
    let g = Game::open(dir, bf_game_mode::BF_MODE_SURVIVAL, 4);
    assert_eq!(unsafe { bf_world_load(g.e) }, bf_result::BF_OK);
    g.w().debug_set_sync_streaming(true);
    play(&g, 1.0);
    g
}
/// A copy of a save with one file changed. None: the file is gone.
fn changed(g: &Game, name: &str, file: &str, now: impl Fn(Vec<u8>) -> Option<Vec<u8>>) -> Game {
    let dir = scratch(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for f in std::fs::read_dir(&g.dir).unwrap().flatten() {
        std::fs::copy(f.path(), format!("{dir}/{}", f.file_name().to_str().unwrap())).unwrap();
    }
    let path = format!("{dir}/{file}");
    match now(std::fs::read(&path).unwrap()) {
        Some(b) => std::fs::write(&path, b).unwrap(),
        None => std::fs::remove_file(&path).unwrap(),
    }
    reopen(&dir)
}

// ---- making a world --------------------------------------------------------------

/// A new world is there as fast as one beside a city was, and nothing in it counts as built.
#[test]
fn a_new_world_is_made_in_no_time() {
    let (mut new, mut old) = (0, 0);
    for seed in [42, 4273135710000567053, 13949687127116303543, 2030, 1022] {
        let g = Game::open(&scratch("fast"), bf_game_mode::BF_MODE_SURVIVAL, 8);
        let ms = |f: &mut dyn FnMut()| { let t = std::time::Instant::now(); f(); t.elapsed().as_millis() };
        new += ms(&mut || { unsafe { bf_world_new(g.e, seed) }; });
        assert_eq!(g.w().debug_edit_count(), 0, "a new world has nothing to save");
        old += ms(&mut || g.w().init_world(seed));
        end(g);
    }
    println!("five new worlds {new} ms, beside a city {old} ms");
    assert!(new < old * 2 + 200, "five new worlds {new} ms, beside a city {old} ms");
}

/// Finding the way to the next village takes up to seconds. Whoever opens a world again waits for
/// none of it: a worker does that, and until then the picture goes on.
#[test]
fn opening_a_world_waits_for_nothing() {
    for seed in [24, SEED] {
        let g = survival("open", seed);
        wake(&g);
        let s = g.w().debug_trail()[0];
        g.w().debug_place_torch(s.at.0, s.ground + 1, s.at.1);
        play(&g, 1.0);
        assert_eq!(g.save(), bf_result::BF_OK);
        let dir = g.dir.clone();
        g.close();
        let mut g = Game::open(&dir, bf_game_mode::BF_MODE_SURVIVAL, 8);
        assert_eq!(unsafe { bf_world_load(g.e) }, bf_result::BF_OK);
        // What the app asks for in every frame: the box of the village, the marker, the picture.
        let t = std::time::Instant::now();
        unsafe { let mut v: bf_village_view = std::mem::zeroed(); bf_village_query(g.e, &mut v); }
        marker(&g);
        assert!(!g.w().debug_way_known(), "seed {seed}: worked out before the first frame, {:?}", t.elapsed());
        g.w().update(&idle(), 0.016);
        println!("seed {seed}: the first frame took {:?}", t.elapsed());
        assert!(!g.w().debug_way_known(), "seed {seed}: worked out in the first frame, {:?}", t.elapsed());
        g.worst = Default::default();
        let began = std::time::Instant::now();
        while !g.w().debug_way_known() {
            assert!(began.elapsed().as_secs() < 120, "seed {seed}: nobody looks for the way");
            g.frame();
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        println!("seed {seed}: a worker knew the way after {:?}, the worst frame until then {:?}", began.elapsed(), g.worst);
        for _ in 0..5 { g.frame(); }
        assert!(matches!(marker(&g).unwrap().3.as_str(), "Lamp" | "Well" | "Tree" | "Bridge" | "Torch"), "then the marker shows the next thing");
        end(g);
    }
}

// ---- torches ----------------------------------------------------------------------

/// From the start in every direction, near and far: a torch counts, or it stays in hand.
#[test]
fn no_torch_is_ever_wasted() {
    let (mut kept, mut said) = (0, String::new());
    for seed in LOST_A_TORCH {
        let g = survival("wasted", seed);
        let v = village(&g);
        let (x, y, z, _) = g.w().get_player();
        for turn in 0..36 {
            for down in [-12, -8, -5, -3, -1, 1] {
                hold(&g, "torch", 1);
                g.w().debug_set_village_lights(v.0, v.1, 0);
                g.w().debug_set_camera(x, y, z, turn as f32 * 0.1745, down as f32 / 57.3);
                g.w().update(&idle(), 0.001);
                click(&g, bf_action_kind::BF_ACT_PLACE);
                let at = format!("seed {seed}, turned {turn}0, {down} up");
                assert_eq!(torches(&g), i32::from(lights(&g) == 0), "{at}: a torch is gone for nothing");
                if torches(&g) == 1 && g.w().debug_ach_toast().contains("sparks") {
                    kept += 1;
                    said = g.w().debug_ach_toast().into();
                }
                if torches(&g) == 0 { clean_up(&g); }
            }
        }
        end(g);
    }
    assert!(kept > 0, "it must say why the torch stays");
    assert_eq!(said, "Not there! Put your torch where the gold sparks fly.");
}

/// The new torches are for the next village, not for the way there. Whoever makes more has
/// them for anything.
#[test]
fn the_torches_for_the_next_village_last() {
    let g = survival("next", SEED);
    let v = village(&g);
    wake(&g);
    let (x, z) = ((v.0 + 90) & 32767, v.1);
    let put = |n: i32| {
        g.w().debug_set_camera(x as f32 + 0.5, worldgen_surface_height(x, z, SEED) as f32 + 4.0, z as f32 + 0.5 + n as f32, 0.0, -1.5);
        g.w().update(&idle(), 0.001);
        click(&g, bf_action_kind::BF_ACT_PLACE);
    };
    hold(&g, "torch", 8);
    put(0);
    assert_eq!(torches(&g), 8, "it says {}", g.w().debug_ach_toast());
    assert!(g.w().debug_ach_toast().contains("Put your torch where") || g.w().debug_ach_toast().contains("for the next village"));
    hold(&g, "torch", 10);
    for n in 0..4 { put(n * 2); }
    assert_eq!(torches(&g), 8, "two were left over");
    end(g);
}

/// Whoever aims at the sparks gets the torch under them, however high they aim.
#[test]
fn aiming_at_the_sparks_is_enough() {
    let (mut hit, mut all) = (0, 0);
    for seed in [24, 36071, 4242, SEED] {
        let g = survival("aim", seed);
        let v = village(&g);
        for away in [0.0, 1.0, 4.0, 7.0, 12.0f32] {
            for up in 0..=4 {
                // From the middle of the village, where no house is in between.
                let (mx, my, mz, _) = marker(&g).unwrap();
                let (sx, sz) = (v.0 as f32, v.1 as f32);
                let len = (sx - mx).hypot(sz - mz);
                let (x, z) = (mx + (sx - mx) / len * away, mz + (sz - mz) / len * away);
                let y = worldgen_surface_height(x.floor() as i32 & 32767, z.floor() as i32 & 32767, seed) as f32 + 2.62;
                let pitch = if away < 0.5 { -1.5 } else { (my + up as f32 + 0.3 - y).atan2(away) };
                hold(&g, "torch", 8);
                g.w().debug_set_village_lights(v.0, v.1, 0);
                g.w().debug_set_camera(x, y, z, (mx - x).atan2(mz - z), pitch);
                g.w().update(&idle(), 0.001);
                let stuck = g.w().debug_player_collides();
                click(&g, bf_action_kind::BF_ACT_INTERACT);
                let counted = lights(&g) == 1;
                assert_eq!(torches(&g), if counted { 7 } else { 8 }, "seed {seed}, {away} away, {up} up");
                assert!(stuck || !g.w().debug_player_collides(), "a torch went into the player");
                all += 1;
                hit += i32::from(counted);
                clean_up(&g); // or the next one finds something there
            }
        }
        end(g);
    }
    assert!(hit * 10 >= all * 9, "{hit} of {all} clicks at the sparks put a torch down");
}

/// It goes where the player points, also when something grows there. A flower does not go on
/// a flower, and is not used up either.
#[test]
fn plants_make_way_for_a_torch() {
    let g = survival("plants", SEED);
    let (px, _, pz, _) = g.w().get_player();
    let (x, z) = (px as i32 + 3, pz as i32);
    let y = worldgen_surface_height(x, z, SEED) + 1;
    let put = |name: &str, on: &str| {
        hold(&g, name, 5);
        g.w().debug_edit(x, y, z, g.w().block_id_by_name(on));
        for d in 1..4 { g.w().debug_edit(x, y + d, z, 0); }
        g.w().debug_set_camera(x as f32 + 0.5, y as f32 + 4.0, z as f32 + 0.5, 0.0, -1.55);
        g.w().update(&idle(), 0.001);
        click(&g, bf_action_kind::BF_ACT_PLACE);
        let left = g.w().debug_item_count(g.w().debug_item_id(name));
        (left, g.w().debug_block_at(x, y, z), g.w().debug_block_at(x, y + 1, z))
    };
    for plant in ["tall_grass_block", "flower_red", "pebble"] {
        assert_eq!(put("torch", plant), (4, g.w().block_id_by_name("torch"), 0), "a torch on {plant}");
    }
    let yellow = g.w().block_id_by_name("flower_yellow");
    assert_eq!(put("flower_red", "flower_yellow"), (5, yellow, 0), "a flower on a flower");
    end(g);
}

/// What a child reads under the crosshair are words, and nothing for the grass they walk on.
#[test]
fn things_have_names_and_grass_has_none() {
    let g = survival("names", SEED);
    let (x, _, z, _) = marker(&g).unwrap();
    let (bx, bz) = (x as i32 & 32767, z as i32 & 32767);
    let y = worldgen_surface_height(bx, bz, SEED) + 1;
    g.w().debug_clear_creatures();
    for (block, name) in [("tall_grass_block", "Tall grass"), ("flower_yellow", "Yellow flower"), ("grass", ""), ("oak_log", "Oak log")] {
        g.w().debug_edit(bx, y, bz, g.w().block_id_by_name(block));
        g.w().debug_set_camera(bx as f32 + 0.5, y as f32 + 4.0, bz as f32 + 0.5, 0.0, -1.55);
        g.w().update(&idle(), 0.001);
        assert_eq!(frame(&g, |f, _| text(&f.hud.look_name)), name);
    }
    end(g);
}

/// A friend who stands between the player and the ground does not swallow the click.
#[test]
fn a_friendly_animal_is_not_in_the_way() {
    let g = survival("friend", SEED);
    let w = g.w();
    // At the first sparks: from there a torch counts in every direction.
    let (x, y, z, _) = marker(&g).unwrap();
    let y = y - 1.0;
    let mut done = 0;
    let look = || frame(&g, |f, _| text(&f.hud.look_name));
    for down in [0.32f32, 0.27, 0.22, 0.17] {
        w.debug_clear_creatures();
        hold(&g, "torch", 8);
        w.debug_set_camera(x, y + 2.62, z, std::f32::consts::FRAC_PI_2, -down);
        w.debug_spawn_named("river_fox"); // five steps ahead
        // The first click makes a friend, the next one puts the torch down.
        w.update(&idle(), 0.001);
        if !look().to_lowercase().contains("fox") { continue; }
        click(&g, bf_action_kind::BF_ACT_INTERACT);
        w.update(&idle(), 0.001);
        if torches(&g) != 8 || !look().to_lowercase().contains("fox") { continue; }
        let v = village(&g);
        w.debug_set_village_lights(v.0, v.1, 0);
        click(&g, bf_action_kind::BF_ACT_INTERACT);
        assert_eq!((torches(&g), lights(&g)), (7, 1), "the friend swallowed the click");
        done += 1;
    }
    assert!(done > 0, "control: a fox in view");
    end(g);
}

// ---- what the screen says ----------------------------------------------------------

/// The hint for a torch is there where a torch goes, and not on the long way.
#[test]
fn the_hint_fits_the_moment() {
    let g = survival("hint", SEED);
    let (mx, my, mz, label) = marker(&g).unwrap();
    assert_eq!(label, "Torch");
    g.w().debug_set_camera(mx + 6.5, my + 2.0, mz + 0.5, 0.0, 0.0);
    play(&g, 0.2);
    assert_eq!(step(&g), 2, "beside the sparks");
    wake(&g);
    assert_eq!(step(&g), 3, "the next village is far away");
    let v = village(&g);
    let (nx, nz) = worldgen_village_near(v.0, v.1, 4000, SEED, |at| at == v).unwrap();
    g.w().debug_set_camera(nx as f32 + 12.5, worldgen_surface_height(nx, nz, SEED) as f32 + 8.0, nz as f32 + 0.5, 0.0, 0.0);
    play(&g, 6.0);
    let (_, ax, az) = worldgen_settlement_near(nx, nz, 160, SEED).unwrap();
    for n in 0..8 {
        assert_eq!(step(&g), 2, "torch {n} in the next one");
        g.w().debug_place_torch(ax - 20 + n * 6, worldgen_surface_height(ax - 20 + n * 6, az + 12, SEED) + 1, az + 12);
        play(&g, 0.1);
        if let Some((x, y, z, _)) = marker(&g) { g.w().debug_set_camera(x + 4.5, y + 3.0, z + 0.5, 0.0, 0.0); }
        play(&g, 0.1);
    }
    play(&g, 14.0);
    assert!(step(&g) < 2, "after that the village itself is on the screen, and other quests");
    end(g);
}

/// They still move when a child has taken its time, and the sun waits all along.
#[test]
fn the_sparks_never_stand_still() {
    let g = survival("sparks", SEED);
    let sparks = || frame(&g, |_, all| all.iter().filter(|e| e.sat < 0.0).map(|e| (e.position.x * 100.0) as i32).collect::<Vec<_>>());
    for minutes in 0..3 {
        let before = sparks();
        play(&g, 0.35);
        assert!(!before.is_empty() && before != sparks(), "after {} minutes", minutes * 10);
        for _ in 0..6_000 { g.w().update(&idle(), 0.1); }
    }
    end(g);
}

/// Villagers say what they need, not what one donates or fortifies.
#[test]
fn the_marker_over_a_villager_is_plain() {
    let source = include_str!("../src/world/quests.rs");
    let bad = ["\"Woodcutter - ", "\"Stone Mason - ", "\"Blacksmith - ", "quest giver"];
    assert!(bad.iter().all(|b| !source.contains(b)));
}

// ---- rewards -----------------------------------------------------------------------

/// There is no room for the reward. It waits, also when the player quits first.
#[test]
fn a_reward_waits_until_there_is_room() {
    let g = survival("room", SEED);
    let w = g.w();
    w.debug_fill_inventory(w.debug_item_id("dirt"), 64);
    wake(&g);
    let t = w.debug_item_id("torch");
    assert_eq!((torches(&g), w.debug_owed(t)), (0, 8), "it waits");
    assert_eq!(g.save(), bf_result::BF_OK);
    let dir = g.dir.clone();
    g.close();
    let g = reopen(&dir);
    assert_eq!((torches(&g), g.w().debug_owed(t)), (0, 8), "after quitting too");
    g.w().debug_clear_inventory();
    play(&g, 0.5);
    assert_eq!((torches(&g), g.w().debug_owed(t)), (8, 0), "and comes once there is room");
    end(g);
}

// ---- what is safe -------------------------------------------------------------------

/// Whoever hides in the village when it wakes is gone at that moment.
#[test]
fn waking_drives_the_monsters_out() {
    let g = survival("out", SEED);
    let (w, v) = (g.w(), village(&g));
    for n in 0..7 { torch(&g, n); }
    let y = worldgen_surface_height(v.0, v.1, SEED) as f32 + 2.0;
    for d in 0..4 { w.debug_spawn_hostile_at(v.0 as f32 + 25.0, y, v.1 as f32 + 25.0 + d as f32); }
    assert!(w.debug_hostile_count() >= 4, "control: some are there");
    torch(&g, 7);
    let left = (0..w.debug_creature_count()).filter_map(|i| w.debug_hostile_at(i))
        .filter(|(x, z)| (x - v.0 as f32).abs().max((z - v.1 as f32).abs()) <= 56.0).count();
    assert_eq!(left, 0, "at once, not some time later");
    end(g);
}

// ---- saves that lost something --------------------------------------------------------

/// However much of the end of world.meta is gone: there is a way on, the night comes when it
/// should, and the player hears of it.
#[test]
fn a_world_that_lost_how_it_began() {
    let g = survival("began", SEED);
    let v = village(&g);
    for awake in [false, true] {
        if awake { wake(&g); } else { for n in 0..3 { torch(&g, n); } }
        play(&g, 1.0);
        assert_eq!(g.save(), bf_result::BF_OK);
        let quest = g.w().debug_active_quest();
        for cut in [1, 4, 8, 11, 12] {
            let b = changed(&g, "began-cut", "world.meta", |b| Some(b[..b.len() - cut].to_vec()));
            let what = format!("awake {awake}, {cut} bytes gone");
            assert_eq!(b.w().debug_first_village(), Some(v), "{what}");
            assert_eq!(b.w().debug_active_quest(), quest, "{what}");
            assert!(b.w().lost().contains(&"how this world began"), "{what}: {:?}", b.w().lost());
            assert!(marker(&b).is_some(), "{what}: a marker");
            if !awake {
                for n in 3..8 { torch(&b, n); }
                play(&b, 14.0);
                assert_eq!(b.w().debug_active_quest(), 202, "{what}: the village can be woken");
            }
            end(b);
        }
        // An older game has saved it. Nothing is broken then, and there is a way on.
        let older = |b: Vec<u8>, tag: &[u8; 4]| b[..b.windows(4).rposition(|w| w == tag).unwrap_or(b.len())].to_vec();
        let b = changed(&g, "began-old", "world.meta", |b| Some(older(b, b"BFGV")));
        assert_eq!(b.save(), bf_result::BF_OK);
        end(b);
        let dir = scratch("began-older");
        let b = changed(&g, "began-older", "villages.dat", |b| Some(older(b, b"BFTO")));
        b.close();
        let meta = format!("{dir}/world.meta");
        std::fs::write(&meta, older(std::fs::read(format!("{}/world.meta", g.dir)).unwrap(), b"BFGV")).unwrap();
        std::fs::write(format!("{dir}/villages.dat"), older(std::fs::read(format!("{}/villages.dat", g.dir)).unwrap(), b"BFTO")).unwrap();
        let _ = std::fs::remove_file(format!("{dir}/save.journal"));
        let b = reopen(&dir);
        assert!(b.w().lost().is_empty(), "an older game breaks nothing: {:?}", b.w().lost());
        assert_eq!((b.w().debug_first_village(), b.w().debug_active_quest()), (Some(v), quest));
        end(b);
    }
    end(g);
}

/// villages.dat is gone, or cut short, after the first village woke: it is awake still.
#[test]
fn an_awake_village_stays_awake() {
    let g = survival("stays", SEED);
    wake(&g);
    assert_eq!(g.save(), bf_result::BF_OK);
    for (name, cut) in [("gone", None), ("empty", Some(0)), ("cut", Some(9))] {
        let b = changed(&g, "stays-cut", "villages.dat", |b| cut.map(|n| b[..n].to_vec()));
        assert_eq!(lights(&b), 8, "{name}");
        assert!(b.w().lost().contains(&"what you did for the villages"), "{name}: {:?}", b.w().lost());
        b.w().debug_set_day_time(0.39);
        for _ in 0..3_000 { b.w().update(&idle(), 0.1); }
        let phase = b.w().debug_day_time();
        assert!(!(0.38..=0.41).contains(&phase), "{name}: the sun stands still at {phase}");
        end(b);
    }
    end(g);
}

/// Is the floor under these feet a roof? Then it is high above the land, with a room or nothing
/// under it. Whoever hops or steps over something is not on one.
fn on_a_roof(w: &World, p: bf_vec3, seed: u64) -> bool {
    let (x, z) = (p.x.floor() as i32 & 32767, p.z.floor() as i32 & 32767);
    let land = worldgen_surface_height(x, z, seed);
    let feet = (land..=(p.y + 0.01).floor() as i32).rev().find(|&y| w.debug_collide_solid(x, y - 1, z)).unwrap_or(land);
    feet > land + 2 && (land + 1..feet - 1).any(|y| !w.debug_collide_solid(x, y, z))
}

/// The villagers come out of their doors onto the ground, and nobody is on a roof then or later.
#[test]
fn nobody_comes_out_on_a_roof() {
    let worlds: u64 = std::env::var("BF_WORLDS").ok().and_then(|n| n.parse().ok()).unwrap_or(24);
    let next = std::sync::atomic::AtomicU64::new(1);
    let all = std::sync::Mutex::new((0, 0, 0, Vec::new(), Vec::new()));
    std::thread::scope(|s| for _ in 0..4 { s.spawn(|| loop {
        let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if i > worlds { break; }
        let seed = if i % 3 == 0 { 5000 + i * 11 } else { i.wrapping_mul(0x9E37_79B9_7F4A_7C15) };
        let g = survival(&format!("roof-{i}"), seed);
        let v = village(&g);
        for n in 0..8 { torch(&g, n); }
        let look = |later: bool| frame(&g, |_, e| {
            let mut bad = Vec::new();
            let mut high = 0;
            for p in e.iter().filter(|e| e.kind == 20).map(|e| e.position) {
                let (x, z) = (p.x.floor() as i32 & 32767, p.z.floor() as i32 & 32767);
                let up = p.y - worldgen_surface_height(x, z, seed) as f32 - 1.0;
                high += i32::from(up > 1.6);
                let roof = on_a_roof(g.w(), p, seed);
                if roof || (!later && up > 1.6) { bad.push((seed, x - v.0, (up * 10.0) as i32, z - v.1, g.w().debug_block_at(x, p.y as i32 - 1, z))); }
            }
            (bad, high)
        });
        let at_once = look(false);
        let people = g.w().debug_villager_count();
        play(&g, 25.0);
        let mut later = look(true);
        // And whoever is there after opening the world again.
        assert_eq!(g.save(), bf_result::BF_OK);
        let dir = g.dir.clone();
        g.close();
        let g = reopen(&dir);
        play(&g, 6.0);
        let people = people.min(g.w().debug_villager_count());
        later.0.extend(frame(&g, |_, e| e.iter().filter(|e| e.kind == 20).map(|e| e.position).filter_map(|p| {
            on_a_roof(g.w(), p, seed).then_some((seed, p.x as i32 - v.0, (p.y * 10.0) as i32, p.z as i32 - v.1, 0))
        }).collect::<Vec<_>>()));
        let mut all = all.lock().unwrap();
        all.0 += people;
        all.1 += i32::from(people == 0);
        all.2 += later.1;
        all.3.extend(at_once.0);
        all.4.extend(later.0);
        end(g);
    }); });
    let (people, nobody, high, at_once, later) = all.into_inner().unwrap();
    println!("{people} villagers in {worlds} worlds; on a roof at once {at_once:?}, after 25 seconds {later:?}; {high} then stand higher than the land, like in a house on a slope");
    assert!(nobody == 0 && at_once.is_empty() && later.is_empty(), "{nobody} empty villages, {} on a roof at once, {} later", at_once.len(), later.len());
}

// ---- worlds from before -----------------------------------------------------------------

/// The grey of old worlds is the light one they always had, and home has its colour, also
/// when the file with the colours is from a world that never had it.
#[test]
fn old_worlds_look_as_they_did() {
    let g = survival("look", SEED);
    g.w().init_world(SEED);
    let home = g.w().map_markers()[0].pos;
    let far = ((home.x + 4000) & 32767, home.z);
    assert_eq!(g.w().debug_region_sat(far.0 >> 4, far.1 >> 4), 0.18, "the grey of an old world");
    play(&g, 0.5);
    g.w().debug_clear_region_saturation();
    assert_eq!(g.save(), bf_result::BF_OK);
    let b = changed(&g, "look-home", "world.meta", |b| Some(b[..b.windows(4).rposition(|w| w == b"BFTM").unwrap()].to_vec()));
    assert_eq!(b.w().debug_first_village(), None);
    assert_eq!(b.w().debug_region_sat(home.x >> 4, home.z >> 4), 1.0, "home has its colour");
    end(b);
    end(g);
    let g = survival("look-new", SEED);
    let v = village(&g);
    assert!(g.w().debug_region_sat(v.0 >> 4, v.1 >> 4) < 0.1, "a new one begins really grey");
    end(g);
}
