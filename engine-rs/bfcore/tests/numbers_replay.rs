//! With every number at normal the game is the game it always was (#368). A replay plays the
//! same minutes twice, walking, digging, building, fighting, flying, by day and by night, and
//! compares everything there is in the two worlds.
//!
//! To compare two versions of the engine, run this in both and compare what it prints:
//!   cargo test --release --test numbers_replay -- --ignored --nocapture

use bfcore::abi::*;
use bfcore::content::{ContentExtra, ContentRegistry};
use bfcore::world::World;
use bfcore::worldgen::TerrainGen;
use std::hash::{DefaultHasher, Hash, Hasher};

const CONTENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content");

#[derive(Clone, Copy, Debug)]
enum Scene {
    /// A new world at its grey village, on foot, by day.
    Village,
    /// Beside a city at night, on hard, on foot.
    CityNight,
    /// Building and flying.
    Flying,
    /// The first village is awake, and the next one is the quest: waking a lamp on the way, dying
    /// beside it, a night there, and the next thing.
    TheWay,
}

fn act(w: &mut World, kind: bf_action_kind, i: i32) {
    w.action(&bf_action { kind, arg_i: i, arg_j: 0, arg_k: 0 });
}

/// Play a scene and say what the world was like every five seconds.
fn play(scene: Scene, seconds: usize, before: &dyn Fn(&mut World)) -> Vec<u64> {
    let (mut c, mut x) = (ContentRegistry::new(), ContentExtra::new());
    assert!(c.load(CONTENT) && x.load(CONTENT));
    let mut w = World::new(Some(TerrainGen::new()));
    let creative = matches!(scene, Scene::Flying);
    w.set_mode(if creative { bf_game_mode::BF_MODE_CREATIVE } else { bf_game_mode::BF_MODE_SURVIVAL });
    w.set_content(&c);
    w.set_extra(&x);
    w.set_render_distance(6);
    w.debug_set_sync_streaming(true);
    match scene {
        Scene::Village | Scene::TheWay => w.new_world(4242),
        _ => w.init_world(4242),
    }
    if let Scene::CityNight = scene {
        w.set_difficulty(2);
        w.debug_set_day_time(0.7);
        w.debug_force_quest_done();
        let sword = w.debug_item_id("iron_sword");
        w.debug_give(sword, 1);
    }
    before(&mut w);
    let mut way = Vec::new();
    if let Scene::TheWay = scene {
        let home = w.debug_first_village().unwrap();
        w.debug_set_village_lights(home.0, home.1, 8);
        (0..120).for_each(|_| w.update(&unsafe { std::mem::zeroed() }, 1.0 / 60.0));
        way = w.debug_trail();
        w.debug_set_camera(way[0].at.0 as f32 - 7.0, way[0].ground as f32 + 2.6, way[0].at.1 as f32, 1.5, -0.1);
    }

    let mut prints = Vec::new();
    let mut f: bf_render_frame = unsafe { std::mem::zeroed() };
    let (mut d, mut s, mut p) = (Vec::new(), Vec::new(), Vec::new());
    for n in 0..seconds * 60 {
        let mut input: bf_frame_input = unsafe { std::mem::zeroed() };
        let part = n / 90 % 8;
        input.move_forward = if part < 5 { 1.0 } else { 0.0 };
        input.move_strafe = [0.0, 0.3, 0.0, -0.4, 0.0, 1.0, -1.0, 0.0][part];
        input.jump = u8::from(n % 70 < 6);
        input.sprint = u8::from(part == 2);
        input.sneak = u8::from(part == 7);
        input.look_yaw_delta = ((n / 40 % 5) as f32 - 1.7) * 0.012;
        input.look_pitch_delta = if n % 400 < 200 { -0.0035 } else { 0.0035 };
        match n % 240 {
            20 => act(&mut w, bf_action_kind::BF_ACT_MINE_START, 0),
            110 => act(&mut w, bf_action_kind::BF_ACT_MINE_STOP, 0),
            130 => act(&mut w, bf_action_kind::BF_ACT_HOTBAR_SELECT, (n / 240 % 9) as i32),
            140 | 150 => act(&mut w, bf_action_kind::BF_ACT_PLACE, 0),
            170 | 180 | 190 => act(&mut w, bf_action_kind::BF_ACT_ATTACK, 0),
            200 => act(&mut w, bf_action_kind::BF_ACT_INTERACT, 0),
            _ => {}
        }
        match (way.len(), n) {
            (0, _) => {}
            (_, 300) => w.debug_place_torch(way[0].at.0, way[0].ground + 1, way[0].at.1),
            (_, 700) => w.debug_respawn_now(),
            (_, 800) => w.debug_set_day_time(0.7),
            (_, 2400) => w.debug_set_camera(way[1].at.0 as f32 - 7.0, way[1].ground as f32 + 2.6, way[1].at.1 as f32, 1.5, -0.1),
            _ => {}
        }
        w.update(&input, 1.0 / 60.0);
        w.build_frame(&mut f, &mut d, &mut s, &mut p, 0.0);
        if n % 300 == 299 {
            prints.push(fingerprint(&mut w, &f));
        }
    }
    prints
}

/// Everything about a world that can be asked from outside, as one number.
fn fingerprint(w: &mut World, f: &bf_render_frame) -> u64 {
    let mut bits: Vec<u32> = Vec::new();
    let mut floats = |v: &[f32]| bits.extend(v.iter().map(|x| x.to_bits()));
    let (x, y, z, yaw) = w.get_player();
    floats(&[x, y, z, yaw, w.debug_health(), w.debug_day_time(), f.hud.oxygen, f.hud.mine_progress]);
    let c = &f.camera;
    floats(&c.view.m);
    floats(&c.proj.m);
    floats(&[c.time_of_day, c.weather, c.local_sat, c.biome_cold, c.underwater, c.underground]);
    floats(&[c.sun_dir.x, c.sun_dir.y, c.sun_dir.z]);
    let entities = unsafe { std::slice::from_raw_parts(f.entities, f.entity_count as usize) };
    for e in entities {
        floats(&[e.position.x, e.position.y, e.position.z, e.yaw, e.scale, e.sat, e.color.x, e.color.y, e.color.z]);
    }
    for i in 0..w.debug_creature_count() {
        floats(&[w.debug_creature_hp(i) as f32, w.debug_creature_motion_speed(i), w.debug_creature_siege_charge(i)]);
    }
    let mut h = DefaultHasher::new();
    bits.hash(&mut h);
    entities.iter().for_each(|e| e.kind.hash(&mut h));
    (0..36).for_each(|i| w.debug_inventory_slot(i).hash(&mut h));
    w.debug_edited().hash(&mut h);
    w.debug_resident().hash(&mut h);
    w.debug_villages().hash(&mut h);
    w.debug_chests().hash(&mut h);
    (f.draw_count, f.prop_instance_count, f.hud.achievement_toast, f.hud.biome_name, f.hud.look_name).hash(&mut h);
    h.finish()
}

const SCENES: [Scene; 4] = [Scene::Village, Scene::CityNight, Scene::Flying, Scene::TheWay];

/// Also when every number was changed, and set back to normal.
#[test]
fn a_replay_ends_in_the_same_world() {
    let there_and_back = |w: &mut World| {
        for name in w.all_number_names() {
            let normal = w.normal_number(&name).unwrap();
            w.set_number(&name, normal + 1.0);
            w.set_number(&name, normal);
        }
    };
    for scene in SCENES {
        assert_eq!(play(scene, 20, &|_| {}), play(scene, 20, &there_and_back), "{scene:?} is not the same twice");
    }
}

#[test]
#[ignore = "prints fingerprints, to compare two versions of the engine"]
fn print_fingerprints() {
    for scene in SCENES {
        println!("{scene:?} {:016x?}", play(scene, 90, &|_| {}));
    }
}
