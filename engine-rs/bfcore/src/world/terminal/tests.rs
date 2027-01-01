//! Every command does what it says (#368).

use super::blocks::{Paint, MOST_CHUNKS};
use super::commands::{names, COMMANDS, WITH_COMMANDS};
use super::*;
use crate::world::numbers_tests::flat;

type W = World<'static>;

/// A meadow with a folder to be saved in.
struct Place {
    w: W,
    dir: String,
    read: u64,
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn place() -> Place {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("bf-terminal-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.to_str().unwrap().to_string();
    let mut w = flat();
    w.set_save_dir(&dir);
    w.pos = V3::new(8.5, 9.6, 8.5);
    let mut p = Place { w, dir, read: 0 };
    p.look_at(8, 7, 14);
    p
}

fn idle() -> bf_frame_input {
    unsafe { std::mem::zeroed() }
}

impl Place {
    fn frame(&mut self) {
        self.w.update(&idle(), 1.0 / 60.0);
    }

    /// Let some time go by.
    fn wait(&mut self, seconds: f64) {
        (0..(seconds * 60.0) as i32).for_each(|_| self.frame());
    }

    /// Type a line, let it be done, and return what came of it.
    fn run(&mut self, line: &str) -> String {
        self.w.terminal_type(line);
        for _ in 0..5000 {
            let t = &self.w.terminal;
            if t.jobs.is_empty() && t.big.is_none() && t.pours.is_empty() {
                break;
            }
            self.frame();
            std::thread::sleep(std::time::Duration::from_micros(300)); // the disk is not a frame
        }
        assert!(self.w.terminal.jobs.is_empty(), "`{line}` never ends");
        self.said()
    }

    /// What the terminal wrote since the last time, without the echo.
    fn said(&mut self) -> String {
        let new: Vec<&Line> = self.w.terminal_lines(self.read).collect();
        let out: Vec<String> = new.iter().filter(|l| l.kind != LineKind::Typed).map(|l| l.text.clone()).collect();
        self.read = new.last().map_or(self.read, |l| l.number);
        out.join("\n")
    }

    /// Stand still and look at a block.
    fn look_at(&mut self, x: i32, y: i32, z: i32) {
        let d = normalize(V3::new(x as f32 + 0.5, y as f32 + 0.98, z as f32 + 0.5) - self.w.pos);
        (self.w.pitch, self.w.yaw) = (d.y.asin(), d.x.atan2(d.z));
        self.w.raycast_target();
        assert_eq!(self.w.target, IVec3 { x, y, z }, "looking at it");
    }

    fn count(&self, b: BlockId) -> usize {
        (-32..48).flat_map(|x| (0..120).flat_map(move |y| (-32..48).map(move |z| (x, y, z))))
            .filter(|&(x, y, z)| self.w.block_at(IVec3 { x, y, z }) == b).count()
    }

    fn all_blocks(&self) -> Vec<BlockId> {
        (-32..48).flat_map(|x| (0..120).flat_map(move |y| (-32..48).map(move |z| (x, y, z))))
            .map(|(x, y, z)| self.w.block_at(IVec3 { x, y, z })).collect()
    }

    fn number(&self, name: &str) -> f64 {
        self.w.get_number(name).unwrap()
    }
}

/// However much happens with wild numbers, it gets no louder than a busy moment of the game.
#[test]
fn with_wild_numbers_there_are_only_so_many_sounds() {
    let p = &mut place();
    let heard = std::rc::Rc::new(std::cell::Cell::new(0));
    let ear = heard.clone();
    p.w.set_fx_callback(Box::new(move |code, _, _| ear.set(ear.get() + i32::from(code < 20))));
    let noise = |p: &mut Place| {
        heard.set(0);
        for _ in 0..120 {
            (0..50).for_each(|i| p.w.fx(i % 20, IVec3 { x: 8, y: 8, z: 8 }, 0));
            p.frame();
        }
        heard.get()
    };
    assert!(noise(p) >= 6000, "control: the normal game hears all of it");
    p.run("set jump 30");
    let n = noise(p);
    assert!((20..=40).contains(&n), "{n} sounds in two seconds");
}

/// Which command, and a test of it. A command without a line here fails the test.
fn check(name: &str) {
    let p = &mut place();
    let has = |text: &str, part: &str| assert!(text.contains(part), "{name}: {text}");
    match name {
        "help" => {
            let text = p.run("help");
            for example in ["set jump 30", "spawn 50 frog", "set time.speed 500", "fill 7 glass", "boom 5", "undo"] {
                has(&text, example);
            }
            names().iter().for_each(|n| has(&text, n));
            for n in names() {
                let text = p.run(&format!("help {n}"));
                has(&text, "Try: ");
            }
            has(&p.run("help gravity"), "gravity = 28");
            has(&p.run("help fil"), "Did you mean `fill`");
        }
        "list" => {
            has(&p.run("list"), "moving (");
            has(&p.run("list moving"), "gravity = 28");
            has(&p.run("list slime"), "slime.speed = 2");
            has(&p.run("list the grey"), "torch.color = 11");
            has(&p.run("list changed"), "Nothing is changed");
            p.run("set jump 30");
            has(&p.run("list changed"), "jump = 30 (normally 8.4)");
            has(&p.run("list xyzzy"), "No number");
        }
        "get" => {
            has(&p.run("get gravity"), "gravity = 28");
            has(&p.run("gravity"), "gravity = 28");
            has(&p.run("get stone.gives"), "stone.gives = cobblestone");
            has(&p.run("get graviti"), "Did you mean `gravity`");
        }
        "set" => {
            has(&p.run("set gravity 5"), "gravity is 5 now, normally 28.");
            has(&p.run("gravity 6"), "gravity is 6 now");
            has(&p.run("gravity = 7"), "gravity is 7 now");
            has(&p.run("set gravity"), "What should");
            has(&p.run("set gravity frog"), "`frog` is not a number");
            has(&p.run("set gravity nan"), "Not a Number");
            has(&p.run("set gravity infinity"), "Infinity");
            has(&p.run("set gravity 1e999"), "fell off");
            assert_eq!(p.number("gravity"), 7.0, "none of these changed it");
            has(&p.run("set walk.speed -5"), "Less than 0 does not work");
            assert_eq!(p.number("walk.speed"), 0.0);
            has(&p.run("set walk.speed 1e300"), "I can only count to 1000000000");
            has(&p.run("set stone.gives torch"), "stone.gives is torch now, normally cobblestone");
            has(&p.run("set jump most"), "jump is 1000000000");
            has(&p.run("set time.speed 1 billion"), "time.speed is 1000000000");
            has(&p.run("set jump normal"), "normal again: 8.4");
        }
        "reset" => {
            p.run("set gravity 5; set jump 30; set slime.speed 9");
            has(&p.run("reset gravity"), "gravity is normal again");
            assert_eq!(p.w.numbers_changed(), 2);
            has(&p.run("reset all"), "2 numbers are normal");
            assert!(p.w.numbers.all_normal());
        }
        "putback" => {
            has(&p.run("putback"), "nothing to put back");
            p.w.terminal.offered = vec![("jump".into(), 30.0), ("slime.speed".into(), 9.0), ("jmp".into(), 2.0)];
            has(&p.run("putback"), "2 numbers are back");
            assert_eq!((p.number("jump"), p.number("slime.speed")), (30.0, 9.0));
            assert_eq!(p.w.numbers_offered(), 0);
        }
        "time" => {
            let phase = |p: &mut Place| World::day_time(p.w.world_clock);
            has(&p.run("time night"), "night");
            assert!((phase(p) - 0.75).abs() < 0.01);
            p.run("time noon");
            assert!((phase(p) - 0.25).abs() < 0.01);
            p.run("time 18");
            assert!((phase(p) - 0.5).abs() < 0.01);
            has(&p.run("time"), "18:0");
            p.run("time stop");
            let before = p.w.world_clock;
            p.wait(1.0);
            assert_eq!(p.w.world_clock, before);
            p.run("time go");
            p.wait(1.0);
            assert!(p.w.world_clock > before);
            has(&p.run("time 25"), "24 hours");
            // And in a new world, where the sun waits while the first village is to wake.
            p.w.first_village = Some((0, 0));
            p.w.active_quest = p.w.first_quest();
            has(&p.run("time night"), "does not wait");
            p.wait(0.5);
            assert!((phase(p) - 0.75).abs() < 0.01);
        }
        "weather" => {
            for (word, cover, rain) in [("clear", 0.0, false), ("rain", 0.95, true), ("storm", 0.95, false), ("clouds", 0.5, false)] {
                p.run(&format!("weather {word}"));
                assert_eq!(p.w.weather_now(), (cover, rain), "{word}");
            }
            p.run("weather auto");
            assert!(p.w.numbers.all_normal());
            has(&p.run("weather fish"), "Which weather");
        }
        "tp" => {
            p.run("tp 20 30 -10");
            let at = p.w.player_voxel();
            assert_eq!((at.x, at.z), (20, World::wrap_block(-10)));
            assert!((28..=30).contains(&at.y), "they may have begun to fall: {at:?}");
            p.run("tp ~5 ~10 ~");
            assert_eq!(p.w.player_voxel().x, 25);
            has(&p.run("tp 1 99999 1"), "I can only take you");
            assert!(p.w.pos.y < 300.0);
            has(&p.run("tp"), "Where?");
            has(&p.run("tp home"), "Home");
            assert!((p.w.player_voxel().x - 1000).abs() <= 64, "or on the next dry land");
        }
        "launch" => {
            p.wait(1.0);
            let y = p.w.pos.y;
            p.run("launch 40");
            p.wait(1.0);
            assert!(p.w.pos.y > y + 10.0);
        }
        "fly" => {
            p.run("fly");
            assert_eq!(p.number("fly"), 1.0);
            p.w.pos.y = 3.0; // in the ground
            p.run("fly off");
            assert!(p.number("fly") == 0.0 && !p.w.box_collides(p.w.pos), "not stuck in the rock");
        }
        "heal" => {
            p.w.health = 3.0;
            p.run("heal");
            assert_eq!(p.w.health, 20.0);
        }
        "give" => {
            p.w.debug_clear_inventory();
            has(&p.run("give 10 torch"), "10 torch");
            assert_eq!(p.w.debug_item_count(p.w.item_id_by_name("torch")), 10);
            has(&p.run("give torch 5"), "5 torch");
            has(&p.run("give stone brick"), "stone_brick");
            has(&p.run("give 1000000 dirt"), "does not fit");
            has(&p.run("give dirt"), "full");
            has(&p.run("give -5 dirt"), "Fewer than none");
            has(&p.run("give torhc"), "Did you mean `torch`");
        }
        "spawn" => {
            p.run("set hurt 0"); // whoever dies is rid of the monsters, as ever
            has(&p.run("spawn 20 slimes"), "20 slime");
            assert_eq!(p.w.debug_count_named("slime"), 20);
            p.run("spawn brown bear");
            assert_eq!(p.w.debug_count_named("brown_bear"), 1);
            p.run("spawn 50 random");
            assert_eq!(p.w.creatures.len(), 71);
            assert!(p.w.creatures.iter().map(|c| c.name.clone()).collect::<HashSet<_>>().len() > 10);
            has(&p.run("spawn"), "Who?");
            has(&p.run("spawn 3 slme"), "Did you mean `slime`");
            has(&p.run("spawn more"), "Nobody is waiting");
            p.wait(2.0);
            assert_eq!(p.w.debug_count_named("slime"), 20, "they stay by day, and near home");
        }
        "kill" => {
            p.run("spawn 5 slime; spawn 5 frog; spawn 2 villager; spawn 1 stone_basilisk");
            has(&p.run("kill slime"), "5 are gone");
            has(&p.run("kill people"), "2 are gone");
            has(&p.run("kill monsters"), "One is gone");
            has(&p.run("kill dragon"), "I know no creature");
            has(&p.run("kill all"), "5 are gone");
            assert!(p.w.creatures.is_empty());
            p.w.health = 9.0;
            has(&p.run("kill me"), "Ow");
            p.wait(0.1);
            assert_eq!(p.w.health, 20.0, "and back again");
        }
        "party" => {
            has(&p.run("party"), "Invite somebody");
            p.run("spawn 5 frog");
            p.wait(1.0);
            p.run("party");
            assert!(p.w.creatures.iter().all(|c| c.vy > 0.0));
        }
        "fill" => {
            let before = p.all_blocks();
            has(&p.run("fill 3 glass"), "27 blocks changed");
            assert_eq!(p.count(25), 27);
            assert_eq!(p.w.block_at(IVec3 { x: 8, y: 8, z: 14 }), 25, "where the player looks");
            p.run("undo");
            assert!(p.all_blocks() == before);
            has(&p.run("fill 10 2 5 gold"), "I know no block");
            has(&p.run("fill 10 2 5 stone brick"), "100 blocks changed");
            p.run("undo");
            has(&p.run("fill 0 8 0 9 8 9 sand"), "100 blocks changed");
            p.run("undo");
            has(&p.run("fill 101 stone"), "I can carry 1,000,000 at once");
            has(&p.run("fill 0 9 0 900000 9 1 stone"), "blocks");
            has(&p.run("fill 0 9 0 999 9 999 stone"), "spread out");
            has(&p.run("fill 0 stone"), "at least");
            has(&p.run("fill glass"), "How big");
            has(&p.run("fill 3 warp totem"), "I know no block");
            p.run("fill 5 random");
            assert!(p.all_blocks().into_iter().collect::<HashSet<_>>().len() > 15);
            p.run("undo");
            assert!(p.all_blocks() == before);
            p.w.pitch = 1.5; // the sky
            p.frame();
            has(&p.run("fill 3 glass"), "Look at a block");
        }
        "ball" => {
            p.run("ball 4 glass");
            let n = p.count(25) as f64;
            assert!((n / (4.0 / 3.0 * std::f64::consts::PI * 64.0) - 1.0).abs() < 0.3, "{n} blocks");
        }
        "boom" => {
            let before = p.all_blocks();
            has(&p.run("boom 3"), "BOOM");
            assert!(p.count(AIR) > before.iter().filter(|b| **b == AIR).count() + 40);
            assert!(!p.w.debris.is_empty());
            p.run("undo");
            assert!(p.all_blocks() == before);
        }
        "replace" => {
            let grass = p.count(GRASS);
            has(&p.run("replace 40 grass sand"), "blocks changed");
            assert_eq!((p.count(GRASS), p.count(SAND)), (0, grass));
            p.run("undo");
            has(&p.run("replace 5 grass stone brick"), "121 blocks changed");
            has(&p.run("replace 5 grass"), "Which block");
        }
        "tree" => {
            has(&p.run("tree 12"), "Look at it grow");
            assert!(p.count(21) >= 12 && p.count(LEAF) > 10);
            p.run("undo");
            assert_eq!((p.count(21), p.count(LEAF)), (0, 0));
            assert!(p.w.numbers.all_normal());
        }
        "mark" | "copy" | "paste" => {
            has(&p.run("paste"), "Copy something first");
            has(&p.run("copy a b"), "no corner a");
            p.look_at(6, 7, 14);
            p.run("fill 1 1 1 glass");
            p.look_at(6, 8, 14);
            p.run("mark a");
            p.look_at(9, 7, 12);
            has(&p.run("mark b"), "Corner b is 9 7 12. Now: fill a b glass");
            has(&p.run("copy a b"), "24 blocks remembered");
            p.look_at(3, 7, 16);
            has(&p.run("paste"), "blocks changed");
            assert_eq!(p.count(25), 2);
            p.run("fill a b stone");
            assert_eq!(p.count(25), 1);
        }
        "undo" => {
            has(&p.run("undo"), "nothing to undo");
            let before = p.all_blocks();
            p.run("fill 3 glass; fill 5 sand; boom 3");
            // What is built there afterwards stays.
            p.w.set_block_internal(IVec3 { x: 8, y: 6, z: 14 }, BRICK);
            p.run("undo; undo; undo");
            assert_eq!(p.count(BRICK), 1);
            p.w.set_block_internal(IVec3 { x: 8, y: 6, z: 14 }, DIRT);
            assert!(p.all_blocks() == before);
        }
        "save" => {
            p.w.set_block_internal(IVec3 { x: 1, y: 20, z: 1 }, BRICK);
            has(&p.run("save"), "Saved");
            let mut back = flat();
            assert!(back.load(&p.dir) && back.block_at(IVec3 { x: 1, y: 20, z: 1 }) == BRICK);
            // Also what the same line did before it.
            p.run("fill 0 30 0 0 30 0 glass; save");
            let mut back = flat();
            assert!(back.load(&p.dir) && back.block_at(IVec3 { x: 0, y: 30, z: 0 }) == 25);
        }
        "where" => has(&p.run("where"), "You look at grass at 8 7 14"),
        "seed" => has(&p.run("seed"), "the number 0"),
        "say" => assert_eq!(p.run("say hello there"), "hello there"),
        "names" | "forget" => {
            has(&p.run("names"), "not made any");
            has(&p.run("frogs = repeat 3 spawn frog; say ribbit"), "From now on `frogs`");
            has(&p.run("names"), "frogs = repeat 3 spawn frog; say ribbit");
            has(&p.run("frogs"), "ribbit");
            assert_eq!(p.w.debug_count_named("frog"), 3);
            has(&p.run("fill = say no"), "is a command already");
            has(&p.run("12 = say no"), "not a name");
            has(&p.run("forget frogs"), "Forgotten");
            has(&p.run("frogs"), "I don't know");
        }
        "stop" => {
            p.w.terminal_type("after 0.2s say one; after 0.3s say two");
            p.w.terminal_type("stop");
            p.wait(1.0);
            assert_eq!(p.said(), "Stopped.");
            has(&p.run("stop"), "All quiet");
        }
        "clear" => {
            p.run("say a; say b");
            p.run("clear");
            assert!(p.w.terminal_lines(0).all(|l| l.kind == LineKind::Cleared));
        }
        "crash" => has(&p.run("crash"), "ask nicely"), // the other half is in tests/terminal_crash.rs
        "repeat" => {
            assert_eq!(p.run("repeat 3 say hi"), "hi\nhi\nhi");
            has(&p.run("repeat"), "Like this");
            has(&p.run("repeat 3"), "Repeat what");
            has(&p.run("repeat -3 say hi"), "Fewer than zero");
            has(&p.run("repeat 1000000 say hi"), "and so on");
            has(&p.said(), "");
            // Dice are rolled each time.
            let text = p.run("repeat 30 say rand 1 100000");
            assert!(text.lines().collect::<HashSet<_>>().len() > 25, "{text}");
        }
        "after" => {
            p.w.terminal_type("after 1s say now");
            p.wait(0.8);
            assert_eq!(p.said(), "");
            p.wait(0.4);
            assert_eq!(p.said(), "now");
            has(&p.run("after"), "Like this");
            has(&p.run("after -1 say x"), "past");
        }
        "rand" => {
            let v: f64 = p.run("say rand 5 7").parse().unwrap();
            assert!((5.0..=7.0).contains(&v));
        }
        "village" | "color" => return, // these need real land: see below
        _ => panic!("there is no test for the command {name}"),
    }
}

#[test]
fn every_command_does_what_it_says() {
    names().iter().for_each(|n| check(n));
}

fn at_a_village() -> Place {
    let mut p = place();
    let (c, x) = (p.w.content, p.w.extra);
    let mut w = World::new(Some(TerrainGen::new()));
    w.set_mode(bf_game_mode::BF_MODE_SURVIVAL);
    w.set_content(c.unwrap());
    w.set_extra(x.unwrap());
    w.debug_set_sync_streaming(true);
    w.set_render_distance(6);
    w.new_world(4242);
    w.set_save_dir(&p.dir);
    p.w = w;
    p.wait(3.0);
    p
}

#[test]
fn villages_and_colour_change_and_come_back() {
    let p = &mut at_a_village();
    let at = p.w.first_village.unwrap();
    let colour = |p: &Place| p.w.colour_at(at.0 as f32 + 0.5, at.1 as f32 + 0.5);
    let land = |p: &Place| p.w.debug_resident().iter().filter(|(c, _)| ((c.0 * 16 - at.0).abs() < 32) && (c.2 * 16 - at.1).abs() < 32)
        .map(|(c, b)| (*c, b.clone())).collect::<Vec<_>>();

    assert!(p.run("color").contains("Color"));
    assert!(colour(p) == 1.0);
    p.run("color off 3");
    assert!(colour(p) < 0.1);
    p.run("undo; undo");
    assert!(colour(p) < 0.1);

    let text = p.run("village");
    assert!(text.contains("a village") && text.contains("asleep"), "{text}");
    p.run("village wake");
    assert!(p.w.is_awake(at));
    p.wait(8.0);
    assert!(colour(p) == 1.0, "the wave has been here");
    p.run("village sleep");
    assert!(!p.w.is_awake(at) && colour(p) < 0.1);
    p.run("undo");
    assert!(p.w.is_awake(at) && colour(p) == 1.0);
    p.run("undo");
    assert!(!p.w.is_awake(at) && colour(p) < 0.1, "asleep and grey as it was");

    p.w.set_number("trees.many", 0.0); // the land is not to do anything by itself now
    let before = land(p);
    for (level, name) in [("1", "wall"), ("2", "town"), ("3", "city"), ("castle", "castle")] {
        let text = p.run(&format!("village {level}")).to_lowercase();
        assert!(text.contains(name), "{text}");
    }
    assert!(p.w.city_is_fortified(at.0, at.1) && p.w.debug_count_wall(at.0, at.1, BRICK) > 20);
    assert!(p.run("village 1").contains("don't shrink"));
    let text = p.run("undo; undo; undo; undo");
    assert!(text.contains("put back"), "{text}");
    p.wait(3.0);
    assert_eq!(p.w.raw_village_tier(at.0, at.1), 0);
    let after = land(p);
    let mut other = Vec::new();
    for (cc, was) in &before {
        let Some((_, is)) = after.iter().find(|a| a.0 == *cc) else { other.push(format!("{cc:?} is gone")); continue };
        let (was, is) = (PaletteChunk::unpack(was).unwrap(), PaletteChunk::unpack(is).unwrap());
        for (x, y, z) in (0..16).flat_map(|x| (0..16).flat_map(move |y| (0..16).map(move |z| (x, y, z)))) {
            if was.get(x, y, z) != is.get(x, y, z) {
                other.push(format!("{cc:?} {x} {y} {z}: {} is {}", was.get(x, y, z), is.get(x, y, z)));
            }
        }
    }
    assert!(other.is_empty(), "{} blocks are not as they were: {:?}", other.len(), &other[..other.len().min(30)]);
}

#[test]
fn typing_the_name_of_a_place_goes_there() {
    let p = &mut at_a_village();
    for place in ["village", "home", "up", "ruin"] {
        let text = p.run(&format!("tp {place}"));
        assert!(!text.contains("know") && !p.w.box_collides(p.w.pos), "{place}: {text}");
    }
}

#[test]
fn typos_and_nonsense_get_an_answer() {
    let p = &mut place();
    for (line, answer) in [
        ("hlep", "Did you mean `help`"),
        ("spwan 3 frog", "Did you mean `spawn`"),
        ("graviti", "Did you mean `gravity`"),
        ("xyzzyplugh", "`help` shows"),
        ("fill 5 stnoe", "Did you mean `stone`"),
        ("HELP", "Six things"),
        ("  set   gravity    3 ; get gravity", "gravity = 3"),
        ("; ; ;", ""),
        ("", ""),
    ] {
        let text = p.run(line);
        assert!(text.contains(answer), "{line}: {text}");
    }
    assert_eq!(p.run("say one; hlep; say two").lines().next(), Some("one"));
    assert!(!p.w.terminal_lines(0).any(|l| l.text == "two"), "after a mistake the rest of the line waits for a better one");
}

#[test]
fn tab_finishes_words() {
    let p = &mut place();
    p.run("frogs = spawn 5 frog");
    for (line, wanted) in [
        ("hel", "help "),
        ("spawn 10 brow", "spawn 10 brown_bear "),
        ("spawn 1", "spawn 1"),
        ("set gravi", "set gravity"),
        ("set gravity.b", "set gravity.blocks "),
        ("set jump n", "set jump normal "),
        ("say a; time mid", "say a; time midnight "),
        ("repeat 10 spa", "repeat 10 spawn "),
        ("after 5s repeat 3 give 5 torc", "after 5s repeat 3 give 5 torch "),
        ("fro", "frogs "),
        ("frogs2 = wea", "frogs2 = weather "),
        ("fill 3 glass_", "fill 3 glass_pane "),
        ("replace 5 gras", "replace 5 grass "),
        ("replace 5 grass san", "replace 5 grass sand "),
        ("kill mon", "kill monsters "),
        ("SPAWN 3 SLI", "SPAWN 3 slime "),
        ("nothing like this", "nothing like this"),
    ] {
        assert_eq!(p.w.terminal_complete(line).0, wanted, "{line}");
    }
    let (_, all) = p.w.terminal_complete("");
    assert_eq!(all.len(), names().len(), "all commands and frogs, and no rand");
    assert!(p.w.terminal_complete("set gravity").1.len() >= 3);
    // Whatever is there, Tab does not crash on it.
    for line in ["é", "say é", "set é; ü", "=", ";", " ", "repeat", "repeat rand", "after rand 1 2 "] {
        p.w.terminal_complete(line);
    }
}

#[test]
fn lists_in_lists_have_a_limit_and_so_has_a_line() {
    let p = &mut place();
    p.run("me = say deep; me");
    let text = p.run("me");
    assert_eq!(text.matches("deep").count(), DEEPEST as usize);
    assert!(text.contains("dizzy"), "{text}");
    p.run("a = repeat 1000 b");
    p.run("b = repeat 1000 heal");
    let text = p.run("a");
    assert!(text.contains("10,000 commands"), "{text}");
    // A list that calls itself later is a clock. That may go on, until `stop`.
    p.run("tick = say tick; after 0.5s tick");
    p.run("tick");
    p.wait(2.2);
    assert_eq!(p.said().matches("tick").count(), 4);
    p.run("stop");
    p.said();
    p.wait(2.0);
    assert_eq!(p.said(), "");
    for i in 0..150 {
        p.w.terminal_type(&format!("after 100s say {i}"));
    }
    assert!(p.w.terminal.timers.len() <= MOST_TIMERS && p.said().contains("100 things are waiting"));
    for i in 0..100 {
        p.run(&format!("name{i} = say {i}"));
    }
    assert_eq!(p.w.terminal.lists.len(), MOST_LISTS);
}

/// What `help` says to try works when somebody tries it, and Tab knows every command.
#[test]
fn every_example_works() {
    let p = &mut at_a_village();
    let six = ["set jump 30", "spawn 50 frog", "set time.speed 500", "fill 7 glass", "boom 5", "undo"];
    let all = COMMANDS.iter().filter(|c| c.name != "crash").map(|c| (c.name, c.example));
    for (name, example) in six.map(|e| (e, e)).into_iter().chain(all).chain(WITH_COMMANDS.map(|c| (c.0, c.3))) {
        // What some of them need: a thing to look at, corners, somebody there, a list.
        p.run("reset all; tp up");
        p.w.pitch = -1.2;
        p.wait(0.5);
        p.run("ball 2 stone; mark a; mark b; copy a b; spawn 1 frog; party2 = say hi");
        p.w.terminal.offered = vec![("jump".into(), 30.0)];
        let before = p.w.terminal.next_line;
        let example = if name == "forget" { "forget party2" } else { example };
        p.run(example);
        p.wait(0.5);
        let wrong: Vec<&str> = p.w.terminal_lines(before).filter(|l| l.kind == LineKind::Wrong).map(|l| l.text.as_str()).collect();
        assert!(wrong.is_empty(), "{example}: {wrong:?}");
        if !example.contains(' ') || !six.contains(&name) {
            assert!(p.w.terminal_complete(name).1.iter().any(|n| n == name), "Tab does not know {name}");
        }
    }
    p.run("reset all");
    p.w.villages.clear();
    let text = p.run("set time.speed 500");
    assert!(text.contains("does not wait"), "{text}");
}

#[test]
fn a_world_that_was_changed_enough_takes_no_new_places() {
    let p = &mut place();
    p.w.edited.extend((0..MOST_CHUNKS as i32 - 2).map(|i| ChunkCoord { x: i % 2048, y: 9, z: 100 + i / 2048 }));
    let text = p.run("fill 3 glass");
    assert!(text.contains("27 blocks changed"), "{text}");
    let text = p.run("fill 0 8 -30 40 30 30 glass");
    assert!(text.contains("its save would get too big"), "{text}");
    let text = p.run("fill 2 stone");
    assert!(text.contains("8 blocks changed"), "the same place again: {text}");
}

/// Totems, villages and colour: what the player did after the command stays.
#[test]
fn undo_takes_back_only_what_the_command_did() {
    let p = &mut at_a_village();
    p.w.set_number("trees.many", 0.0);
    let me = p.w.player_voxel();
    let spot = |i: i32| World::canon_block(IVec3 { x: me.x + 3 * i, y: me.y + 30, z: me.z + 5 });
    let there = |p: &Place, i: i32| (p.w.totems.iter().any(|t| t.pos == spot(i)), p.w.block_at(spot(i)) == WARP_TOTEM);
    let put = |p: &mut Place, i: i32| assert!(p.w.debug_place_totem(spot(i).x, spot(i).y, spot(i).z));
    let broken = |p: &mut Place, i: i32| p.w.debug_break(spot(i).x, spot(i).y, spot(i).z);
    (1..=2).for_each(|i| put(p, i));
    let name = p.w.totems[1].num;
    let b = spot(2);
    p.run(&format!("fill {} {} {} {} {} {} glass", b.x, b.y, b.z, b.x, b.y, b.z));
    assert_eq!((there(p, 1), there(p, 2)), ((true, true), (false, false)));
    put(p, 3);
    broken(p, 1);
    p.run("undo");
    assert_eq!(there(p, 1), (false, false), "broken by the player since");
    assert_eq!(there(p, 2), (true, true), "painted over by the command");
    assert_eq!(there(p, 3), (true, true), "put there by the player since");
    assert!(p.w.totems.iter().any(|t| t.pos == spot(2) && t.num == name), "and it has its name again");

    // A wall by command, and then the player wakes the village and brings it things.
    let at = p.w.first_village.unwrap();
    let colour = |p: &Place| p.w.colour_at(at.0 as f32 + 0.5, at.1 as f32 + 0.5);
    p.run("village 1");
    for i in 0..10 {
        let (x, z) = (at.0 + 12 + i * 2 % 7, at.1 - 12 + i * 3);
        p.w.debug_place_torch(x, worldgen::worldgen_surface_height(x, z, 4242) + 1, z);
    }
    p.wait(8.0);
    assert!(p.w.is_awake(at) && colour(p) == 1.0, "control: eight torches wake it");
    p.w.villages.get_mut(&at).unwrap().progress += 4;
    p.run("undo");
    let v = p.w.villages.get(&at).cloned().unwrap_or_default();
    assert_eq!((v.tier, v.lights, v.torches.len(), v.progress), (1, 8, 8, 4), "it is theirs now, they gave stone for the next one");
    assert!(colour(p) == 1.0);

    // And what the player raised after the command stays raised.
    p.run("village 1");
    p.w.raise_village(at.0, at.1, 2);
    p.run("undo");
    assert_eq!(p.w.raw_village_tier(at.0, at.1), 2);
}

/// What is in a chest is somebody's, also when a command made the chest.
#[test]
fn undo_leaves_a_chest_that_somebody_uses() {
    for left_the_world in [false, true] {
        let p = &mut place();
        let at = |x: i32| IVec3 { x, y: 30, z: 5 };
        p.run("fill 3 30 5 8 30 5 chest");
        let mut things = [ItemStack::default(); CHEST_SLOTS];
        // Nobody has touched the first. Somebody looks into the next, and empties the one after it.
        p.w.ensure_chest(at(4));
        p.w.set_chest_contents(at(5), Some(things));
        things[3] = ItemStack { item: p.w.item_id_by_name("iron_sword"), count: 1, durability: 77 };
        p.w.set_chest_contents(at(6), Some(things));
        if left_the_world {
            assert!(p.w.save(&p.dir));
            let mut back = flat();
            assert!(back.load(&p.dir));
            back.set_save_dir(&p.dir);
            (p.w, p.read) = (back, 0);
        }
        let text = p.run("undo");
        let stand: Vec<i32> = (3..=8).filter(|x| p.w.block_at(at(*x)) == CHEST).collect();
        assert_eq!(stand, [6], "{text}");
        let slot = p.w.chest_contents(at(6)).unwrap()[3];
        assert_eq!((slot.item, slot.count, slot.durability), (things[3].item, 1, 77));
        assert!(text.contains("5 blocks put back") && text.contains("One chest stays"), "{text}");
        assert!(p.w.known_chests().len() == 1, "the others are forgotten with their block");
    }
}

/// A world saved by a player whose health no number explains. Opened, they are well.
#[test]
fn a_loaded_player_is_alive_and_well() {
    for (saved, opened) in [(7.5, 7.5), (20.0, 20.0), (0.0, 20.0), (-3.0, 20.0), (1e9, 20.0), (f32::INFINITY, 20.0), (f32::NAN, 20.0)] {
        let p = &mut place();
        p.w.health = saved;
        assert!(p.w.save(&p.dir));
        let mut back = flat();
        assert!(back.load(&p.dir));
        assert_eq!(back.health, opened, "saved with {saved}");
    }
}

/// Nobody is so high or so deep that they never see the ground again.
#[test]
fn a_loaded_player_is_in_the_world() {
    for (saved, opened) in [(30.0, 30.0), (4000.0, 4000.0), (1e9, 4000.0), (-1e9, -39.0)] {
        let p = &mut place();
        (p.w.pos.y, p.w.spawn.y) = (saved, saved);
        assert!(p.w.save(&p.dir));
        let mut back = flat();
        assert!(back.load(&p.dir));
        assert_eq!((back.pos.y, back.spawn.y), (opened, opened), "saved at {saved}");
    }
}

/// The walls are the people's once the player has helped them on: to better ones, or with the
/// first stone or iron for those. What was given is never lost.
#[test]
fn undo_leaves_the_walls_of_a_village_that_has_grown() {
    for (level, then, given) in [(1, 2, 0), (1, 3, 0), (2, 3, 0), (1, 4, 0), (1, 1, 1), (1, 1, 15), (2, 2, 7), (3, 3, 31)] {
        let p = &mut at_a_village();
        p.w.set_number("trees.many", 0.0);
        let at = p.w.first_village.unwrap();
        let land = |p: &Place| (-20..=20).flat_map(|x| (0..40).flat_map(move |y| (-20..=20).map(move |z| (x, y, z))))
            .map(|(x, y, z)| p.w.block_at(IVec3 { x: at.0 + x, y, z: at.1 + z })).collect::<Vec<_>>();
        p.run(&format!("village {level}"));
        p.w.raise_village(at.0, at.1, then); // as its people do with what they are given
        p.w.villages.get_mut(&at).unwrap().progress += given;
        p.wait(1.0);
        let before = land(p);
        let text = p.run("undo");
        p.wait(1.0);
        let gone = land(p).iter().zip(&before).filter(|(a, b)| a != b).count();
        assert_eq!(gone, 0, "{level} and then {then}, {given} given: {text}");
        assert!(text.contains("has grown since"), "{text}");
        assert_eq!(p.w.villages[&at].progress, given, "{level} and then {then}");
        assert_eq!((p.w.raw_village_tier(at.0, at.1), p.w.city_is_fortified(at.0, at.1)), (then.min(3), then == 4));
    }
}

#[test]
fn undo_says_that_a_hole_is_full_again() {
    let p = &mut place();
    p.run("fill 0 3 0 9 7 9 air");
    assert!(!p.run("undo").contains("hole"), "nobody was in there");
    p.run("fill 0 3 0 9 7 9 air");
    p.w.set_block_internal(IVec3 { x: 4, y: 3, z: 4 }, BRICK);
    let text = p.run("undo");
    assert!(text.contains("the hole is full again") && p.w.block_at(IVec3 { x: 4, y: 3, z: 4 }) == BRICK, "{text}");
}

/// Somebody else may have changed the colour since, with a torch or a village that woke.
#[test]
fn undo_leaves_colour_that_is_another_one_now() {
    let p = &mut place();
    let key = |dx: i32| World::region_key(ChunkCoord { x: dx * KREGION_CHUNKS, y: 0, z: 0 });
    p.w.region_sat.clear();
    p.run("color on 1");
    assert_eq!((p.w.region_sat.get(&key(0)), p.w.region_sat.get(&key(1))), (Some(&1.0), Some(&1.0)));
    p.w.region_sat.insert(key(1), 0.5);
    p.run("undo");
    assert_eq!((p.w.region_sat.get(&key(0)), p.w.region_sat.get(&key(1))), (None, Some(&0.5)));
}

/// A folder that nothing can be written in, as when the disk is full.
fn full(dir: &str, yes: bool) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(if yes { 0o555 } else { 0o755 })).unwrap();
}

/// A save that failed has saved no undo either, so the next one has to.
#[test]
fn undo_is_in_the_save_after_a_failed_one() {
    for by_itself in [false, true] {
        let p = &mut place();
        p.run("fill 3 glass");
        full(&p.dir, true);
        if by_itself {
            p.w.start_saving().unwrap();
            assert!(p.w.finish_saving().is_err());
        } else {
            assert!(!p.w.save(&p.dir));
        }
        full(&p.dir, false);
        assert!(p.w.save(&p.dir));
        let mut back = flat();
        assert!(back.load(&p.dir));
        assert_eq!(back.terminal.undos.len(), 1, "by itself: {by_itself}");
    }
}

/// Another folder gets the steps too, and a step that was taken back is gone from the save.
#[test]
fn the_undo_in_the_save_is_the_one_in_the_game() {
    let p = &mut place();
    let steps = |dir: &str| {
        let mut back = flat();
        assert!(back.load(dir));
        back.terminal.undos.len()
    };
    p.run("fill 3 glass");
    assert!(p.w.save(&p.dir));
    let other = format!("{}-other", p.dir);
    assert!(p.w.save(&other));
    assert_eq!((steps(&p.dir), steps(&other)), (1, 1));
    let _ = std::fs::remove_dir_all(&other);
    p.run("undo");
    assert!(p.w.save(&p.dir));
    assert_eq!(steps(&p.dir), 0);
}

/// A village goes back to sleep, and the one beside it, that woke since, keeps its colour.
#[test]
fn undo_leaves_the_colour_of_the_next_village() {
    let p = &mut at_a_village();
    let at = p.w.first_village.unwrap();
    let wide = KREGION_CHUNKS * KCHUNK_DIM;
    let colour = |p: &Place, dx: i32| p.w.region_sat(World::to_chunk(IVec3 { x: at.0 + dx * wide, y: 0, z: at.1 }));
    p.run("village wake");
    p.wait(8.0);
    assert!((-1..=1).all(|dx| colour(p, dx) == 1.0), "control");
    p.w.villages.insert((World::wrap_block(at.0 + wide), at.1), VillageState { lights: 8, ..VillageState::default() });
    p.run("undo");
    assert!(!p.w.is_awake(at) && colour(p, -1) < 0.1);
    assert!(colour(p, 0) == 1.0 && colour(p, 1) == 1.0, "these belong to the other one too");
}

/// Numbers put back while the disk was full are written down as soon as there is room again.
#[test]
fn numbers_are_written_down_when_there_is_room_again() {
    let p = &mut place();
    let marker = format!("{}/numbers.on", p.dir);
    p.w.terminal.offered = vec![("jump".into(), 30.0)];
    assert!(p.w.save(&p.dir));
    let mut back = flat();
    assert!(back.load(&p.dir) && back.numbers_offered() == 1);
    back.set_save_dir(&p.dir);
    p.w = back;
    full(&p.dir, true);
    p.run("putback");
    full(&p.dir, false);
    assert!(p.w.numbers.jump == 30.0 && !std::path::Path::new(&marker).exists());
    assert!(p.w.save(&p.dir));
    // Or nobody would know at the next start that the game died with them on.
    assert!(std::path::Path::new(&marker).exists());
}

#[test]
fn falling_water_stops_where_the_save_would_get_too_big() {
    let p = &mut place();
    p.w.set_number("water.falls", 1000.0);
    let pour = |p: &mut Place, x: i32| {
        p.w.set_block_internal(IVec3 { x: x + 1, y: 40, z: 40 }, WATER);
        let many = p.w.edited.len();
        p.w.flow_water(IVec3 { x, y: 40, z: 40 });
        let low = (0..=40).find(|y| p.w.block_at(IVec3 { x, y: *y, z: 40 }) == WATER).unwrap();
        (low, p.w.edited.len() - many)
    };
    let (low, more) = pour(p, 24);
    assert!(low < 16 && more > 0, "control: it falls to the ground");
    p.w.edited.extend((0..MOST_CHUNKS as i32).map(|i| ChunkCoord { x: i % 2048, y: 9, z: 900 + i / 2048 }));
    assert_eq!(pour(p, 40), (32, 0), "to the end of the part that is changed already");
}

/// A save holds all of a big change, and no save begins in the middle of one by itself.
#[test]
fn a_save_has_all_of_a_big_change() {
    let p = &mut place();
    let (low, high) = (IVec3 { x: -30, y: 20, z: -30 }, IVec3 { x: 29, y: 60, z: 29 });
    p.w.start_big_change("fill", low, high, Paint::All(BRICK)).unwrap();
    p.w.go_on_with_big_change(std::time::Duration::ZERO);
    assert!(p.w.is_changing_blocks() && p.count(BRICK) < 60 * 41 * 60, "control: it is not done yet");
    p.w.autosave(1e6);
    assert!(!p.w.is_saving(), "in the middle of it");
    assert!(p.w.save(&p.dir));
    let mut back = Place { w: flat(), dir: format!("{}-none", p.dir), read: 0 };
    assert!(back.w.load(&p.dir));
    assert_eq!(back.count(BRICK), 60 * 41 * 60);
    p.w.autosave(1e6);
    assert!(p.w.is_saving(), "control: and then it may");
    p.w.finish_saving().unwrap();
}

/// A save that was begun before the reset still has the numbers on. So until a later one is
/// done, numbers.on has to say that they are off, also when the world is closed before that.
#[test]
fn a_reset_counts_more_than_an_older_save() {
    let p = &mut place();
    let marker = format!("{}/numbers.on", p.dir);
    let there = || std::path::Path::new(&marker).exists();
    p.run("set jump 30; save");
    p.w.start_saving().unwrap();
    p.w.reset(&["all".into()]).unwrap();
    p.w.finish_saving().unwrap();
    assert!(there(), "that save has the old numbers");
    p.w.close_numbers();
    assert!(there(), "and no other came");
    let mut back = flat();
    assert!(back.load(&p.dir) && back.numbers.all_normal() && back.numbers_offered() == 0);
    assert!(p.w.save(&p.dir) && !there(), "now the save says it");
}

#[test]
fn the_picture_changes_once_in_a_while_at_most() {
    let p = &mut place();
    for line in ["a = time 8; after 0.1s b", "b = time 20; after 0.1s a", "a"] {
        p.w.terminal_type(line);
    }
    let mut clock = p.w.world_clock;
    let changes = (0..300).filter(|_| {
        p.frame();
        let before = std::mem::replace(&mut clock, p.w.world_clock);
        (clock - before).abs() > 60.0
    });
    let n = changes.count();
    assert!((8..=13).contains(&n), "{n} changes in five seconds");
    // What happens in one frame is one change, and nobody has to wait for it.
    p.run("stop");
    p.wait(1.0);
    p.w.terminal_type("repeat 20 time 9; say done");
    assert!(p.said().contains("done"));
}

/// What the numbers make the world do by itself counts too, and so does every command.
#[test]
fn the_numbers_can_not_make_a_save_grow_for_ever() {
    let p = &mut at_a_village();
    let before = p.w.edited.len();
    p.run("color on 5; set trees.every 0; set trees.many 50; set trees.tries 3000; set tree.height 40");
    p.wait(6.0);
    assert!(p.w.edited.len() > before + 20, "control: a forest grows");
    let old = p.w.edited.clone();
    p.w.edited.extend((0..MOST_CHUNKS as i32).map(|i| ChunkCoord { x: i % 2048, y: 9, z: 900 + i / 2048 }));
    let full = p.w.edited.len();
    p.run("tp up; set trees.area 500");
    p.wait(3.0);
    assert_eq!(p.w.edited.len(), full, "trees");
    // Where something was changed already it goes on.
    let &cc = old.iter().find(|cc| p.w.store.is_resident(**cc)).unwrap();
    assert!(p.w.may_change_by_itself(cc) && !p.w.may_change_by_itself(ChunkCoord { x: 5, y: 5, z: 5 }));

    // Footprints in snow, at the speed of a billion.
    let snow = IVec3 { x: 5 * 16 + 3, y: 5 * 16, z: 5 * 16 + 3 };
    let mut ch = PaletteChunk::new(World::to_chunk(snow), AIR);
    ch.set(3, 0, 3, SNOW_LAYER);
    p.w.store.insert(ch);
    p.w.stamp_footprint(snow);
    assert_eq!(p.w.edited.len(), full, "footprints");

    p.w.pitch = -1.2;
    p.wait(0.1);
    for line in ["tree 20", "village 2", "village castle"] {
        let text = p.run(line);
        assert!(text.contains("its save would get too big"), "{line}: {text}");
    }
    assert_eq!(p.w.edited.len(), full);
    // The normal game is as it was, in however big a world.
    p.run("reset all");
    p.wait(20.0);
    assert!(p.w.numbers.all_normal() && p.w.may_change_by_itself(ChunkCoord { x: 5, y: 5, z: 5 }));
}

#[test]
fn nothing_paints_the_terminal_white() {
    let p = &mut place();
    p.w.terminal_type("say a\u{2588}b \u{2b1c}\u{2b1b} \u{25a0} \u{28ff} \u{1f7e9}c \u{1fb0d} é!");
    p.frame();
    for l in p.w.terminal_lines(0) {
        assert!(!l.text.chars().any(|c| "\u{2588}\u{2b1c}\u{2b1b}\u{25a0}\u{28ff}\u{1f7e9}\u{1fb0d}".contains(c)), "{:?}", l.text);
    }
    assert!(p.said().contains("ab") , "letters stay");
}

#[test]
fn tab_takes_any_name_there_is() {
    let p = &mut place();
    for name in ["\u{e9}a", "\u{e8}b", "na\u{ef}ve", "na\u{ee}ve"] {
        p.w.terminal.lists.insert(name.into(), "say x".into()); // the terminal makes no such name, a file can hold one
    }
    assert_eq!(p.w.terminal_complete("forget "), ("forget ".into(), ["na\u{ee}ve", "na\u{ef}ve", "\u{e8}b", "\u{e9}a"].map(String::from).to_vec()));
    assert_eq!(p.w.terminal_complete("forget na").0, "forget na");
    assert_eq!(p.w.terminal_complete("forget \u{e9}").0, "forget \u{e9}a ");
}

/// What comes over the network is somebody else's (#368).
#[test]
fn strange_numbers_from_a_host_do_nothing_strange() {
    let mut p = place();
    let mut host = flat();
    for (name, v) in [("gravity", 5.0), ("jump", 1e9), ("frog.size", 9.0), ("stone.gives", 3.0)] {
        host.set_number(name, v).unwrap();
    }
    let good = host.pack_numbers();
    host.set_number("view.far", 40.0).unwrap();
    assert!(host.pack_numbers() == good, "how far they see is their own business");
    host.set_number("view.far", 0.0).unwrap();
    p.w.take_numbers(&good);
    assert!(p.w.numbers.all_normal(), "only a guest listens");
    p.w.guest = true;
    p.w.take_numbers(&good);
    assert!(p.w.numbers == host.numbers);
    for n in 0..good.len() {
        p.w.take_numbers(&good[..n]); // cut short: nothing of it counts
        assert!(p.w.numbers == host.numbers, "{n} bytes");
    }
    let one = |name: &[u8], v: f64| [&1u32.to_le_bytes()[..], &[name.len() as u8], name, &v.to_le_bytes()].concat();
    for v in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        p.w.take_numbers(&one(b"gravity", v));
        assert!(p.w.numbers.all_normal());
    }
    p.w.take_numbers(&one(b"walk.speed", 1e300));
    assert_eq!(p.w.numbers.walk_speed, 1e9, "as far as the table allows");
    p.w.take_numbers(&one(b"stone.gives", 60_000.0));
    p.w.take_numbers(&one(b"no.such.thing", 1.0));
    p.w.take_numbers(&one(&[0xFF, 0xFE], 1.0));
    p.w.take_numbers(&[&u32::MAX.to_le_bytes()[..], &[1; 5000]].concat());
    assert!(p.w.numbers.how_many_changed() <= 1);
    let mut dice = Dice::new(5);
    for len in 0..600 {
        let junk: Vec<u8> = (0..len).map(|_| dice.next() as u8).collect();
        p.w.take_numbers(&junk);
    }
    p.w.take_numbers(&0u32.to_le_bytes());
    assert!(p.w.numbers.all_normal());
    p.frame();
}

/// For whoever writes about it: every number and every command.
///   cargo test --release --lib print_everything -- --ignored --nocapture
#[test]
#[ignore = "prints the tables"]
fn print_everything() {
    use crate::numbers::{show, OF_BLOCKS, OF_CREATURES, TABLE};
    for n in TABLE {
        println!("{} | {} | {} | {} | {} to {} | {}", n.group, n.name, show(n.normal), n.unit, show(n.least), show(n.most), n.what);
    }
    for n in OF_CREATURES.iter().chain(OF_BLOCKS) {
        println!("each | .{} | {} | {} to {} | {}", n.ending, n.unit, show(n.least), show(n.most), n.what);
    }
    let p = &mut place();
    for name in names() {
        println!("{}", p.run(&format!("help {name}")).replace('\n', " |"));
    }
    println!("{}", p.run("help"));
}
