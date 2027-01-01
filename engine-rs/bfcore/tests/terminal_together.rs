//! Playing together with the terminal (#368): only the host's commands change the world, and
//! the host's numbers are everyone's.
mod party;
use bfcore::abi::*;
use bfcore::world::LineKind;
use party::*;

fn run(p: &mut Party, who: usize, line: &str) -> String {
    let w = p.games[who].w();
    let before = w.terminal_lines(0).last().map_or(0, |l| l.number);
    w.terminal_type(line);
    p.until(60.0, line, |p| !p.games[who].w().terminal_is_busy());
    p.games[who].w().terminal_lines(before).filter(|l| l.kind != LineKind::Typed).map(|l| l.text.clone()).collect::<Vec<_>>().join("\n")
}

fn number(p: &Party, who: usize, name: &str) -> f64 {
    p.games[who].w().get_number(name).unwrap()
}

#[test]
fn only_the_host_changes_things_and_everyone_has_the_hosts_numbers() {
    let mut p = Party::new("terminal", 2, 4242);
    run(&mut p, 0, "set gravity 5; set slime.speed 9; set stone.gives torch");
    p.until(10.0, "the numbers with both guests", |p| (1..3).all(|i| number(p, i, "gravity") == 5.0 && number(p, i, "slime.speed") == 9.0 && number(p, i, "stone.gives") == number(p, 0, "stone.gives")));

    // What a guest types changes nothing, for nobody. Looking is fine.
    let before = (p.games[0].w().debug_edited(), p.games[1].w().debug_creature_count());
    for line in bfcore_commands(&p) {
        let text = run(&mut p, 1, &line);
        assert!(text.contains("your friend's world"), "{line}: {text}");
    }
    assert!(run(&mut p, 1, "gravity").contains("gravity = 5 (normally 28)"));
    assert!(run(&mut p, 1, "where").contains("You are at"));
    assert!(run(&mut p, 1, "help").contains("Six things"));
    p.play(1.0);
    assert!(p.games[0].w().debug_edited() == before.0);
    assert_eq!(number(&p, 0, "gravity"), 5.0);

    // Blocks arrive like any others, also when they are put back.
    let (x, y, z) = p.games[0].home();
    let at = ((x + 40) & 32767, y + 60, (z + 40) & 32767);
    let there = |p: &Party| (0..3).map(|i| p.games[i].w().debug_block_at(at.0, at.1, at.2)).collect::<Vec<_>>();
    run(&mut p, 0, &format!("fill {} {} {} {} {} {} glass", at.0 - 9, at.1 - 9, at.2 - 9, at.0 + 9, at.1 + 9, at.2 + 9));
    p.until(20.0, "the box of glass for everyone", |p| there(p) == [25; 3]);
    run(&mut p, 0, "undo");
    p.until(20.0, "and gone for everyone", |p| there(p) == [0; 3]);

    // Whoever comes later has them from the start, and all are normal again together.
    let guest = Game::new_world(&scratch("terminal-late"), 5);
    p.wifi.push(Wifi::new(p.wifi[0].host(), 5));
    assert_eq!(guest.join(p.wifi[2].port), bf_result::BF_OK);
    p.games.push(guest);
    p.until(20.0, "the third guest has them", |p| p.games[3].status().state == bf_net_state::BF_NET_JOINED && number(p, 3, "gravity") == 5.0);
    run(&mut p, 0, "reset all");
    p.until(10.0, "normal for everyone", |p| p.games.iter().all(|g| g.w().numbers_changed() == 0));
    p.end();
}

/// Every command that writes, with something behind it.
fn bfcore_commands(_: &Party) -> Vec<String> {
    ["set gravity 9", "gravity 9", "reset all", "putback", "time night", "weather rain", "tp home", "launch", "fly", "heal", "give torch",
     "spawn 5 slime", "kill all", "party", "fill 3 glass", "ball 3 glass", "boom 3", "replace 5 grass sand", "tree", "paste", "undo",
     "village wake", "color on", "save", "x = say hi", "forget x", "crash please", "repeat 2 heal"].map(String::from).to_vec()
}

/// A guest has numbers of their own at home. They stay there, and are there when they are back.
#[test]
fn a_guests_own_numbers_stay_at_home() {
    let host = Game::new_world(&scratch("visit-host"), 4242);
    let port = host.host();
    let dir = scratch("visit-guest");
    let _ = std::fs::remove_dir_all(&dir);
    let guest = Game::new_world(&dir, 99);
    let mut p = Party { games: vec![host, guest], wifi: vec![Wifi::new(port, 3)] };
    run(&mut p, 1, "set jump 30");
    assert_eq!(number(&p, 1, "jump"), 30.0);
    assert_eq!(p.games[1].join(p.wifi[0].port), bf_result::BF_OK);
    p.until(20.0, "in", |p| p.games[1].status().state == bf_net_state::BF_NET_JOINED);
    assert_eq!(number(&p, 1, "jump").to_string(), "8.399999618530273", "the host's world is a normal one");
    let back = Game::load(&{
        let copy = format!("{dir}-copy");
        let _ = std::fs::remove_dir_all(&copy);
        std::fs::create_dir_all(&copy).unwrap();
        folder(&dir).into_iter().for_each(|(name, bytes, _)| std::fs::write(format!("{copy}/{name}"), bytes).unwrap());
        copy
    });
    assert_eq!((back.w().get_number("jump"), back.w().numbers_offered()), (Some(30.0), 0), "at home nothing was closed by accident");
    let copy = back.dir.clone();
    back.close();
    let _ = std::fs::remove_dir_all(copy);
    p.end();
}
