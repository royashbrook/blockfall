//! What a child does with a new world and a terminal (#368, #364): follows the gold sparks, types
//! something now and then, wakes the village, tries things out, takes them back, goes to bed, and
//! plays on another day.
mod kid;
mod party;
use bfcore::abi::*;
use bfcore::world::{LineKind, BRICK};
use kid::*;

/// Type a line and go on playing until it is done. What the terminal says to it.
fn types(kid: &mut Kid, line: &str) -> String {
    let w = kid.game.w();
    let before = w.terminal_lines(0).last().map_or(0, |l| l.number);
    w.terminal_type(line);
    let idle: bf_frame_input = unsafe { std::mem::zeroed() };
    for _ in 0..3000 {
        if !kid.game.w().terminal_is_busy() {
            break;
        }
        kid.step(&idle);
        std::thread::sleep(std::time::Duration::from_micros(500)); // the disk is not a frame
    }
    assert!(!kid.game.w().terminal_is_busy(), "`{line}` never ends");
    let new: Vec<_> = kid.game.w().terminal_lines(before).filter(|l| l.kind != LineKind::Typed).collect();
    assert!(new.iter().all(|l| l.kind != LineKind::Wrong), "{line}: {}", new.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" | "));
    new.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n")
}

fn awake(kid: &Kid) -> bool {
    let at = kid.game.w().debug_first_village().unwrap();
    kid.game.w().debug_village_lights(at.0, at.1) >= 8
}

/// The land around a place, and what is built there.
fn land(kid: &Kid, at: (i32, i32, i32)) -> Vec<u16> {
    let all = (-24..=24).flat_map(|x| (-12..=24).flat_map(move |y| (-24..=24).map(move |z| (x, y, z))));
    all.map(|(x, y, z)| kid.game.w().debug_block_at((at.0 + x) & 32767, at.1 + y, (at.2 + z) & 32767)).collect()
}

#[test]
fn a_child_wakes_the_village_with_the_terminal_and_comes_back() {
    let mut kid = Kid::new_world("terminal-kid", 24);
    let (first, mut answers) = (kid.quest().0, String::new());
    // The sparks are the game, and every few seconds there is something to type.
    let mut ideas = ["help", "where", "spawn 5 frog", "set jump 12", "say hello", "weather rain", "list moving", "heal", "reset jump", "time"].iter();
    let mut next = 2.0;
    while kid.quest().0 == first && kid.seconds < 600.0 {
        if kid.seconds >= next {
            if let Some(line) = ideas.next() {
                answers += &types(&mut kid, line);
            }
            next = kid.seconds + 2.0;
        }
        kid.play();
    }
    assert!(awake(&kid) && kid.quest().0 != first, "after {:.0} seconds the village still sleeps: {:?}", kid.seconds, kid.quest());
    println!("awake after {:.0} seconds", kid.seconds);
    assert_eq!(ideas.count(), 0, "all of it was typed while they walked");
    for part in ["Six things to try first", "set jump 30", "You are at", "Here come 5 frog", "hello"] {
        assert!(answers.contains(part), "{part}: {answers}");
    }

    // A house of their own, and then ten things to try around it.
    types(&mut kid, "kill monsters; set hurt 0");
    let (x, y, z, _) = kid.game.w().get_player();
    let at = ((x as i32 + 30) & 32767, y as i32 + 40, z as i32 & 32767);
    let house: Vec<_> = (0..27).map(|i| (at.0 + i % 3, at.1 + i / 9, at.2 + i / 3 % 3)).collect();
    house.iter().for_each(|b| kid.game.w().debug_edit(b.0, b.1, b.2, BRICK));
    types(&mut kid, "set trees.many 0"); // the land is to change only by what is typed now
    let (px, py, pz, yaw) = kid.game.w().get_player();
    kid.game.w().debug_set_camera(px, py, pz, yaw, -0.9);
    kid.step(&unsafe { std::mem::zeroed() });
    let around = (px as i32, py as i32, pz as i32);
    let before = (land(&kid, around), land(&kid, at));
    let fill = format!("fill {} {} {} {} {} {} glass", at.0 - 5, at.1 - 3, at.2 - 5, at.0 + 6, at.1 + 6, at.2 + 6);
    for line in ["give 10 torch", "spawn 10 frog", "fill 5 glass", "boom 4", "tree 9", "party", &fill, "color off 1", "set gravity 10", "village 1"] {
        types(&mut kid, line);
    }
    assert!(house.iter().all(|b| kid.game.w().debug_block_at(b.0, b.1, b.2) != BRICK), "control: the glass is in the house");
    assert!(land(&kid, around) != before.0, "control: there is something to take back");
    // All of it back, and the house stands.
    types(&mut kid, "undo; undo; undo; undo; undo; undo");
    assert!(house.iter().all(|b| kid.game.w().debug_block_at(b.0, b.1, b.2) == BRICK));
    let other = land(&kid, around).iter().zip(&before.0).filter(|(a, b)| a != b).count() + land(&kid, at).iter().zip(&before.1).filter(|(a, b)| a != b).count();
    assert_eq!(other, 0, "blocks that are not as they were");
    assert!(awake(&kid), "the village they woke is awake");

    // To bed in the middle of something: the last thing they typed is in the save too.
    types(&mut kid, &fill);
    let (quest, torches) = (kid.quest(), kid.game.w().debug_item_count(kid.game.w().debug_item_id("torch")));
    assert_eq!(kid.game.save(), bf_result::BF_OK);
    let dir = kid.game.dir.clone();
    kid.game.close();

    let mut kid = Kid::comes_back(&dir, 24);
    assert!(kid.game.w().lost().is_empty(), "{:?}", kid.game.w().lost());
    assert!(awake(&kid));
    assert_eq!((kid.quest().0, kid.game.w().debug_item_count(kid.game.w().debug_item_id("torch"))), (quest.0, torches));
    assert_eq!((kid.game.w().get_number("gravity"), kid.game.w().numbers_offered()), (Some(10.0), 0));
    types(&mut kid, "undo");
    assert!(house.iter().all(|b| kid.game.w().debug_block_at(b.0, b.1, b.2) == BRICK), "undo works on another day");

    // And on they go: to the sparks, with a torch, and the first thing on the way wakes up.
    types(&mut kid, "reset all");
    types(&mut kid, "tp sparks");
    let things = |kid: &Kid| kid.game.w().debug_villages().iter().filter(|v| v.3 == 1).count();
    assert_eq!(things(&kid), 0);
    let began = kid.seconds;
    while things(&kid) == 0 && kid.seconds < began + 120.0 {
        kid.play();
    }
    assert_eq!(things(&kid), 1, "{:?}, {}", kid.quest(), kid.message());
    println!("something on the way is awake {:.0} seconds after coming back", kid.seconds - began);
    kid.close();
}
