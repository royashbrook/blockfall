//! Worlds from before #364 keep their home, their colour and their quests. The ones in
//! tests/worlds were made by release 0.1.0 (e352d4b) and by 65c22dc: seed 24, at the second
//! quest with 5 of 8 torches, something built at home, one village with all eight torches and
//! one with three.
mod party;
use bfcore::abi::*;
use party::*;

const HOME: (f32, f32) = (1135.5, 331.5);
const AWAKE: (i32, i32) = (1765, 435);
const GREY: (i32, i32) = (926, 32273);

fn open(made_by: &str, name: &str) -> Game {
    let dir = scratch(&format!("{name}-{made_by}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let from = format!("{}/tests/worlds/{made_by}", env!("CARGO_MANIFEST_DIR"));
    for f in std::fs::read_dir(from).unwrap().flatten() {
        std::fs::copy(f.path(), format!("{dir}/{}", f.file_name().to_str().unwrap())).unwrap();
    }
    load(&dir)
}

fn load(dir: &str) -> Game {
    let g = Game::open(dir, bf_game_mode::BF_MODE_SURVIVAL, 4);
    assert_eq!(unsafe { bfcore::ffi::bf_world_load(g.e) }, bf_result::BF_OK);
    assert!(g.w().lost().is_empty(), "nothing of it is damaged: {:?}", g.w().lost());
    g
}

fn hud(g: &Game) -> bf_hud_state {
    unsafe {
        let mut f: bf_render_frame = std::mem::zeroed();
        bfcore::ffi::bf_frame_acquire_render(g.e, &mut f);
        bfcore::ffi::bf_frame_end(g.e);
        f.hud
    }
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap()]).into_owned()
}

fn quests(g: &Game) -> Vec<(String, u8)> {
    unsafe {
        let mut all: [bf_quest_entry; 32] = std::mem::zeroed();
        let n = bfcore::ffi::bf_quest_list(g.e, all.as_mut_ptr(), 32) as usize;
        all[..n].iter().map(|q| (text(&q.title), q.state)).collect()
    }
}

/// Everything that has to be as it was.
fn check(g: &Game, when: &str) {
    let w = g.w();
    let home = w.map_markers().into_iter().find(|m| m.kind == 0).unwrap().pos;
    assert_eq!((home.x as f32 + 0.5, home.z as f32 + 0.5), HOME, "home, {when}");
    let (x, _, z, _) = w.get_player();
    assert!((x - HOME.0).abs() < 2.0 && (z - HOME.1).abs() < 2.0, "the player, {when}");
    let sat = |x: i32, z: i32| w.debug_region_sat(x >> 4, z >> 4);
    for (dx, dz) in [(0, 0), (-250, 0), (250, 250), (0, -250)] {
        assert_eq!(sat(HOME.0 as i32 + dx, (HOME.1 as i32 + dz) & 32767), 1.0, "colour at home, {when}");
    }
    assert_eq!(sat(AWAKE.0, AWAKE.1), 1.0, "the village with eight torches, {when}");
    assert!(sat(GREY.0, GREY.1) < 0.5, "the village with three, {when}");
    assert_eq!((w.debug_village_lights(AWAKE.0, AWAKE.1), w.debug_village_lights(GREY.0, GREY.1)), (8, 3), "{when}");
    assert_eq!(w.debug_active_quest(), 2, "the quest, {when}");
    let h = hud(g);
    assert!((h.quest_progress - 5.0 / 8.0).abs() < 0.01, "5 of 8 torches, {when}: {}", h.quest_progress);
    let list = quests(g);
    assert_eq!(list.len(), 15, "the same quests as ever, {when}");
    assert_eq!((list[0].1, list[1].1, list[2].1), (2, 1, 0), "done, active, still to come, {when}");
    let torch = w.debug_item_id("torch");
    assert_eq!(w.debug_item_count(torch), 0, "nothing was put in the backpack, {when}");
}

fn keeps_everything(made_by: &str) {
    let g = open(made_by, "old");
    check(&g, "as it was opened");
    let phase = g.w().debug_day_time();
    assert!((phase - 0.35).abs() < 0.001, "the time of day: {phase}");
    // Play a little, save, and open what this version wrote.
    let w = g.w();
    w.debug_set_sync_streaming(true);
    for _ in 0..200 {
        w.update(&unsafe { std::mem::zeroed() }, 0.05);
    }
    assert!(w.debug_villager_count() > 0, "the people at home are out as always");
    check(&g, "after playing");
    assert_eq!(g.save(), bf_result::BF_OK);
    let dir = g.dir.clone();
    g.close();
    let g = load(&dir);
    check(&g, "saved and opened again");

    // The quests go on where they were, and no quest of new worlds comes in between.
    let w = g.w();
    for _ in 0..3 {
        w.debug_notify("place_block", "torch");
    }
    assert_eq!(w.debug_active_quest(), 3);
    for (trigger, target) in [("craft_item", "crafting_table"), ("craft_item", "stone_pickaxe"), ("craft_item", "stone_shovel"),
                              ("reach_location", "dim_barrens"), ("befriend_creature", "gloom_stag")] {
        w.debug_notify(trigger, target);
    }
    for _ in 0..8 {
        w.debug_notify("collect_item", "color_dust");
    }
    for (trigger, target) in [("calm_boss", "stone_basilisk"), ("craft_item", "beacon_block"), ("light_beacon", "beacon_block"),
                              ("calm_boss", "dim_ramlord")] {
        w.debug_notify(trigger, target);
    }
    assert_eq!(w.debug_active_quest(), 12);
    w.debug_notify("restore_region", "dim_barrens");
    assert!(w.debug_all_quests_done(), "quest 12 is the last one");
    g.close();
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_world_of_release_0_1_0_is_as_it_was() {
    keeps_everything("0.1.0");
}

#[test]
fn a_world_of_65c22dc_is_as_it_was() {
    keeps_everything("65c22dc");
}

/// Five more torches wake the village that had three, also when the first three were placed
/// before anybody noted where.
#[test]
fn a_half_lit_village_of_an_old_world_can_still_be_woken() {
    for made_by in ["0.1.0", "65c22dc"] {
        let g = open(made_by, "half");
        let w = g.w();
        for i in 0..5 {
            assert!(w.debug_village_lights(GREY.0, GREY.1) < 8);
            w.debug_note_village_torch(GREY.0 + i * 3, 20, GREY.1);
        }
        assert_eq!(w.debug_village_lights(GREY.0, GREY.1), 8);
        for _ in 0..400 {
            w.update(&unsafe { std::mem::zeroed() }, 0.05);
        }
        assert_eq!(w.debug_region_sat(GREY.0 >> 4, GREY.1 >> 4), 1.0);
        let dir = g.dir.clone();
        g.close();
        let _ = std::fs::remove_dir_all(dir);
    }
}
