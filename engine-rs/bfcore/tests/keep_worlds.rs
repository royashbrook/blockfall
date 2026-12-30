//! What a player built stays built: walking away, saving, loading, and save files that
//! were damaged or cut short (#358).

use bfcore::abi::*;
use bfcore::content::{ContentExtra, ContentRegistry};
use bfcore::ffi::*;
use bfcore::world::{self, World};
use bfcore::worldgen::{self, TerrainGen};

use std::ffi::CString;
use std::os::raw::c_void;

const CONTENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content");

extern "C" fn alloc_fn(_user: *mut c_void, bytes: u32) -> bf_gpu_buffer {
    // u64-aligned block with its length in front, so free_fn can release it.
    let words = (bytes as usize).div_ceil(8) + 1;
    let mut v = vec![0u64; words].into_boxed_slice();
    v[0] = words as u64;
    let p = Box::into_raw(v) as *mut u64;
    bf_gpu_buffer { handle: p as u64, contents: unsafe { p.add(1) } as *mut c_void, bytes }
}
extern "C" fn free_fn(_user: *mut c_void, h: bf_handle) {
    if h == 0 {
        return;
    }
    unsafe {
        let p = h as *mut u64;
        drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, *p as usize)));
    }
}
fn allocator() -> bf_gpu_allocator {
    bf_gpu_allocator { user: std::ptr::null_mut(), alloc: Some(alloc_fn), free_: Some(free_fn) }
}

fn registry() -> (ContentRegistry, ContentExtra) {
    let mut c = ContentRegistry::new();
    assert!(c.load(CONTENT));
    let mut x = ContentExtra::new();
    assert!(x.load(CONTENT));
    (c, x)
}

fn new_world<'c>(c: &'c ContentRegistry, x: &'c ContentExtra) -> World<'c> {
    let mut w = World::new(Some(TerrainGen::new()));
    w.set_mode(bf_game_mode::BF_MODE_CREATIVE);
    w.set_content(c);
    w.set_extra(x);
    w.set_allocator(allocator());
    w.set_render_distance(8); // the app's smallest slider value
    w.debug_set_sync_streaming(true);
    w
}

fn idle() -> bf_frame_input {
    unsafe { std::mem::zeroed() }
}

fn frames(w: &mut World, n: usize) {
    let mut f: bf_render_frame = unsafe { std::mem::zeroed() };
    let (mut d, mut s, mut p) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..n {
        w.update(&idle(), 1.0 / 60.0);
        w.build_frame(&mut f, &mut d, &mut s, &mut p, 0.0);
    }
}

fn dir(name: &str) -> String {
    let p = std::env::temp_dir().join(format!("bf-keep-{}-{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    p.to_str().unwrap().to_string()
}

/// A child builds something at home, explores past the render distance, comes home.
#[test]
fn building_is_still_there_after_walking_away_and_back() {
    let (c, x) = registry();
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    frames(&mut w, 60);
    let (px, py, pz, _) = w.get_player();
    let (bx, by, bz) = (px as i32 + 2, py as i32, pz as i32 + 2);
    w.debug_edit(bx, by, bz, world::BRICK);
    let sky = by + 48; // a second build with nothing but air around it
    w.debug_edit(bx, sky, bz, world::BRICK);
    frames(&mut w, 30);
    assert_eq!(w.debug_block_at(bx, by, bz), world::BRICK);

    w.debug_set_camera(px + 600.0, py + 30.0, pz, 0.0, 0.0);
    frames(&mut w, 60);
    w.debug_set_camera(px, py, pz, 0.0, 0.0);
    frames(&mut w, 400);
    assert_eq!(
        w.debug_block_at(bx, by, bz),
        world::BRICK,
        "the block placed at home vanished after a walk"
    );
    // And both are drawn, not just stored, when the player stands beside them.
    for y in [by, sky] {
        w.debug_set_camera(bx as f32, y as f32 + 1.0, bz as f32 - 4.0, 0.0, 0.0);
        let mut f: bf_render_frame = unsafe { std::mem::zeroed() };
        let (mut d, mut s, mut p) = (Vec::new(), Vec::new(), Vec::new());
        w.build_frame(&mut f, &mut d, &mut s, &mut p, 0.0);
        let o = (bx.div_euclid(16) * 16, y.div_euclid(16) * 16, bz.div_euclid(16) * 16);
        assert!(
            d.iter().any(|i| (i.chunk_origin.x, i.chunk_origin.y, i.chunk_origin.z) == o),
            "the block at height {y} is stored but its chunk is not drawn"
        );
    }
}

/// Same trip, but the house had been saved to disk first. Reload afterwards.
#[test]
fn saved_building_survives_a_trip_and_the_next_save() {
    let (c, x) = registry();
    let d = dir("trip");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    frames(&mut w, 60);
    let (px, py, pz, _) = w.get_player();
    let (bx, by, bz) = (px as i32 + 2, py as i32, pz as i32 + 2);
    w.debug_edit(bx, by, bz, world::BRICK);
    frames(&mut w, 30);
    assert!(w.save(&d));
    {
        let mut check = new_world(&c, &x);
        assert!(check.load(&d));
        assert_eq!(check.debug_block_at(bx, by, bz), world::BRICK, "control: first save is good");
    }
    w.debug_set_camera(px + 600.0, py + 30.0, pz, 0.0, 0.0);
    frames(&mut w, 60);
    w.debug_set_camera(px, py, pz, 0.0, 0.0);
    frames(&mut w, 400);
    assert!(w.save(&d));
    let mut back = new_world(&c, &x);
    assert!(back.load(&d));
    let got = back.debug_block_at(bx, by, bz);
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(got, world::BRICK, "the second save overwrote the house on disk with bare terrain");
}

fn engine(d: &str) -> (bf_engine, Vec<CString>) {
    let content = CString::new(CONTENT).unwrap();
    let save = CString::new(d).unwrap();
    let name = CString::new("kid").unwrap();
    let cfg = bf_engine_config {
        abi_version: BF_ABI_VERSION,
        world_seed: 0,
        role: bf_session_role::BF_ROLE_SINGLEPLAYER,
        start_mode: bf_game_mode::BF_MODE_SURVIVAL,
        render_distance_chunks: 8,
        memory_budget_bytes: 0,
        content_dir: content.as_ptr(),
        save_dir: save.as_ptr(),
        player_name: name.as_ptr(),
    };
    let mut err = bf_result::BF_OK;
    let e = unsafe { bf_engine_create(&cfg, &mut err) };
    assert!(!e.is_null());
    (e, vec![content, save, name])
}

fn meta_seed(d: &str) -> Option<u64> {
    let b = std::fs::read(format!("{d}/world.meta")).ok()?;
    Some(u64::from_le_bytes(b.get(4..12)?.try_into().ok()?))
}

/// world.meta is cut to zero bytes (what a power cut or a full disk leaves, because
/// save() truncates it first). The app ignores the load error, then saves on quit.
#[test]
#[ignore = "#358 item 3"]
fn opening_a_damaged_world_does_not_wipe_what_is_left() {
    let d = dir("damaged");
    unsafe {
        let (e, _k) = engine(&d);
        assert_eq!(bf_world_new(e, 987654321), bf_result::BF_OK);
        assert_eq!(bf_world_save(e), bf_result::BF_OK);
        bf_engine_destroy(e);
    }
    let player_before = std::fs::read(format!("{d}/player.dat")).unwrap();
    std::fs::write(format!("{d}/world.meta"), b"").unwrap();
    let (r, f);
    unsafe {
        // Renderer.setupEngine: `_ = bf_world_load(e)`; frames; shutdown: `_ = bf_world_save(e)`.
        let (e, _k) = engine(&d);
        r = bf_world_load(e);
        let a = allocator();
        bf_set_gpu_allocator(e, &a);
        let mut fr: bf_render_frame = std::mem::zeroed();
        for _ in 0..30 {
            bf_frame_begin(e, &idle(), 0.016);
            bf_frame_acquire_render(e, &mut fr);
            bf_frame_end(e);
        }
        println!("chunks drawn after the failed load: {}", fr.draw_count);
        f = bf_world_save(e);
        bf_engine_destroy(e);
    }
    let player_after = std::fs::read(format!("{d}/player.dat")).unwrap();
    let seed = meta_seed(&d);
    let _ = std::fs::remove_dir_all(&d);
    println!("load={r:?} save={f:?} seed_after={seed:?}");
    assert_eq!(r, bf_result::BF_ERR_CORRUPT_SAVE);
    assert_eq!(player_before, player_after, "player.dat was overwritten with a blank player");
    assert_ne!(seed, Some(0), "world.meta was rewritten with seed 0, a different world");
}

/// Half-written files other than world.meta: does load say anything?
#[test]
#[ignore = "#358 item 3"]
fn half_written_files_are_reported_not_silently_reset() {
    let (c, x) = registry();
    let d = dir("half");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    let (px, py, pz, _) = w.get_player();
    let (bx, by, bz) = (px as i32 + 2, py as i32, pz as i32 + 2);
    w.debug_edit(bx, by, bz, world::BRICK);
    let gem = w.debug_item_id("crystal_shard");
    w.debug_give(gem, 40);
    assert!(w.save(&d));
    let mut silent = Vec::new();
    let mut names: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).collect();
    names.sort();
    for p in names {
        let good = std::fs::read(&p).unwrap();
        std::fs::write(&p, b"").unwrap(); // File::create ran, the write never landed
        let mut back = new_world(&c, &x);
        let ok = back.load(&d);
        let lost_block = back.debug_block_at(bx, by, bz) != world::BRICK;
        let lost_gems = back.debug_item_count(gem) != 40;
        if ok && (lost_block || lost_gems) {
            silent.push(format!(
                "{} (block lost: {lost_block}, items lost: {lost_gems})",
                p.file_name().unwrap().to_string_lossy()
            ));
        }
        std::fs::write(&p, &good).unwrap();
    }
    let _ = std::fs::remove_dir_all(&d);
    assert!(silent.is_empty(), "load returned OK but silently lost data for: {silent:#?}");
}

/// #339 fortress: stand in a loaded world whose south gate is closed (the state it is
/// built in). The one-time legacy repair must not fire on it.
#[test]
#[ignore = "#358 item 6"]
fn a_doorway_cut_in_the_fortress_wall_survives_reload() {
    let (c, x) = registry();
    let d = dir("fort");
    let seed = 11u64;
    let (_t, ax, az) = worldgen::worldgen_city_near(0, 0, 4096, seed).expect("city");
    let r = World::debug_fortress_radius();
    let mut w = new_world(&c, &x);
    w.init_world(seed);
    let y0 = worldgen::worldgen_surface_height(ax, az, seed);
    w.debug_set_camera(ax as f32, y0 as f32 + 4.0, az as f32, 0.0, 0.0);
    frames(&mut w, 300);
    let smith = w.debug_spawn_villager_role(ax, az, 6);
    w.debug_clear_inventory();
    let iron = w.debug_item_id("iron_ingot");
    w.debug_give(iron, 64);
    w.debug_set_selected(0);
    assert!(w.debug_try_donation(smith));
    assert!(w.debug_city_fortified(ax, az));
    // Cut a doorway well away from every gate and from the repair's probe column.
    let (dx, dz) = (ax + r, az + 25);
    let s = worldgen::worldgen_surface_height(dx, dz, seed);
    assert_eq!(w.debug_block_at(dx, s + 1, dz), world::BRICK);
    w.debug_edit(dx, s + 1, dz, world::AIR);
    w.debug_edit(dx, s + 2, dz, world::AIR);
    assert!(w.save(&d));
    let mut back = new_world(&c, &x);
    assert!(back.load(&d));
    let got = (back.debug_block_at(dx, s + 1, dz), back.debug_block_at(dx, s + 2, dz));
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(got, (world::AIR, world::AIR), "the wall was rebuilt over the doorway on load");
}

/// Random damage to any save file must never panic (release builds abort on panic).
#[test]
fn fuzzed_save_files_never_panic() {
    let (c, x) = registry();
    let d = dir("fuzz");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    let (px, py, pz, _) = w.get_player();
    w.debug_edit(px as i32 + 2, py as i32, pz as i32 + 2, world::CHEST);
    w.debug_chest_slot(px as i32 + 2, py as i32, pz as i32 + 2, 0);
    assert!(w.save(&d));
    let mut names: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).collect();
    names.sort();
    let mut rng = 0x9E3779B97F4A7C15u64;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    let mut panics = Vec::new();
    for round in 0..60 {
        let p = &names[next() as usize % names.len()];
        let good = std::fs::read(p).unwrap();
        let mut bad = good.clone();
        for _ in 0..(1 + next() % 12) {
            let i = next() as usize % bad.len().min(400);
            bad[i] = if next() % 3 == 0 { 0xFF } else { next() as u8 };
        }
        std::fs::write(p, &bad).unwrap();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut back = new_world(&c, &x);
            back.set_render_distance(4);
            if back.load(&d) {
                frames(&mut back, 3);
            }
        }));
        if r.is_err() {
            panics.push(format!("round {round} {}", p.display()));
        }
        std::fs::write(p, &good).unwrap();
    }
    let _ = std::fs::remove_dir_all(&d);
    assert!(panics.is_empty(), "{panics:#?}");
}

/// Two builds far apart, both safely on disk. Load, play at one, walk to the other.
#[test]
fn a_second_saved_building_is_still_there_when_you_visit_it() {
    let (c, x) = registry();
    let d = dir("two");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    let (px, py, pz, _) = w.get_player();
    let (bx, bz) = (px as i32 + 600, pz as i32);
    let by = worldgen::worldgen_surface_height(bx, bz, 4242) + 2;
    w.debug_generate_chunk_at(bx, by, bz);
    w.debug_edit(bx, by, bz, world::BRICK);
    assert!(w.save(&d));
    let mut back = new_world(&c, &x);
    assert!(back.load(&d));
    assert_eq!(back.debug_block_at(bx, by, bz), world::BRICK, "control: loaded");
    frames(&mut back, 600); // ten seconds at home
    back.debug_set_camera(px + 20.0, py, pz, 0.0, 0.0); // a few steps, one chunk border
    frames(&mut back, 5);
    back.debug_set_camera(bx as f32, by as f32 + 6.0, bz as f32, 0.0, 0.0);
    frames(&mut back, 400);
    let seen = back.debug_block_at(bx, by, bz);
    assert!(back.save(&d));
    let mut third = new_world(&c, &x);
    assert!(third.load(&d));
    let on_disk = third.debug_block_at(bx, by, bz);
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!((seen, on_disk), (world::BRICK, world::BRICK), "(seen when visiting, on disk after saving)");
}

/// The first test again exactly as the app runs it: async streaming, render distance 24.
#[test]
fn building_survives_a_trip_with_the_apps_real_settings() {
    let (c, x) = registry();
    let mut w = new_world(&c, &x);
    w.set_render_distance(24);
    w.debug_set_sync_streaming(false);
    w.init_world(4242);
    let step = |w: &mut World, n: usize| {
        for _ in 0..n {
            frames(w, 1);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    };
    step(&mut w, 200);
    let (px, py, pz, _) = w.get_player();
    let (bx, by, bz) = (px as i32 + 2, py as i32, pz as i32 + 2);
    w.debug_edit(bx, by, bz, world::BRICK);
    step(&mut w, 100);
    // Fly 500 blocks out and back in creative sprint-sized steps.
    for i in (0..=50).chain((0..50).rev()) {
        w.debug_set_camera(px + i as f32 * 10.0, py + 30.0, pz, 0.0, 0.0);
        step(&mut w, 3);
    }
    w.debug_set_camera(px, py, pz, 0.0, 0.0);
    step(&mut w, 400);
    assert_eq!(w.debug_block_at(bx, by, bz), world::BRICK, "500 blocks out and back: the block is gone");
}

/// Saved while flying through a hill in creative (no collision there), then reloaded.
#[test]
#[ignore = "#358 item 7"]
fn loading_inside_a_hill_does_not_move_home() {
    let (c, x) = registry();
    let d = dir("home");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    let h0 = w.map_markers()[0].pos;
    let (fx, fz) = (h0.x + 300, h0.z + 300);
    let s = worldgen::worldgen_surface_height(fx, fz, 4242);
    w.debug_set_camera(fx as f32 + 0.5, s as f32 - 2.0, fz as f32 + 0.5, 0.0, 0.0);
    frames(&mut w, 30);
    assert!(w.save(&d));
    let mut back = new_world(&c, &x);
    assert!(back.load(&d));
    let h1 = back.map_markers()[0].pos;
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!((h1.x, h1.z), (h0.x, h0.z), "Home moved to where the player happened to quit");
}
