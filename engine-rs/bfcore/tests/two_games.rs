//! Playing together in two processes, each with the engine the app has, over the loopback
//! network (#359). The test starts itself again as a game of its own, and tells it what to
//! do line by line.

use bfcore::abi::*;
use bfcore::content::ContentRegistry;
use bfcore::ffi::*;
use bfcore::world::{self, World};
use bfcore::worldgen::{self, TerrainGen};

use std::ffi::CString;
use std::io::{BufRead, BufReader, Write};
use std::os::raw::c_void;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::time::{Duration, Instant};

const CONTENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content");
const SEED: u64 = 4242;

// ---- a game ---------------------------------------------------------------

extern "C" fn alloc_fn(_u: *mut c_void, bytes: u32) -> bf_gpu_buffer {
    let words = (bytes as usize).div_ceil(8) + 1;
    let mut v = vec![0u64; words].into_boxed_slice();
    v[0] = words as u64;
    let p = Box::into_raw(v) as *mut u64;
    bf_gpu_buffer { handle: p as u64, contents: unsafe { p.add(1) } as *mut c_void, bytes }
}
extern "C" fn free_fn(_u: *mut c_void, h: bf_handle) {
    if h != 0 {
        unsafe {
            let p = h as *mut u64;
            drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, *p as usize)));
        }
    }
}

/// Not a test: the game that the tests below start.
#[test]
fn a_game_of_its_own() {
    let Ok(folder) = std::env::var("BF_GAME") else { return };
    let (tell, told) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if tell.send(line).is_err() {
                break;
            }
        }
        std::process::exit(0); // the test is gone
    });
    let (content, save) = (CString::new(CONTENT).unwrap(), CString::new(folder).unwrap());
    let ip = CString::new("127.0.0.1").unwrap();
    let cfg = bf_engine_config {
        abi_version: BF_ABI_VERSION,
        world_seed: 0,
        role: bf_session_role::BF_ROLE_SINGLEPLAYER,
        start_mode: bf_game_mode::BF_MODE_CREATIVE,
        render_distance_chunks: 16,
        memory_budget_bytes: 0,
        content_dir: content.as_ptr(),
        save_dir: save.as_ptr(),
        player_name: ip.as_ptr(),
    };
    let input: bf_frame_input = unsafe { std::mem::zeroed() };
    unsafe {
        let mut err = bf_result::BF_OK;
        let e = bf_engine_create(&cfg, &mut err);
        let gpu = bf_gpu_allocator { user: std::ptr::null_mut(), alloc: Some(alloc_fn), free_: Some(free_fn) };
        bf_set_gpu_allocator(e, &gpu);
        assert_eq!(bf_world_load(e), bf_result::BF_OK);
        let mut worst = Duration::ZERO;
        let mut players = 0;
        let mut port = 0;
        loop {
            let start = Instant::now();
            bf_frame_begin(e, &input, 1.0 / 60.0);
            let mut frame = std::mem::zeroed();
            bf_frame_acquire_render(e, &mut frame);
            if frame.entity_count > 0 {
                let seen = std::slice::from_raw_parts(frame.entities, frame.entity_count as usize);
                players = seen.iter().filter(|e| e.kind == 100).count();
            }
            let toast = String::from_utf8_lossy(&frame.hud.achievement_toast).trim_end_matches('\0').to_string();
            bf_frame_end(e);
            worst = worst.max(start.elapsed());
            while let Ok(line) = told.try_recv() {
                let words: Vec<&str> = line.split(' ').collect();
                let n: Vec<i32> = words[1..].iter().map(|w| w.parse().unwrap()).collect();
                let w = world_of_engine(e);
                // Whoever builds or takes something goes there, and comes back.
                let home = w.get_player();
                let goes = ["place", "break", "take", "fill"].contains(&words[0]);
                if goes {
                    w.debug_set_camera(n[0] as f32, n[1] as f32 + 2.0, n[2] as f32, 0.0, 0.0);
                }
                let answer = match words[0] {
                    "host" => {
                        port = n[0];
                        format!("{:?}", bf_net_host_start(e, n[0] as u16))
                    }
                    "port" => port.to_string(),
                    "state" | "other_version" => {
                        let mut s = std::mem::zeroed();
                        bf_net_status_get(e, &mut s);
                        if words[0] == "state" { format!("{:?}", s.state) } else { s.other_version.to_string() }
                    }
                    "join" => format!("{:?}", bf_net_client_connect(e, ip.as_ptr(), n[0] as u16)),
                    "stop" => format!("{:?}", bf_net_stop(e)),
                    "others" => bf_net_peer_count(e).to_string(),
                    "players" => players.to_string(),
                    "toast" => toast.clone(),
                    "seed" => w.world_seed().to_string(),
                    "block" => w.debug_block_at(n[0], n[1], n[2]).to_string(),
                    "place" => {
                        w.debug_edit(n[0], n[1], n[2], n[3] as u16);
                        "placed".into()
                    }
                    "break" => {
                        w.debug_break(n[0], n[1], n[2]);
                        "broken".into()
                    }
                    "take" => {
                        let at = bfcore::types::IVec3 { x: n[0], y: n[1], z: n[2] };
                        w.chest_take(at, n[3] as usize).to_string()
                    }
                    "gems" => w.debug_item_count(w.debug_item_id("crystal_shard")).to_string(),
                    "fill" => {
                        let at = bfcore::types::IVec3 { x: n[0], y: n[1], z: n[2] };
                        while (0..9).any(|i| w.chest_take(at, i)) {}
                        w.debug_clear_inventory();
                        w.debug_give(w.debug_item_id("crystal_shard"), 9);
                        w.chest_deposit(at, 0).to_string()
                    }
                    "stand" => {
                        w.debug_set_camera(n[0] as f32, n[1] as f32, n[2] as f32, 0.0, 0.0);
                        "there".into()
                    }
                    "where" => format!("{:.0}", w.get_player().0),
                    // What the iPad app does in the background and back again.
                    "away" => {
                        bf_world_let_go(e);
                        "away".into()
                    }
                    "back" => format!("{:?}", bf_world_take_back(e)),
                    "worst" => std::mem::take(&mut worst).as_micros().to_string(),
                    "save" => format!("{:?}", bf_world_save(e)),
                    "quit" => {
                        bf_engine_destroy(e);
                        println!("= gone");
                        return;
                    }
                    other => panic!("what is {other}?"),
                };
                if goes {
                    w.debug_set_camera(home.0, home.1, home.2, home.3, 0.0);
                }
                println!("= {answer}");
            }
            std::thread::sleep((start + Duration::from_micros(16_667)).saturating_duration_since(Instant::now()));
        }
    }
}

struct Game {
    process: Child,
    say: ChildStdin,
    hear: std::io::Lines<BufReader<std::process::ChildStdout>>,
    folder: String,
}

impl Game {
    /// Start a game on a folder of its own, with a world in it or without one.
    fn start(name: &str) -> Game {
        Self::start_in(folder(name))
    }

    fn start_in(folder: String) -> Game {
        let mut process = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "a_game_of_its_own", "--nocapture"])
            .env("BF_GAME", &folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let hear = BufReader::new(process.stdout.take().unwrap()).lines();
        Game { say: process.stdin.take().unwrap(), process, hear, folder }
    }

    fn ask(&mut self, line: &str) -> String {
        writeln!(self.say, "{line}").unwrap();
        loop {
            let answer = self.hear.next().unwrap_or_else(|| panic!("the game stopped at \"{line}\"")).unwrap();
            // The first one comes after what the test runner prints without a line end.
            if let Some((_, answer)) = answer.split_once("= ") {
                return answer.to_string();
            }
        }
    }

    /// How long until it gives this answer, in seconds.
    fn wait_for(&mut self, line: &str, answer: &str, at_most: f64) -> f64 {
        let start = Instant::now();
        loop {
            let got = self.ask(line);
            let seconds = start.elapsed().as_secs_f64();
            if got == answer {
                return seconds;
            }
            assert!(seconds < at_most, "after {seconds:.1} s \"{line}\" is still {got}, not {answer}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        let _ = self.process.kill(); // it may be gone already
        let _ = self.process.wait();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn folder(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("bf-two-{}-{name}", std::process::id()));
    d.to_str().unwrap().to_string()
}

/// A port that is free now.
fn port() -> u16 {
    std::net::UdpSocket::bind("0.0.0.0:0").unwrap().local_addr().unwrap().port()
}

/// Save a world with this many changed chunks around home, a brick on the ground in each.
/// Says where the farthest one is.
fn build(name: &str, chunks: usize) -> (i32, i32, i32) {
    build_seed(name, chunks, SEED)
}

fn build_seed(name: &str, chunks: usize, seed: u64) -> (i32, i32, i32) {
    let content = Box::leak(Box::new(ContentRegistry::new()));
    assert!(content.load(CONTENT));
    let mut w = World::new(Some(TerrainGen::new()));
    w.set_mode(bf_game_mode::BF_MODE_CREATIVE);
    w.set_content(content);
    w.init_world(seed);
    let (x, _, z, _) = w.get_player();
    let (mut last, mut n) = ((0, 0, 0), 0);
    for r in 0i32.. {
        for dx in -r..=r {
            for dz in (-r..=r).filter(|dz| dx.abs().max(dz.abs()) == r) {
                if n == chunks {
                    assert!(w.save(&folder(name)));
                    return last;
                }
                let (x, z) = ((x as i32 + dx * 16) & 32767, (z as i32 + dz * 16) & 32767);
                last = (x, worldgen::worldgen_surface_height(x, z, seed) + 1, z);
                w.debug_edit(last.0, last.1, last.2, world::BRICK);
                n += 1;
            }
        }
    }
    unreachable!()
}

// ---- the tests ------------------------------------------------------------

/// How long a guest waits for a big world. BF_CHUNKS=5000 asks for another size.
#[test]
fn a_big_world_arrives_in_seconds_and_nobody_freezes() {
    let chunks = std::env::var("BF_CHUNKS").map_or(1000, |n| n.parse().unwrap());
    let (x, y, z) = build("big-host", chunks);
    let (mut host, mut guest) = (Game::start("big-host"), Game::start("big-guest"));
    let port = port();
    assert_eq!(host.ask(&format!("host {port}")), "BF_OK");
    std::thread::sleep(Duration::from_secs(3)); // both have loaded what is around them
    let quiet = [&mut host, &mut guest].map(|g| g.ask("worst"));
    assert_eq!(guest.ask(&format!("join {port}")), "BF_OK");
    let there = guest.wait_for("seed", &SEED.to_string(), 5.0);
    let entering = guest.ask("worst");
    let all = there + guest.wait_for(&format!("block {x} {y} {z}"), &world::BRICK.to_string(), 60.0);
    let busy = [&mut host, &mut guest].map(|g| g.ask("worst"));
    println!(
        "{chunks} changed chunks: in the host's world after {there:.2} s, all of it after {all:.2} s\n\
         longest frame in ms, host {:.1} before and {:.1} during, guest {:.1} before, {:.1} stepping in, {:.1} during",
        ms(&quiet[0]), ms(&busy[0]), ms(&quiet[1]), ms(&entering), ms(&busy[1])
    );
    assert_eq!(guest.ask(&format!("block {x} {} {z}", y + 3)), "0", "control");
}

/// A host and guests in it, all in one world.
fn together(name: &str, guests: usize) -> Vec<Game> {
    let mut games = vec![Game::start(&format!("{name}-host"))];
    let port = port();
    let seed = games[0].ask("seed");
    assert_eq!(games[0].ask(&format!("host {port}")), "BF_OK");
    for i in 0..guests {
        let mut guest = Game::start(&format!("{name}-guest{i}"));
        assert_eq!(guest.ask(&format!("join {port}")), "BF_OK");
        guest.wait_for("seed", &seed, 10.0);
        games.push(guest);
    }
    for g in &mut games {
        g.wait_for("players", &guests.to_string(), 10.0);
    }
    games
}

/// Going to the menu or quitting: everybody else knows at once.
#[test]
fn whoever_quits_is_gone_at_once() {
    let mut games = together("quits", 2);
    assert_eq!(games[0].ask("others"), "2");
    assert_eq!(games[2].ask("quit"), "gone");
    let seconds = games[0].wait_for("others", "1", 2.0);
    games[0].wait_for("players", "1", 0.5);
    games[1].wait_for("players", "1", 0.5);
    assert_eq!(games[1].ask("toast"), "A friend left.");
    assert_eq!(games[0].ask("stop"), "BF_OK");
    let host = games[1].wait_for("others", "0", 2.0);
    println!("a guest was gone after {seconds:.2} s, the host after {host:.2} s");
    games[1].wait_for("players", "0", 0.5);
    assert_eq!(games[0].ask("others"), "0", "a host who stopped is alone");
}

/// A crash, or no wifi any more: nobody hears anything. After a while they are gone too.
#[test]
fn whoever_crashes_is_gone_after_a_while() {
    let mut games = together("crash", 2);
    games[2].process.kill().unwrap();
    let guest = games[0].wait_for("others", "1", 15.0);
    games[0].wait_for("players", "1", 0.5);
    games[1].wait_for("players", "1", 0.5);
    // The one who is left plays on with everybody else, and then alone.
    assert_eq!(games[0].ask("toast"), "A friend left.");
    games[0].process.kill().unwrap();
    let host = games[1].wait_for("others", "0", 15.0);
    games[1].wait_for("players", "0", 0.5);
    println!("a guest was gone after {guest:.1} s, the host after {host:.1} s");
    assert!(guest > 5.0 && host > 5.0, "a short hiccup must not throw anyone out");
}

impl Game {
    /// Closing the lid: the process stands still, and hears nothing.
    fn signal(&self, what: &str) {
        let done = Command::new("kill").args([what, &self.process.id().to_string()]).status().unwrap();
        assert!(done.success());
    }
}

fn brick(x: i32, y: i32, z: i32) -> (String, String) {
    (format!("place {x} {y} {z} {}", world::BRICK), format!("block {x} {y} {z}"))
}

/// One Mac sleeps longer than the other one waits for it. Nobody does anything, and they are
/// together again, with what both built meanwhile and one player each.
#[test]
fn after_a_long_sleep_they_find_each_other_again() {
    for sleeper in [1, 0] {
        let mut games = together(&format!("sleep{sleeper}"), 1);
        let bricks: Vec<_> = (0..50).map(|i| brick(500 + i * 40, 70, 900)).collect();
        // One just before the lid closes, in the same frame.
        writeln!(games[sleeper].say, "{}", bricks[0].0).unwrap();
        assert_eq!(games[sleeper].ask("where").is_empty(), false);
        games[sleeper].signal("-STOP");
        let awake = 1 - sleeper;
        for b in &bricks[1..] {
            games[awake].ask(&b.0);
        }
        games[awake].wait_for("others", "0", 15.0);
        std::thread::sleep(Duration::from_secs(3));
        games[sleeper].signal("-CONT");
        let seconds = games[awake].wait_for("others", "1", 10.0);
        println!("player {sleeper} slept, and was back after {seconds:.1} s");
        for i in [awake, sleeper] {
            games[i].wait_for("others", "1", 5.0);
            games[i].wait_for("players", "1", 5.0);
            for b in &bricks {
                games[i].wait_for(&b.1, &world::BRICK.to_string(), 5.0);
            }
        }
    }
}

/// H pressed again, J pressed by the host or in the middle of a visit: nothing happens.
#[test]
fn hosting_again_does_not_silently_break_a_connected_guest() {
    let mut games = together("again", 1);
    let port: u16 = games[0].ask("port").parse().unwrap();
    assert_eq!(games[0].ask(&format!("host {port}")), "BF_OK");
    assert_eq!(games[0].ask(&format!("join {port}")), "BF_ERR_NET", "nobody can join themselves");
    assert_eq!(games[1].ask(&format!("join {port}")), "BF_OK");
    assert_eq!(games[1].ask(&format!("host {port}")), "BF_ERR_NET", "it is not the guest's world to share");
    let ((a, seen_a), (b, seen_b)) = (brick(800, 70, 800), brick(840, 70, 800));
    games[0].ask(&a);
    games[1].ask(&b);
    games[1].wait_for(&seen_a, "8", 2.0);
    games[0].wait_for(&seen_b, "8", 2.0);
    for g in &mut games {
        assert_eq!((g.ask("others"), g.ask("players")), ("1".into(), "1".into()));
    }
}

/// The host's game crashes, is started again and hosts the same world. The guest gets back
/// in without doing anything, and what the host had saved is what counts.
#[test]
fn a_guest_gets_back_to_a_host_that_was_started_again() {
    let mut games = together("restart", 1);
    let port = games[0].ask("port");
    games[1].ask("stand 700 90 700");
    let ((saved, see_saved), (unsaved, see_unsaved)) = (brick(700, 70, 700), brick(740, 70, 700));
    games[0].ask(&saved);
    assert_eq!(games[0].ask("save"), "BF_OK");
    games[0].ask(&unsaved);
    games[1].wait_for(&see_unsaved, "8", 2.0);
    games[0].process.kill().unwrap();
    games[0].process.wait().unwrap();
    let folder = std::mem::take(&mut games[0].folder); // or it would be deleted
    games[0] = Game::start_in(folder);
    assert_eq!(games[0].ask(&format!("host {port}")), "BF_OK");
    let seconds = games[0].wait_for("others", "1", 15.0);
    println!("back after {seconds:.1} s");
    games[1].wait_for("players", "1", 5.0);
    games[1].wait_for(&see_saved, "8", 5.0);
    assert_eq!(games[1].ask(&see_unsaved), "0", "the host does not have this one any more");
    assert_eq!(games[1].ask("where"), "700");
    // With another world it is not the visit they were on.
    games[0].process.kill().unwrap();
    games[0].process.wait().unwrap();
    std::fs::remove_dir_all(&games[0].folder).unwrap();
    build_seed("restart-host", 1, 99);
    let folder = std::mem::take(&mut games[0].folder);
    games[0] = Game::start_in(folder);
    assert_eq!(games[0].ask("seed"), "99", "control: another world");
    assert_eq!(games[0].ask(&format!("host {port}")), "BF_OK");
    games[1].wait_for("state", "BF_NET_OTHER_WORLD", 15.0);
    assert_eq!(games[1].ask("seed"), "1337");
    games[0].wait_for("others", "0", 5.0);
}

/// Another version of the game hosts, or knocks. Both are told, and nobody goes anywhere.
#[test]
fn another_version_is_told_apart() {
    let other = std::net::UdpSocket::bind("0.0.0.0:0").unwrap();
    other.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut game = Game::start("version");
    assert_eq!(game.ask(&format!("join {}", other.local_addr().unwrap().port())), "BF_OK");
    let mut buf = [0u8; 2048];
    let (n, from) = other.recv_from(&mut buf).unwrap();
    assert!(n > 42 && buf[..4] == *b"BFNW", "control: it asks");
    // What a newer host answers: its own version, and the flag that says why.
    buf[4] += 1;
    buf[7] = 0x81;
    other.send_to(&buf[..42], from).unwrap();
    game.wait_for("state", "BF_NET_OTHER_VERSION", 2.0);
    assert_eq!(game.ask("seed"), "1337", "they stay at home");
    // And now somebody with an older one knocks here.
    let port = port();
    assert_eq!(game.ask(&format!("host {port}")), "BF_OK");
    assert_eq!(game.ask("other_version"), "0");
    let mut hello = b"BFNW\x01\x00\x00\x00\x01\x00\x00\x00".to_vec();
    hello.resize(24, 0);
    hello[22] = 2;
    hello.extend_from_slice(&[1, 0]);
    other.send_to(&hello, ("127.0.0.1", port)).unwrap();
    game.wait_for("other_version", "1", 2.0);
    assert_eq!((game.ask("state"), game.ask("others")), ("BF_NET_HOSTING".into(), "0".into()));
}

/// The iPad app goes to the background and comes back: at once, whoever hosts.
#[test]
fn back_from_the_background_they_are_together_at_once() {
    for away in [1, 0] {
        let mut games = together(&format!("away{away}"), 1);
        games[1].ask("stand 700 90 700");
        games[away].ask("away");
        let (place, block) = brick(700, 70, 700);
        games[1 - away].ask(&place);
        std::thread::sleep(Duration::from_secs(1));
        assert_eq!(games[away].ask("back"), "BF_OK");
        let seconds = games[away].wait_for(&block, &world::BRICK.to_string(), 6.0);
        println!("player {away} was back after {seconds:.1} s");
        for g in &mut games {
            g.wait_for("players", "1", 5.0);
            assert_eq!(g.ask("others"), "1");
        }
        assert_eq!(games[1].ask("where"), "700", "the guest must still be where they were");
    }
}

/// The wifi goes while a guest has their hand in a chest. Nothing in it is lost or doubled.
#[test]
fn a_chest_keeps_its_count_when_the_link_breaks() {
    let mut games = together("chest", 1);
    assert_eq!(games[0].ask(&format!("place 600 70 600 {}", world::CHEST)), "placed");
    assert_eq!(games[0].ask("fill 600 70 600"), "true");
    let full = Instant::now();
    while games[1].ask("take 600 70 600 8") != "false" || games[1].ask("block 600 70 600") != world::CHEST.to_string() {
        assert!(full.elapsed().as_secs() < 5);
    }
    std::thread::sleep(Duration::from_millis(300));
    games[1].ask("away"); // from here on nothing gets out, and what comes in is lost
    let had: i32 = games[1].ask("gems").parse().unwrap();
    assert_eq!(games[1].ask("take 600 70 600 0"), "true");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(games[1].ask("back"), "BF_OK");
    games[1].wait_for("gems", &(had + 9).to_string(), 6.0);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(games[1].ask("gems"), (had + 9).to_string());
    assert_eq!(games[0].ask("take 600 70 600 0"), "false", "the host still has them too");
}

/// A bad wifi between a port of its own and the host: every datagram takes `delay`, one in
/// `lose_one_in` never arrives, and no more than `bytes_per_second` go through each way.
/// It stops with the test.
fn bad_wifi(host: u16, delay: Duration, lose_one_in: u64, bytes_per_second: f64) -> u16 {
    let front = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let back = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    front.set_nonblocking(true).unwrap();
    back.set_nonblocking(true).unwrap();
    let port = front.local_addr().unwrap().port();
    std::thread::spawn(move || {
        let mut guest = None;
        let mut dice = 88172645463325252u64;
        // For each way what is in the air, and when the last of it is through.
        let mut air = [std::collections::VecDeque::<(Instant, Vec<u8>)>::new(), Default::default()];
        let mut free = [Instant::now(); 2];
        let mut buf = [0u8; 2048];
        loop {
            for way in 0..2 {
                while let Ok((n, from)) = [&front, &back][way].recv_from(&mut buf) {
                    if way == 0 {
                        guest = Some(from);
                    }
                    dice ^= dice << 13;
                    dice ^= dice >> 7;
                    dice ^= dice << 17;
                    // A router that is this far behind throws away what comes next.
                    let behind = free[way].saturating_duration_since(Instant::now());
                    if dice % lose_one_in == 0 || behind > Duration::from_millis(300) {
                        continue;
                    }
                    free[way] = free[way].max(Instant::now()) + Duration::from_secs_f64(n as f64 / bytes_per_second);
                    air[way].push_back((free[way] + delay, buf[..n].to_vec()));
                }
                while air[way].front().is_some_and(|(at, _)| *at <= Instant::now()) {
                    let (_, d) = air[way].pop_front().unwrap();
                    let _ = match (way, guest) {
                        (0, _) => back.send_to(&d, ("127.0.0.1", host)),
                        (_, Some(guest)) => front.send_to(&d, guest),
                        _ => Ok(0),
                    };
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    port
}

/// 1,000 changed chunks over 2 Mbit/s with 50 ms each way and one packet in twenty lost,
/// while both build. It takes its time, but they are together all along.
#[test]
fn a_slow_and_lossy_wifi_only_takes_longer() {
    let (x, y, z) = build("slow-host", 1000);
    let mut games = [Game::start("slow-host"), Game::start("slow-guest")];
    let host = port();
    assert_eq!(games[0].ask(&format!("host {host}")), "BF_OK");
    let wifi = bad_wifi(host, Duration::from_millis(50), 20, 250_000.0);
    assert_eq!(games[1].ask(&format!("join {wifi}")), "BF_OK");
    let there = games[1].wait_for("seed", &SEED.to_string(), 10.0);
    let bricks: Vec<_> = (0..40).map(|i| brick(500 + i * 3, 90, 900 + i % 2)).collect();
    let mut slowest = 0.0f64;
    for (i, b) in bricks.iter().enumerate() {
        games[i % 2].ask(&b.0);
        slowest = slowest.max(games[1 - i % 2].wait_for(&b.1, "8", 10.0));
        assert_eq!((games[0].ask("others"), games[1].ask("others")), ("1".into(), "1".into()));
    }
    let start = Instant::now();
    let all = games[1].wait_for(&format!("block {x} {y} {z}"), "8", 60.0);
    println!(
        "bad wifi: in the world after {there:.1} s, a block took at most {slowest:.1} s, and {all:.1} s after \
         {} blocks the whole world was there ({:?})", bricks.len(), start.elapsed()
    );
}

fn ms(micros: &str) -> f64 {
    micros.parse::<f64>().unwrap() / 1000.0
}
