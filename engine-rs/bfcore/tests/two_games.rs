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
                let answer = match words[0] {
                    "host" => format!("{:?}", bf_net_host_start(e, n[0] as u16)),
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
                    "worst" => std::mem::take(&mut worst).as_micros().to_string(),
                    "save" => format!("{:?}", bf_world_save(e)),
                    "quit" => {
                        bf_engine_destroy(e);
                        println!("= gone");
                        return;
                    }
                    other => panic!("what is {other}?"),
                };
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
        let folder = folder(name);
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
    let content = Box::leak(Box::new(ContentRegistry::new()));
    assert!(content.load(CONTENT));
    let mut w = World::new(Some(TerrainGen::new()));
    w.set_mode(bf_game_mode::BF_MODE_CREATIVE);
    w.set_content(content);
    w.init_world(SEED);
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
                last = (x, worldgen::worldgen_surface_height(x, z, SEED) + 1, z);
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

fn ms(micros: &str) -> f64 {
    micros.parse::<f64>().unwrap() / 1000.0
}
