//! However the game dies while somebody plays with the terminal (#368), the world opens again
//! with everything the player built, and the numbers that were on are off.
//!
//! The game plays in another process, which really dies: this same program, asked to run
//! only `the_game_that_dies`. Longer: BF_CRASHES=200 cargo test --release --test terminal_crash
mod party;
use bfcore::abi::*;
use bfcore::world::{LineKind, BRICK};
use party::*;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

const SEED: u64 = 4242;

/// What the player built, 60 blocks of it. The wild commands happen far from here.
fn house(g: &Game) -> Vec<(i32, i32, i32)> {
    let home = g.w().map_markers()[0].pos;
    (0..60).map(|i| (home.x + 3 + i % 5, home.y + 20 + i / 20, home.z + i / 5 % 4)).collect()
}

fn said(g: &Game) -> String {
    g.w().terminal_lines(0).map(|l| l.text.clone()).collect::<Vec<_>>().join("\n")
}

/// The folder as it is now, for a game that did not see the end of the other one.
fn as_if_it_died(dir: &str) -> String {
    let copy = format!("{dir}-died");
    let _ = std::fs::remove_dir_all(&copy);
    std::fs::create_dir_all(&copy).unwrap();
    folder(dir).into_iter().for_each(|(name, bytes, _)| std::fs::write(format!("{copy}/{name}"), bytes).unwrap());
    copy
}

fn run(g: &mut Game, line: &str) {
    g.w().terminal_type(line);
    for _ in 0..3000 {
        if !g.w().terminal_is_busy() {
            return;
        }
        g.frame();
        std::thread::sleep(Duration::from_micros(500));
    }
    panic!("`{line}` never ends");
}

fn made_world(name: &str) -> String {
    let dir = scratch(name);
    let _ = std::fs::remove_dir_all(&dir);
    let mut g = Game::new_world(&dir, SEED);
    for (x, y, z) in house(&g) {
        g.w().debug_edit(x, y, z, BRICK);
    }
    (0..30).for_each(|_| g.frame());
    assert_eq!(g.save(), bf_result::BF_OK);
    g.close();
    dir
}

/// Another process that plays in this world and types these lines.
fn child(dir: &str, lines: &str) -> Child {
    Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "the_game_that_dies", "--nocapture"])
        .env("BF_DIES_IN", dir)
        .env("BF_DIES_OF", lines)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
#[ignore = "only runs inside the other tests here"]
fn the_game_that_dies() {
    let Ok(dir) = std::env::var("BF_DIES_IN") else { return };
    let mut g = Game::load(&dir);
    let (x, y, z) = g.home();
    g.w().terminal_type(&format!("tp {} {} {}", x + 400, y + 30, z));
    (0..30).for_each(|_| g.frame());
    let input = bf_frame_input { move_forward: 1.0, look_yaw_delta: 0.01, ..unsafe { std::mem::zeroed() } };
    loop {
        for line in std::env::var("BF_DIES_OF").unwrap().split('\n') {
            g.w().terminal_type(line);
            for _ in 0..8 {
                unsafe { bfcore::ffi::bf_frame_begin(g.e, &input, 1.0 / 60.0) };
                g.frame();
            }
        }
    }
}

/// The world opens, the house stands, the numbers are off, and it can be played and saved.
/// Returns how many numbers it offers.
fn is_fine(dir: &str, what: &str) -> usize {
    let were_on = std::path::Path::new(&format!("{dir}/numbers.on")).exists();
    let mut g = Game::load(dir);
    assert!(g.w().lost().is_empty(), "{what}: lost {:?}", g.w().lost());
    for (x, y, z) in house(&g) {
        assert_eq!(g.w().debug_block_at(x, y, z), BRICK, "{what}: the house at {x} {y} {z}");
    }
    assert_eq!(g.w().numbers_changed(), 0, "{what}: the numbers are off");
    let offered = g.w().numbers_offered();
    if offered > 0 {
        assert!(said(&g).contains("`putback` puts them back"), "{what}: {}", said(&g));
        // Offered since an earlier time, the terminal says it and nothing pops up.
        assert_eq!(g.w().debug_ach_toast().contains("stopped by accident"), were_on, "{what}");
    }
    let slowest = (0..120).map(|_| { let t = std::time::Instant::now(); g.frame(); t.elapsed() }).max().unwrap();
    assert!(slowest < Duration::from_secs(5), "{what}: a frame took {slowest:?}");
    let (x, y, z, _) = g.w().get_player();
    assert!(x.is_finite() && z.is_finite() && (-60.0..5000.0).contains(&y), "{what}: the player is at {x} {y} {z}");
    assert!(g.w().debug_creature_count() < 200, "{what}: {} creatures", g.w().debug_creature_count());
    assert_eq!(g.save(), bf_result::BF_OK, "{what}");
    g.close();
    offered
}

#[test]
fn a_crash_on_purpose_is_a_real_crash_and_costs_nothing() {
    let dir = made_world("on-purpose");
    let mut dies = child(&dir, "set gravity 5; set slime.speed 77; pals = spawn 3 frog\ncrash please");
    let end = dies.wait().unwrap();
    assert!(!end.success(), "it did not crash");
    assert_eq!(is_fine(&dir, "crash please"), 2);
    // They are still offered next time, until somebody decides.
    let mut g = Game::load(&dir);
    assert_eq!(g.w().numbers_offered(), 2);
    assert!(said(&g).contains("gravity 5"));
    run(&mut g, "putback");
    assert_eq!((g.w().get_number("gravity"), g.w().get_number("slime.speed")), (Some(5.0), Some(77.0)));
    assert!(said(&g).contains("Brave!"));
    run(&mut g, "pals");
    assert_eq!(g.w().debug_count_named("frog"), 3, "their own commands are in the save too");
    // Closed the right way, a world keeps its numbers.
    g.save();
    g.close();
    let g = Game::load(&dir);
    assert_eq!((g.w().get_number("gravity"), g.w().numbers_offered()), (Some(5.0), 0));
    // This one dies without a word: nobody closes it.
    let copy = format!("{dir}-copy");
    let _ = std::fs::remove_dir_all(&copy);
    std::fs::create_dir_all(&copy).unwrap();
    folder(&dir).into_iter().for_each(|(name, bytes, _)| std::fs::write(format!("{copy}/{name}"), bytes).unwrap());
    g.close();
    assert_eq!(is_fine(&copy, "died right after opening"), 2);
    let g = Game::load(&copy);
    assert_eq!(g.w().numbers_offered(), 2, "also after a crash, a save and another start");
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&copy);
}

/// Killed at any moment, in the middle of commands, big changes and saves.
#[test]
fn killed_at_any_moment_the_world_is_fine() {
    let rounds = std::env::var("BF_CRASHES").ok().and_then(|v| v.parse().ok()).unwrap_or(12);
    let dir = made_world("killed");
    let wild = [
        "set game.speed 50; set gravity -3; fill 40 1 40 glass; undo; spawn 200 random",
        "set trees.every 0; set trees.many 1000; set trees.tries 1000; ball 12 sand; save; set creature.size 9",
        "set time.speed 1000000; village castle; undo; boom 20; fill 60 stone; replace 30 grass sand",
        "repeat 50 (; tp ~rand ~ ~5; set walk.speed 1000; color off 9; undo; copy 20; paste; save",
        "kill all; set health.most 1; set hurt 1000; kill me; set reach 0; heal; reset all; save",
    ];
    let mut dice = Dice(0x5EED_CAFE);
    let mut offers = 0;
    for round in 0..rounds {
        let mut dies = child(&dir, &wild[round % wild.len()].replace("; ", "\n"));
        std::thread::sleep(Duration::from_millis(1200 + dice.below(2500)));
        dies.kill().unwrap(); // SIGKILL: it gets no chance to do anything
        dies.wait().unwrap();
        offers += usize::from(is_fine(&dir, &format!("round {round}")) > 0);
    }
    assert!(offers > 0, "control: numbers were on when some of them died");
    let size: u64 = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.metadata().unwrap().len()).sum();
    println!("{rounds} kills, {offers} with numbers on, the folder is {} KB", size / 1024);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The world is saved before a command that could go badly. If that does not work, the command
/// is not done and says why.
#[test]
fn without_a_save_nothing_wild_happens() {
    let dir = made_world("no-save");
    let mut g = Game::load(&dir);
    let last = |g: &Game| g.w().terminal_lines(0).last().map(|l| (l.kind, l.text.clone())).unwrap();
    // A folder that nothing can be written in is what a full disk or a pulled-out drive is like.
    use std::os::unix::fs::PermissionsExt;
    let writable = |yes: bool| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(if yes { 0o755 } else { 0o555 })).unwrap();
    writable(false);
    for line in ["set gravity 5", "spawn 1000 slime", "boom 9", "crash please", "village castle"] {
        run(&mut g, line);
        let (kind, text) = last(&g);
        assert!(kind == LineKind::Wrong && text.contains("did not work"), "{line}: {text}");
    }
    assert_eq!((g.w().numbers_changed(), g.w().debug_count_named("slime")), (0, 0));
    run(&mut g, "get gravity");
    assert!(last(&g).1.starts_with("gravity = 28"), "looking still works");
    writable(true);
    run(&mut g, "set gravity 5");
    assert_eq!(g.w().get_number("gravity"), Some(5.0), "and with a save it is done");
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
}

/// On a full disk there is always a way back to normal.
#[test]
fn back_to_normal_needs_no_save() {
    let dir = made_world("way-back");
    let mut g = Game::load(&dir);
    use std::os::unix::fs::PermissionsExt;
    let writable = |dir: &str, yes: bool| std::fs::set_permissions(dir, std::fs::Permissions::from_mode(if yes { 0o755 } else { 0o555 })).unwrap();
    let (x, y, z) = g.home();
    run(&mut g, "set gravity -1000; set jump 30; set hurt 9");
    run(&mut g, &format!("fill {x} {} {z} {x} {} {z} glass", y + 50, y + 50));
    run(&mut g, "save");
    writable(&dir, false);
    run(&mut g, "gravity normal");
    assert_eq!(g.w().get_number("gravity"), Some(28.0), "{}", said(&g));
    run(&mut g, "reset jump");
    assert_eq!(g.w().get_number("jump"), Some(8.4_f32.into()), "{}", said(&g));
    run(&mut g, "undo");
    assert_eq!(g.w().debug_block_at(x, y + 50, z), 0, "{}", said(&g));
    run(&mut g, "reset all");
    assert_eq!(g.w().numbers_changed(), 0, "{}", said(&g));
    // Closed like this, without a save: nothing of it is on at the next start.
    writable(&dir, true); // a full disk lets you delete things, a folder like this does not
    g.close();
    let mut g = Game::load(&dir);
    assert_eq!((g.w().numbers_changed(), g.w().numbers_offered()), (0, 3), "{}", said(&g));
    // They can be put back too. Whatever happens then, the folder says that they are off.
    writable(&dir, false);
    run(&mut g, "putback");
    assert_eq!(g.w().numbers_changed(), 3, "{}", said(&g));
    writable(&dir, true);
    let copy = as_if_it_died(&dir);
    g.close();
    let g = Game::load(&copy);
    assert_eq!((g.w().numbers_changed(), g.w().numbers_offered()), (0, 3));
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&copy);
}

/// The ways back save the world too, as long as that works: if the game dies of them, what was
/// built a moment ago is there.
#[test]
fn every_way_back_saves_first() {
    for line in ["set gravity 5", "set gravity 5 normal", "set gravity normal", "gravity = normal", "reset all", "undo", "putback"] {
        let mut dir = made_world("first-save");
        let mut g = Game::load(&dir);
        let (x, y, z) = g.home();
        run(&mut g, "set gravity 3; set jump 9");
        run(&mut g, &format!("fill {x} {} {z} {x} {} {z} glass", y + 50, y + 50));
        if line == "putback" {
            let died = as_if_it_died(&dir);
            g.close();
            let _ = std::fs::remove_dir_all(&dir);
            dir = died;
            g = Game::load(&dir);
            assert_eq!(g.save(), bf_result::BF_OK);
        }
        g.w().debug_edit(x + 3, y + 45, z, BRICK);
        run(&mut g, line);
        let copy = as_if_it_died(&dir);
        g.close();
        let g = Game::load(&copy);
        assert_eq!(g.w().debug_block_at(x + 3, y + 45, z), BRICK, "{line}");
        g.close();
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&copy);
    }
}

/// undo.dat of another world fits nowhere here.
#[test]
fn undo_of_another_world_does_nothing() {
    let dir = made_world("one-world");
    let mut g = Game::load(&dir);
    let at = house(&g)[0];
    let all = format!("{} {} {} {} {} {}", at.0 - 9, at.1 - 4, at.2 - 9, at.0 + 20, at.1 + 9, at.2 + 20);
    run(&mut g, &format!("fill {all} glass"));
    assert_eq!(g.save(), bf_result::BF_OK);
    g.close();
    let other = scratch("other-world");
    let _ = std::fs::remove_dir_all(&other);
    let g = Game::new_world(&other, SEED + 1);
    for i in 0..9 {
        g.w().debug_edit(at.0 + i, at.1, at.2, 25);
    }
    assert_eq!(g.save(), bf_result::BF_OK);
    g.close();
    std::fs::copy(format!("{dir}/undo.dat"), format!("{other}/undo.dat")).unwrap();
    let mut g = Game::load(&other);
    assert!(g.w().lost().is_empty());
    run(&mut g, "undo");
    assert!(said(&g).contains("nothing to undo"), "{}", said(&g));
    assert!((0..9).all(|i| g.w().debug_block_at(at.0 + i, at.1, at.2) == 25));
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&other);
}

/// The worst day: they fill the house with glass, the game dies, and everything is saved.
#[test]
fn undo_works_after_leaving() {
    let dir = made_world("undo");
    let mut g = Game::load(&dir);
    let at = house(&g)[0];
    let fill = format!("fill {} {} {} {} {} {} glass", at.0 - 9, at.1 - 4, at.2 - 9, at.0 + 20, at.1 + 9, at.2 + 20);
    let stands = |g: &Game| house(g).iter().filter(|b| g.w().debug_block_at(b.0, b.1, b.2) == BRICK).count();
    run(&mut g, "set jump 30");
    run(&mut g, &fill);
    run(&mut g, "color on 2");
    assert_eq!(stands(&g), 0, "control: it is gone");
    assert_eq!(g.save(), bf_result::BF_OK);
    let died = as_if_it_died(&dir);
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
    let dir = died;
    for cut in [0usize, 3, 50, 4000] {
        // A damaged file costs the undo, and nothing else.
        let copy = format!("{dir}-cut{cut}");
        let _ = std::fs::remove_dir_all(&copy);
        std::fs::create_dir_all(&copy).unwrap();
        for (name, bytes, _) in folder(&dir) {
            let n = if name == "undo.dat" { cut.min(bytes.len()) } else { bytes.len() };
            std::fs::write(format!("{copy}/{name}"), &bytes[..n]).unwrap();
        }
        let mut g = Game::load(&copy);
        run(&mut g, "undo; undo");
        assert_eq!(g.save(), bf_result::BF_OK);
        g.close();
        let _ = std::fs::remove_dir_all(&copy);
    }
    let mut g = Game::load(&dir);
    // What they build now stays when the glass goes.
    g.w().debug_edit(at.0 - 9, at.1, at.2 - 9, BRICK);
    run(&mut g, "undo; undo");
    assert_eq!(stands(&g), 60, "{}", said(&g));
    assert_eq!((g.w().debug_block_at(at.0 - 9, at.1, at.2 - 9), g.w().debug_block_at(at.0 - 8, at.1, at.2 - 9)), (BRICK, 0));
    assert_eq!(g.save(), bf_result::BF_OK);
    g.close();
    let mut g = Game::load(&dir);
    assert_eq!(stands(&g), 60);
    run(&mut g, "undo");
    assert!(said(&g).contains("nothing to undo"), "it is taken back once: {}", said(&g));
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
}

/// iPadOS ends an app in the background without a word. That is no accident.
#[test]
fn an_app_that_ends_in_the_background_keeps_its_numbers() {
    let dir = made_world("background");
    let mut g = Game::load(&dir);
    run(&mut g, "set jump 30");
    assert_eq!(g.save(), bf_result::BF_OK);
    unsafe { bfcore::ffi::bf_world_let_go(g.e) };
    let ended = Game::load(&dir);
    assert_eq!((ended.w().get_number("jump"), ended.w().numbers_offered()), (Some(30.0), 0));
    ended.close();
    // Or it comes back, and dies then.
    let dir2 = made_world("background2");
    let mut g2 = Game::load(&dir2);
    run(&mut g2, "set jump 30");
    unsafe {
        bfcore::ffi::bf_world_let_go(g2.e);
        assert_eq!(bfcore::ffi::bf_world_take_back(g2.e), bf_result::BF_OK);
    }
    assert!(std::path::Path::new(&format!("{dir2}/numbers.on")).exists(), "it is on again");
    std::mem::forget(g2);
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

/// Reset, and then the game dies before the next save: they stay off, without a word about it.
#[test]
fn numbers_that_were_reset_do_not_come_back() {
    let dir = made_world("reset");
    let mut g = Game::load(&dir);
    run(&mut g, "set jump 30; set hurt 9");
    run(&mut g, "save");
    run(&mut g, "reset all");
    std::mem::forget(g); // nobody closes it
    let copy = format!("{dir}-copy");
    let _ = std::fs::remove_dir_all(&copy);
    std::fs::create_dir_all(&copy).unwrap();
    folder(&dir).into_iter().for_each(|(name, bytes, _)| std::fs::write(format!("{copy}/{name}"), bytes).unwrap());
    let mut g = Game::load(&copy);
    assert_eq!((g.w().numbers_changed(), g.w().numbers_offered()), (0, 0));
    assert!(!said(&g).contains("accident"), "{}", said(&g));
    run(&mut g, "save");
    g.close();
    assert!(!std::path::Path::new(&format!("{copy}/numbers.on")).exists());
    let g = Game::load(&copy);
    assert_eq!((g.w().numbers_changed(), g.w().numbers_offered()), (0, 0));
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&copy);
}

/// A world without changed numbers has the same files as ever, and an older game can open one
/// that has some: it looks at the files it knows.
#[test]
fn a_normal_world_has_no_trace_of_the_terminal() {
    let dir = made_world("no-trace");
    let mut g = Game::load(&dir);
    run(&mut g, "help; list; where; spawn 3 frog; time night");
    run(&mut g, "save");
    let names = |dir: &str| folder(dir).into_iter().map(|f| f.0).filter(|n| !n.ends_with(".chunk")).collect::<Vec<_>>();
    let plain = ["chests.dat", "map.dat", "player.dat", "villages.dat", "world.meta"];
    let changed: Vec<String> = names(&dir).into_iter().filter(|n| !plain.contains(&n.as_str())).collect();
    // `time night` lets the sun go on in a new world, and that is a number.
    assert_eq!(changed, ["numbers.dat", "numbers.on"]);
    run(&mut g, "reset all; save");
    assert!(!names(&dir).contains(&"numbers.on".into()));
    g.close();
    let dir2 = made_world("no-trace2");
    let mut g = Game::load(&dir2);
    run(&mut g, "help; list; where; spawn 3 frog; fill 2 glass; undo; save");
    assert_eq!(names(&dir2), plain);
    g.close();
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}
