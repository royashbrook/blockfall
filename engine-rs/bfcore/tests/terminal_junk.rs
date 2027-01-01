//! Whatever is typed into the terminal (#368), and whatever the numbers are, the game goes on
//! and the world can be saved, opened and played.
//!
//! Longer: BF_LINES=20000 cargo test --release --test terminal_junk -- --nocapture
mod party;
use bfcore::abi::*;
use bfcore::numbers::TABLE;
use bfcore::world::BRICK;
use party::*;
use std::time::{Duration, Instant};

fn made(name: &str) -> (Game, String) {
    let dir = scratch(name);
    let _ = std::fs::remove_dir_all(&dir);
    let mut g = Game::new_world(&dir, 4242);
    (0..30).for_each(|_| g.frame());
    (g, dir)
}

/// One frame of a player who walks, jumps, looks around, hits and builds, and maybe digs.
fn frame(g: &mut Game, n: u64, digs: bool) -> bf_render_frame {
    let input = bf_frame_input {
        move_forward: if n % 90 < 60 { 1.0 } else { -1.0 },
        jump: u8::from(n % 50 < 5),
        sprint: u8::from(n % 200 < 50),
        look_yaw_delta: 0.02,
        look_pitch_delta: if n % 100 < 50 { -0.02 } else { 0.02 },
        ..unsafe { std::mem::zeroed() }
    };
    unsafe {
        let mut f: bf_render_frame = std::mem::zeroed();
        bfcore::ffi::bf_frame_begin(g.e, &input, 1.0 / 60.0);
        let act = |kind| bfcore::ffi::bf_input_action(g.e, &bf_action { kind, arg_i: 0, arg_j: 0, arg_k: 0 });
        match n % 40 {
            5 if digs => drop(act(bf_action_kind::BF_ACT_MINE_START)),
            25 => drop(act(bf_action_kind::BF_ACT_MINE_STOP)),
            30 => drop(act(bf_action_kind::BF_ACT_PLACE)),
            35 => drop(act(bf_action_kind::BF_ACT_ATTACK)),
            _ => {}
        }
        bfcore::ffi::bf_frame_acquire_render(g.e, &mut f);
        bfcore::ffi::bf_frame_end(g.e);
        f
    }
}

/// What the renderer gets is always something that can be painted.
fn can_be_painted(f: &bf_render_frame, what: &str) {
    let c = &f.camera;
    let all = [c.position.x, c.position.y, c.position.z, c.time_of_day, c.weather, c.local_sat, c.sun_dir.x, c.sun_dir.y, c.underwater];
    assert!(all.iter().chain(&c.view.m).chain(&c.proj.m).all(|v| v.is_finite()), "{what}: the camera {all:?}");
    assert!((0.0..=1.0).contains(&c.time_of_day) && (0.0..=1.0).contains(&c.local_sat) && (0.0..3.0).contains(&c.weather), "{what}: {all:?}");
    let entities = unsafe { std::slice::from_raw_parts(f.entities, f.entity_count as usize) };
    let wrong = entities.iter().find(|e| ![e.position.x, e.position.y, e.position.z, e.yaw, e.scale].iter().all(|v| v.is_finite()));
    assert!(wrong.is_none(), "{what}: a creature at {:?}", wrong.map(|e| (e.position.x, e.position.y, e.position.z, e.scale)));
}

/// It is saved, opened, played, and what was built is there.
fn opens_again(g: Game, dir: &str, built: &[(i32, i32, i32)], what: &str) -> Game {
    assert_eq!(g.save(), bf_result::BF_OK, "{what}");
    g.close();
    let mut g = Game::load(dir);
    assert!(g.w().lost().is_empty(), "{what}: {:?}", g.w().lost());
    stands(&g, built, what);
    for n in 0..5 {
        can_be_painted(&frame(&mut g, n, false), what);
    }
    g
}

fn stands(g: &Game, built: &[(i32, i32, i32)], what: &str) {
    for at in built {
        assert_eq!(g.w().debug_block_at(at.0, at.1, at.2), BRICK, "{what}: what was built at {at:?}");
    }
}

/// Something of the player's, so far east of home and so high above it.
fn build(g: &Game, far: i32, up: i32) -> (i32, i32, i32) {
    let home = g.w().map_markers()[0].pos;
    let at = ((home.x + far) & 32767, home.y + up, home.z);
    g.w().debug_edit(at.0, at.1, at.2, BRICK);
    at
}

/// Every number at its least, at its most, and in between. The world opens with it on, too.
#[test]
fn every_number_at_its_wildest() {
    let (mut g, dir) = made("wildest");
    let far = build(&g, 3000, 40); // where the player who digs never comes
    let more = std::env::var("BF_LINES").is_ok();
    let mut slow = Vec::new();
    let mut names: Vec<(String, f64, f64)> = TABLE.iter().map(|n| (n.name.to_string(), n.least, n.most)).collect();
    for kind in ["slime", "brown_bear", "fish", "villager", "dim_ramlord"] {
        names.extend([("speed", 0.0, 1e6), ("health", 1.0, 1e9), ("damage", 0.0, 1e9), ("size", 0.05, 100.0), ("often", 0.0, 1000.0)].map(|(e, a, b)| (format!("{kind}.{e}"), a, b)));
    }
    names.extend([("hard", 0.0, 1e9), ("drops", 0.0, 1000.0)].map(|(e, a, b)| (format!("stone.{e}"), a, b)));
    for (name, least, most) in names {
        for v in [least, most, (most / 1000.0).max(least)] {
            let what = format!("{name} = {v}");
            g.w().terminal_type(&format!("tp home; spawn 5 random; spawn 3 slime; set {name} {v}"));
            // In Survival it is about gravity and monsters, and in Creative about flying. Then
            // once more without digging, and what was built near home stays as it is.
            let mut built = vec![far];
            for (mode, digs) in [(bf_game_mode::BF_MODE_SURVIVAL, true), (bf_game_mode::BF_MODE_CREATIVE, true), (bf_game_mode::BF_MODE_SURVIVAL, false)] {
                g.w().set_mode(mode);
                if !digs {
                    g.w().terminal_type("tp home");
                    frame(&mut g, 25, false); // lets go of what was dug
                    built.extend([build(&g, 6, 0), build(&g, 6, 1), build(&g, 9, 12)]);
                }
                let t = Instant::now();
                let mut n = 0;
                while n < if more { 200 } else { 40 } && t.elapsed() < Duration::from_secs(4) {
                    can_be_painted(&frame(&mut g, n, digs), &what);
                    n += 1;
                }
                stands(&g, &built, &what);
                let ms = t.elapsed().as_secs_f64() * 1000.0 / n as f64;
                if ms > 60.0 {
                    slow.push(format!("{what}: {ms:.0} ms a frame"));
                }
            }
            assert!(g.w().get_number(&name).is_some());
            g = opens_again(g, &dir, &built, &what);
            g.w().terminal_type("reset all; kill all");
            (0..200).for_each(|n| if g.w().terminal_is_busy() { frame(&mut g, n, false); std::thread::sleep(Duration::from_millis(1)); });
            assert_eq!(g.w().numbers_changed(), 0, "{what}");
        }
    }
    println!("slow frames:\n{}", slow.join("\n"));
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
}

/// Lines out of the words that mean something, wild numbers, and noise.
fn line(dice: &mut Dice, words: &[String]) -> String {
    let some = |dice: &mut Dice, all: &[&str]| all[dice.below(all.len() as u64) as usize].to_string();
    let number = |dice: &mut Dice| match dice.below(9) {
        0 => some(dice, &["0", "-1", "nan", "inf", "-inf", "1e999", "1e300", "-1e300", "1e-300", "0.0000001", "-0", "--5", "1,000", "½"]),
        1 => format!("{}e{}", dice.below(10), dice.below(40)),
        2 => format!("-{}", dice.below(1000)),
        3 => format!("rand {} {}", dice.below(50), dice.below(50)),
        4 => format!("{}.{}", dice.below(100), dice.below(100)),
        5 => format!("~{}", dice.below(30)),
        _ => format!("{}", dice.below(40)),
    };
    let n = dice.below(7);
    let mut out = match dice.below(12) {
        0 => format!("repeat {} ", number(dice)),
        1 => format!("after {}s ", number(dice)),
        2 => format!("n{} = ", dice.below(60)),
        _ => String::new(),
    };
    for _ in 0..=n {
        let word = match dice.below(10) {
            0..=4 => words[dice.below(words.len() as u64) as usize].clone(),
            5..=7 => number(dice),
            8 => some(dice, &[";", "=", ";;", "a", "b", "there", "here", "all", "random", "me", "on", "off", "stop", "rain", "é", "🐸", "\u{0}", "'", "\"", "../../x", "$(ls)", "%s%n"]),
            _ => format!("n{}", dice.below(60)),
        };
        out += &word;
        out += if dice.one_in(12) { "" } else if dice.one_in(6) { "; " } else { " " };
    }
    // Twenty of a kind are enough here. Thousands of them are another test.
    if out.contains("spawn") && dice.below(4) > 0 {
        out = format!("spawn {} random", dice.below(20));
    }
    out
}

#[test]
fn random_lines_by_the_thousand() {
    let lines = std::env::var("BF_LINES").ok().and_then(|v| v.parse().ok()).unwrap_or(1500);
    let (mut g, dir) = made("junk");
    let house = build(&g, 3000, 40); // the player here digs as well
    let mut words = g.w().terminal_complete("").1;
    words.retain(|w| w != "crash"); // it would work
    let commands = words.clone();
    words.extend(g.w().all_number_names().into_iter().step_by(3));
    words.extend(["frog", "slime", "glass", "stone", "sand", "water", "torch", "please"].map(String::from));
    // Commands as often as everything else together.
    let times = words.len() / commands.len();
    (0..times).for_each(|_| words.extend(commands.iter().cloned()));
    let mut dice = Dice(0xB10C_FA11);
    let (start, mut slowest) = (Instant::now(), (Duration::ZERO, String::new()));
    for i in 0..lines as u64 {
        let text = line(&mut dice, &words);
        g.w().terminal_type(&text);
        for n in 0..3 {
            let t = Instant::now();
            can_be_painted(&frame(&mut g, i * 3 + n, true), &text);
            if t.elapsed() > slowest.0 {
                slowest = (t.elapsed(), text.clone());
            }
        }
        // It must not become so much that nothing else gets its turn.
        if g.w().debug_creature_count() > 400 {
            g.w().terminal_type("stop");
            g.w().terminal_type("kill all");
        }
        if i % 250 == 249 {
            g.w().terminal_type("stop");
            g.w().debug_edit(house.0, house.1, house.2, BRICK); // a boom may have been here
            g = opens_again(g, &dir, &[house], &format!("line {i}: {text}"));
            assert!(g.w().debug_edit_count() <= 20_100, "{} chunks", g.w().debug_edit_count());
            g.w().terminal_type("reset all; tp home");
        }
    }
    println!("{lines} lines in {:.0?}. The slowest frame, {:.0?}, was in: {}", start.elapsed(), slowest.0, slowest.1);
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
}

/// A save stays small enough, however much is filled. (It writes 20,000 files, so it takes a
/// while. The limit itself has a quick test in world/terminal/tests.rs.)
#[test]
#[ignore = "takes minutes: cargo test --release --test terminal_junk a_save -- --ignored --nocapture"]
fn a_save_does_not_grow_for_ever() {
    let (mut g, dir) = made("grows");
    let mut refused = false;
    for i in 0..80 {
        let (x, z) = (i % 40 * 800, 200 + i / 40 * 800);
        g.w().terminal_type(&format!("fill {x} 0 {z} {} 15 {} random", x + 249, z + 249));
        for n in 0..60_000 {
            if !g.w().terminal_is_busy() {
                break;
            }
            frame(&mut g, n, true);
            std::thread::sleep(Duration::from_millis(1)); // the disk is not a frame
        }
        refused |= g.w().terminal_lines(0).any(|l| l.text.contains("its save would get too big"));
    }
    let edits = g.w().debug_edit_count();
    assert_eq!(g.save(), bf_result::BF_OK);
    let size: u64 = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.metadata().unwrap().len()).sum();
    println!("{edits} chunks, {} MB", size >> 20);
    assert!(refused && edits <= 20_010, "{edits} chunks");
    assert!(size < 150 << 20, "{} MB", size >> 20);
    let t = Instant::now();
    g.close();
    let g = Game::load(&dir);
    println!("opening it takes {:.1?}", t.elapsed());
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
}
