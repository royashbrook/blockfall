mod party;
use bfcore::abi::*;
use bfcore::world;
use party::*;

const WORLDS: [u64; 4] = [31337, 90210, 5, 777777];
fn compare(p: &Party) -> Vec<String> {
    let mut bad = Vec::new();
    let host = p.games[0].w().debug_edited();
    for (i, g) in p.games.iter().enumerate().skip(1) {
        let mine = g.w().debug_edited();
        for (k, v) in &host {
            match mine.get(k) {
                Some(m) if m == v => {}
                Some(m) => bad.push(format!("guest {i} chunk {k:?} differs ({} vs {} bytes)", v.len(), m.len())),
                None => bad.push(format!("guest {i} lacks chunk {k:?}")),
            }
        }
        for (k, v) in &mine { if !host.contains_key(k) {
            // Changed for the guest only: is it another chunk than the land it was?
            if g.w().debug_generate(k.0, k.1, k.2).as_ref() != Some(v) { bad.push(format!("guest {i} has chunk {k:?} the host never changed")); }
        } }
        let (hc, gc) = (p.games[0].w().debug_chests(), g.w().debug_chests());
        let (hv, gv) = (p.games[0].w().debug_villages(), g.w().debug_villages());
        if hv != gv { bad.push(format!("villages: host {hv:?} guest {i} {gv:?}")); }
        for (k, v) in &hc {
            // Nobody has told the guest: it is as the seed fills it, and there it must be the same.
            let rolled = || g.w().chest_slots(at(k.0, k.1, k.2)).map(|s| s.map(|s| (s.item, s.count, s.durability)).to_vec());
            if gc.get(k).map(|m| m.to_vec()).or_else(rolled).as_deref() != Some(&v[..]) { bad.push(format!("guest {i} chest {k:?}: host {v:?} guest {:?}", gc.get(k))); } }
    }
    bad
}

/// Random building and rummaging by three over a wifi that loses 15%, repeats and reorders,
/// with sleeping and links that break. In turn also with full backpacks, guests who quit and
/// others who join, and a host whose game is started again from its save.
/// SEED0, ROUNDS and MODE ask for others.
#[test]
fn random_building_converges() {
    let rounds: u64 = std::env::var("ROUNDS").map_or(4, |r| r.parse().unwrap());
    let first: u64 = std::env::var("SEED0").map_or(1, |r| r.parse().unwrap());
    for round in first..first + rounds {
        let mode = std::env::var("MODE").unwrap_or_else(|_| ["plain", "full", "quit", "restart"][(round % 4) as usize].into());
        let seed = WORLDS[(round / 4 % 4) as usize];
        let mut dice = Dice(round.wrapping_mul(0x9E3779B97F4A7C15) | 1);
        let mut p = Party::new(&format!("{mode}-{round}"), 2, seed);
        let (x, y, z) = p.games[0].home();
        // Six barrels; gems in them and in every backpack.
        let barrels: Vec<_> = (0..6).map(|i| at(x + 3 + i * 5, y + 12, z + 3)).collect();
        for b in &barrels { p.games[0].w().debug_edit(b.x, b.y, b.z, world::CHEST); while (0..9).any(|i| p.games[0].w().chest_take(*b, i)) {} }
        p.play(0.5);
        let gem = p.games[0].w().debug_item_id("crystal_shard");
        let coal = p.games[0].w().debug_item_id("iron_ingot");
        let brick_item = p.games[0].w().debug_item_id("iron_sword");
        for g in &p.games { g.w().debug_clear_inventory(); }
        p.games[0].w().debug_give(gem, 200);
        p.games[1].w().debug_give(coal, 150);
        p.games[2].w().debug_give(gem, 77);
        for _ in 0..3 { p.games[2].w().debug_give(brick_item, 1); }
        let total = |p: &Party, item: u16| -> i32 {
            let chests: i32 = p.games[0].w().debug_chests().values().flatten().filter(|s| s.0 == item).map(|s| i32::from(s.1)).sum();
            p.games.iter().map(|g| g.count(item)).sum::<i32>() + chests
        };
        let before = [gem, coal, brick_item].map(|i| total(&p, i));
        let mut quits = 0; let mut restarts = 0; let mut full = 0;
        // A village some way off, that all three help to grow.
        let (ax, az) = (0i32..4096).find_map(|n| {
            let (kind, ax, az, _) = bfcore::worldgen::worldgen_structure_near((x + n % 64 * 256) & 32767, (z + n / 64 * 256) & 32767, seed);
            (bfcore::worldgen::worldgen_settlement_near(ax, az, 1, seed).is_some() && !bfcore::worldgen::worldgen_is_city(kind)).then_some((ax, az))
        }).unwrap();
        let ay = bfcore::worldgen::worldgen_surface_height(ax, az, seed);
        let materials = ["oak_log", "stone_brick", "raw_iron"].map(|n| p.games[0].w().debug_item_id(n));
        let mut given = [0i32; 3];
        let mut torches = 0;
        for w in &mut p.wifi { w.loss = 15; w.dup = 5; w.delay_ms = 10; w.jitter_ms = 60; }
        for g in &mut p.games { g.worst = std::time::Duration::ZERO; }
        let mut story = Vec::new();
        for step in 0..2500 {
            let who = dice.below(3) as usize;
            let w = p.games[who].w();
            match dice.below(10) {
                0..=4 => {
                    // Close together, so they get in each other's way, and now and then far off.
                    let (dx, dy, dz) = (dice.below(12) as i32, dice.below(5) as i32, dice.below(12) as i32);
                    let far = if dice.one_in(12) { 400 * (1 + dice.below(6) as i32) } else { 0 };
                    let at = (x + 40 + dx + far, y + 12 + dy, z + dz);
                    w.debug_set_camera(at.0 as f32, at.1 as f32 + 10.0, at.2 as f32, 0.0, 0.0);
                    let b = [world::BRICK, world::GLOW, 3, 6, world::AIR, 9][dice.below(6) as usize];
                    let b = if std::env::var("DISTINCT").is_ok() { [[3u16, 4], [9, 10], [15, 29]][who][dice.below(2) as usize] } else { b };
                    w.debug_edit(at.0, at.1, at.2, b);
                }
                5 if std::env::var("DISTINCT").is_err() => {
                    let (dx, dz) = (dice.below(12) as i32, dice.below(12) as i32);
                    let s = bfcore::worldgen::worldgen_surface_height(x + 40 + dx, z + dz, seed);
                    w.debug_break(x + 40 + dx, s, z + dz);
                }
                6 | 7 => { w.chest_take(barrels[dice.below(6) as usize], dice.below(9) as usize); }
                5 | 8 => { let slot = dice.below(12) as usize; w.chest_deposit(barrels[dice.below(6) as usize], slot); }
                _ => {
                    if dice.one_in(4) {
                        w.debug_set_camera(ax as f32, ay as f32 + 12.0, az as f32, 0.0, 0.0);
                        if dice.one_in(5) || (mode == "full" && w.debug_item_count(w.debug_item_id("dirt")) > 0) {
                            w.debug_place_torch(ax - 20 + torches, ay + 30, az);
                            torches += 1;
                        } else {
                            let kind = dice.below(3) as usize;
                            let n = 1 + dice.below(40) as i32;
                            w.debug_give(materials[kind], n as u16);
                            given[kind] += n;
                            let slot = (0..36).find(|&i| w.debug_inventory_slot(i).0 == materials[kind]).unwrap();
                            w.debug_set_selected(slot as u8);
                            w.debug_clear_creatures();
                            let villager = w.debug_spawn_villager_role(ax, az, 4 + if dice.one_in(6) { dice.below(3) } else { kind as u64 } as i32);
                            assert!(w.debug_try_donation(villager));
                            w.debug_clear_creatures();
                        }
                    } else if dice.one_in(8) {
                        // Break a barrel with things in it, and put one back.
                        let b = barrels[dice.below(6) as usize];
                        w.debug_break(b.x, b.y, b.z);
                        story.push(format!("{step}: {who} breaks {b:?}"));
                    } else if dice.one_in(3) {
                        let b = barrels[dice.below(6) as usize];
                        if w.debug_block_at(b.x, b.y, b.z) == world::AIR { w.debug_edit(b.x, b.y, b.z, world::CHEST); story.push(format!("{step}: {who} places {b:?}")); }
                    }
                }
            }
            if dice.one_in(350) { let i = dice.below(2) as usize; p.wifi[i].cut_to_guest ^= true; story.push(format!("{step}: to guest {} cut {}", i + 1, p.wifi[i].cut_to_guest)); }
            if dice.one_in(350) { let i = dice.below(2) as usize; p.wifi[i].cut_to_host ^= true; story.push(format!("{step}: to host from {} cut {}", i + 1, p.wifi[i].cut_to_host)); }
            if dice.one_in(400) { // the iPad goes to the background and comes back
                let i = dice.below(3) as usize;
                unsafe { bfcore::ffi::bf_world_let_go(p.games[i].e); }
                p.play(dice.below(15) as f64 / 10.0);
                assert_eq!(unsafe { bfcore::ffi::bf_world_take_back(p.games[i].e) }, bf_result::BF_OK);
                story.push(format!("{step}: {i} was away"));
            }
            if mode == "full" && dice.one_in(60) {
                // A backpack that is full, or has room again.
                let w = p.games[who].w(); let dirt = w.debug_item_id("dirt");
                if w.debug_item_count(dirt) == 0 { w.debug_give(dirt, 64 * 36); full += 1; } else { for _ in 0..40 { if w.debug_item_count(dirt) > 0 { w.debug_remove_item(dirt, 64); } } }
            }
            if mode == "quit" && dice.one_in(300) {
                let i = 1 + dice.below(2) as usize;
                let old = std::mem::replace(&mut p.games[i], Game::new_world(&scratch(&format!("quit-{round}-{step}")), 900 + step));
                let d = old.dir.clone(); if dice.one_in(2) { p.wifi[i - 1].cut_to_host = true; } old.close(); let _ = std::fs::remove_dir_all(d);
                p.wifi[i - 1].cut_to_host = false; p.wifi[i - 1].cut_to_guest = false;
                assert_eq!(p.games[i].join(p.wifi[i - 1].port), bf_result::BF_OK);
                quits += 1;
                p.until(30.0, "a new guest", |p| p.games[i].status().state == bf_net_state::BF_NET_JOINED);
                p.games[i].w().debug_clear_inventory();
            }
            if mode == "restart" && dice.one_in(500) {
                // The host saves, and is gone without a word. It starts again from the save.
                assert_eq!(p.games[0].save(), bf_result::BF_OK);
                for w in &mut p.wifi { w.cut_to_guest = true; w.cut_to_host = true; }
                let dir = p.games[0].dir.clone();
                p.games.remove(0).close();
                std::thread::sleep(std::time::Duration::from_millis(30)); for _ in 0..3 { for w in &mut p.wifi { w.pump(); } std::thread::sleep(std::time::Duration::from_millis(80)); }
                let host = Game::load(&dir);
                let port = host.host();
                p.games.insert(0, host);
                p.games[0].w().debug_clear_inventory(); // its things do not matter here
                for w in &mut p.wifi { w.to = Some(port); w.cut_to_guest = false; w.cut_to_host = false; }
                restarts += 1;
                if dice.one_in(2) { p.until(40.0, "back", |p| p.games.iter().skip(1).all(|g| g.status().state == bf_net_state::BF_NET_JOINED)); }
            }
            if dice.one_in(3) { p.step(); }
        }
        for w in &mut p.wifi { w.cut_to_guest = false; w.cut_to_host = false; }
        p.until(40.0, "together again", |p| p.games.iter().skip(1).all(|g| { let s = g.status(); s.state == bf_net_state::BF_NET_JOINED && s.arrived >= 1.0 }) && p.games[0].status().others == 2);
        for w in &mut p.wifi { w.loss = 0; w.dup = 0; w.jitter_ms = 0; }
        // What was said is still on its way. This is how far behind a guest can be.
        let start = std::time::Instant::now();
        p.play(2.0);
        let mut bad = compare(&p);
        while !bad.is_empty() && start.elapsed().as_secs() < 30 {
            p.play(1.0);
            bad = compare(&p);
        }
        println!("   the same after {:.0} s", start.elapsed().as_secs_f64());
        p.play(2.0);
        bad.extend(compare(&p));
        let after = [gem, coal, brick_item].map(|i| total(&p, i));
        // Everything the village did not use is still somewhere.
        let village = p.games[0].w().debug_villages().into_iter().find(|v| (v.0, v.1) == ((ax & 32767), (az & 32767)));
        let (tier, lights, wood, progress, fortified) = village.map_or((0, 0, 0, 0, false), |v| (v.2, v.3, v.4, v.5, v.6));
        let used = [
            if tier >= 1 { 124 } else { wood * 2 },
            if tier >= 2 { 16 } else { progress },
            match tier { 0 | 1 => 0, 2 => progress, _ => 8 + if fortified { 32 } else { progress } },
        ];
        let left = materials.map(|m| total(&p, m));
        let hidden: i32 = p.games[0].w().debug_chests().iter().filter(|(k, _)| p.games[0].w().debug_block_at(k.0, k.1, k.2) != world::CHEST).flat_map(|c| c.1).filter(|s| [gem, coal, brick_item].contains(&s.0)).map(|s| i32::from(s.1)).sum();
        println!("   mode {mode} world {seed}: {quits} quits, {restarts} restarts, {full} times full, {hidden} things in barrels that are not there");
        let counts = mode != "quit" && mode != "restart";
        let fair = !counts || (0..3).all(|i| (given[i] - used[i] <= left[i]) && given[i] - used[i] + 60 >= left[i]) && i32::from(lights) == torches.min(8);
        println!("   village: tier {tier}, {lights} of {torches} torches, given {given:?}, used {used:?}, left {left:?}");
        println!("round {round}: {} chunks, {} events, items {before:?} -> {after:?}, {} differences, worst frame {:?}", p.games[0].w().debug_edit_count(), story.len(), bad.len(), p.games.iter().map(|g| g.worst.as_millis()).collect::<Vec<_>>());
        for b in bad.iter().take(12) { println!("   {b}"); }
        if !bad.is_empty() || (counts && before != after) || !fair { println!("   story {story:#?}"); }
        // What the host saves is what everybody saw.
        assert_eq!(p.games[0].save(), bf_result::BF_OK);
        let (chunks, chests, villages) = (p.games[0].w().debug_edited(), p.games[0].w().debug_chests(), p.games[0].w().debug_villages());
        let dir = p.games[0].dir.clone();
        let host = p.games.remove(0);
        host.close();
        let again = Game::load(&dir);
        assert!(again.w().debug_edited() == chunks, "the saved chunks differ");
        assert!(again.w().debug_chests() == chests, "the saved chests differ");
        assert!(again.w().debug_villages() == villages, "the saved villages differ");
        again.close();
        let _ = std::fs::remove_dir_all(&dir);
        p.end();
        assert!(bad.is_empty() && (!counts || before == after) && fair, "round {round}");
        assert!(mode == "full" || hidden == 0, "round {round}: {hidden} things are in barrels that are not there");
    }
}
