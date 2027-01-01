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

/// Cut any file short, or lose one, and the world still opens with everything that can be
/// read (0.1.0 did, and killing it during a save leaves such files). It says what did not
/// come back. The first save keeps a copy of the damaged file, and after it all is well.
#[test]
fn a_world_with_a_damaged_file_opens_with_the_rest_and_keeps_a_copy() {
    let (c, x) = registry();
    let d = dir("half");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    let (px, py, pz, _) = w.get_player();
    let (bx, by, bz) = (px as i32 + 2, py as i32, pz as i32 + 2);
    w.debug_edit(bx, by, bz, world::BRICK);
    w.debug_edit(bx, 60, bz, world::GLOW); // another chunk
    w.debug_edit(bx, by + 1, bz, world::CHEST);
    w.debug_chest_slot(bx, by + 1, bz, 0);
    w.debug_edit(bx, by + 2, bz, world::CHEST);
    w.debug_chest_slot(bx, by + 2, bz, 0);
    w.debug_place_totem(bx, 61, bz);
    w.debug_set_village_tier(500, 500, 2);
    let gem = w.debug_item_id("crystal_shard");
    w.debug_give(gem, 40);
    assert!(w.save(&d));
    let good = folder(&d);
    let house = format!("c_{}_{}_{}.chunk", bx.div_euclid(16), by.div_euclid(16), bz.div_euclid(16));
    let open = || {
        let mut back = new_world(&c, &x);
        back.try_load(&d).map(|_| back)
    };
    let holds = |w: &World| {
        [
            ("the house", w.debug_block_at(bx, by, bz) == world::BRICK),
            ("the light", w.debug_block_at(bx, 60, bz) == world::GLOW),
            ("the backpack", w.debug_item_count(gem) == 40),
            ("the totem", w.debug_totem_count() == 1),
            ("the village", w.debug_village_raw_tier(500, 500) == 2),
        ]
    };
    let mut wrong: Vec<String> = Vec::new();
    for (p, whole) in &good {
        let name = p.file_name().unwrap().to_str().unwrap().to_string();
        // The words for the player, and what this file holds of the list above.
        let (words, own) = match name.as_str() {
            "world.meta" => ("colors", ""),
            "player.dat" => ("backpack", "the backpack"),
            "chests.dat" => ("barrels", ""),
            "villages.dat" => ("villages", "the village"),
            "map.dat" => ("map", "the totem"),
            n if *n == house => ("built", "the house"),
            _ => ("built", "the light"),
        };
        for keep in [None, Some(0), Some(3), Some(whole.len() / 2), Some(whole.len() - 1)] {
            let what = format!("{name} cut to {keep:?} of {} bytes", whole.len());
            match keep {
                Some(n) => std::fs::write(p, &whole[..n]).unwrap(),
                // Chunks, chests, villages and maps can be missing from a good save.
                None if name == "player.dat" => std::fs::remove_file(p).unwrap(),
                None => continue,
            }
            if name == "world.meta" && keep < Some(12) {
                match open() {
                    Err(e) if e.to_string().contains(&name) => {}
                    other => wrong.push(format!("{what}: no seed, but {:?}", other.err())),
                }
                std::fs::write(p, whole).unwrap();
                continue;
            }
            let damaged = folder(&d);
            let mut back = match open() {
                Ok(back) => back,
                Err(e) => {
                    wrong.push(format!("{what}: does not open: {e}"));
                    std::fs::write(p, whole).unwrap();
                    continue;
                }
            };
            if folder(&d) != damaged {
                wrong.push(format!("{what}: opening changed the folder"));
            }
            let end = keep == Some(whole.len() - 1);
            let words = match name.as_str() {
                "map.dat" if end => "traders",
                "world.meta" if end => "how this world began",
                _ => words,
            };
            if !back.lost().iter().any(|l| l.contains(words)) || back.lost().len() != 1 {
                wrong.push(format!("{what}: it told the player {:?}", back.lost()));
            }
            for (thing, there) in holds(&back) {
                if !there && thing != own {
                    wrong.push(format!("{what}: {thing} is gone too"));
                }
            }
            if !back.save(&d) {
                wrong.push(format!("{what}: does not save"));
            }
            if let Some(n) = keep {
                let copy = std::fs::read(format!("{d}/{name}.damaged-1")).ok();
                if copy.as_deref() != Some(&whole[..n]) {
                    wrong.push(format!("{what}: no copy was kept"));
                }
            }
            match open() {
                Ok(again) if again.lost().is_empty() => {}
                Ok(again) => wrong.push(format!("{what}: after a save, still {:?}", again.lost())),
                Err(e) => wrong.push(format!("{what}: after a save: {e}")),
            }
            // Start over from the good save.
            std::fs::remove_dir_all(&d).unwrap();
            std::fs::create_dir(&d).unwrap();
            good.iter().for_each(|(p, b)| std::fs::write(p, b).unwrap());
        }
    }
    let whole = open().unwrap();
    let _ = std::fs::remove_dir_all(&d);
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(whole.lost().is_empty(), "control: nothing is lost from a whole save");
    assert_eq!(holds(&whole).map(|h| h.1), [true; 5], "control");
}

/// The part before the cut counts, down to the last whole entry.
#[test]
fn a_file_cut_short_keeps_what_comes_before_the_cut() {
    let (c, x) = registry();
    let d = dir("cut");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    let home = w.get_player();
    let gem = w.debug_item_id("crystal_shard");
    w.debug_clear_inventory();
    w.debug_give(gem, 40);
    for i in 0..3 {
        w.debug_place_totem(home.0 as i32 + i, 60, home.2 as i32);
    }
    w.debug_visit_village(500, 500);
    assert!(w.save(&d));
    let cut = |name: &str, keep: usize| {
        let whole = std::fs::read(format!("{d}/{name}")).unwrap();
        std::fs::write(format!("{d}/{name}"), &whole[..keep]).unwrap();
        let mut back = new_world(&c, &x);
        back.try_load(&d).unwrap();
        std::fs::write(format!("{d}/{name}"), &whole).unwrap();
        back
    };
    // 34 bytes of place and health, then 6 for each slot: the first two slots.
    let bag = cut("player.dat", 34 + 12).debug_item_count(gem);
    // No whole place in the file: the player starts at home, not under the ground.
    let start = cut("player.dat", 9).get_player();
    // An achievement counts even when its number is cut off, as in 0.1.0.
    let player = std::fs::read(format!("{d}/player.dat")).unwrap();
    let quests = player.windows(4).position(|t| t == b"BFQ1").unwrap();
    let steps = u32::from_le_bytes(player[quests + 13..quests + 17].try_into().unwrap()) as usize;
    let first = quests + 17 + steps * 4 + 4;
    let mut done = player.clone();
    done[first] = 1;
    std::fs::write(format!("{d}/player.dat"), &done).unwrap();
    let mut f: bf_render_frame = unsafe { std::mem::zeroed() };
    cut("player.dat", first + 2).build_frame(&mut f, &mut vec![], &mut vec![], &mut vec![], 0.0);
    // Half of the explored land, and two of three totems.
    let seen = new_world_from(&c, &x, &d).map_explored_bits().to_vec();
    let half = seen.iter().position(|&b| b != 0).unwrap() + 40;
    let map = cut("map.dat", 8 + half);
    let two = cut("map.dat", 8 + seen.len() + 8 + 2 * 16 + 5);
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(bag, 40);
    assert_eq!((start.0, start.2), (home.0, home.2));
    assert_eq!(f.hud.achievements_done, 1);
    assert!((0..half).all(|i| map.map_explored_bits()[i] & seen[i] == seen[i]), "explored land");
    assert_eq!((map.debug_totem_count(), two.debug_totem_count()), (0, 2));
}

fn new_world_from<'c>(c: &'c ContentRegistry, x: &'c ContentExtra, d: &str) -> World<'c> {
    let mut w = new_world(c, x);
    w.try_load(d).unwrap();
    w
}

/// A disk that will not read a file is not a damaged file. The world stays shut, and
/// nothing is written, so it is all there when the disk is well again.
#[test]
fn a_file_that_cannot_be_read_is_not_treated_as_damaged() {
    use std::os::unix::fs::PermissionsExt;
    let d = dir("unreadable");
    unsafe {
        let (e, _k) = engine(&d);
        assert_eq!(bf_world_new(e, 987654321), bf_result::BF_OK);
        assert_eq!(bf_world_save(e), bf_result::BF_OK);
        bf_engine_destroy(e);
    }
    let before = folder(&d);
    let mut got = Vec::new();
    for name in ["player.dat", "map.dat", "world.meta"] {
        let set = |mode| {
            let p = std::fs::Permissions::from_mode(mode);
            std::fs::set_permissions(format!("{d}/{name}"), p).unwrap()
        };
        set(0o000);
        unsafe {
            let (e, _k) = engine(&d);
            let r = bf_world_load(e);
            let why = std::ffi::CStr::from_ptr(bf_last_error(e)).to_str().unwrap().to_string();
            got.push((r, why.contains(name), bf_world_save(e)));
            bf_engine_destroy(e);
        }
        set(0o644);
    }
    let after = folder(&d);
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(got, [(bf_result::BF_ERR_IO, true, bf_result::BF_ERR_NOT_READY); 3]);
    assert!(before == after, "a file was written");
}

/// Copies never replace each other, also when the save after them fails and is tried again.
#[test]
fn a_second_damaged_file_does_not_replace_the_first_copy() {
    let (c, x) = registry();
    let d = dir("copies");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    assert!(w.save(&d));
    let file = |n: &str| format!("{d}/{n}");
    for text in ["first", "second"] {
        std::fs::write(file("chests.dat"), text).unwrap();
        let mut back = new_world_from(&c, &x, &d);
        std::fs::create_dir(file("save.journal.tmp")).unwrap();
        for _ in 0..3 {
            assert!(!back.save(&d), "control: the save fails");
            assert_eq!(std::fs::read(file("chests.dat")).unwrap(), text.as_bytes());
        }
        std::fs::remove_dir(file("save.journal.tmp")).unwrap();
        assert!(back.save(&d) && back.save(&d));
    }
    let copies = [1, 2, 3].map(|n| std::fs::read_to_string(file(&format!("chests.dat.damaged-{n}"))).ok());
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(copies, [Some("first".into()), Some("second".into()), None]);
}

/// Damage is dealt with once. The save after that neither takes away what was built in the
/// damaged place since, nor puts a copy back that a grown-up has cleared away.
#[test]
fn a_damaged_chunk_is_forgotten_after_a_good_save() {
    let (c, x) = registry();
    let by_hand = |w: &mut World, d: &str| w.try_save(d);
    let by_itself = |w: &mut World, _: &str| wait_for_autosave(w);
    let ways: [(&str, &dyn Fn(&mut World, &str) -> std::io::Result<()>); 2] =
        [("save", &by_hand), ("autosave", &by_itself)];
    let mut got = Vec::new();
    for (name, save) in ways {
        let d = dir(&format!("forgotten-{name}"));
        let mut w = new_world(&c, &x);
        w.init_world(4242);
        w.debug_edit(5, 40, 5, world::GLOW);
        assert!(w.save(&d));
        std::fs::write(format!("{d}/c_0_2_0.chunk"), b"BF").unwrap();
        let mut back = new_world_from(&c, &x, &d);
        back.set_save_dir(&d);
        back.debug_edit(6, 40, 5, world::BRICK);
        save(&mut back, &d).unwrap();
        let copy = format!("{d}/c_0_2_0.chunk.damaged-1");
        std::fs::remove_file(&copy).unwrap();
        save(&mut back, &d).unwrap();
        let built = new_world_from(&c, &x, &d).debug_block_at(6, 40, 5);
        got.push((name, built, std::path::Path::new(&copy).exists()));
        let _ = std::fs::remove_dir_all(&d);
    }
    assert_eq!(got, [("save", world::BRICK, false), ("autosave", world::BRICK, false)]);
}

/// What the apps show: nothing for a whole world, one line for each thing that got lost.
#[test]
fn the_app_can_ask_what_was_lost() {
    let d = dir("lost");
    let ask = |e| unsafe { std::ffi::CStr::from_ptr(bf_world_lost(e)).to_str().unwrap().to_string() };
    unsafe {
        let (e, _k) = engine(&d);
        assert_eq!(bf_world_new(e, 7), bf_result::BF_OK);
        assert_eq!(ask(e), "");
        assert_eq!(bf_world_save(e), bf_result::BF_OK);
        bf_engine_destroy(e);
    }
    for name in ["map.dat", "player.dat"] {
        std::fs::write(format!("{d}/{name}"), b"").unwrap();
    }
    let (first, second);
    unsafe {
        let (e, _k) = engine(&d);
        assert_eq!(bf_world_load(e), bf_result::BF_OK);
        first = ask(e);
        assert_eq!(bf_world_save(e), bf_result::BF_OK);
        bf_engine_destroy(e);
        let (e, _k) = engine(&d);
        assert_eq!(bf_world_load(e), bf_result::BF_OK);
        second = ask(e);
        bf_engine_destroy(e);
    }
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(first, "your backpack, your quests and where you were\nyour map");
    assert_eq!(second, "");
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

/// Two copies of the game on one world would mix their saves. The second one is told so and
/// writes nothing. When the first is gone, even killed, the world opens again.
#[test]
fn a_world_that_is_open_in_another_copy_of_the_game_does_not_open_twice() {
    if let Ok(d) = std::env::var("BF_KEEP_OPEN") {
        let (e, _k) = engine(&d);
        assert_eq!(unsafe { bf_world_load(e) }, bf_result::BF_OK);
        println!("open");
        std::thread::sleep(std::time::Duration::from_secs(120)); // the test kills it before
        return;
    }
    let d = dir("twice");
    let play = |e, seconds: i32| unsafe {
        for _ in 0..seconds * 10 {
            bf_frame_begin(e, &idle(), 0.1);
        }
    };
    unsafe {
        let (e, _k) = engine(&d);
        assert_eq!(bf_world_new(e, 777), bf_result::BF_OK);
        assert_eq!(bf_world_save(e), bf_result::BF_OK);
        let (second, _k) = engine(&d);
        assert_eq!(bf_world_load(second), bf_result::BF_ERR_BUSY, "twice in one process");
        bf_engine_destroy(second);
        bf_engine_destroy(e);
    }
    let mut other = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "a_world_that_is_open_in_another_copy_of_the_game_does_not_open_twice", "--nocapture"])
        .env("BF_KEEP_OPEN", &d)
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let out = std::io::BufReader::new(other.stdout.take().unwrap());
    let is_open = std::io::BufRead::lines(out).any(|line| line.unwrap().contains("open"));
    let before = folder(&d);
    let (load, why, save, new, save_new, after_kill);
    unsafe {
        let (e, _k) = engine(&d);
        load = bf_world_load(e);
        why = std::ffi::CStr::from_ptr(bf_last_error(e)).to_str().unwrap().to_string();
        save = bf_world_save(e);
        play(e, 61);
        // A new world in the same folder is no way around it either.
        new = bf_world_new(e, 5);
        save_new = bf_world_save(e);
        play(e, 61);
        bf_engine_destroy(e);
    }
    let after = folder(&d);
    other.kill().unwrap();
    other.wait().unwrap();
    unsafe {
        let (e, _k) = engine(&d);
        after_kill = (bf_world_load(e), bf_world_save(e));
        bf_engine_destroy(e);
    }
    let _ = std::fs::remove_dir_all(&d);
    assert!(is_open, "control: the other copy has it open");
    assert_eq!((load, save), (bf_result::BF_ERR_BUSY, bf_result::BF_ERR_NOT_READY));
    assert!(why.contains("another copy"), "{why}");
    assert_eq!((new, save_new), (bf_result::BF_OK, bf_result::BF_ERR_BUSY));
    assert!(before == after, "the second copy wrote in the folder");
    assert_eq!(after_kill, (bf_result::BF_OK, bf_result::BF_OK), "after the first was killed");
}

/// iPadOS may end an app that is suspended while it holds a lock, so the iPad lets go of the
/// folder in the background. Whoever saves the world meanwhile is never saved over.
#[test]
fn a_world_let_go_in_the_background_is_only_taken_back_unchanged() {
    use bf_result::*;
    let d = dir("let-go");
    let minute = |e| unsafe { (0..610).for_each(|_| drop(bf_frame_begin(e, &idle(), 0.1))) };
    // Another copy of the game opens the world, and saves it or not.
    let visit = |save: bool| unsafe {
        let (e, _k) = engine(&d);
        let r = bf_world_load(e);
        if r == BF_OK && save {
            assert_eq!(bf_world_save(e), BF_OK);
        }
        bf_engine_destroy(e);
        r
    };
    let start = || unsafe {
        let _ = std::fs::remove_dir_all(&d);
        let (e, k) = engine(&d);
        assert_eq!((bf_world_new(e, 777), bf_world_save(e)), (BF_OK, BF_OK));
        (e, k)
    };
    unsafe {
        let (e, _k) = start();
        assert_eq!(visit(false), BF_ERR_BUSY, "control: held during play");
        bf_world_let_go(e);
        assert_eq!(visit(false), BF_OK, "let go");
        let before = folder(&d);
        minute(e);
        bf_world_let_go(e); // this waits for a save that is being written
        assert!(before == folder(&d), "an autosave in the background");
        // iPadOS can ask for memory back at any time, and the app saves then.
        assert_eq!(bf_world_save(e), BF_OK);
        assert_eq!(visit(false), BF_OK, "let go again after a save in the background");
        assert_eq!(bf_world_take_back(e), BF_OK, "nobody changed it");
        assert_eq!(visit(false), BF_ERR_BUSY, "held again");
        assert_eq!((bf_world_take_back(e), bf_world_save(e)), (BF_OK, BF_OK), "no harm in asking twice");
        bf_engine_destroy(e);

        // Someone saved it and left, or only has it open. Letting go twice hides nothing.
        for still_open in [false, true] {
            let (e, _k) = start();
            bf_world_let_go(e);
            let (other, _k) = engine(&d);
            assert_eq!(bf_world_load(other), BF_OK);
            if !still_open {
                assert_eq!(bf_world_save(other), BF_OK);
                bf_engine_destroy(other);
            }
            let theirs = folder(&d);
            minute(e);
            bf_world_let_go(e);
            let in_background = bf_world_save(e);
            let back = bf_world_take_back(e);
            let after = bf_world_save(e);
            minute(e);
            bf_world_let_go(e);
            minute(e);
            let untouched = theirs == folder(&d);
            if still_open {
                bf_engine_destroy(other);
                assert_eq!(bf_world_take_back(e), BF_ERR_BUSY, "not later either");
            }
            bf_engine_destroy(e);
            assert_eq!((in_background, back, after), (BF_ERR_BUSY, BF_ERR_BUSY, BF_ERR_NOT_READY), "still open: {still_open}");
            assert!(untouched, "saved over, still open: {still_open}");
        }
    }
    let _ = std::fs::remove_dir_all(&d);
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
    let start = std::time::Instant::now();
    while start.elapsed().as_secs() < 30 {
        std::thread::sleep(std::time::Duration::from_millis(1));
        if let Some(done) = w.autosave(0.0) {
            return done;
        }
    }
    panic!("the autosave did not finish in 30 seconds");
}

/// A village that grows builds its shops around what the player built there. The chunk is
/// on the disk already, without them, so the next save has to write it again. On loading
/// nothing is added to a chunk the player changed.
#[test]
fn shops_a_village_grew_beside_a_players_block_are_saved() {
    let (c, x) = registry();
    let d = dir("growth");
    let mut w = new_world(&c, &x);
    w.init_world(4242);
    // A plain village: a city has its shops from the start.
    let (ax, az) = (0..64)
        .filter_map(|i| worldgen::worldgen_settlement_near(i % 8 * 2000, i / 8 * 2000, 1000, 4242))
        .find(|&(typ, ..)| !worldgen::worldgen_is_city(typ))
        .map(|(_, ax, az)| (ax, az))
        .unwrap();
    // Where its first shop comes, with a block of the player's in every chunk it reaches.
    let ground = worldgen::worldgen_surface_height(ax - 4, az + 4, 4242);
    let blocks = |w: &World| -> Vec<u16> {
        let corner = |v: i32| v.div_euclid(16) * 16;
        let (cx, cz) = (corner(ax - 4), corner(az + 4));
        (0..16 * 16 * 48)
            .map(|i| w.debug_block_at(cx + i % 16, corner(ground) + i / 256, cz + i / 16 % 16))
            .collect()
    };
    for y in 0..3 {
        w.debug_edit(ax - 4, ground.div_euclid(16) * 16 + y * 16 + 15, az + 4, world::GLOW);
    }
    assert!(w.save(&d));
    let before = blocks(&w);
    w.debug_set_village_tier(ax, az, 2);
    let grown = blocks(&w);
    assert!(before != grown, "control: the village grew here");
    assert!(w.save(&d));
    let back = blocks(&new_world_from(&c, &x, &d));
    let _ = std::fs::remove_dir_all(&d);
    let lost = grown.iter().zip(&back).filter(|(a, b)| a != b).count();
    assert_eq!(lost, 0, "blocks of the shops that were not saved");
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
