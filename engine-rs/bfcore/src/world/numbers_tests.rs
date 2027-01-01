//! For every number in the table: a world with another value, and what is different in it
//! (#368). A number without a line here fails the test, and so does one that does nothing.

use super::*;
use crate::numbers::{number, show, TABLE};
use std::cmp::Ordering::{self, Greater, Less};
use std::sync::OnceLock;

const CONTENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content");

fn content() -> &'static (ContentRegistry, ContentExtra) {
    static C: OnceLock<(ContentRegistry, ContentExtra)> = OnceLock::new();
    C.get_or_init(|| {
        let (mut c, mut x) = (ContentRegistry::new(), ContentExtra::new());
        assert!(c.load(CONTENT) && x.load(CONTENT));
        (c, x)
    })
}

type W = World<'static>;

fn world(gen: Option<TerrainGen>) -> W {
    let mut w = World::new(gen);
    w.set_mode(bf_game_mode::BF_MODE_SURVIVAL);
    w.set_content(&content().0);
    w.set_extra(&content().1);
    w.debug_set_sync_streaming(true);
    w
}

/// With the normal number it is the old sum, to the last bit.
#[test]
fn a_monster_reaches_as_far_as_ever() {
    let n = Numbers::default();
    let under = |v: f32| f32::from_bits(v.to_bits() - 1);
    assert!(World::in_reach(&n, under(1.3), under(1.6)));
    assert!(!World::in_reach(&n, 1.3, 1.0) && !World::in_reach(&n, 1.0, 1.6));
    let mut far = Numbers::default();
    far.monster_reach = 10.0;
    assert!(World::in_reach(&far, 9.9, 10.2) && !World::in_reach(&far, 9.9, 10.4));
}

/// A meadow, 80 blocks wide, with the grass at 7 and the player in the air above it.
pub(super) fn flat() -> W {
    let mut w = world(None);
    w.generate_test_world();
    w.spawn = V3::new(1000.0, 12.0, 1000.0); // home is safe, and must not matter here
    w
}

/// Land as it is, home far away so that monsters and bosses may come, and nobody there yet.
fn land() -> W {
    let mut w = world(Some(TerrainGen::new()));
    w.set_render_distance(4);
    w.init_world(4242);
    (0..120).for_each(|_| w.stream_tick());
    w.creatures.clear();
    w.spawn = V3::new(w.pos.x + 3000.0, 12.0, w.pos.z);
    w
}

fn night() -> W {
    let mut w = land();
    // Off to the wild, away from the city.
    w.pos.x = World::wrap_pos_f(w.pos.x + 400.0);
    w.pos.y = w.surface_top(w.pos.x as i32, w.pos.z as i32) as f32 + 2.0;
    w.last_center = World::to_chunk(w.player_voxel());
    w.recompute_stream_set();
    (0..120).for_each(|_| w.stream_tick());
    w.world_clock = World::clock_for_phase(0.7);
    w.quests_completed = 1;
    w
}

fn idle() -> bf_frame_input {
    unsafe { std::mem::zeroed() }
}

fn forward() -> bf_frame_input {
    bf_frame_input { move_forward: 1.0, ..idle() }
}

fn run(w: &mut W, input: &bf_frame_input, seconds: f32) {
    (0..(seconds * 50.0) as i32).for_each(|_| w.update(input, 0.02));
}

/// How far the player gets in a second. They land first.
fn way(w: &mut W, input: &bf_frame_input) -> f64 {
    run(w, &idle(), 1.0);
    let (x, _, z, _) = w.get_player();
    run(w, input, 1.0);
    f64::from(World::wrap_signed_f(w.pos.x - x).hypot(World::wrap_signed_f(w.pos.z - z)))
}

fn creature(w: &mut W, name: &str, at: (f32, f32, f32)) -> usize {
    let d = w.extra.unwrap().creatures().iter().find(|d| d.name == name).unwrap();
    let mut c = Creature { pos: V3::new(at.0, at.1, at.2), name: name.into(), model: d.model, ..Creature::default() };
    c.hostile = d.disposition == "hostile";
    c.hp = 1_000_000;
    w.add_creature(c);
    w.creatures.len() - 1
}

fn away(w: &W, i: usize) -> f64 {
    f64::from((w.creatures[i].pos.x - w.pos.x).hypot(w.creatures[i].pos.z - w.pos.z))
}

fn under_water(w: &mut W) {
    for (x, y, z) in (5..12).flat_map(|x| (8..28).flat_map(move |y| (5..12).map(move |z| (x, y, z)))) {
        w.set_block_internal(IVec3 { x, y, z }, WATER);
    }
    w.pos = V3::new(8.5, 18.0, 8.5);
    w.vy = 0.0;
}

/// An item with these properties into the hand.
fn hold(w: &mut W, wanted: impl Fn(&crate::content::ItemDef) -> bool) {
    let c = &content().0;
    let id = (1..500).find(|&i| c.item_by_id(i).is_some_and(&wanted)).unwrap();
    w.selected = 0;
    w.inv.as_mut().unwrap().set(0, ItemStack { item: id, count: 1, durability: 0xFFFF });
}

fn hit(w: &mut W) -> f64 {
    let i = creature(w, "brown_bear", (10.0, 8.0, 8.0));
    w.attack_creature(i as i32);
    f64::from(1_000_000 - w.creatures[i].hp)
}

/// One monster stands two blocks away for three seconds and does not move.
fn beside_a_monster(w: &mut W, blocks: f32) -> f64 {
    w.health = 20.0;
    w.pos = V3::new(8.5, 9.6, 8.5);
    let i = creature(w, "slime", (8.5 + blocks, 8.0, 8.5));
    w.creatures[i].speed = 0.0;
    (0..60).for_each(|_| {
        w.hurt_cd = 0.0;
        w.update_creatures(0.05);
    });
    f64::from(w.health)
}

/// Let the land around the player fill up, and look at who came.
fn who_comes(w: &mut W, seconds: usize, dt: f32) -> Vec<Creature> {
    for _ in 0..(seconds as f32 / dt) as usize {
        w.maintain_creatures(dt);
    }
    w.creatures.clone()
}

fn animals(w: &mut W) -> Vec<Creature> {
    w.difficulty = 0;
    who_comes(w, 300, 0.5).into_iter().filter(|c| !c.is_boss && !c.aquatic).collect()
}

fn monsters(w: &mut W, seconds: usize) -> Vec<Creature> {
    who_comes(w, seconds, 0.5).into_iter().filter(|c| c.hostile).collect()
}

fn nearest(w: &W, all: &[Creature]) -> f64 {
    assert!(!all.is_empty(), "nobody came");
    all.iter().map(|c| f64::from((c.pos.x - w.pos.x).hypot(c.pos.z - w.pos.z))).fold(1e9, f64::min)
}

fn farthest(w: &W, all: &[Creature]) -> f64 {
    all.iter().map(|c| f64::from((c.pos.x - w.pos.x).hypot(c.pos.z - w.pos.z))).fold(0.0, f64::max)
}

/// The nearest village that is not a city, and people of a trade to give something to.
fn give(w: &mut W, tier: u8, npc: i32, item: &str, count: u16) -> f64 {
    let (x, z) = worldgen::worldgen_village_near(500, 500, 4000, 4242, |_| false).unwrap();
    w.debug_set_village_tier(x, z, tier);
    let stack = ItemStack { item: w.item_id_by_name(item), count, durability: 0xFFFF };
    w.give_to_village(x, z, npc, stack);
    f64::from(w.raw_village_tier(x, z)) + f64::from(u8::from(w.city_is_fortified(x, z)))
}

/// Logs that grow on the meadow in 40 rounds.
fn new_trees(w: &mut W) -> f64 {
    w.gen = Some(TerrainGen::new()); // only land that grew from a seed grows trees
    for _ in 0..40 {
        w.regrow_timer = 0.0;
        w.maintain_regrowth(0.01);
    }
    let all = (-32..48).flat_map(|x| (-32..48).flat_map(move |z| (8..20).map(move |y| IVec3 { x, y, z })));
    all.filter(|at| w.block_at(*at) == 21).count() as f64
}

fn lying_around(w: &mut W, breaks: i32) -> f64 {
    (0..breaks).for_each(|i| w.spawn_debris_burst(IVec3 { x: i % 10, y: 9, z: i / 10 }, STONE, 1));
    w.debris.len() as f64
}

/// Another value, what to look at, and how that compares to normal.
type Look = fn(&mut W) -> f64;
fn what_it_does(name: &str) -> (f64, fn() -> W, Look, Ordering) {
    match name {
        // ---- time
        "time.speed" => (1000.0, flat, |w| { run(w, &idle(), 1.0); w.world_clock }, Greater),
        "game.speed" => (8.0, flat, |w| { run(w, &idle(), 1.0); w.world_clock }, Greater),
        "sun.waits" => (0.0, flat, |w| {
            w.first_village = Some((0, 0));
            w.active_quest = w.first_quest(); // to wake it
            w.world_clock = World::clock_for_phase(0.7);
            w.hold_the_sun();
            w.world_clock
        }, Greater),
        // ---- weather
        "weather.now" => (3.0, flat, |w| { w.seed = 1; w.world_clock = 1500.0; f64::from(w.weather_now().1) }, Greater),
        "weather.speed" => (0.0, flat, |w| {
            let mut cover = || { w.world_clock += 500.0; w.weather_now().0 };
            let first = cover();
            (0..20).filter(|_| cover() != first).count() as f64
        }, Less),
        "weather.clouds" => (0.9, flat, |w| (0..200).map(|i| { w.world_clock = f64::from(i) * 300.0; f64::from(w.weather_now().0) }).sum(), Greater),
        "weather.dry" => (1.0, flat, |w| (0..200).filter(|&i| { w.world_clock = f64::from(i) * 300.0; w.weather_now().1 }).count() as f64, Less),
        // ---- moving
        "walk.speed" => (10.0, flat, |w| way(w, &forward()), Greater),
        "run.speed" => (15.0, flat, |w| way(w, &bf_frame_input { sprint: 1, ..forward() }), Greater),
        "fly.speed" => (20.0, flat, |w| { w.mode = bf_game_mode::BF_MODE_CREATIVE; way(w, &forward()) }, Greater),
        "fly.fast" => (90.0, flat, |w| { w.mode = bf_game_mode::BF_MODE_CREATIVE; way(w, &bf_frame_input { sprint: 1, ..forward() }) }, Greater),
        "fly.hyper" => (200.0, flat, |w| { w.mode = bf_game_mode::BF_MODE_CREATIVE; w.hyperspeed = true; way(w, &forward()) }, Greater),
        "fly" => (1.0, flat, |w| { run(w, &bf_frame_input { fly_ascend: 1, ..idle() }, 1.0); f64::from(w.pos.y) }, Greater),
        "gravity" => (5.0, flat, |w| { w.pos.y = 30.0; run(w, &idle(), 0.6); f64::from(w.pos.y) }, Greater),
        "jump" => (16.0, flat, |w| {
            run(w, &idle(), 1.0);
            let up = |_| { w.update(&bf_frame_input { jump: 1, ..idle() }, 0.02); f64::from(w.pos.y) };
            (0..50).map(up).fold(0.0, f64::max)
        }, Greater),
        "fall.most" => (2.0, flat, |w| { w.pos.y = 60.0; run(w, &idle(), 1.0); f64::from(w.pos.y) }, Greater),
        "swim.up" => (9.0, flat, |w| { under_water(w); w.update(&bf_frame_input { jump: 1, ..idle() }, 0.02); f64::from(w.vy) }, Greater),
        "swim.down" => (9.0, flat, |w| { under_water(w); w.update(&bf_frame_input { sneak: 1, ..idle() }, 0.02); f64::from(w.vy) }, Less),
        "swim.sink" => (0.0, flat, |w| { under_water(w); run(w, &idle(), 0.2); f64::from(w.vy) }, Greater),
        "swim.sink.most" => (0.5, flat, |w| { under_water(w); run(w, &idle(), 1.0); f64::from(w.vy) }, Greater),
        "reach" => (2.0, flat, |w| { w.pitch = -1.5; w.raycast_target(); f64::from(u8::from(w.has_target)) }, Less),
        "view.zoom" | "view.bob" => (5.0, flat, |w| {
            (w.bob_amt, w.bob_phase) = (1.0, 0.8);
            let mut f: bf_render_frame = unsafe { std::mem::zeroed() };
            w.build_frame(&mut f, &mut Vec::new(), &mut Vec::new(), &mut Vec::new(), 0.0);
            f64::from(f.camera.proj.m[5] + f.camera.position.y)
        }, Greater),
        "view.far" => (20.0, flat, |w| f64::from(w.stream_r), Greater),
        // ---- health
        "health.most" => (40.0, flat, |w| { w.respawn(); f64::from(w.health) }, Greater),
        "health.back" => (5.0, flat, |w| { w.health = 5.0; run(w, &idle(), 1.0); f64::from(w.health) }, Greater),
        "health.wait" => (0.0, flat, |w| { w.hurt_player(5.0); run(w, &idle(), 1.0); f64::from(w.health) }, Greater),
        "hurt" => (0.0, flat, |w| { w.hurt_player(5.0); f64::from(w.health) }, Greater),
        "hurt.pause" => (0.0, flat, |w| { w.hurt_player(5.0); w.hurt_player(5.0); f64::from(w.health) }, Less),
        "breath" => (4.0, flat, |w| { under_water(w); run(w, &idle(), 1.0); f64::from(w.oxygen) }, Less),
        "breath.back" => (0.1, flat, |w| { w.oxygen = 0.0; run(w, &idle(), 0.5); f64::from(w.oxygen) }, Less),
        "drown" => (5.0, flat, |w| { under_water(w); w.oxygen = 0.0; w.update(&idle(), 0.02); f64::from(w.health) }, Less),
        "armor" => (0.01, flat, |w| {
            let c = &content().0;
            let hat = (1..500).find(|&i| c.item_by_id(i).is_some_and(|d| d.armor_points > 0)).unwrap();
            w.equipment[0] = ItemStack { item: hat, count: 1, durability: 0xFFFF };
            f64::from(w.absorb_armor_damage(10.0))
        }, Greater),
        // ---- digging
        "dig.time" | "dig.hard" => (1.0, flat, |w| f64::from(w.break_time(STONE)), Greater),
        "dig.tool" => (0.01, flat, |w| { hold(w, |d| d.tool_tier == 3); f64::from(w.break_time(STONE)) }, Less),
        "dig.wrong" => (1.0, flat, |w| { w.debug_clear_inventory(); f64::from(w.break_time(STONE)) }, Less),
        "tool.wear" => (0.0, flat, |w| { hold(w, |d| d.tool_durability > 5); w.damage_held_tool(); f64::from(w.inv.as_ref().unwrap().get(0).durability) }, Greater),
        "drops" => (5.0, flat, |w| { w.break_block(IVec3 { x: 3, y: 7, z: 3 }); w.debris.iter().filter(|d| d.item != 0).map(|d| f64::from(d.many)).sum() }, Greater),
        "magnet" => (20.0, flat, |w| {
            w.pos = V3::new(8.5, 9.6, 8.5);
            w.debug_spawn_debris(16.0, 9.0, 8.5, BRICK);
            (0..100).for_each(|_| w.update_debris(0.05));
            f64::from(w.debug_item_count(w.item_that_places(BRICK)))
        }, Greater),
        "magnet.pull" => (300.0, flat, |w| {
            w.pos = V3::new(8.5, 9.6, 8.5);
            w.debug_spawn_debris(10.4, 9.0, 8.5, BRICK);
            w.debris.truncate(1);
            w.debris[0].vel = V3::default();
            (0..200).take_while(|_| { w.update_debris(0.02); !w.debris.is_empty() }).count() as f64
        }, Less),
        "pieces" => (50.0, flat, |w| lying_around(w, 1), Greater),
        "pieces.most" => (10.0, flat, |w| lying_around(w, 30), Less),
        "bounce" => (1.0, flat, |w| {
            w.pos.x = 40.0;
            w.debug_spawn_debris(0.5, 14.0, 0.5, STONE);
            (0..40).for_each(|_| w.update_debris(0.05));
            w.debris.iter().map(|d| f64::from(d.vel.y.abs())).sum()
        }, Greater),
        "gravity.blocks" => (5.0, flat, |w| {
            w.set_block_internal(IVec3 { x: 3, y: 30, z: 3 }, SAND);
            w.apply_gravity_above(IVec3 { x: 3, y: 29, z: 3 });
            (0..10).for_each(|_| w.update_falling(0.05));
            f64::from(w.falling[0].pos.y)
        }, Greater),
        "falling.most" => (3.0, flat, |w| {
            (0..20).for_each(|i| w.set_block_internal(IVec3 { x: 3, y: 20 + i, z: 3 }, SAND));
            w.apply_gravity_above(IVec3 { x: 3, y: 19, z: 3 });
            w.falling.len() as f64
        }, Less),
        "tree.logs" | "tree.leaves" => (3.0, flat, |w| {
            for y in 8..28 {
                w.set_block_internal(IVec3 { x: 3, y, z: 3 }, 21);
                w.set_block_internal(IVec3 { x: 4, y, z: 3 }, LEAF);
            }
            w.fell_tree(IVec3 { x: 3, y: 8, z: 3 });
            let left = (8..28).filter(|&y| w.block_at(IVec3 { x: 4, y, z: 3 }) == LEAF).count();
            w.falling.len() as f64 - left as f64
        }, Less),
        "water.falls" => (2.0, flat, |w| {
            w.set_block_internal(IVec3 { x: 4, y: 30, z: 3 }, WATER);
            w.flow_water(IVec3 { x: 3, y: 30, z: 3 });
            f64::from((8..31).find(|&y| w.block_at(IVec3 { x: 3, y, z: 3 }) == WATER).unwrap())
        }, Greater),
        // ---- fighting
        "hit.hand" => (10.0, flat, |w| { w.debug_clear_inventory(); hit(w) }, Greater),
        "hit.axe" => (10.0, flat, |w| { hold(w, |d| d.tool_kind == 2); hit(w) }, Greater),
        "hit.sword" | "hit.metal" => (10.0, flat, |w| { hold(w, |d| d.tool_kind == 4 && d.tool_tier > 0); hit(w) }, Greater),
        "hit.push" => (5.0, flat, |w| { hit(w); away(w, 0) }, Greater),
        "hit.hop" => (9.0, flat, |w| { hit(w); f64::from(w.creatures[0].vy) }, Greater),
        "hit.reach" => (30.0, flat, |w| {
            (w.pos, w.yaw, w.pitch) = (V3::new(0.5, 9.0, 0.5), 0.0, 0.0);
            creature(w, "brown_bear", (0.5, 8.5, 20.0));
            f64::from(w.creature_in_view())
        }, Greater),
        "monster.every" => (100.0, flat, |w| beside_a_monster(w, 1.0), Greater),
        "monster.reach" => (5.0, flat, |w| beside_a_monster(w, 3.0), Less),
        // ---- creatures
        "creature.speed" => (4.0, flat, |w| {
            let i = w.debug_spawn_creature_at(-20.0, 8.0, 3.0, 0.0, 2.0);
            (0..40).for_each(|_| w.update_creatures(0.05));
            f64::from(w.creatures[i as usize].pos.z)
        }, Greater),
        "creature.size" => (3.0, flat, |w| { creature(w, "frog", (0.0, 8.0, 0.0)); f64::from(w.creatures[0].scale) }, Greater),
        "creature.damage" => (3.0, flat, |w| beside_a_monster(w, 1.0), Less),
        "creature.turn" => (0.5, flat, |w| f64::from(creature_ai::step_locomotion(&w.numbers, &Default::default(), 2.0, 1.0, 0.1).2), Less),
        "creature.climb" | "creature.climb.speed" => (0.01, flat, |w| {
            for (x, z) in (-30..30).flat_map(|x| (5..30).map(move |z| (x, z))) {
                w.set_block_internal(IVec3 { x, y: 8, z }, STONE);
            }
            let i = w.debug_spawn_creature_at(-20.0, 8.0, 3.0, 0.0, 2.0);
            (0..30).for_each(|_| w.update_creatures(0.05));
            f64::from(w.creatures[i as usize].pos.y)
        }, Less),
        "gravity.creatures" => (2.0, flat, |w| {
            let i = creature(w, "frog", (0.0, 40.0, 0.0));
            (0..10).for_each(|_| w.update_creatures(0.05));
            f64::from(w.creatures[i].pos.y)
        }, Greater),
        "animals.most" => (2.0, land, |w| animals(w).len() as f64, Less),
        "animals.near" => (24.0, land, |w| { let all = animals(w); nearest(w, &all) }, Greater),
        "animals.far" => (9.0, land, |w| { let all = animals(w); farthest(w, &all) }, Less),
        "animals.flee" => (0.0, flat, |w| {
            w.pos = V3::new(8.5, 9.6, 8.5);
            let i = creature(w, "sand_skink", (11.0, 8.0, 8.5));
            (0..40).for_each(|_| w.update_creatures(0.05));
            away(w, i)
        }, Less),
        "bosses.most" => (0.0, night, |w| { w.difficulty = 0; who_comes(w, 400, 0.5).iter().filter(|c| c.is_boss).count() as f64 }, Less),
        "fish.most" => (0.0, land, |w| {
            let at = w.player_voxel();
            for (x, z) in (-24..24).flat_map(|x| (-24..24).map(move |z| (x, z))) {
                w.set_block_internal(IVec3 { x: at.x + x, y: at.y + 3, z: at.z + z }, WATER);
            }
            who_comes(w, 100, 0.5).iter().filter(|c| c.aquatic).count() as f64
        }, Less),
        "monsters.most" => (1.0, night, |w| monsters(w, 200).len() as f64, Less),
        "monsters.near" => (21.0, night, |w| { let all = monsters(w, 200); nearest(w, &all) }, Greater),
        "monsters.far" => (11.0, night, |w| { let all = monsters(w, 200); farthest(w, &all) }, Less),
        "monsters.every" => (60.0, night, |w| monsters(w, 40).len() as f64, Less),
        "monsters.light" => (16.0, night, |w| {
            let all: Vec<ChunkCoord> = w.meshes.keys().chain(&w.dirty).copied().collect();
            for cc in all {
                if let Some(ch) = w.store.get_mut(cc) {
                    ch.set_all_light(vec![15; 4096]);
                }
            }
            monsters(w, 60).len() as f64
        }, Greater),
        "monsters.always" => (1.0, night, |w| { w.world_clock = World::clock_for_phase(0.25); monsters(w, 60).len() as f64 }, Greater),
        "monsters.see" => (3.0, flat, |w| {
            w.pos = V3::new(8.5, 9.6, 8.5);
            let i = creature(w, "slime", (-3.5, 8.0, 8.5));
            (0..60).for_each(|_| w.update_creatures(0.05));
            away(w, i)
        }, Greater),
        "pet.follow" => (9.0, flat, |w| {
            w.pos = V3::new(8.5, 9.6, 8.5);
            let i = creature(w, "frog", (-3.5, 8.0, 8.5));
            w.creatures[i].friendly = true;
            (0..200).for_each(|_| w.update_creatures(0.05));
            away(w, i)
        }, Greater),
        "creatures.leave" => (20.0, land, |w| {
            let i = creature(w, "elder", (w.pos.x + 50.0, w.pos.y, w.pos.z));
            w.creatures[i].name = "old friend".into();
            w.maintain_creatures(5.0);
            w.debug_count_named("old friend").into()
        }, Less),
        "ruin.guards" => (1.0, land, |w| {
            at_a_ruin(w);
            w.debug_ruin_hostile_count().into()
        }, Less),
        "ruin.back" => (7.0, land, |w| {
            let at = at_a_ruin(w);
            w.debug_kill_ruin_hostiles();
            w.maintain_danger_sites(4.0);
            assert!(w.debug_ruin_site_cleared(at.0, at.1));
            w.pos.x += 200.0;
            (0..10).for_each(|_| w.maintain_danger_sites(4.0));
            f64::from(u8::from(w.debug_ruin_site_cleared(at.0, at.1)))
        }, Less),
        // ---- villages
        "village.people" => (1.0, flat, |w| w.debug_roster(villages::SettlementClass::Village).into(), Less),
        "town.people" => (1.0, flat, |w| w.debug_roster(villages::SettlementClass::Town).into(), Less),
        "city.people" => (1.0, flat, |w| w.debug_roster(villages::SettlementClass::City).into(), Less),
        "people.most" => (2.0, flat, |w| w.debug_roster(villages::SettlementClass::City).into(), Less),
        "castle.guards" => (0.0, flat, |w| { w.debug_set_city_fortified(8, 8, true); w.debug_roster(villages::SettlementClass::City).into() }, Less),
        "guard.reach" => (1.0, flat, |w| {
            w.debug_set_city_fortified(8, 8, true);
            let mut guard = Creature { model: 20, npc_id: 7, home_x: 8, home_z: 8, pos: V3::new(8.5, 8.0, 8.5), ..Creature::default() };
            guard.speed = 0.0;
            w.creatures.push(guard);
            let i = creature(w, "smudgeling", (-60.0, 8.0, 8.5));
            (w.creatures[i].from_assault, w.creatures[i].home_x, w.creatures[i].home_z) = (true, 8, 8);
            // Nothing hostile may be inside a castle, so the guard stands at its edge.
            w.creatures[0].pos.x = -52.0;
            (0..20).for_each(|_| { w.creatures[1].pos = V3::new(-60.0, 8.0, 8.5); w.creatures[0].pos = V3::new(-52.0, 8.0, 8.5); w.update_creatures(0.05); });
            f64::from(w.creatures[1].hp)
        }, Greater),
        "people.rest" => (1.0, flat, |w| VillagerRoutine { timer: 0.9, ..VillagerRoutine::default() }.progress(&w.numbers).into(), Less),
        "people.work" => (1.0, flat, |w| VillagerRoutine { timer: 0.9, state: VillagerRoutineState::Work, station_y: 0 }.progress(&w.numbers).into(), Less),
        "people.cheer" => (2.0, land, |w| {
            let numbers = w.numbers.clone();
            w.new_world(4242);
            w.numbers = numbers;
            (0..200).for_each(|_| w.stream_tick());
            let home = w.first_village.unwrap();
            w.debug_set_village_lights(home.0, home.1, 8);
            w.wake_village(home, home);
            w.creatures.iter().map(|c| f64::from(c.cheer)).fold(0.0, f64::max)
        }, Less),
        "village.stone" => (4.0, land, |w| give(w, 1, 5, "stone_brick", 8), Greater),
        "village.iron" => (2.0, land, |w| give(w, 2, 6, "iron_ingot", 4), Greater),
        "castle.iron" => (4.0, land, |w| give(w, 3, 6, "iron_ingot", 8), Greater),
        "attack.size" => (10.0, flat, |w| w.settlement_assault_size(8, 8, 1).into(), Greater),
        "attack.every" => (7.0, night, |w| {
            let (x, z) = (w.pos.x as i32, w.pos.z as i32);
            w.villages.insert((x, z), VillageState { tier: 1, ..VillageState::default() });
            w.maintain_creatures(3.0);
            assert!(w.debug_assault_count() > 0, "an attack");
            f64::from(w.assault_cooldown)
        }, Less),
        "gate.step" => (0.4, flat, |w| {
            w.fortress_gate_animation = Some(FortressGateAnimation { ax: 8, az: 8, x_gate: true, side: 1, step: 0, opening: true, elapsed: 0.0 });
            (0..5).for_each(|_| w.update_fortress_gate_animation(0.05));
            w.fortress_gate_animation.map_or(9.0, |g| f64::from(g.step))
        }, Less),
        "cart.speed" => (10.0, land, |w| {
            let (x, z, ..) = w.debug_caravan_endpoints(0).unwrap();
            (w.pos.x, w.pos.z) = (x as f32, z as f32);
            w.debug_caravan_tick(0.1);
            (0..9).map(|i| w.debug_caravan_state(i).map_or(0.0, |s| f64::from(s.0))).sum()
        }, Greater),
        // ---- growing
        "trees.every" => (100.0, land, |w| { w.maintain_regrowth(9.0); f64::from(w.regrow_timer) }, Greater),
        "trees.many" | "trees.tries" => (0.0, flat, new_trees, Less),
        "trees.area" => (1.0, flat, new_trees, Less),
        "tree.height" => (20.0, flat, |w| {
            w.grow_small_tree(3, 7, 3);
            f64::from((8..60).rev().find(|&y| w.block_at(IVec3 { x: 3, y, z: 3 }) == 21).unwrap())
        }, Greater),
        // ---- the grey
        "grey.color" => (0.5, flat, |w| { w.region_sat.clear(); w.first_village = Some((0, 0)); f64::from(w.colour_at(3.0, 3.0)) }, Greater),
        "grey.color.old" => (0.5, flat, |w| { w.region_sat.clear(); f64::from(w.colour_at(3.0, 3.0)) }, Greater),
        "torch.color" => (30.0, flat, |w| { torch(w); (0..100).for_each(|_| w.spread_colour(0.1)); f64::from(w.colour_at(20.5, 0.5)) }, Greater),
        "torch.speed" => (0.5, flat, |w| { torch(w); (0..10).for_each(|_| w.spread_colour(0.1)); f64::from(w.colour_at(5.5, 0.5)) }, Less),
        "wave.speed" => (3.0, flat, |w| {
            w.region_sat.clear();
            w.wake_village((0, 0), (0, 0));
            (0..5).for_each(|_| w.spread_colour(0.1));
            f64::from(w.colour_at(22.5, 0.5))
        }, Greater),
        "safe.near" => (5.0, flat, |w| f64::from(u8::from(w.is_safe(1030, 1000))), Less),
        "safe.things" => (5.0, flat, |w| {
            w.villages.insert((200, 200), VillageState { lights: 1, torches: vec![(200, 200)], ..VillageState::default() });
            f64::from(u8::from(w.is_safe(210, 200)))
        }, Less),
        "sparks.reach" => (5.0, flat, |w| {
            (w.pos, w.yaw, w.pitch) = (V3::new(8.5, 9.6, 8.5), 0.0, 0.0);
            w.sparks_at = Some(IVec3 { x: 8, y: 8, z: 30 });
            f64::from(u8::from(w.sparks_in_view().is_some()))
        }, Less),
        "boss.far" => (5.0, flat, |w| { w.pos = V3::new(1030.0, 9.0, 1000.0); f64::from(u8::from(w.boss_may_come())) }, Greater),
        _ => panic!("nothing here shows what the number {name} does"),
    }
}

/// A torch at 0, 0 in a grey village there.
fn torch(w: &mut W) {
    w.region_sat.clear();
    w.villages.insert((0, 0), VillageState { lights: 1, torches: vec![(0, 0)], ..VillageState::default() });
    w.add_patches(true);
}

/// To a ruin, with all its guards there. Says where it is.
fn at_a_ruin(w: &mut W) -> (i32, i32) {
    let mut found = None;
    'far: for r in 1..40 {
        for (x, z) in [(r, 0), (0, r), (-r, 0), (0, -r)] {
            let (px, pz) = (World::wrap_block(x * 90), World::wrap_block(z * 90));
            if let Some(s) = worldgen::worldgen_dangerous_site_typed_near(px, pz, 48, w.seed) {
                if !worldgen::worldgen_danger_site_is_boss(s.0) {
                    found = Some(s);
                    break 'far;
                }
            }
        }
    }
    let (_, ax, ay, az) = found.unwrap();
    w.pos = V3::new(ax as f32 + 0.5, ay as f32 + 2.0, az as f32 + 0.5);
    w.last_center = World::to_chunk(w.player_voxel());
    w.recompute_stream_set();
    (0..160).for_each(|_| w.stream_tick());
    (0..200).for_each(|_| w.maintain_danger_sites(4.0));
    (World::wrap_block(ax), World::wrap_block(az))
}

fn see(name: &str, make: fn() -> W, look: Look, v: f64) -> f64 {
    let mut w = make();
    w.set_number(name, v).unwrap();
    look(&mut w)
}

#[test]
fn every_number_does_something() {
    let mut wrong = Vec::new();
    for n in TABLE {
        let (other, make, look, expected) = what_it_does(n.name);
        let normal = see(n.name, make, look, n.normal);
        let changed = see(n.name, make, look, other);
        if changed.partial_cmp(&normal) != Some(expected) {
            wrong.push(format!("{} = {}: {changed}, and {normal} normally. Expected: {expected:?}", n.name, show(other)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The same for what each kind of creature and block has for itself.
#[test]
fn every_kind_has_numbers_that_do_something() {
    let mut w = flat();
    for d in content().1.creatures() {
        let set = |w: &mut W, ending: &str, v: f64| w.set_number(&format!("{}.{ending}", d.name), v).unwrap();
        w.creatures.clear();
        creature(&mut w, &d.name, (0.0, 8.0, 0.0));
        w.creatures[0].speed = d.move_speed * 0.5; // a slow one of its kind
        assert_eq!(w.get_number(&format!("{}.speed", d.name)), Some(f64::from(d.move_speed)));
        set(&mut w, "speed", f64::from(d.move_speed) * 4.0);
        assert!((w.creatures[0].speed / d.move_speed - 2.0).abs() < 1e-3, "{}: twice as fast as its kind was", d.name);
        set(&mut w, "health", 777.0);
        set(&mut w, "size", 2.0);
        creature(&mut w, &d.name, (0.0, 8.0, 0.0));
        assert_eq!((w.creatures[1].hp, w.creatures[1].scale), (777, Creature::default().scale * 2.0), "{}", d.name);
        set(&mut w, "damage", 9.0);
        assert_eq!(w.own_damage(&d.name, 2.5), 9.0);
        // Nobody else comes any more, and then nobody at all.
        let pool: Vec<CreatureDefX> = content().1.creatures().iter().filter(|o| o.name == d.name || o.id % 2 == 0).cloned().collect();
        set(&mut w, "often", 1000.0);
        let it = pool.iter().position(|o| o.name == d.name).unwrap();
        let came = (0..100).filter(|_| w.pick_kind(&pool) == Some(it)).count();
        assert!(came > 90, "{} came {came} times out of 100", d.name);
        set(&mut w, "often", 0.0);
        assert_eq!(w.pick_kind(&pool[it..=it]), None);
        for ending in ["speed", "health", "size", "damage", "often"] {
            let normal = w.normal_number(&format!("{}.{ending}", d.name)).unwrap();
            set(&mut w, ending, normal);
        }
        assert!(w.numbers.all_normal(), "{}", d.name);
    }
    let diamond = w.item_id_by_name("crystal_shard");
    for b in w.block_names() {
        let id = w.block_id_by_name(&b);
        w.set_number(&format!("{b}.gives"), diamond.into()).unwrap();
        w.set_number(&format!("{b}.drops"), 3.0).unwrap();
        w.debris.clear();
        w.set_block_internal(IVec3 { x: 3, y: 20, z: 3 }, id);
        w.break_block(IVec3 { x: 3, y: 20, z: 3 });
        let got = if World::is_log(id) {
            let before = w.debug_item_count(diamond);
            w.falling.iter_mut().for_each(|f| f.pos.y = 0.0);
            w.update_falling(0.01);
            w.debug_item_count(diamond) - before
        } else {
            w.debris.iter().filter(|d| d.item == diamond).map(|d| i32::from(d.many)).sum()
        };
        assert_eq!(got, 3, "{b}");
        let before = w.break_time(id);
        let hard = w.normal_number(&format!("{b}.hard")).unwrap();
        w.set_number(&format!("{b}.hard"), hard + 100.0).unwrap();
        assert!(w.break_time(id) > before, "{b}");
        w.debug_clear_inventory();
        w.numbers = Numbers::default();
    }
}

/// Setting every number to what it is already changes nothing at all, whatever it goes through
/// on the way: text, f64, the table and back.
#[test]
fn normal_is_exactly_normal() {
    let mut w = flat();
    for name in w.all_number_names() {
        let v = w.normal_number(&name).unwrap();
        let text: f64 = show(v).parse().unwrap();
        w.set_number(&name, text).unwrap();
        assert!(w.numbers == Numbers::default(), "{name}");
    }
    assert!(number("gravity").is_some() && number("gravitas").is_none());
}
