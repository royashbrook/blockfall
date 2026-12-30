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

fn folder(d: &str) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut v: Vec<_> = std::fs::read_dir(d)
        .unwrap()
        .flatten()
        .map(|e| (e.path(), std::fs::read(e.path()).unwrap()))
        .collect();
    v.sort();
    v
}

/// world.meta is empty, as a power cut or a full disk left it before saves were whole.
/// Even an app that plays on after the failed load and saves on quit changes nothing.
#[test]
fn opening_a_damaged_world_does_not_wipe_what_is_left() {
    let d = dir("damaged");
    unsafe {
        let (e, _k) = engine(&d);
        assert_eq!(bf_world_new(e, 987654321), bf_result::BF_OK);
        assert_eq!(bf_world_save(e), bf_result::BF_OK);
        bf_engine_destroy(e);
    }
    std::fs::write(format!("{d}/world.meta"), b"").unwrap();
    let before = folder(&d);
    let (r, f, why);
    unsafe {
        let (e, _k) = engine(&d);
        r = bf_world_load(e);
        why = std::ffi::CStr::from_ptr(bf_last_error(e)).to_str().unwrap().to_string();
        let a = allocator();
        bf_set_gpu_allocator(e, &a);
        let mut fr: bf_render_frame = std::mem::zeroed();
        for _ in 0..30 {
            bf_frame_begin(e, &idle(), 0.016);
            bf_frame_acquire_render(e, &mut fr);
            bf_frame_end(e);
        }
        f = bf_world_save(e);
        bf_engine_destroy(e);
    }
    let after = folder(&d);
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(r, bf_result::BF_ERR_CORRUPT_SAVE);
    assert!(why.contains("world.meta"), "the error names the file: {why}");
    assert_eq!(f, bf_result::BF_ERR_NOT_READY);
    assert!(before == after, "the files were changed after the load failed");
}

/// Cut any file short, or lose one that every save has, and loading says which.
#[test]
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
    for (p, good) in folder(&d) {
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        let mut check = |what: &str| match new_world(&c, &x).try_load(&d) {
            Err(e) if e.to_string().contains(&name) => {}
            other => silent.push(format!("{name} {what}: {other:?}")),
        };
        for keep in [0, 3, good.len() / 2] {
            std::fs::write(&p, &good[..keep]).unwrap();
            check(&format!("cut to {keep} of {} bytes", good.len()));
        }
        if name == "world.meta" || name == "player.dat" {
            std::fs::remove_file(&p).unwrap();
            check("missing");
        }
        std::fs::write(&p, &good).unwrap();
    }
    let mut back = new_world(&c, &x);
    let ok = back.load(&d);
    let _ = std::fs::remove_dir_all(&d);
    assert!(silent.is_empty(), "these were not reported: {silent:#?}");
    assert!(ok, "control: the whole save loads");
    assert_eq!(back.debug_block_at(bx, by, bz), world::BRICK);
    assert_eq!(back.debug_item_count(gem), 40);
}

/// Kill the game while it is saving, many times. The world always opens, and everything
/// in it is from the same save. Each save changes two chunks and the backpack together.
#[test]
fn a_game_killed_while_saving_leaves_a_whole_world() {
    let (c, x) = registry();
    let place = |w: &mut World, odd: bool| {
        let gem = w.debug_item_id("crystal_shard");
        w.debug_clear_inventory();
        w.debug_give(gem, if odd { 1 } else { 2 });
        let b = if odd { world::BRICK } else { world::GLOW };
        w.debug_edit(5, 40, 5, b);
        w.debug_edit(500, 40, 5, b);
    };
    if let Ok(d) = std::env::var("BF_KEEP_SAVING") {
        let mut w = new_world(&c, &x);
        assert!(w.load(&d));
        for i in 0.. {
            place(&mut w, i % 2 == 1);
            assert!(w.save(&d));
            if i == 0 {
                println!("saving");
            }
        }
    }
    let d = dir("killed");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    place(&mut w, true);
    assert!(w.save(&d));
    let mut journals = 0;
    for round in 0..12u64 {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_game_killed_while_saving_leaves_a_whole_world", "--nocapture"])
            .env("BF_KEEP_SAVING", &d)
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // Wait until it saves in a loop, then a little longer, different every time.
        let out = std::io::BufReader::new(child.stdout.take().unwrap());
        for line in std::io::BufRead::lines(out) {
            if line.unwrap().contains("saving") {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20 + round * 7));
        child.kill().unwrap();
        child.wait().unwrap();
        journals += i32::from(std::path::Path::new(&format!("{d}/save.journal")).exists());
        let mut back = new_world(&c, &x);
        back.try_load(&d).unwrap();
        let gem = back.debug_item_id("crystal_shard");
        let got = (
            back.debug_block_at(5, 40, 5),
            back.debug_block_at(500, 40, 5),
            back.debug_item_count(gem),
        );
        assert!(
            got == (world::BRICK, world::BRICK, 1) || got == (world::GLOW, world::GLOW, 2),
            "round {round}: a mix of two saves: {got:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&d);
    println!("{journals} of 12 kills landed between two files of a save");
}

/// Nobody quits, nobody saves: after a minute of play the world is on the disk.
#[test]
fn a_minute_of_play_is_saved_without_quitting() {
    extern "C" fn on_event(saves: *mut c_void, ev: *const bf_event) {
        unsafe {
            if (*ev).kind == bf_event_kind::BF_EVT_SAVE_DONE {
                (*(saves as *mut Vec<i32>)).push((*ev).i);
            }
        }
    }
    let d = dir("autosave");
    let mut saves: Vec<i32> = Vec::new();
    let exists = || std::path::Path::new(&format!("{d}/world.meta")).exists();
    unsafe {
        let (e, _k) = engine(&d);
        bf_set_event_callback(e, Some(on_event), &mut saves as *mut _ as *mut c_void);
        assert_eq!(bf_world_new(e, 777), bf_result::BF_OK);
        for _ in 0..590 {
            bf_frame_begin(e, &idle(), 0.1);
        }
        assert!(!exists(), "59 seconds: not yet");
        for _ in 0..200 {
            bf_frame_begin(e, &idle(), 0.0); // paused: no time passes
        }
        assert!(!exists(), "a paused game does not save over and over");
        for _ in 0..20 {
            bf_frame_begin(e, &idle(), 0.1);
        }
        for _ in 0..500 {
            bf_frame_begin(e, &idle(), 0.0);
            if !saves.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let opens = {
            let (c, x) = registry();
            new_world(&c, &x).load(&d)
        };
        bf_engine_destroy(e);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(saves, [0], "one save, and it worked");
        assert!(opens);
    }
}

fn wait_for_autosave(w: &mut World) -> std::io::Result<()> {
    if let Some(done) = w.autosave(60.0) {
        return done;
    }
    loop {
        std::thread::sleep(std::time::Duration::from_millis(1));
        if let Some(done) = w.autosave(0.0) {
            return done;
        }
    }
}

/// Autosaves only write what changed. Nothing may fall between two of them: not a block
/// placed while one is being written, and not the blocks of one that failed.
#[test]
fn autosaves_that_fail_or_overlap_with_building_lose_nothing() {
    let (c, x) = registry();
    let d = dir("autosave-parts");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    w.set_save_dir(&d);
    let read = |spots: &[i32]| {
        let mut back = new_world(&c, &x);
        back.try_load(&d).unwrap();
        spots.iter().map(|&bx| back.debug_block_at(bx, 40, 5)).collect::<Vec<_>>()
    };
    w.debug_edit(5, 40, 5, world::BRICK);
    wait_for_autosave(&mut w).unwrap();
    assert_eq!(read(&[5]), [world::BRICK]);

    // A chunk that did not change is not written again.
    let first = format!("{d}/c_0_2_0.chunk");
    let written = std::fs::metadata(&first).unwrap().modified().unwrap();
    w.debug_edit(100, 40, 5, world::BRICK);
    wait_for_autosave(&mut w).unwrap();
    assert_eq!(std::fs::metadata(&first).unwrap().modified().unwrap(), written);

    // Same chunk, changed again right after the save has taken its copy.
    w.debug_edit(200, 40, 5, world::BRICK);
    let _ = w.autosave(60.0);
    w.debug_edit(201, 40, 5, world::BRICK);
    assert!(w.save(&d));
    assert_eq!(read(&[5, 100, 200, 201]), [world::BRICK; 4]);

    // The disk refuses one autosave. The player hears it, and the next one has it all.
    std::fs::create_dir(format!("{d}/save.journal.tmp")).unwrap();
    w.debug_edit(300, 40, 5, world::BRICK);
    assert!(wait_for_autosave(&mut w).is_err());
    let mut f: bf_render_frame = unsafe { std::mem::zeroed() };
    w.build_frame(&mut f, &mut Vec::new(), &mut Vec::new(), &mut Vec::new(), 0.0);
    let toast = String::from_utf8_lossy(&f.hud.achievement_toast).to_string();
    assert_eq!(read(&[5, 100, 200, 201]), [world::BRICK; 4], "the save before it is intact");
    std::fs::remove_dir(format!("{d}/save.journal.tmp")).unwrap();
    wait_for_autosave(&mut w).unwrap();
    let got = read(&[5, 100, 200, 201, 300]);

    // Someone emptied the folder while the game was open: write everything again.
    std::fs::remove_dir_all(&d).unwrap();
    wait_for_autosave(&mut w).unwrap();
    let again = read(&[5, 100, 200, 201, 300]);
    let _ = std::fs::remove_dir_all(&d);
    assert!(toast.contains("could not be saved"), "{toast}");
    assert_eq!(got, [world::BRICK; 5]);
    assert_eq!(again, [world::BRICK; 5]);
}

/// Worlds from before the map wrapped around hold chunks under negative names. The next
/// save writes them under the new name, and the old file must not win after that.
#[test]
fn a_chunk_saved_under_its_old_name_does_not_undo_a_newer_one() {
    let (c, x) = registry();
    let d = dir("old-name");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    w.debug_edit(32767, 40, 5, world::GLOW);
    assert!(w.save(&d));
    let mut old = std::fs::read(format!("{d}/c_2047_2_0.chunk")).unwrap();
    old[8..12].copy_from_slice(&(-1i32).to_le_bytes());
    std::fs::write(format!("{d}/c_-1_2_0.chunk"), old).unwrap();
    w.debug_edit(32767, 40, 5, world::BRICK);
    assert!(w.save(&d));
    // The files are read in no fixed order, so look more than once.
    let got: Vec<_> = (0..12)
        .map(|_| {
            let mut back = new_world(&c, &x);
            assert!(back.load(&d));
            back.debug_block_at(32767, 40, 5)
        })
        .collect();
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(got, [world::BRICK; 12]);
}

/// The game itself edits places that are not loaded, such as an old fortress it extends
/// while opening a world. The terrain around the edit has to be there.
#[test]
fn an_edit_where_nothing_is_loaded_keeps_the_terrain() {
    let (c, x) = registry();
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    let (px, _, pz, _) = w.get_player();
    let (bx, bz) = (px as i32 + 640, pz as i32);
    let by = worldgen::worldgen_surface_height(bx, bz, 4242) - 1;
    w.debug_edit(bx, by, bz, world::GLOW);
    let mut plain = new_world(&c, &x);
    plain.init_world(4242);
    plain.debug_generate_chunk_at(bx, by, bz);
    let corner = |v: i32| v.div_euclid(16) * 16;
    for i in 0..4096 {
        let p = (corner(bx) + i % 16, corner(by) + i / 16 % 16, corner(bz) + i / 256);
        let want = if p == (bx, by, bz) { world::GLOW } else { plain.debug_block_at(p.0, p.1, p.2) };
        assert_eq!(w.debug_block_at(p.0, p.1, p.2), want, "at {p:?}");
    }
}

/// The fortress of 0.1.0 had lower walls and narrower gates. Opening such a world raises
/// it once, except where the player changed it, and later changes stay too.
#[test]
fn an_old_fortress_is_raised_once_around_what_the_player_changed() {
    const BARS: u16 = 53;
    const LAMP: u16 = 35;
    let (c, x) = registry();
    let d = dir("old-fort");
    let seed = 11u64;
    let (_t, ax, az) = worldgen::worldgen_city_near(0, 0, 4096, seed).expect("city");
    let r = World::debug_fortress_radius();
    let at = |dx: i32, dz: i32, dy: i32| {
        let (wx, wz) = (ax + dx, az + dz);
        (wx, worldgen::worldgen_surface_height(wx, wz, seed) + dy, wz)
    };
    let mut w = new_world(&c, &x);
    w.init_world(seed);
    w.debug_set_city_fortified(ax, az, true);
    let ring: Vec<(i32, i32)> =
        (-r..=r).flat_map(|i| [(i, r), (i, -r), (r, i), (-r, i)]).collect();
    for &(dx, dz) in &ring {
        let along = dx.abs().min(dz.abs());
        for dy in 1..=9 {
            let b = match dy {
                1..=3 if along <= 1 => BARS,
                1..=3 => world::BRICK,
                4 if along > 1 && (dx + dz) % 2 == 0 => world::BRICK,
                5 if along == 2 => LAMP,
                _ => world::AIR,
            };
            let p = at(dx, dz, dy);
            w.debug_edit(p.0, p.1, p.2, b);
        }
    }
    let set = |w: &mut World, dx: i32, dz: i32, dy: i32, b: u16| {
        let p = at(dx, dz, dy);
        w.debug_edit(p.0, p.1, p.2, b);
    };
    // A doorway, a window, a light on the wall.
    let theirs = [(r, 25, 1, world::AIR), (r, 25, 2, world::AIR), (-r, 13, 2, 25), (20, r, 5, world::GLOW)];
    for (dx, dz, dy, b) in theirs {
        set(&mut w, dx, dz, dy, b);
    }
    let read = |w: &World, dx: i32, dz: i32| -> Vec<u16> {
        (1..=9).map(|dy| at(dx, dz, dy)).map(|p| w.debug_block_at(p.0, p.1, p.2)).collect()
    };
    assert!(w.save(&d));
    let mut back = new_world(&c, &x);
    assert!(back.load(&d));
    let b = world::BRICK;
    let wall = read(&back, r, 31);
    let gate = read(&back, 0, r);
    let post = read(&back, 3, r);
    let kept = theirs.map(|(dx, dz, dy, _)| read(&back, dx, dz)[dy as usize - 1]);

    // Now they take the top off a raised wall, so it looks like an old one again.
    set(&mut back, r, 31, 4, world::AIR);
    set(&mut back, r, 31, 5, world::AIR);
    assert!(back.save(&d));
    let mut third = new_world(&c, &x);
    assert!(third.load(&d));
    let lowered = read(&third, r, 31);
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(wall, [b, b, b, b, b, 0, 0, 0, 0]);
    assert_eq!(gate, [BARS, BARS, BARS, BARS, BARS, b, 0, 0, 0]);
    assert_eq!(post, [b, b, b, b, b, b, b, b, LAMP]);
    assert_eq!(kept, theirs.map(|t| t.3), "the player's changes to the old fortress");
    assert_eq!(lowered, [b, b, b, 0, 0, 0, 0, 0, 0], "raised a second time");
}

/// Every gate of a new fortress is closed, which used to pass for an old one: the whole
/// wall was built again on every load.
#[test]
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
    assert_eq!((h1.x, h1.y, h1.z), (h0.x, h0.y, h0.z), "Home moved to where the player quit");
    assert!(!back.debug_player_collides(), "the player is out of the hill");
}
