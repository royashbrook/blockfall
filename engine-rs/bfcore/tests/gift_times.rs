//! How long a gift to a village stops the picture, for a player alone.
use bfcore::abi::*;
use bfcore::content::{ContentExtra, ContentRegistry};
use bfcore::world::World;
use bfcore::worldgen::{self, TerrainGen};

const CONTENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content");
const GIFTS: [(&str, i32, u16); 9] = [
    ("dirt", 4, 1), ("oak_log", 4, 2), ("oak_log", 4, 64), ("oak_log", 4, 64), ("stone_brick", 5, 1),
    ("stone_brick", 5, 16), ("raw_iron", 6, 8), ("raw_iron", 6, 31), ("raw_iron", 6, 1),
];

/// For each gift the milliseconds, and the village's level after it.
fn give_them_all() -> Vec<(f64, u8)> {
    let c = Box::leak(Box::new(ContentRegistry::new()));
    assert!(c.load(CONTENT));
    let e = Box::leak(Box::new(ContentExtra::new()));
    e.load(CONTENT);
    let mut w = World::new(Some(TerrainGen::new()));
    w.set_mode(bf_game_mode::BF_MODE_CREATIVE);
    w.set_content(c);
    w.set_extra(e);
    w.set_render_distance(12);
    w.debug_set_sync_streaming(true);
    w.init_world(4242);
    let (x, _, z, _) = w.get_player();
    let (ax, az) = (0..).step_by(256).find_map(|r| {
        let (kind, ax, az, _) = worldgen::worldgen_structure_near(x as i32 + r, z as i32, 4242);
        let village = worldgen::worldgen_settlement_near(ax, az, 1, 4242).is_some() && !worldgen::worldgen_is_city(kind);
        village.then_some((ax, az))
    }).unwrap();
    let s = worldgen::worldgen_surface_height(ax, az, 4242);
    w.debug_set_camera(ax as f32, s as f32 + 14.0, az as f32, 0.0, 0.0);
    let input: bf_frame_input = unsafe { std::mem::zeroed() };
    for _ in 0..600 { w.update(&input, 0.05); }
    GIFTS.iter().map(|&(name, npc, n)| {
        w.debug_clear_inventory();
        w.debug_give(w.debug_item_id(name), n);
        w.debug_set_selected(0);
        w.debug_clear_creatures();
        let villager = w.debug_spawn_villager_role(ax, az, npc);
        let t = std::time::Instant::now();
        assert!(w.debug_try_donation(villager));
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        for _ in 0..60 { w.update(&input, 0.016); } // the roads
        (ms, w.debug_village_tier(ax, az) as u8)
    }).collect()
}

/// A gift that builds nothing takes no time, and one that builds a level less than in 0.1.0,
/// where it was 94 to 138 ms on this M4. The fastest of three counts, because other tests
/// run at the same time.
#[test]
fn a_gift_does_not_stop_the_picture() {
    let runs = [give_them_all(), give_them_all(), give_them_all()];
    let mut before = 0;
    for (i, (name, _, n)) in GIFTS.iter().enumerate() {
        let (ms, tier) = (runs.iter().map(|r| r[i].0).fold(f64::MAX, f64::min), runs[0][i].1);
        println!("{n} {name}: {ms:.1} ms, level {tier}");
        assert!(ms < if tier > before { 80.0 } else { 20.0 }, "{n} {name}: {ms:.1} ms");
        before = tier;
    }
    assert_eq!(before, 3);
}
