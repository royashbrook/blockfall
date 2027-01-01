//! Colour that comes back is there for everyone in the world (#364), whoever placed the torch,
//! and also for who comes later.
mod party;
use bfcore::abi::*;
use bfcore::worldgen::*;
use party::*;

const SEED: u64 = 4242;

/// Everybody next to the first village of the host's world.
fn gather(name: &str, guests: usize) -> (Party, (i32, i32)) {
    let mut p = Party::new(name, guests, SEED);
    let village = p.games[0].w().debug_first_village().expect("it begins grey");
    for g in &p.games {
        assert_eq!(g.w().debug_first_village(), Some(village), "the guest is in the same story");
    }
    p.play(1.0);
    (p, village)
}

fn put(p: &Party, who: usize, village: (i32, i32), n: i32) -> (f32, f32) {
    let (x, z) = (village.0 - 20 + n * 6, village.1 + if n % 2 == 0 { 12 } else { -12 });
    p.games[who].w().debug_place_torch(x, worldgen_surface_height(x, z, SEED) + 20, z);
    (x as f32 + 0.5, z as f32 + 0.5)
}

fn colours(p: &Party, at: (f32, f32)) -> Vec<f32> {
    p.games.iter().map(|g| g.w().debug_colour_at(at.0, at.1)).collect()
}

#[test]
fn everyone_sees_the_colour_come_back_whoever_placed_the_torch() {
    let (mut p, village) = gather("wake", 2);
    let far = (village.0 as f32 + 70.0, village.1 as f32);
    assert!(colours(&p, far).iter().all(|&c| c < 0.3), "grey for all: {:?}", colours(&p, far));
    // One, two and three take turns.
    for n in 0..7 {
        let at = put(&p, n as usize % 3, village, n);
        p.until(20.0, "a patch for everyone", |p| colours(p, at).iter().all(|&c| c > 0.95));
    }
    assert!(colours(&p, far).iter().all(|&c| c < 0.3), "and only there");
    assert!(p.games.iter().all(|g| !g.w().debug_waking()));
    put(&p, 1, village, 7);
    p.until(20.0, "the wave at the host and at both guests", |p| p.games.iter().all(|g| g.w().debug_waking() || g.w().debug_region_sat(village.0 >> 4, village.1 >> 4) == 1.0));
    p.until(30.0, "all the land in colour", |p| colours(p, far).iter().all(|&c| c == 1.0));
    p.until(30.0, "villagers with everyone", |p| p.games.iter().all(|g| g.w().debug_villager_count() == 3));
    p.play(3.0);
    assert!(colours(&p, far).iter().all(|&c| c == 1.0), "and it stays");
    let quests: Vec<u32> = p.games.iter().map(|g| g.w().debug_active_quest()).collect();
    assert_eq!(quests, [202, 202, 202], "everyone goes on to the next village");
    p.end();
}

#[test]
fn who_comes_later_finds_the_colour_there() {
    let host = Game::new_world(&scratch("later-host"), SEED);
    let port = host.host();
    let village = host.w().debug_first_village().unwrap();
    let mut p = Party { games: vec![host], wifi: Vec::new() };
    p.play(1.0);
    let mut patches = Vec::new();
    for n in 0..3 {
        patches.push(put(&p, 0, village, n));
    }
    let enter = |p: &mut Party, name: &str| {
        let g = Game::new_world(&scratch(name), 999);
        p.wifi.push(Wifi::new(port, 5));
        assert_eq!(g.join(p.wifi.last().unwrap().port), bf_result::BF_OK);
        p.games.push(g);
        p.until(20.0, "in", |p| p.games.last().unwrap().status().state == bf_net_state::BF_NET_JOINED);
        p.until(20.0, "and told", |p| p.games.last().unwrap().w().debug_village_lights(village.0, village.1) > 0);
    };
    enter(&mut p, "later-a");
    for &at in &patches {
        assert!(p.games[1].w().debug_colour_at(at.0, at.1) > 0.95, "a patch from before is there at once");
    }
    assert!(!p.games[1].w().debug_waking());
    for n in 3..8 {
        put(&p, 0, village, n);
    }
    p.until(30.0, "awake for both", |p| p.games.iter().all(|g| g.w().debug_region_sat(village.0 >> 4, village.1 >> 4) == 1.0));
    enter(&mut p, "later-b");
    assert_eq!(p.games[2].w().debug_region_sat(village.0 >> 4, village.1 >> 4), 1.0, "in colour from the first moment");
    assert!(!p.games[2].w().debug_waking(), "without a second wave");
    p.end();
}

/// The things on the way to the next village are the same for all, and so is what was woken.
#[test]
fn everyone_sees_what_was_woken_on_the_way() {
    let (mut p, _) = gather("way", 2);
    let trail = p.games[0].w().debug_trail();
    assert!(trail.len() >= 2 && p.games.iter().all(|g| g.w().debug_trail() == trail), "{trail:?}");
    for (who, s) in [(2, trail[0]), (0, trail[1])] {
        // Near enough for the host to believe it.
        p.games[who].w().debug_set_camera(s.at.0 as f32 + 0.5, s.ground as f32 + 20.0, s.at.1 as f32 + 9.5, 0.0, 0.0);
        p.play(0.5);
        p.games[who].w().debug_place_torch(s.at.0, s.ground + 1, s.at.1);
        let at = (s.middle.0 as f32, s.middle.1 as f32);
        p.until(20.0, "its colour for everyone", |p| colours(p, at).iter().all(|&c| c > 0.95));
        let ((x, y, z), awake, _) = s.blocks(SEED).into_iter().find(|b| b.0 .1 > s.ground).unwrap();
        // Whoever is far away hears of the blocks as well.
        p.until(20.0, "and awake for everyone", |p| p.games.iter().all(|g| g.w().debug_block_at(x, y, z) == awake));
    }
    // And for who comes later, whose game does not know the way yet when it hears of this.
    let late = Game::new_world(&scratch("way-late"), 5);
    let port = p.wifi[0].host();
    p.wifi.push(Wifi::new(port, 9));
    assert_eq!(late.join(p.wifi[2].port), bf_result::BF_OK);
    p.games.push(late);
    for s in [trail[0], trail[1]] {
        p.until(60.0, "its colour for who comes later", |p| p.games[3].w().debug_colour_at(s.middle.0 as f32, s.middle.1 as f32) > 0.95);
    }
    p.end();
}

/// The reward for waking the village comes once, also when the host quits and comes back. Who
/// comes when it is awake already goes on with the next village.
#[test]
fn a_guest_is_rewarded_once() {
    let (mut p, village) = gather("once", 1);
    for n in 0..8 {
        put(&p, 0, village, n);
    }
    let torch = p.games[1].w().debug_item_id("torch");
    p.until(30.0, "the reward for the guest", |p| p.games[1].count(torch) >= 8);
    p.until(30.0, "awake", |p| p.games.iter().all(|g| g.w().debug_region_sat(village.0 >> 4, village.1 >> 4) == 1.0));
    let had = p.games[1].count(torch);
    assert_eq!(p.games[0].save(), bf_result::BF_OK);
    p.wifi[0].cut_to_guest = true;
    p.wifi[0].cut_to_host = true;
    let dir = p.games[0].dir.clone();
    p.games.remove(0).close();
    let mut p = Party { games: vec![p.games.remove(0)], wifi: std::mem::take(&mut p.wifi) };
    p.until(15.0, "lost", |p| p.games[0].status().state == bf_net_state::BF_NET_LOST);
    let host = Game::load(&dir);
    p.wifi[0].to = Some(host.host());
    p.games.insert(0, host);
    p.wifi[0].cut_to_guest = false;
    p.wifi[0].cut_to_host = false;
    p.until(30.0, "back, and on the way to the next village", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED && p.games[1].w().debug_active_quest() == 202);
    p.play(2.0);
    assert_eq!(p.games[1].count(torch), had, "no second reward");
    p.end();
}

/// A world from before #364 has its colour around home, also for a guest.
#[test]
fn a_guest_sees_the_colour_of_an_old_world() {
    let dir = scratch("oldhost");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for f in std::fs::read_dir(format!("{}/tests/worlds/0.1.0", env!("CARGO_MANIFEST_DIR"))).unwrap().flatten() {
        std::fs::copy(f.path(), format!("{dir}/{}", f.file_name().to_str().unwrap())).unwrap();
    }
    let host = Game::load(&dir);
    let port = host.host();
    let guest = Game::new_world(&scratch("oldguest"), 5);
    let wifi = Wifi::new(port, 7);
    assert_eq!(guest.join(wifi.port), bf_result::BF_OK);
    let mut p = Party { games: vec![host, guest], wifi: vec![wifi] };
    p.until(20.0, "in", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED);
    let homes = |p: &Party| p.games.iter().map(|g| g.w().map_markers()[0].pos).map(|h| (h.x, h.z)).collect::<Vec<_>>();
    assert_eq!(homes(&p), [(1135, 331); 2], "the same home");
    let sat = |p: &Party, x: i32, z: i32| p.games.iter().map(|g| g.w().debug_region_sat(x >> 4, z >> 4)).collect::<Vec<_>>();
    p.until(20.0, "colour at home, and at the village with eight torches", |p| {
        sat(p, 1135, 331) == [1.0; 2] && sat(p, 1765, 435) == [1.0; 2]
    });
    assert!(sat(&p, 926, 32273).iter().all(|&s| s < 0.5), "grey is grey for both");
    // A glow block brings back a piece of land. Everyone has to see that too.
    let land = (5000, 5000);
    assert!(sat(&p, land.0, land.1).iter().all(|&s| s < 0.5));
    let w = p.games[1].w();
    let y = worldgen_surface_height(land.0, land.1, 24);
    w.debug_set_camera(land.0 as f32 + 0.5, y as f32 + 30.0, land.1 as f32 + 0.5, 0.0, 0.0);
    p.play(0.5);
    p.games[1].w().debug_edit(land.0, y + 28, land.1, bfcore::world::GLOW);
    p.until(20.0, "the land around a guest's glow block", |p| sat(p, land.0, land.1) == [1.0; 2]);
    p.end();
}
