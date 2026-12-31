mod party;
use bfcore::abi::*;
use bfcore::content::ContentRegistry;
use bfcore::net::NetChannel;
use bfcore::session::{NetRole, NetSession};
use bfcore::world::{self, World};
use bfcore::worldgen::{worldgen_surface_height, TerrainGen};
use party::*;
use std::cell::RefCell;
use std::rc::Rc;

type Out = Rc<RefCell<Vec<(u16, NetChannel, Vec<u8>)>>>;
fn msg(kind: u16, parts: &[&[u8]]) -> Vec<u8> { let mut d = kind.to_le_bytes().to_vec(); parts.iter().for_each(|p| d.extend_from_slice(p)); d }
fn hello(who: u64, visit: u64, answered: u32) -> Vec<u8> { msg(1, &[&who.to_le_bytes(), &visit.to_le_bytes(), &[0; 8], &answered.to_le_bytes()]) }
fn v3(p: (i32, i32, i32)) -> Vec<u8> { [p.0, p.1, p.2].iter().flat_map(|v| v.to_le_bytes()).collect() }
fn deed(n: u32, what: u8, p: (i32, i32, i32), more: &[u8]) -> Vec<u8> { msg(11, &[&n.to_le_bytes(), &v3(p), &[what], &v3(p), more]) }
fn stack(i: u16, n: u16) -> Vec<u8> { [i, n, 0xFFFF].iter().flat_map(|v| v.to_le_bytes()).collect() }
fn edit(n: u32, p: (i32, i32, i32), was: u16, now: u16) -> Vec<u8> { deed(n, 0, p, &[was.to_le_bytes(), now.to_le_bytes()].concat()) }

fn a_host() -> (World<'static>, NetSession, Out, (i32, i32, i32)) {
    let c = Box::leak(Box::new(ContentRegistry::new()));
    assert!(c.load(CONTENT));
    let mut w = World::new(Some(TerrainGen::new()));
    w.set_mode(bf_game_mode::BF_MODE_CREATIVE);
    w.set_content(c);
    w.init_world(4242);
    let mut s = NetSession::new(NetRole::Host);
    let out: Out = Default::default();
    let o = out.clone();
    s.set_sender(Box::new(move |p, ch, d| o.borrow_mut().push((p, ch, d.to_vec()))));
    s.install_edit_callback(&mut w);
    let (x, y, z, _) = w.get_player();
    (w, s, out, (x as i32, y as i32, z as i32))
}
fn answers(out: &Out, peer: u16) -> Vec<(u32, u8, u16, u8)> {
    out.borrow().iter().filter(|m| m.0 == peer && m.2[0] == 12 && m.2[1] == 0)
        .map(|m| (u32::from_le_bytes(m.2[2..6].try_into().unwrap()), m.2[6], u16::from_le_bytes([m.2[7], m.2[8]]), m.2[9])).collect()
}

/// A breaks a barrel. That is two deeds in two packets, and the second one got lost and comes a
/// moment later. Meanwhile B puts something in.
#[test]
fn a_barrel_filled_between_the_two_halves_of_breaking_it() {
    let (mut w, mut s, out, (x, y, z)) = a_host();
    let b = (x + 3, y + 6, z);
    w.debug_edit(b.0, b.1, b.2, world::CHEST);
    let p = at(b.0, b.1, b.2);
    while (0..9).any(|i| w.chest_take(p, i)) {}
    let gem = w.debug_item_id("crystal_shard");
    for g in [1u16, 2] { s.on_payload(g, NetChannel::ReliableOrdered, &hello(100 + u64::from(g), 0, 0), &mut w); }
    s.on_payload(1, NetChannel::ReliableOrdered, &deed(1, 3, b, &[]), &mut w);
    s.on_payload(2, NetChannel::ReliableOrdered, &deed(1, 2, b, &stack(gem, 20)), &mut w);
    s.on_payload(1, NetChannel::ReliableOrdered, &edit(2, b, world::CHEST, world::AIR), &mut w);
    let hidden: u16 = w.debug_chests().values().flatten().filter(|s| s.0 == gem).map(|s| s.1).sum();
    let block = w.debug_block_at(b.0, b.1, b.2);
    println!("block {block}, gems in it {hidden}");
    assert_eq!((block, hidden), (world::AIR, 0), "20 gems of the second guest are in a barrel that is not there");
    let back = out.borrow().iter().find(|m| m.0 == 2 && m.2[..2] == [12, 0]).map(|m| m.2[10..].to_vec());
    assert_eq!(back, Some(stack(gem, 20)), "the second guest has them back");
    // Nor does a barrel with things in it go away in any other way.
    w.debug_edit(b.0, b.1, b.2, world::CHEST);
    while (0..9).any(|i| w.chest_take(p, i)) {}
    s.on_payload(2, NetChannel::ReliableOrdered, &deed(2, 2, b, &stack(gem, 20)), &mut w);
    s.on_payload(1, NetChannel::ReliableOrdered, &edit(3, b, world::CHEST, world::BRICK), &mut w);
    assert_eq!(w.debug_block_at(b.0, b.1, b.2), world::CHEST);
    // Empty it may.
    s.on_payload(2, NetChannel::ReliableOrdered, &deed(3, 1, b, &[vec![0u8], stack(gem, 20)].concat()), &mut w);
    s.on_payload(1, NetChannel::ReliableOrdered, &edit(4, b, world::CHEST, world::BRICK), &mut w);
    assert_eq!(w.debug_block_at(b.0, b.1, b.2), world::BRICK);
}

/// Each number once: said again, out of order, after a new link, and up to the last one.
#[test]
fn each_number_is_done_once() {
    let (mut w, mut s, out, (x, y, z)) = a_host();
    let gem = w.debug_item_id("crystal_shard");
    let b = (x + 3, y + 6, z);
    w.debug_edit(b.0, b.1, b.2, world::CHEST);
    let p = at(b.0, b.1, b.2);
    while (0..9).any(|i| w.chest_take(p, i)) {}
    let inside = |w: &World| -> i32 { w.debug_chests().values().flatten().filter(|s| s.0 == gem).map(|s| i32::from(s.1)).sum() };
    let r = NetChannel::ReliableOrdered;
    s.on_payload(1, r, &hello(7, 0, 0), &mut w);
    // Again, out of order, skipped.
    for n in [1u32, 1, 3, 2, 3, 1, 4] { s.on_payload(1, r, &deed(n, 2, b, &stack(gem, 1)), &mut w); }
    println!("after 1 1 3 2 3 1 4: {} gems, answers {:?}", inside(&w), answers(&out, 1));
    assert_eq!(inside(&w), 3);
    // Back on a new link with what they had an answer to: gets the rest again.
    out.borrow_mut().clear();
    s.on_payload(2, r, &hello(7, 0, 1), &mut w);
    println!("back: {:?}, others {}", answers(&out, 2), s.peer_count());
    assert_eq!(answers(&out, 2).iter().map(|a| a.0).collect::<Vec<_>>(), [3, 4]);
    s.on_payload(2, r, &deed(4, 2, b, &stack(gem, 1)), &mut w);
    assert_eq!(inside(&w), 3);
    // Two at once with one identity: the later one stays, and the number goes on.
    s.on_payload(3, r, &hello(7, 0, 4), &mut w);
    s.on_payload(2, r, &deed(5, 2, b, &stack(gem, 1)), &mut w);
    assert_eq!((inside(&w), s.peer_count()), (3, 1), "the one who was replaced is not heard");
    // The last number there is.
    s.on_payload(3, r, &deed(u32::MAX, 2, b, &stack(gem, 1)), &mut w);
    s.on_payload(3, r, &deed(0, 2, b, &stack(gem, 1)), &mut w);
    s.on_payload(3, r, &deed(1, 2, b, &stack(gem, 1)), &mut w);
    println!("after the last number: {}", inside(&w));
    assert_eq!(inside(&w), 4);
    // Another host's session: remembers nothing, and does old high numbers.
    let mut s2 = NetSession::new(NetRole::Host);
    s2.set_sender(Box::new(|_, _, _| {}));
    s2.on_payload(1, r, &hello(7, 5, 40), &mut w);
    for n in [41u32, 42, 43] { s2.on_payload(1, r, &deed(n, 2, b, &stack(gem, 1)), &mut w); }
    assert_eq!(inside(&w), 7);
}


/// While the host's game is away the guest builds on land nobody touched, some way off. The host
/// starts again from its save.
#[test]
fn what_a_guest_built_while_the_host_restarted() {
    let mut p = Party::new("restart", 1, 4242);
    let (x, y, z) = p.games[0].home();
    assert_eq!(p.games[0].save(), bf_result::BF_OK);
    p.wifi[0].cut_to_guest = true; p.wifi[0].cut_to_host = true;
    let dir = p.games[0].dir.clone();
    p.games.remove(0).close();
    let mut p = Party { games: vec![p.games.remove(0)], wifi: std::mem::take(&mut p.wifi) };
    p.until(15.0, "lost", |p| p.games[0].status().state == bf_net_state::BF_NET_LOST);
    let spots: Vec<_> = [10, 25, 40, 55, 70, 100, 130, 150].iter().map(|&d| (x + d, worldgen_surface_height(x + d, z, 4242) + 1, z)).collect();
    for q in &spots { p.games[0].w().debug_edit(q.0, q.1, q.2, world::BRICK); }
    let host = Game::load(&dir);
    p.wifi[0].to = Some(host.host());
    p.games.insert(0, host);
    p.wifi[0].cut_to_guest = false; p.wifi[0].cut_to_host = false;
    p.wifi[0].delay_ms = 500;
    p.until(30.0, "back", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED);
    // The host has not heard of them yet, but the guest never sees their own blocks go.
    assert!(spots.iter().all(|q| p.games[1].w().debug_block_at(q.0, q.1, q.2) == world::BRICK));
    p.wifi[0].delay_ms = 0;
    p.settle();
    let see = |p: &Party| -> Vec<[u16; 2]> { spots.iter().map(|q| [0, 1].map(|i| p.games[i].w().debug_block_at(q.0, q.1, q.2))).collect() };
    println!("host and guest see {:?} (home y {y})", see(&p));
    // The guest walks there to look.
    p.games[1].w().debug_set_camera(spots[7].0 as f32, 90.0, z as f32, 0.0, 0.0);
    p.play(1.0);
    p.settle();
    let seen = see(&p);
    println!("after walking there   {seen:?}");
    p.end();
    assert!(seen.iter().all(|s| s[0] == s[1]), "they see different blocks");
    assert!(seen.iter().all(|s| s[0] == world::BRICK), "something the guest built is gone");
}

/// On a wifi with 100 ms each way: what does the guest see at a place they work on?
#[test]
fn nothing_flickers_while_the_answer_is_on_its_way() {
    let mut p = Party::new("flicker", 2, 4242);
    let (x, y, z) = p.games[0].home();
    p.wifi.iter_mut().for_each(|w| { w.delay_ms = 100; w.jitter_ms = 50; w.loss = 5; });
    let q = (x + 4, y + 5, z);
    let mut wanted = world::AIR;
    let mut wrong = 0;
    let mut dice = Dice(4711);
    for i in 0..1200 {
        if dice.one_in(6) {
            wanted = if wanted == world::AIR { [world::BRICK, world::GLOW, 3][dice.below(3) as usize] } else { world::AIR };
            p.games[1].w().debug_edit(q.0, q.1, q.2, wanted);
        }
        // Others build all around, enough for whole chunks now and then.
        if i % 40 == 0 { for d in 0..30 { p.games[0].w().debug_edit(q.0 + d % 6 + 1, q.1 + d / 6, q.2, if i % 80 == 0 { world::BRICK } else { world::AIR }); } }
        if dice.one_in(5) { p.games[2].w().debug_edit(q.0, q.1 + 1 + dice.below(3) as i32, q.2 + 1, world::GLOW); }
        p.step();
        if p.games[1].w().debug_block_at(q.0, q.1, q.2) != wanted { wrong += 1; }
    }
    p.settle();
    p.until_heard(2, 0);
    p.until_heard(0, 1);
    p.until_heard(0, 2);
    let end = [0, 1, 2].map(|i| p.games[i].w().debug_block_at(q.0, q.1, q.2));
    println!("in 1200 frames the guest saw something else {wrong} times; in the end all see {end:?}, wanted {wanted}");
    p.end();
    assert_eq!((wrong, end), (0, [wanted; 3]));
}

/// The things a guest sees: together never more than there are, also for a moment.
#[test]
fn nothing_shows_twice_while_the_answer_is_on_its_way() {
    let mut p = Party::new("twice", 1, 4242);
    let (x, y, z) = p.games[0].home();
    let gem = p.games[0].w().debug_item_id("crystal_shard");
    let b = at(x + 3, y + 10, z + 3);
    let w = p.games[0].w();
    w.debug_edit(b.x, b.y, b.z, world::CHEST);
    while (0..9).any(|i| w.chest_take(b, i)) {}
    w.debug_clear_inventory();
    p.settle();
    let g = p.games[1].w();
    g.debug_clear_inventory();
    g.debug_give(gem, 200);
    p.wifi[0].delay_ms = 100;
    let mut dice = Dice(99);
    let (mut most, mut least, mut blocked) = (0, 999, 0);
    for _ in 0..1500 {
        if dice.one_in(8) {
            if dice.one_in(2) { if !g.chest_take(b, dice.below(9) as usize) { blocked += 1; } } else { let s = (0..36).find(|&i| g.debug_inventory_slot(i).0 == gem); if let Some(s) = s { g.chest_deposit(b, s); } }
        }
        p.step();
        let shown: i32 = p.games[1].count(gem) + (0..9).map(|i| g.debug_chest_slot(b.x, b.y, b.z, i)).filter(|s| s.0 == gem).map(|s| i32::from(s.1)).sum::<i32>();
        most = most.max(shown); least = least.min(shown);
    }
    p.settle();
    println!("of 200 gems the guest saw between {least} and {most}; {blocked} takes from an empty place");
    let sum = p.games[1].count(gem) + p.games[0].w().debug_chests().values().flatten().filter(|s| s.0 == gem).map(|s| i32::from(s.1)).sum::<i32>();
    p.end();
    assert_eq!(sum, 200);
    assert!(most <= 200);
}



/// Joining over a bad wifi, again and again, while the host has work to do.
#[test]
fn joining_over_a_bad_wifi() {
    let mut p = Party::new("join", 1, 4242);
    let step_ms: u64 = std::env::var("FRAME_MS").map_or(8, |v| v.parse().unwrap());
    let (mut failed, mut slowest) = (0, 0.0f64);
    for n in 0..12u64 {
        // Whoever was here says goodbye: only eight can be here at once.
        p.wifi[0].loss = 0;
        p.games[1].stop();
        p.until(15.0, "they have left", |p| p.games[0].status().others == 0);
        let old = p.games.pop().unwrap();
        let d = old.dir.clone(); old.close(); let _ = std::fs::remove_dir_all(d);
        let host = p.wifi[0].host();
        p.wifi[0] = Wifi::new(host, 1000 + n).bad();
        p.games.push(Game::new_world(&scratch(&format!("join-{n}")), 900 + n));
        assert_eq!(p.games[1].join(p.wifi[0].port), bf_result::BF_OK);
        let t = std::time::Instant::now();
        let mut frames = 0;
        while p.games[1].status().state == bf_net_state::BF_NET_ASKING { p.step(); frames += 1; std::thread::sleep(std::time::Duration::from_millis(step_ms)); }
        let s = t.elapsed().as_secs_f64();
        slowest = slowest.max(s);
        println!("{n}: in after {s:.1} s, {frames} frames");
        if p.games[1].status().state != bf_net_state::BF_NET_JOINED { failed += 1; println!("{n}: {:?} after {s:.1} s and {frames} frames, host says {} others", p.games[1].status().state, p.games[0].status().others); }
    }
    println!("frames of {step_ms} ms more: {failed} of 12 did not get in; the slowest took {slowest:.1} s");
    p.end();
    assert_eq!(failed, 0);
}





/// On a wifi that is fine otherwise one single packet gets lost, each of the first ones in
/// turn, on the way there and on the way back. That costs a moment and no more.
#[test]
fn one_lost_packet_while_joining() {
    let host = Game::new_world(&scratch("one-host"), 4242);
    let port = host.host();
    let mut p = Party { games: vec![host], wifi: vec![] };
    let mut late = Vec::new();
    for nth in 0..=12usize {
        let (way, nth) = (nth / 7, nth % 7 + nth / 7); // 0 is none of them, then six each way
        let mut w = Wifi::new(port, 5);
        w.delay_ms = 5;
        if way == 0 { w.lose_to_host = nth; } else { w.lose_to_guest = nth; }
        p.wifi = vec![w];
        p.games.push(Game::new_world(&scratch(&format!("one-{way}-{nth}")), 900));
        assert_eq!(p.games[1].join(p.wifi[0].port), bf_result::BF_OK);
        // Counted in frames: how fast they are is up to this Mac.
        let mut frames = 0;
        while p.games[1].status().state == bf_net_state::BF_NET_ASKING { p.step(); frames += 1; }
        let state = p.games[1].status().state;
        println!("way {way}, packet {nth} lost: {state:?} after {frames} frames");
        if state != bf_net_state::BF_NET_JOINED || frames > 300 { late.push((way, nth, state, frames)); }
        let g = p.games.pop().unwrap();
        g.stop();
        for _ in 0..5 { p.step(); }
        let d = g.dir.clone(); g.close(); let _ = std::fs::remove_dir_all(d);
    }
    p.end();
    assert!(late.is_empty(), "{late:?}");
}

/// The guest's Mac is busy for some seconds right after asking, and the host gives them up.
#[test]
fn a_guest_who_is_slow_to_come_in() {
    for freeze in [3.0, 6.0, 8.0] {
        let mut host = Game::new_world(&scratch(&format!("slow-host{freeze}")), 4242);
        let port = host.host();
        let mut guest = Game::new_world(&scratch(&format!("slow-guest{freeze}")), 777);
        assert_eq!(guest.join(port), bf_result::BF_OK);
        guest.frame();
        let t = std::time::Instant::now();
        while t.elapsed().as_secs_f64() < freeze { host.frame(); std::thread::sleep(std::time::Duration::from_millis(10)); }
        let t = std::time::Instant::now();
        while guest.status().state == bf_net_state::BF_NET_ASKING { host.frame(); guest.frame(); std::thread::sleep(std::time::Duration::from_millis(10)); }
        let state = guest.status().state;
        println!("frozen for {freeze} s: {state:?} after another {:.1} s", t.elapsed().as_secs_f64());
        for g in [host, guest] { let d = g.dir.clone(); g.close(); let _ = std::fs::remove_dir_all(d); }
        assert_eq!(state, bf_net_state::BF_NET_JOINED, "frozen for {freeze} s");
    }
}

/// A wall comes where the guest stands, as a whole chunk and block by block. They are lifted
/// out of it, and so is the host when the guest builds.
#[test]
fn a_wall_where_somebody_stands() {
    let mut p = Party::new("wall", 1, 4242);
    let (x, _, z) = p.games[0].home();
    let inside = |p: &Party, i: usize| { let (x, y, z) = p.games[i].home(); [0, 1].iter().any(|d| p.games[i].w().debug_collide_solid(x, y - d, z)) };
    for (builder, stander) in [(0, 1), (1, 0)] {
        // The first block of a chunk goes as the whole chunk, the later ones one by one.
        let q = (x + 40, worldgen_surface_height(x + 40, z + 20 * builder as i32, 4242) + 20, z + 20 * builder as i32);
        p.games[builder].w().debug_set_camera(q.0 as f32 + 6.0, q.1 as f32 + 3.0, q.2 as f32, 0.0, 0.0);
        for n in 0..4 {
            let w = p.games[stander].w();
            w.debug_set_camera(q.0 as f32 + 0.5, (q.1 + 2 * n) as f32 + 1.62, q.2 as f32 + 0.5, 0.0, 0.0);
            p.games[builder].w().debug_edit(q.0, q.1 + 2 * n, q.2, world::BRICK);
            p.until(15.0, "it is there", |p| p.games[stander].w().debug_block_at(q.0, q.1 + 2 * n, q.2) == world::BRICK);
            assert!(!inside(&p, stander), "player {stander} sticks in block {n} of player {builder}");
        }
    }
    p.end();
}

/// Two players put a block in the same place at the same moment, in survival. There is only
/// one place, so one of them has the block back.
#[test]
fn the_block_that_came_second() {
    let mut p = Party::new("second", 1, 4242);
    let (x, _, z) = p.games[0].home();
    for (n, items) in [["stone_brick", "stone_brick"], ["stone_brick", "oak_planks"]].iter().enumerate() {
        let q = (x + 6, worldgen_surface_height(x + 6, z, 4242) + 8 + 6 * n as i32, z);
        for g in &p.games { g.w().set_mode(bf_game_mode::BF_MODE_SURVIVAL); g.w().debug_clear_inventory(); }
        for dx in -2..=2 { for dz in -2..=2 { p.games[0].w().debug_edit(q.0 + dx, q.1, q.2 + dz, 3); } }
        p.settle();
        let act: bf_action = unsafe { let mut a: bf_action = std::mem::zeroed(); a.kind = bf_action_kind::BF_ACT_PLACE; a };
        let ids = items.map(|i| p.games[0].w().debug_item_id(i));
        let look = |p: &Party| for g in &p.games { g.w().debug_set_camera(q.0 as f32 + 0.5, q.1 as f32 + 4.5, q.2 as f32 + 0.5, 0.0, -1.55); };
        for (g, id) in p.games.iter().zip(ids) { g.w().debug_give(id, 10); g.w().debug_set_selected(0); }
        look(&p);
        p.step();
        p.wifi[0].delay_ms = 100;
        look(&p);
        for g in &p.games { unsafe { bfcore::ffi::bf_input_action(g.e, &act); } }
        let count = |p: &Party| [0, 1].map(|i| p.games[i].count(ids[i]));
        assert_eq!(count(&p), [9, 9], "control: both have placed one");
        p.settle();
        let there = [0, 1].map(|i| p.games[i].w().debug_block_at(q.0, q.1 + 1, q.2));
        assert_eq!(count(&p), [9, 10], "{items:?}");
        assert!(there[0] == there[1] && there[0] == p.games[0].w().debug_block_at(q.0, q.1 + 1, q.2) && there[0] != world::AIR, "{there:?}");
        p.wifi[0].delay_ms = 0;
    }
    p.end();
}

/// A guest offers something no villager wants, thirty times, and all of it arrives in one
/// frame. The host's picture must not stand still for that.
#[test]
fn thirty_gifts_in_one_frame() {
    let (mut w, mut s, out, (x, _, z)) = a_host();
    let (ax, az) = (0..).step_by(256).find_map(|r| {
        let (kind, ax, az, _) = bfcore::worldgen::worldgen_structure_near(x + r, z, 4242);
        (bfcore::worldgen::worldgen_settlement_near(ax, az, 1, 4242).is_some() && !bfcore::worldgen::worldgen_is_city(kind)).then_some((ax & 32767, az & 32767))
    }).unwrap();
    s.on_payload(1, NetChannel::ReliableOrdered, &hello(7, 0, 0), &mut w);
    let (dirt, log) = (w.debug_item_id("dirt"), w.debug_item_id("oak_log"));
    for (what, first) in [(dirt, 1u32), (log, 31)] {
        for n in first..first + 30 { s.on_payload(1, NetChannel::ReliableOrdered, &deed(n, 4, (ax, 0, az), &[vec![4u8], stack(what, 2)].concat()), &mut w); }
        // What comes after a gift waits behind it.
        assert_eq!(answers(&out, 1).len() as u32, first, "one gift in this frame");
        for n in 1..30 { s.update(0.016, &mut w); assert_eq!(answers(&out, 1).len() as u32, first + n); }
        s.update(0.016, &mut w);
    }
    let all: Vec<u32> = answers(&out, 1).iter().map(|a| a.0).collect();
    assert_eq!(all, (1..=60).collect::<Vec<_>>(), "all of them, in order");
    assert_eq!(w.debug_villages().iter().find(|v| (v.0, v.1) == (ax, az)).map(|v| v.4), Some(30), "two logs for each piece of the wall");
}

/// The host takes only so much new land from guests at once. Then it says so.
#[test]
fn too_much_new_land_is_said_plainly() {
    let (mut w, mut s, out, (x, _, z)) = a_host();
    s.on_payload(1, NetChannel::ReliableOrdered, &hello(7, 0, 0), &mut w);
    for n in 0..520i32 {
        let q = ((x + 640 + n % 32 * 16) & 32767, 90, (z + n / 32 * 16) & 32767);
        s.on_payload(1, NetChannel::ReliableOrdered, &edit(n as u32 + 1, q, world::AIR, world::BRICK), &mut w);
        s.on_payload(1, NetChannel::ReliableOrdered, &msg(8, &[&[0; 4], &(n as u32 + 1).to_le_bytes()]), &mut w);
    }
    let said: Vec<String> = out.borrow().iter().filter(|m| m.2[0] == 12 && m.2.len() > 10).map(|m| String::from_utf8_lossy(&m.2[10..]).into_owned()).collect();
    assert_eq!(said.len(), 20, "{said:?}");
    assert!(said.iter().all(|t| t.contains("a lot of new land")), "{said:?}");
}

/// The host's game crashes a few seconds after a guest put something in a barrel: it is in
/// there. And it does not save all the time while they go on.
#[test]
fn a_crash_soon_after_a_guest_put_something_away() {
    let mut p = Party::new("soon", 1, 4242);
    let (x, y, z) = p.games[0].home();
    let gem = p.games[0].w().debug_item_id("crystal_shard");
    let b = at(x + 3, y + 10, z + 3);
    let w = p.games[0].w();
    w.debug_edit(b.x, b.y, b.z, world::CHEST);
    while (0..9).any(|i| w.chest_take(b, i)) {}
    w.debug_clear_inventory();
    p.settle();
    assert_eq!(p.games[0].save(), bf_result::BF_OK);
    let g = p.games[1].w();
    g.debug_clear_inventory();
    g.debug_give(gem, 20);
    // The files as a crash would leave them.
    let crash = |p: &Party| -> i32 {
        let copy = scratch("soon-crash");
        let _ = std::fs::remove_dir_all(&copy);
        std::fs::create_dir_all(&copy).unwrap();
        for (name, bytes, _) in folder(&p.games[0].dir) { if !name.contains("lock") { std::fs::write(format!("{copy}/{name}"), bytes).unwrap(); } }
        let again = Game::load(&copy);
        let n = again.w().debug_chests().values().flatten().filter(|s| s.0 == gem).map(|s| i32::from(s.1)).sum();
        again.close();
        let _ = std::fs::remove_dir_all(&copy);
        n
    };
    assert!(g.chest_deposit(b, 0));
    p.settle();
    assert_eq!(crash(&p), 0, "control: not saved in that moment");
    for _ in 0..5 * 60 { p.step(); }
    p.until(10.0, "written", |p| crash(p) == 20);
    // Ten seconds of the game with something every frame.
    let written = |p: &Party| folder(&p.games[0].dir).into_iter().find(|f| f.0 == "world.meta").unwrap().2;
    let (mut saves, mut last) = (0, written(&p));
    for i in 0..10 * 60 {
        if i % 2 == 0 { g.chest_take(b, 0); } else { (0..36).find(|&s| g.debug_inventory_slot(s).0 == gem).map(|s| g.chest_deposit(b, s)); }
        p.step();
        let now = written(&p);
        if now != last { saves += 1; last = now; }
    }
    println!("{saves} saves in ten seconds");
    p.end();
    assert!((2..=4).contains(&saves), "{saves} saves in ten seconds");
}

/// A guest's warp totem is on the host's map, and gone when they break it.
#[test]
fn a_guests_totem_is_on_the_hosts_map() {
    let mut p = Party::new("totem", 1, 4242);
    let (x, y, z) = p.games[1].home();
    for (block, on_the_map) in [(55, 1), (world::AIR, 0)] {
        p.games[1].w().debug_edit(x + 4, y + 9, z, block);
        p.settle();
        assert_eq!(p.games[0].w().debug_totem_count(), on_the_map);
    }
    p.end();
}

/// A village gets a road. The guest builds where it leads through before they have heard of
/// it, and in the end both see the same there, road and all.
#[test]
fn a_block_on_a_road_the_guest_has_not_heard_of() {
    let mut p = Party::new("road", 1, 4242);
    let (x, _, z) = p.games[0].home();
    let (ax, az) = (0..).step_by(256).find_map(|r| {
        let (kind, ax, az, _) = bfcore::worldgen::worldgen_structure_near(x + r, z, 4242);
        (bfcore::worldgen::worldgen_settlement_near(ax, az, 1, 4242).is_some() && !bfcore::worldgen::worldgen_is_city(kind)).then_some((ax, az))
    }).unwrap();
    let up = worldgen_surface_height(ax, az, 4242) as f32 + 14.0;
    for g in &p.games { g.w().debug_set_camera(ax as f32, up, az as f32, 0.0, 0.0); }
    p.play(4.0);
    p.settle();
    p.wifi[0].delay_ms = 300;
    p.games[0].w().debug_set_village_tier(ax, az, 2);
    let road = |x: i32, z: i32| p.games[0].w().debug_road_material_at(x & 32767, z & 32767) != world::AIR;
    let (rx, rz) = (20..60).flat_map(|r| (-r..=r).flat_map(move |t| [(r, t), (-r, t), (t, r), (t, -r)]))
        .map(|(dx, dz)| (ax + dx, az + dz)).find(|&(x, z)| road(x, z)).expect("a road");
    let s = worldgen_surface_height(rx, rz, 4242);
    p.games[1].w().debug_edit(rx, s + 5, rz, world::BRICK);
    p.settle();
    let column = |p: &Party, i: usize| -> Vec<u16> { (s - 6..s + 8).map(|y| p.games[i].w().debug_block_at(rx, y, rz)).collect() };
    let seen = [column(&p, 0), column(&p, 1)];
    p.end();
    assert_eq!(seen[0], seen[1]);
    assert!(seen[0].contains(&world::BRICK));
}

/// The wifi is so slow that an answer takes longer than the guest waits before they ask again.
/// A link on which the host answers must be given the time.
#[test]
fn a_very_slow_wifi_still_leads_back() {
    let mut p = Party::new("slowback", 1, 4242);
    p.wifi[0].cut_to_guest = true;
    p.wifi[0].cut_to_host = true;
    p.until(15.0, "lost", |p| p.games[1].status().state == bf_net_state::BF_NET_LOST);
    p.wifi[0].cut_to_guest = false;
    p.wifi[0].cut_to_host = false;
    p.wifi[0].delay_ms = 700;
    let after = p.until(30.0, "back", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED);
    println!("back after {after:.1} s");
    p.end();
}
