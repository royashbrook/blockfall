//! What a child must never run into while waking villages (#364): a torch that is gone for
//! nothing, a quest nobody can finish, a night that never comes.
mod kid;
mod party;
use bfcore::abi::*;
use bfcore::ffi::*;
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

