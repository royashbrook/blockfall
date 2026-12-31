mod party;
use bfcore::abi::*;
use bfcore::world;
use party::*;

fn barrel_with(p: &mut Party, item: u16, n: u16) -> bfcore::types::IVec3 {
    let (x, y, z) = p.games[0].home();
    let b = at(x + 3, y + 10, z + 3);
    let w = p.games[0].w();
    w.debug_edit(b.x, b.y, b.z, world::CHEST);
    while (0..9).any(|i| w.chest_take(b, i)) {}
    w.debug_clear_inventory();
    if n > 0 { w.debug_give(item, n); assert!(w.chest_deposit(b, 0)); }
    p.until_heard(0, 1);
    b
}
fn in_barrel(p: &Party, item: u16) -> i32 { p.games[0].w().debug_chests().values().flatten().filter(|s| s.0 == item).map(|s| i32::from(s.1)).sum() }

/// The host's game crashes. While the guest is trying to get back they break a barrel. The host
/// starts again from its save.
#[test]
fn a_barrel_broken_while_the_host_restarts() {
    let mut p = Party::new("restart", 1, 4242);
    let gem = p.games[0].w().debug_item_id("crystal_shard");
    let b = barrel_with(&mut p, gem, 40);
    p.games[1].w().debug_clear_inventory();
    assert_eq!(p.games[0].save(), bf_result::BF_OK);
    // A crash: nothing is said. (Cut the wifi first, so the goodbye is lost.)
    p.wifi[0].cut_to_guest = true;
    p.wifi[0].cut_to_host = true;
    let dir = p.games[0].dir.clone();
    let old = p.games.remove(0);
    old.close();
    let guest = p.games.remove(0);
    let mut p = Party { games: vec![guest], wifi: vec![] };
    p.until(15.0, "lost", |p| p.games[0].status().state == bf_net_state::BF_NET_LOST);
    p.games[0].w().debug_break(b.x, b.y, b.z);
    let host = Game::load(&dir);
    assert_eq!(host.w().debug_chests().values().flatten().filter(|s| s.0 == gem).map(|s| s.1).sum::<u16>(), 40, "control: the save has them");
    // The guest asks at the same address: here a new wifi can't be put in between, so join anew.
    let port = host.host();
    p.games.insert(0, host);
    assert_eq!(p.games[1].join(port), bf_result::BF_OK); // the app does this when it finds the host again
    p.until(15.0, "back", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED && p.games[1].status().arrived >= 1.0);
    p.settle();
    println!("block for the host {}, for the guest {}; gems: host's barrels {}, guest {}, host {}",
        p.games[0].w().debug_block_at(b.x, b.y, b.z), p.games[1].w().debug_block_at(b.x, b.y, b.z), in_barrel(&p, gem), p.games[1].count(gem), p.games[0].count(gem));
    let visible = if p.games[0].w().debug_block_at(b.x, b.y, b.z) == world::CHEST { in_barrel(&p, gem) } else { 0 };
    let sum = visible + p.games[1].count(gem) + p.games[0].count(gem);
    p.end();
    assert_eq!(sum, 40, "gems anybody can still get at");
}

/// Many moves while the link is gone, and the answers get lost too.
#[test]
fn a_hundred_wishes_and_a_link_that_breaks_twice() {
    let mut p = Party::new("hundred", 1, 4242);
    let gem = p.games[0].w().debug_item_id("crystal_shard");
    let b = barrel_with(&mut p, gem, 0);
    let g = p.games[1].w();
    g.debug_clear_inventory();
    p.wifi[0].cut_to_guest = true;
    p.wifi[0].cut_to_host = true;
    p.until(15.0, "lost", |p| p.games[1].status().state == bf_net_state::BF_NET_LOST);
    for _ in 0..100 { g.debug_give(gem, 1); let s = (0..36).find(|&i| g.debug_inventory_slot(i).0 == gem).unwrap(); assert!(g.chest_deposit(b, s)); }
    assert_eq!(p.games[1].count(gem), 0);
    // Back. The host hears all of it, and as soon as it has, no answer gets to the guest.
    p.wifi[0].cut_to_guest = false;
    p.wifi[0].cut_to_host = false;
    let t = std::time::Instant::now();
    while in_barrel(&p, gem) == 0 && t.elapsed().as_secs() < 15 {
        p.wifi[0].pump();
        p.games[1].frame();
        p.wifi[0].pump();
        // The welcome may go through; the grants not.
        if p.games[1].status().state == bf_net_state::BF_NET_JOINED { p.wifi[0].cut_to_guest = true; }
        p.games[0].frame();
    }
    // Until then all that is on its way gets there, and the guest hears nothing of it.
    p.until(15.0, "lost again", |p| p.games[1].status().state == bf_net_state::BF_NET_LOST);
    let first = in_barrel(&p, gem);
    p.wifi[0].cut_to_guest = false;
    p.until(15.0, "back again", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED);
    p.settle();
    println!("in the barrel after the first time {first}, now {}, guest {}", in_barrel(&p, gem), p.games[1].count(gem));
    let sum = in_barrel(&p, gem) + p.games[1].count(gem);
    p.end();
    assert_eq!(sum, 100);
}

/// A guest helps a village grow. Does the host's village grow, and do both see the same land?
#[test]
fn a_village_the_guest_helps() {
    let mut p = Party::new("village", 1, 4242);
    let (x, _, z) = p.games[0].home();
    let (ax, az) = (0..).step_by(256).find_map(|r| {
        let (kind, ax, az, _) = bfcore::worldgen::worldgen_structure_near(x + r, z, 4242);
        (bfcore::worldgen::worldgen_settlement_near(ax, az, 1, 4242).is_some() && !bfcore::worldgen::worldgen_is_city(kind)).then_some((ax, az))
    }).unwrap();
    let s = bfcore::worldgen::worldgen_surface_height(ax, az, 4242);
    for g in &p.games { g.w().debug_set_camera(ax as f32, s as f32 + 12.0, az as f32, 0.0, 0.0); }
    p.play(4.0);
    let differ = |p: &Party| { let (h, g) = (p.games[0].w().debug_resident(), p.games[1].w().debug_resident()); (h.iter().filter(|(k, v)| g.get(*k).is_some_and(|m| m != *v)).count(), h.len(), g.len()) };
    println!("before: {:?} chunks differ", differ(&p));
    let start = differ(&p).0;
    // What giving the woodcutter the last log does.
    p.games[1].w().debug_set_village_tier(ax, az, 2);
    p.settle();
    let d = differ(&p);
    println!("after the guest finished the wall: tier host {} guest {}, {d:?} chunks differ", p.games[0].w().debug_village_tier(ax, az), p.games[1].w().debug_village_tier(ax, az));
    // The host does anything for any village: the guest's goes back.
    p.games[0].w().debug_note_village_torch(ax, s + 1, az);
    p.play(2.5);
    println!("after the host put a torch somewhere: tier host {} guest {}, {:?}", p.games[0].w().debug_village_tier(ax, az), p.games[1].w().debug_village_tier(ax, az), differ(&p));
    p.end();
    assert_eq!(start, 0, "control");
    assert_eq!(d.0, 0, "the two see different land");
}

/// Everything a guest can go through, and their own folder afterwards.
#[test]
fn the_guests_own_folder_is_never_touched() {
    use bf_net_state::*;
    let mut p = Party::new("own", 1, 4242);
    let port_a = p.wifi[0].port;
    let dir = p.games[1].dir.clone();
    let own = folder(&dir);
    assert!(own.iter().any(|f| f.0 == "world.meta"), "control: their world was saved when they joined, {:?}", own.iter().map(|f| &f.0).collect::<Vec<_>>());
    let same = |what: &str| { let now = folder(&dir); assert!(now == own, "{what}: the folder changed: {:?}", now.iter().map(|f| &f.0).collect::<Vec<_>>()); };
    let build = |g: &Game, n: i32| { let (x, y, z) = g.home(); for i in 0..20 { g.w().debug_edit(x + i, y + 5, z + n, world::BRICK); } assert_eq!(g.save(), bf_result::BF_OK); };
    build(&p.games[1], 1);
    same("saving while visiting");
    for _ in 0..70 { p.games[1].frame_dt(1.0); } // more than a minute: autosaves
    same("a minute of play");
    unsafe { bfcore::ffi::bf_world_let_go(p.games[1].e); }
    assert_eq!(p.games[1].save(), bf_result::BF_OK);
    p.play(0.5);
    assert_eq!(unsafe { bfcore::ffi::bf_world_take_back(p.games[1].e) }, bf_result::BF_OK);
    p.until(8.0, "back", |p| p.games[1].status().state == BF_NET_JOINED);
    build(&p.games[1], 2);
    same("the background");
    assert_eq!(p.games[1].join(port_a), bf_result::BF_OK); // joining twice
    p.play(0.5);
    same("joining twice");
    // Vanishes in the middle, and the guest goes on alone, saves, hosts (refused), joins another.
    p.games[0].stop();
    p.until(15.0, "host left", |p| p.games[1].status().state == BF_NET_HOST_LEFT);
    build(&p.games[1], 3);
    for _ in 0..70 { p.games[1].frame_dt(1.0); }
    same("alone in the friend's world");
    unsafe { assert_eq!(bfcore::ffi::bf_net_host_start(p.games[1].e, 40123), bf_result::BF_ERR_NET); }
    let other = Game::new_world(&scratch("own-other"), 5151);
    let port_b = other.host();
    p.games.push(other);
    assert_eq!(p.games[1].join(port_b), bf_result::BF_OK);
    p.until(10.0, "in the other world", |p| p.games[1].status().state == BF_NET_JOINED && p.games[1].w().world_seed() == 5151);
    build(&p.games[1], 4);
    p.play(1.0);
    same("visiting another host");
    let (x, y, z) = p.games[2].home();
    assert!(p.games[2].w().debug_edited().len() > 0, "control: the other host has it {:?}", (x, y, z));
    // Killed: nothing is run. Then home, and hosting.
    p.games[1].stop();
    build(&p.games[1], 5);
    same("after stopping");
    let guest = p.games.remove(1);
    guest.close();
    same("closing");
    let home = Game::load(&dir);
    assert_eq!(home.w().world_seed(), 777);
    let port = home.host();
    let visitor = Game::new_world(&scratch("own-visitor"), 31);
    assert_eq!(visitor.join(port), bf_result::BF_OK);
    p.games.push(home);
    p.games.push(visitor);
    p.until(10.0, "a visitor", |p| p.games[3].w().world_seed() == 777 && p.games[3].status().state == BF_NET_JOINED);
    p.end();
}

/// The host is asked in the middle of the transfer, and is gone; and it comes back.
#[test]
fn a_host_that_vanishes_while_its_world_arrives() {
    let host = Game::new_world(&scratch("vanish-host"), 4242);
    let (x, y, z) = host.home();
    for i in 0..1500 { host.w().debug_edit((x + i % 40 * 16) & 32767, y + 20, (z + i / 40 * 16) & 32767, world::BRICK); }
    let port = host.host();
    let guest = Game::new_world(&scratch("vanish-guest"), 777);
    let mut wifi = Wifi::new(port, 5);
    wifi.delay_ms = 80;
    assert_eq!(guest.join(wifi.port), bf_result::BF_OK);
    let mut p = Party { games: vec![host, guest], wifi: vec![wifi] };
    p.until(20.0, "half", |p| { let s = p.games[1].status(); s.state == bf_net_state::BF_NET_JOINED && s.arrived > 0.2 });
    let dir = p.games[1].dir.clone();
    let own = folder(&dir);
    p.wifi[0].cut_to_guest = true; p.wifi[0].cut_to_host = true;
    println!("arrived {}", p.games[1].status().arrived);
    p.until(15.0, "lost", |p| p.games[1].status().state == bf_net_state::BF_NET_LOST);
    assert_eq!(p.games[1].status().others, 0);
    p.wifi[0].cut_to_guest = false; p.wifi[0].cut_to_host = false;
    p.until(30.0, "all", |p| { let s = p.games[1].status(); s.state == bf_net_state::BF_NET_JOINED && s.arrived >= 1.0 });
    p.settle();
    // What changed meanwhile goes first, so the last of the old ones may still be coming.
    let late = p.until(15.0, "the same for both", |p| p.games[0].w().debug_edited() == p.games[1].w().debug_edited());
    println!("the same {late:.2} s later");
    assert!(folder(&dir) == own);
    p.end();
}

/// The same village, the way a player does it: logs to the woodcutter.
#[test]
fn a_guest_gives_logs_to_the_woodcutter() {
    let mut p = Party::new("wood", 1, 4242);
    let (x, _, z) = p.games[0].home();
    let (ax, az) = (0..).step_by(256).find_map(|r| {
        let (kind, ax, az, _) = bfcore::worldgen::worldgen_structure_near(x + r, z, 4242);
        (bfcore::worldgen::worldgen_settlement_near(ax, az, 1, 4242).is_some() && !bfcore::worldgen::worldgen_is_city(kind)).then_some((ax, az))
    }).unwrap();
    let s = bfcore::worldgen::worldgen_surface_height(ax, az, 4242);
    for g in &p.games { g.w().debug_set_camera(ax as f32, s as f32 + 12.0, az as f32, 0.0, 0.0); }
    p.play(4.0);
    let w = p.games[1].w();
    w.debug_clear_inventory();
    let give = |w: &mut bfcore::world::World, name: &str, npc: i32| {
        w.debug_clear_inventory();
        w.debug_give(w.debug_item_id(name), 64);
        w.debug_set_selected(0);
        let i = w.debug_spawn_villager_role(ax, az, npc);
        (w.debug_try_donation(i), w.debug_item_count(w.debug_item_id(name)))
    };
    p.games.iter_mut().for_each(|g| g.worst = std::time::Duration::ZERO);
    let logs = w.debug_item_id("oak_log");
    for _ in 0..2 { give(w, "oak_log", 4); p.settle(); }
    assert_eq!(p.games[1].count(logs), 4, "a stack of 64 logs is 32 of 62 places in the wall, the rest comes back");
    let bricks = w.debug_item_id("stone_brick");
    give(w, "stone_brick", 5);
    p.until(30.0, "the host's village grows for both", |p| p.games.iter().all(|g| g.w().debug_village_tier(ax, az) == 2));
    p.settle();
    assert_eq!(p.games[1].count(bricks), 48, "the mason needs 16");
    // And what the village has no use for.
    give(w, "dirt", 5);
    p.settle();
    assert_eq!(p.games[1].count(w.debug_item_id("dirt")), 64);
    println!("longest frames: host {:?}, guest {:?}", p.games[0].worst, p.games[1].worst);
    let differ = |p: &Party| { let (h, g) = (p.games[0].w().debug_resident(), p.games[1].w().debug_resident()); h.iter().filter(|(k, v)| g.get(*k).is_some_and(|m| m != *v)).count() };
    println!("tier host {} guest {}, {} chunks differ", p.games[0].w().debug_village_tier(ax, az), p.games[1].w().debug_village_tier(ax, az), differ(&p));
    let tiers = (p.games[0].w().debug_village_tier(ax, az), p.games[1].w().debug_village_tier(ax, az), differ(&p));
    p.end();
    assert_eq!((tiers.0, tiers.2), (tiers.1, 0));
}

/// The host may take as long as it likes to answer, and the answer may get lost with the link:
/// what the woodcutter does not need comes back, also when a second gift from the same place
/// in the backpack was on its way before the first answer, and something else is there by now.
#[test]
fn logs_come_back_however_late_the_answer_is() {
    for lost in [false, true] {
        let mut p = Party::new(&format!("latelogs{lost}"), 1, 4242);
        let (x, _, z) = p.games[0].home();
        let (ax, az) = (0..).step_by(256).find_map(|r| {
            let (kind, ax, az, _) = bfcore::worldgen::worldgen_structure_near(x + r, z, 4242);
            (bfcore::worldgen::worldgen_settlement_near(ax, az, 1, 4242).is_some() && !bfcore::worldgen::worldgen_is_city(kind)).then_some((ax, az))
        }).unwrap();
        let s = bfcore::worldgen::worldgen_surface_height(ax, az, 4242);
        let g = p.games[1].w();
        g.debug_set_camera(ax as f32, s as f32 + 12.0, az as f32, 0.0, 0.0);
        let (logs, dirt) = (g.debug_item_id("oak_log"), g.debug_item_id("dirt"));
        let wall = |p: &Party| p.games[0].w().debug_villages().iter().map(|v| v.4).max().unwrap_or(0);
        // Two seconds there and two back, or only there and no way back.
        if lost { p.wifi[0].cut_to_guest = true; } else { p.wifi[0].delay_ms = 2000; }
        g.debug_clear_inventory();
        g.debug_set_selected(0);
        for _ in 0..2 {
            g.debug_give(logs, 64);
            assert_eq!(g.debug_inventory_slot(0), (logs, 64), "both from the same place");
            let i = g.debug_spawn_villager_role(ax, az, 4);
            assert!(g.debug_try_donation(i));
        }
        g.debug_give(dirt, 10);
        p.until(20.0, "the host has both gifts", |p| wall(p) == 62);
        for _ in 0..5 { p.step(); }
        assert_eq!((g.debug_item_count(logs), g.debug_inventory_slot(0)), (0, (dirt, 10)), "control: the answers are not here yet");
        if lost {
            p.until(20.0, "lost", |p| p.games[1].status().state == bf_net_state::BF_NET_LOST);
            p.wifi[0].cut_to_guest = false;
            p.until(20.0, "back", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED);
        }
        p.settle();
        assert_eq!((g.debug_item_count(logs), g.debug_owed(logs), g.debug_item_count(dirt)), (4, 0, 10), "128 logs for 62 places, lost: {lost}");
        p.end();
    }
}

/// Eight torches around a village: whoever puts them there, everybody's ward counts them once.
#[test]
fn torches_of_two_players_light_one_ward() {
    let mut p = Party::new("torches", 1, 4242);
    let (x, _, z) = p.games[0].home();
    let (_, ax, az) = bfcore::worldgen::worldgen_settlement_near(x, z, 64, 4242).unwrap();
    let s = bfcore::worldgen::worldgen_surface_height(ax, az, 4242);
    for g in &p.games { g.w().debug_set_camera(ax as f32, s as f32 + 12.0, az as f32, 0.0, 0.0); }
    let before = p.games[0].w().debug_village_lights(ax, az);
    for i in 0..5 { p.games[1].w().debug_place_torch(ax + i, s + 20, az); }
    for i in 0..2 { p.games[0].w().debug_place_torch(ax + i, s + 21, az); }
    let lights = |p: &Party| [0, 1].map(|i| p.games[i].w().debug_village_lights(ax, az));
    p.settle();
    let seven = lights(&p)[0];
    p.until(15.0, "the guest is told of seven", |p| lights(p)[1] == seven);
    // The last one while the link is gone.
    p.wifi[0].cut_to_guest = true; p.wifi[0].cut_to_host = true;
    p.until(15.0, "lost", |p| p.games[1].status().state == bf_net_state::BF_NET_LOST);
    p.games[1].w().debug_place_torch(ax + 7, s + 20, az);
    p.wifi[0].cut_to_guest = false; p.wifi[0].cut_to_host = false;
    p.until(20.0, "back", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED);
    p.settle();
    let eight = lights(&p)[0];
    p.until(15.0, "the guest is told of eight", |p| lights(p)[1] == eight);
    let colours = |p: &Party| [0, 1].map(|i| p.games[i].w().debug_region_sat(ax >> 4, az >> 4));
    p.until(15.0, "the colours come back for both", |p| colours(p).iter().all(|&c| c > 0.9));
    p.end();
    assert_eq!((before, seven, eight), (0, 7, 8));
}

/// A city leads roads to its neighbours once somebody has found it. The guest finds one far
/// from the host: both have it on the map, and the same roads.
#[test]
fn a_city_the_guest_finds() {
    let mut p = Party::new("city", 1, 4242);
    let (x, _, z) = p.games[0].home();
    let (cx, cz) = (2000..12000).step_by(500).find_map(|r| {
        bfcore::worldgen::worldgen_city_near((x + r) & 32767, z, 2000, 4242).map(|c| (c.1, c.2)).filter(|c| (c.0 - x).abs() > 1000)
    }).expect("a city");
    let before = [0, 1].map(|i| (p.games[i].w().debug_visited_village_count(), p.games[i].w().debug_road_route_count()));
    let s = bfcore::worldgen::worldgen_surface_height(cx, cz, 4242);
    p.games[1].w().debug_set_camera(cx as f32, s as f32 + 20.0, cz as f32, 0.0, 0.0);
    p.play(0.2);
    p.games[1].w().debug_visit_village(cx, cz);
    p.until(20.0, "on both maps", |p| p.games.iter().all(|g| g.w().debug_visited_village_count() > before[0].0));
    // The host comes to look, and the land must be the same.
    p.games[0].w().debug_set_camera(cx as f32, s as f32 + 20.0, cz as f32, 0.0, 0.0);
    p.play(4.0);
    p.settle();
    let after = [0, 1].map(|i| (p.games[i].w().debug_visited_village_count(), p.games[i].w().debug_road_route_count()));
    let (h, g) = (p.games[0].w().debug_resident(), p.games[1].w().debug_resident());
    let differ = h.iter().filter(|(k, v)| g.get(*k).is_some_and(|m| m != *v)).count();
    println!("{before:?} -> {after:?}, {differ} of {} chunks differ", h.len());
    p.end();
    assert!(after[0] == after[1] && after[0].1 > before[0].1, "{before:?} -> {after:?}");
    assert_eq!(differ, 0);
}

/// The wifi is gone for some minutes and both play on. The host builds a floor and walls where
/// the guest stands and touches nothing. Then they are together again.
#[test]
fn what_the_host_builds_while_the_guest_is_lost() {
    let mut p = Party::new("lostbuild", 1, 4242);
    let (x, _, z) = p.games[0].home();
    let (mut x, mut z) = (x, z);
    let w = p.games[0].w();
    let grass = |x: i32, z: i32| (-24..24).step_by(4).flat_map(|a| (-24..24).step_by(4).map(move |b| (a, b))).filter(|&(a, b)| w.debug_region_sat((x + a) >> 4, (z + b) >> 4) >= 0.5).count();
    let mut best = 0; let (hx, hz) = (x, z);
    for a in (-160..=160).step_by(20) { for b in (-160..=160).step_by(20) { let far = (a as i32).abs().max((b as i32).abs()) >= 60; let n = grass(hx + a, hz + b); if far && n > best { best = n; x = hx + a; z = hz + b; } } }
    println!("coloured {best} of 144 at {} {}", x - hx, z - hz);
    let s = bfcore::worldgen::worldgen_surface_height(x, z, 4242);
    let lawn = s + 12;
    for dx in -45..45 { for dz in -45..45 { p.games[0].w().debug_edit(x + dx, lawn, z + dz, 1); } }
    for g in &p.games { g.w().debug_set_camera(x as f32, s as f32 + 18.0, z as f32, 0.0, 0.0); }
    for _ in 0..200 { p.step(); }
    p.wifi[0].cut_to_guest = true; p.wifi[0].cut_to_host = true;
    p.until(15.0, "lost", |p| p.games[1].status().state == bf_net_state::BF_NET_LOST);
    let mut built = Vec::new();
    for dx in -30..30 { for dz in -30..30 {
        let g = lawn;
        for dy in 1..=6 { let q = (x + dx, g + dy, z + dz); p.games[0].w().debug_edit(q.0, q.1, q.2, world::BRICK); built.push(q); }
    } }
    let changed = p.games[1].w().debug_edited();
    let minutes: f64 = std::env::var("MINUTES").map_or(5.0, |m| m.parse().unwrap());
    for _ in 0..(minutes * 600.0) as i32 { for g in &mut p.games { g.frame_dt(0.1); } for w in &mut p.wifi { w.pump(); } }
    let wrong = |p: &Party| built.iter().filter(|q| p.games[0].w().debug_block_at(q.0, q.1, q.2) != world::BRICK).count();
    let alone = wrong(&p);
    assert!(p.games[1].w().debug_edited() == changed, "the friend's land changed by itself in the guest's game");
    println!("chunks the guest changed meanwhile {}, host {}", p.games[1].w().debug_edit_count(), p.games[0].w().debug_edit_count());
    p.wifi[0].cut_to_guest = false; p.wifi[0].cut_to_host = false;
    p.until(20.0, "back", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED && p.games[1].status().arrived >= 1.0);
    p.settle();
    let after = wrong(&p);
    let mut kinds = std::collections::BTreeMap::new();
    for q in &built { *kinds.entry(p.games[0].w().debug_block_at(q.0, q.1, q.2)).or_insert(0) += 1; }
    println!("{minutes} minutes apart: of {} blocks the host placed, {alone} were gone before the guest came back and {after} after; blocks there now {kinds:?}", built.len());
    p.end();
    assert_eq!(after, 0, "the guest did not touch anything");
}

/// The guest broke a barrel with a full backpack, so the host's things wait for room. Then the
/// host's game is started again.
#[test]
fn what_waits_for_room_when_the_host_restarts() {
    let mut p = Party::new("owedrestart", 1, 4242);
    let (gem, dirt) = (p.games[0].w().debug_item_id("crystal_shard"), p.games[0].w().debug_item_id("dirt"));
    let b = barrel_with(&mut p, gem, 40);
    p.games[1].w().debug_fill_inventory(dirt, 64);
    p.games[1].w().debug_break(b.x, b.y, b.z);
    p.settle();
    println!("waiting for room: {}, in the host's barrels {}", p.games[1].w().debug_owed(gem), in_barrel(&p, gem));
    assert_eq!(p.games[1].w().debug_owed(gem), 40);
    assert_eq!(p.games[0].save(), bf_result::BF_OK);
    p.wifi[0].cut_to_guest = true; p.wifi[0].cut_to_host = true;
    let dir = p.games[0].dir.clone();
    p.games.remove(0).close();
    let guest = p.games.remove(0);
    let mut p = Party { games: vec![guest], wifi: vec![] };
    p.until(15.0, "lost", |p| p.games[0].status().state == bf_net_state::BF_NET_LOST);
    let host = Game::load(&dir);
    let port = host.host();
    p.games.insert(0, host);
    p.games[1].join(port);
    p.until(15.0, "back", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED);
    p.games[1].w().debug_clear_inventory();
    p.settle();
    let sum = in_barrel(&p, gem) + p.games[1].count(gem) + p.games[0].count(gem);
    println!("afterwards there are {sum}");
    p.end();
    assert_eq!(sum, 40);
}

/// Host and guest break the same block at about the same time, and the guest's wifi goes just
/// then: something the guest built a moment earlier has not reached the host yet.
#[test]
fn a_block_that_only_the_guest_has() {
    let mut p = Party::new("ghost", 1, 4242);
    let (x, y, z) = p.games[0].home();
    let same = (x + 4, bfcore::worldgen::worldgen_surface_height(x + 4, z + 4, 4242), z + 4);
    let ghost = (x + 160, y + 25, z);
    println!("block both break is {}", p.games[0].w().debug_block_at(same.0, same.1, same.2));
    p.wifi[0].cut_to_host = true;
    p.games[1].w().debug_edit(ghost.0, ghost.1, ghost.2, world::BRICK);
    if std::env::var("CONTROL").is_err() { p.games[1].w().debug_break(same.0, same.1, same.2); }
    p.games[0].w().debug_break(same.0, same.1, same.2);
    p.until_heard(0, 1); // that the host broke it too
    p.wifi[0].cut_to_guest = true;
    p.until(20.0, "lost", |p| p.games[1].status().state == bf_net_state::BF_NET_LOST);
    p.wifi[0].cut_to_host = false; p.wifi[0].cut_to_guest = false;
    p.until(20.0, "back", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED && p.games[1].status().arrived >= 1.0);
    p.settle();
    let see = |p: &Party| [0, 1].map(|i| p.games[i].w().debug_block_at(ghost.0, ghost.1, ghost.2));
    let first = see(&p);
    // The host builds beside it.
    p.games[0].w().debug_edit(ghost.0 + 1, ghost.1, ghost.2, world::BRICK);
    p.settle();
    println!("host and guest see {first:?}, and after the host built beside it {:?}", see(&p));
    p.end();
    assert_eq!(first[0], first[1], "they see different blocks");
}

/// The host makes or loads another world: the guests were in the old one, and hear that it is
/// over at once.
#[test]
fn a_host_who_opens_another_world_ends_the_visit() {
    for load in [false, true] {
        let mut p = Party::new(&format!("otherworld{load}"), 1, 4242);
        assert_eq!(p.games[0].save(), bf_result::BF_OK);
        unsafe {
            let r = if load { bfcore::ffi::bf_world_load(p.games[0].e) } else { bfcore::ffi::bf_world_new(p.games[0].e, 99) };
            assert_eq!(r, bf_result::BF_OK);
        }
        let seconds = p.until(8.0, "it is over for the guest", |p| p.games[1].status().state == bf_net_state::BF_NET_HOST_LEFT);
        println!("after {seconds:.2} s");
        assert_eq!(p.games[0].status().state, bf_net_state::BF_NET_OFF);
        // Nothing the guest does now gets into the new world.
        let (x, y, z) = p.games[1].home();
        p.games[1].w().debug_edit(x, y + 9, z, world::BRICK);
        p.play(0.3);
        assert_ne!(p.games[0].w().debug_block_at(x, y + 9, z), world::BRICK);
        p.end();
    }
}

/// The guest puts something into a barrel that the host has just broken, and into one the host
/// has filled up. It comes back to the same place in the backpack.
#[test]
fn what_has_no_place_in_a_barrel_comes_back() {
    let mut p = Party::new("putback", 1, 4242);
    let (gem, dirt) = (p.games[0].w().debug_item_id("crystal_shard"), p.games[0].w().debug_item_id("dirt"));
    for full in [false, true] {
        let b = barrel_with(&mut p, gem, 0);
        let (h, g) = (p.games[0].w(), p.games[1].w());
        g.debug_clear_inventory();
        g.debug_give(dirt, 64);
        g.debug_give(gem, 40);
        p.wifi[0].delay_ms = 60;
        if full {
            h.debug_fill_inventory(dirt, 64);
            assert!((0..9).all(|i| h.chest_deposit(b, i)));
        } else {
            h.debug_break(b.x, b.y, b.z);
        }
        assert!(g.chest_deposit(b, 1), "for the guest it is still there, with room");
        assert_eq!(g.debug_item_count(gem), 0);
        p.settle();
        assert_eq!((g.debug_inventory_slot(1), in_barrel(&p, gem)), ((gem, 40), 0), "full: {full}");
        p.wifi[0].delay_ms = 0;
        h.debug_edit(b.x, b.y, b.z, world::AIR);
        p.settle();
    }
    p.end();
}

/// What a guest put into a barrel and gave to a villager while the link was gone never got
/// there. Leaving gives it back.
#[test]
fn leaving_gives_back_what_never_arrived() {
    for stop in [false, true] {
        let mut p = Party::new(&format!("giveback{stop}"), 1, 4242);
        let (gem, logs) = (p.games[0].w().debug_item_id("crystal_shard"), p.games[0].w().debug_item_id("oak_log"));
        let b = barrel_with(&mut p, gem, 0);
        p.wifi[0].cut_to_host = true;
        let (x, _, z) = p.games[0].home();
        let (_, ax, az) = bfcore::worldgen::worldgen_settlement_near(x, z, 64, 4242).unwrap();
        let g = p.games[1].w();
        g.debug_clear_inventory();
        g.debug_give(gem, 40);
        g.debug_give(logs, 30);
        assert!(g.chest_deposit(b, 0));
        g.debug_set_selected(1);
        let villager = g.debug_spawn_villager_role(ax, az, 4);
        assert!(g.debug_try_donation(villager));
        p.play(0.5);
        assert_eq!((g.debug_item_count(gem), g.debug_item_count(logs)), (0, 0), "control: on their way");
        if stop { p.games[1].stop(); } else { p.games[0].stop(); p.until(8.0, "the host has left", |p| p.games[1].status().state == bf_net_state::BF_NET_HOST_LEFT); }
        assert_eq!((g.debug_item_count(gem), g.debug_item_count(logs), in_barrel(&p, gem)), (40, 30, 0), "stop: {stop}");
        p.end();
    }
}

/// iPadOS takes the socket of an app in the background and says nothing. So it is closed on
/// the way there, and the port is free. On the way back it is ours again.
#[test]
fn the_socket_is_closed_in_the_background() {
    let mut p = Party::new("socket", 1, 4242);
    let port = p.wifi[0].host();
    let taken = || std::net::UdpSocket::bind(("0.0.0.0", port)).is_err();
    assert!(taken(), "control");
    unsafe { bfcore::ffi::bf_world_let_go(p.games[0].e); }
    assert!(!taken(), "the host still holds its port in the background");
    assert_eq!(unsafe { bfcore::ffi::bf_world_take_back(p.games[0].e) }, bf_result::BF_OK);
    p.settle();
    assert!(taken());
    assert_eq!(p.games[0].status().others, 1, "and the guest is still there");
    p.end();
}

/// The host does not do what no player could have done, and the guest sees what really is there.
#[test]
fn the_host_only_does_what_a_player_can_do() {
    let mut p = Party::new("reach", 1, 4242);
    let (x, y, z) = p.games[0].home();
    let sees = |p: &Party, at: (i32, i32, i32)| [0, 1].map(|i| p.games[i].w().debug_block_at(at.0, at.1, at.2));
    // From where they stand, and from too far away.
    let (near, far) = ((x + 100, y + 20, z), (x + 200, y + 20, z));
    let g = p.games[1].w();
    g.debug_edit(near.0, near.1, near.2, world::BRICK);
    g.debug_edit(far.0, far.1, far.2, world::BRICK);
    p.settle();
    assert_eq!((sees(&p, near), sees(&p, far)), ([world::BRICK; 2], [world::AIR; 2]));
    // Both build in one place at once: the first one stays. But leaves and water make way.
    p.wifi[0].delay_ms = 60;
    let (stone, leaf) = ((x + 5, y + 20, z), (x + 7, y + 20, z));
    p.games[0].w().debug_edit(stone.0, stone.1, stone.2, world::STONE);
    p.games[0].w().debug_edit(leaf.0, leaf.1, leaf.2, world::LEAF);
    g.debug_edit(stone.0, stone.1, stone.2, world::BRICK);
    g.debug_edit(leaf.0, leaf.1, leaf.2, world::BRICK);
    p.settle();
    assert_eq!((sees(&p, stone), sees(&p, leaf)), ([world::STONE; 2], [world::BRICK; 2]));
    p.end();
}

/// The guest alone, far from the host, takes a village from its first log to a fortress and
/// opens a gate. The host comes later and finds the same.
#[test]
fn a_fortress_far_from_the_host() {
    let mut p = Party::new("fortress", 1, 4242);
    let (x, _, z) = p.games[0].home();
    let (ax, az) = (0..60 * 60).find_map(|i| {
        let (kind, ax, az, _) = bfcore::worldgen::worldgen_structure_near(x + 1500 + i % 60 * 256, z + i / 60 * 256, 4242);
        let village = bfcore::worldgen::worldgen_settlement_near(ax, az, 1, 4242).is_some() && !bfcore::worldgen::worldgen_is_city(kind);
        (village && (ax - x).abs() > 1000).then_some((ax, az))
    }).expect("a village");
    let up = bfcore::worldgen::worldgen_surface_height(ax, az, 4242) as f32 + 12.0;
    p.games[1].w().debug_set_camera(ax as f32, up, az as f32, 0.0, 0.0);
    p.play(4.0);
    let mut packets = 0;
    for (name, npc, times) in [("oak_log", 4, 2), ("stone_brick", 5, 1), ("raw_iron", 6, 2)] {
        for _ in 0..times {
            packets = p.wifi[0].carried;
            let w = p.games[1].w();
            w.debug_clear_inventory();
            w.debug_give(w.debug_item_id(name), 64);
            w.debug_set_selected(0);
            let i = w.debug_spawn_villager_role(ax, az, npc);
            assert!(w.debug_try_donation(i));
            p.settle();
        }
    }
    let state = |p: &Party| [0, 1].map(|i| p.games[i].w().debug_villages().into_iter().find(|v| (v.0, v.1) == (ax & 32767, az & 32767)));
    let late = p.until(15.0, "a fortress for both", |p| { let s = state(p); s[0] == s[1] && s[0].is_some_and(|v| v.6) });
    packets = p.wifi[0].carried - packets;
    println!("the guest knew {late:.1} s and {packets} packets later, longest frames {:?}", [0, 1].map(|i| p.games[i].worst));
    let grown = state(&p);
    assert!(grown[0] == grown[1] && grown[0].is_some_and(|v| v.2 == 3 && v.6), "{grown:?}");
    let g = p.games[1].w();
    g.debug_set_camera((ax + 45) as f32, up, az as f32, 0.0, 0.0);
    let y = bfcore::worldgen::worldgen_surface_height(ax + 52, az, 4242) + 1;
    assert!(g.debug_toggle_fortress_gate(ax + 52, y, az));
    for _ in 0..60 { p.step(); } // a gate takes half a second of the game's time
    p.games[0].w().debug_set_camera(ax as f32, up, az as f32, 0.0, 0.0);
    p.games[1].w().debug_set_camera(ax as f32, up, az as f32, 0.0, 0.0);
    p.play(5.0);
    p.settle();
    let gate = [0, 1].map(|i| p.games[i].w().debug_block_at(ax + 52, y, az));
    let (h, g) = (p.games[0].w().debug_resident(), p.games[1].w().debug_resident());
    let differ: Vec<_> = h.iter().filter(|(k, v)| g.get(*k).is_some_and(|m| m != *v)).map(|(k, _)| *k).collect();
    println!("gate {gate:?}, {} of {} chunks differ", differ.len(), h.len());
    p.end();
    assert_eq!(gate, [world::AIR; 2]);
    assert!(differ.is_empty(), "{differ:?}");
    assert!(packets < 1000, "a fortress took {packets} packets, on a bad wifi that takes many seconds");
}
