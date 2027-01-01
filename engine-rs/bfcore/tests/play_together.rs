//! Playing together: both players' worlds are kept (#358), and they see the same one (#359).
//! Two sessions are joined through the real
//! ReliableEndpoint state machine over in-memory queues, except where a test says socket.

use bfcore::abi::*;
use bfcore::content::ContentRegistry;
use bfcore::net::{NetChannel, ReliableEndpoint};
use bfcore::session::{NetRole, NetSession};
use bfcore::world::{self, World};
use bfcore::worldgen::{self, TerrainGen};

use std::cell::RefCell;
use std::collections::VecDeque;
use std::os::raw::c_void;
use std::rc::Rc;

const CONTENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content");
const SEED: u64 = 4242;

type Wire = Rc<RefCell<Vec<Vec<u8>>>>;
type Inbox = Rc<RefCell<Vec<(NetChannel, Vec<u8>)>>>;
type Outbox = Rc<RefCell<Vec<(u16, NetChannel, Vec<u8>)>>>;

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

fn registry() -> ContentRegistry {
    let mut c = ContentRegistry::new();
    assert!(c.load(CONTENT));
    c
}

fn new_world(c: &ContentRegistry) -> World<'_> {
    let mut w = World::new(Some(TerrainGen::new()));
    w.set_mode(bf_game_mode::BF_MODE_CREATIVE);
    w.set_content(c);
    w.set_allocator(bf_gpu_allocator {
        user: std::ptr::null_mut(),
        alloc: Some(alloc_fn),
        free_: Some(free_fn),
    });
    w.set_render_distance(8);
    w.debug_set_sync_streaming(true);
    w
}

fn frames(w: &mut World, n: usize) -> bf_render_frame {
    let mut f: bf_render_frame = unsafe { std::mem::zeroed() };
    let input: bf_frame_input = unsafe { std::mem::zeroed() };
    let (mut d, mut s, mut p) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..n {
        w.update(&input, 1.0 / 60.0);
        w.build_frame(&mut f, &mut d, &mut s, &mut p, 0.0);
    }
    f
}

fn session(role: NetRole, w: &mut World) -> (NetSession, Outbox) {
    let mut s = NetSession::new(role);
    let out: Outbox = Rc::new(RefCell::new(Vec::new()));
    let o = out.clone();
    s.set_sender(Box::new(move |p, ch, d| o.borrow_mut().push((p, ch, d.to_vec()))));
    s.install_edit_callback(w);
    (s, out)
}

fn endpoint(out: &Wire) -> (ReliableEndpoint, Inbox) {
    let o = out.clone();
    let mut e = ReliableEndpoint::new(Box::new(move |d| o.borrow_mut().push(d.to_vec())));
    let inbox: Inbox = Rc::new(RefCell::new(Vec::new()));
    let i = inbox.clone();
    e.set_receiver(Box::new(move |ch, d| i.borrow_mut().push((ch, d.to_vec()))));
    (e, inbox)
}

/// Host + one guest, wired like bf_frame_begin does it.
struct Pair<'c> {
    host: World<'c>,
    guest: World<'c>,
    hs: NetSession,
    gs: NetSession,
    ho: Outbox,
    go: Outbox,
    he: ReliableEndpoint,
    ge: ReliableEndpoint,
    hi: Inbox,
    gi: Inbox,
    peer: u16, // what the host calls the guest
    to_guest: Wire,
    to_host: Wire,
    now: f64,
    /// The link: how much gets lost, how many frames it takes, what is on its way.
    loss: f64,
    delay: usize,
    air: VecDeque<(Vec<Vec<u8>>, Vec<Vec<u8>>)>,
    dice: u64,
    most_bytes: usize, // to the guest in one frame
}

impl<'c> Pair<'c> {
    fn join(host: World<'c>, guest: World<'c>) -> Pair<'c> {
        let p = Pair::ask_to_join(host, guest);
        assert!(p.gs.joined(), "control: guest joined");
        p
    }
    fn ask_to_join(host: World<'c>, guest: World<'c>) -> Pair<'c> {
        let mut p = Pair::new(host, guest);
        p.pump(30);
        p
    }
    fn new(mut host: World<'c>, mut guest: World<'c>) -> Pair<'c> {
        let (hs, ho) = session(NetRole::Host, &mut host);
        let (mut gs, go) = session(NetRole::Client, &mut guest);
        let to_guest: Wire = Default::default();
        let to_host: Wire = Default::default();
        let (he, hi) = endpoint(&to_guest);
        let (ge, gi) = endpoint(&to_host);
        gs.on_peer_join(1);
        Pair { host, guest, hs, gs, ho, go, he, ge, hi, gi, peer: 1, to_guest, to_host, now: 0.0, loss: 0.0, delay: 0, air: VecDeque::new(), dice: 88172645463325252, most_bytes: 0 }
    }
    /// The guest asks to be let in again, over a new link.
    fn relink(&mut self) {
        self.peer += 1;
        self.air.clear();
        (self.he, self.hi) = endpoint(&self.to_guest);
        (self.ge, self.gi) = endpoint(&self.to_host);
        self.gs.on_link_lost(&mut self.guest);
    }
    fn pump(&mut self, n: usize) {
        for _ in 0..n {
            self.now += 0.016;
            self.hs.update(0.016, &mut self.host);
            self.gs.update(0.016, &mut self.guest);
            for (_, ch, d) in std::mem::take(&mut *self.ho.borrow_mut()) {
                self.he.send(ch, &d);
            }
            for (_, ch, d) in std::mem::take(&mut *self.go.borrow_mut()) {
                self.ge.send(ch, &d);
            }
            self.he.update(self.now);
            self.ge.update(self.now);
            let mut sent = [&self.to_host, &self.to_guest].map(|w| std::mem::take(&mut *w.borrow_mut()));
            self.most_bytes = self.most_bytes.max(sent[1].iter().map(Vec::len).sum());
            let (dice, loss) = (&mut self.dice, self.loss);
            sent.iter_mut().for_each(|w| w.retain(|_| {
                *dice ^= *dice << 13;
                *dice ^= *dice >> 7;
                *dice ^= *dice << 17;
                (*dice % 1000) as f64 >= loss * 1000.0
            }));
            let [a, b] = sent;
            self.air.push_back((a, b));
            if self.air.len() <= self.delay {
                continue;
            }
            let (a, b) = self.air.pop_front().unwrap();
            a.iter().for_each(|d| self.he.on_datagram(d));
            b.iter().for_each(|d| self.ge.on_datagram(d));
            for (ch, d) in std::mem::take(&mut *self.hi.borrow_mut()) {
                self.hs.on_payload(self.peer, ch, &d, &mut self.host);
            }
            for (ch, d) in std::mem::take(&mut *self.gi.borrow_mut()) {
                self.gs.on_payload(1, ch, &d, &mut self.guest);
            }
        }
    }
}

/// May I join? From someone new.
fn hello(who: u64) -> Vec<u8> {
    let mut d = 1u16.to_le_bytes().to_vec();
    d.extend_from_slice(&who.to_le_bytes());
    d.extend_from_slice(&[0; 20]);
    d
}

fn home(w: &World) -> (i32, i32, i32) {
    let (x, y, z, _) = w.get_player();
    (x as i32, y as i32, z as i32)
}

/// A guest builds where they stand, or the host does not believe it.
fn stand(w: &mut World, x: i32, y: i32, z: i32) {
    w.debug_set_camera(x as f32, y as f32 + 3.0, z as f32, 0.0, 0.0);
}

/// The parent has a house. The child joins. Does the child see the house?
#[test]
fn guest_sees_what_the_host_built_before_they_joined() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (x, y, z) = home(&host);
    host.debug_edit(x + 2, y, z + 2, world::BRICK);
    let mut p = Pair::join(host, new_world(&c));
    // Control: an edit made AFTER joining does arrive.
    p.host.debug_edit(x + 3, y, z + 3, world::BRICK);
    p.pump(60);
    assert_eq!(p.guest.debug_block_at(x + 3, y, z + 3), world::BRICK, "control");
    assert_eq!(
        p.guest.debug_block_at(x + 2, y, z + 2),
        world::BRICK,
        "the guest does not see anything built before they joined"
    );
}

/// The host's world is big: 1,500 changed chunks all over the planet, over a link that is
/// slow and loses one packet in ten, while both go on building.
#[test]
fn the_whole_world_arrives_over_a_bad_link() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (x, y, z) = home(&host);
    let far: Vec<_> = (0..1500i32).map(|i| (i * 7919 % 32768, 20 + i % 40, i * 104729 % 32768)).collect();
    far.iter().for_each(|&(x, y, z)| host.debug_edit(x, y, z, world::BRICK));
    let mut p = Pair::new(host, new_world(&c));
    (p.loss, p.delay) = (0.1, 3);
    p.pump(30);
    // Both build while it arrives: next to each other, and in one of the far chunks.
    for i in 0..40 {
        p.host.debug_edit(x + i % 8, y + 8, z + i / 8, world::BRICK);
        stand(&mut p.guest, x, y, z);
        p.guest.debug_edit(x + i % 8, y + 9, z + i / 8, world::GLOW);
        stand(&mut p.guest, far[0].0, far[0].1, far[0].2);
        p.guest.debug_edit(far[0].0, far[0].1 + 1, far[0].2, world::GLOW);
        p.pump(5);
    }
    let mut frames = 200;
    while p.gs.arrived() < 1.0 && frames < 6000 {
        p.pump(10);
        frames += 10;
    }
    p.pump(100);
    println!("{frames} frames, at most {} bytes in one", p.most_bytes);
    let missing = far.iter().filter(|&&(x, y, z)| p.guest.debug_block_at(x, y, z) != world::BRICK).count();
    assert_eq!(missing, 0, "of 1500 blocks the host placed all over the world, the guest misses {missing}");
    // A chunk comes whole, not as one block in the air.
    for &(x, y, z) in &far[..50] {
        let corner = [x, y, z].map(|v| v.div_euclid(16) * 16);
        let [h, g] = [&p.host, &p.guest].map(|w| solid_count(w, corner[0], corner[1], corner[2]));
        assert_eq!(h, g, "the chunk at {corner:?}");
    }
    for i in 0..40 {
        for dy in [8, 9] {
            let at = (x + i % 8, y + dy, z + i / 8);
            assert_eq!(p.host.debug_block_at(at.0, at.1, at.2), p.guest.debug_block_at(at.0, at.1, at.2), "at {at:?}");
        }
    }
    assert_eq!(p.host.debug_block_at(far[0].0, far[0].1 + 1, far[0].2), world::GLOW);
    assert_eq!(p.guest.debug_block_at(far[0].0, far[0].1 + 1, far[0].2), world::GLOW);
    assert!(p.most_bytes < 200_000, "{} bytes in one frame would flood the wifi", p.most_bytes);
}

/// A village the host helped grow has workshops in chunks nobody changed by hand.
#[test]
fn a_village_that_grew_looks_the_same_to_the_guest() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (x, _, z) = home(&host);
    // The nearest village, not a city: those are complete from the start.
    let (ax, az) = (0..).step_by(256).find_map(|r| {
        let (kind, ax, az, _) = worldgen::worldgen_structure_near(x + r, z, SEED);
        (worldgen::worldgen_settlement_near(ax, az, 1, SEED).is_some() && !worldgen::worldgen_is_city(kind)).then_some((ax, az))
    }).unwrap();
    let shape = |w: &mut World| -> Vec<u16> {
        let mut blocks = Vec::new();
        for cx in -1..=1 {
            for cy in 0..4 {
                for cz in -1..=1 {
                    w.debug_generate_chunk_at(ax + cx * 16, cy * 16 + 8, az + cz * 16);
                }
            }
        }
        for dx in -12..12 {
            for y in 0..64 {
                blocks.extend((-12..12).map(|dz| w.debug_block_at(ax + dx, y, az + dz)));
            }
        }
        blocks
    };
    let mut before = new_world(&c);
    before.init_world(SEED);
    host.debug_set_village_tier(ax, az, 2);
    let mut p = Pair::join(host, new_world(&c));
    let grown = shape(&mut p.host);
    assert!(grown != shape(&mut before), "control: it grew");
    assert!(shape(&mut p.guest) == grown, "the guest sees the village as it was");
    // And again while they play, when the land is already there.
    p.host.debug_set_village_tier(ax, az, 3);
    p.pump(120);
    assert_eq!(p.guest.debug_village_tier(ax, az), 3, "it grew again");
}

/// The child joins from inside their own world (J only works in a world), plays, quits.
/// Their own world is as they left it, with what they built since the last save.
#[test]
fn joining_a_friend_does_not_destroy_the_guests_own_world() {
    let c = registry();
    let d = std::env::temp_dir().join(format!("bf-guest-{}", std::process::id()));
    let d = d.to_str().unwrap().to_string();
    let _ = std::fs::remove_dir_all(&d);
    let mut own = new_world(&c);
    own.init_world(777);
    let (x, y, z) = home(&own);
    own.debug_edit(x + 2, y, z + 2, world::BRICK);
    assert!(own.save(&d));

    let mut guest = new_world(&c);
    assert!(guest.load(&d));
    assert_eq!(guest.world_seed(), 777);
    guest.set_save_dir(&d);
    guest.debug_edit(x + 4, y, z + 2, world::BRICK); // not saved yet
    let mut host = new_world(&c);
    host.init_world(SEED);
    let mut p = Pair::join(host, guest);
    p.guest.debug_edit(x + 2, y, z + 2, world::GLOW); // built in the host's world
    assert!(p.guest.save(&d));

    let mut again = new_world(&c);
    assert!(again.load(&d));
    let seed = again.world_seed();
    let blocks = [2, 4].map(|dx| again.debug_block_at(x + dx, y, z + 2));
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(seed, 777, "the guest's own save now holds the host's world seed");
    assert_eq!(blocks, [world::BRICK; 2], "saved block, block placed just before joining");
}

/// If the player's own world cannot be saved, they stay in it and hear about it.
#[test]
fn a_player_whose_world_cannot_be_saved_does_not_leave_it() {
    let c = registry();
    let file = std::env::temp_dir().join(format!("bf-not-a-folder-{}", std::process::id()));
    std::fs::write(&file, b"").unwrap();
    let mut w = new_world(&c);
    w.init_world(777);
    frames(&mut w, 1); // the first frame has its own toast
    let (x, y, z) = home(&w);
    w.debug_edit(x + 2, y, z + 2, world::BRICK);
    w.set_save_dir(file.join("world").to_str().unwrap());
    let joined = w.join_world(SEED, bf_game_mode::BF_MODE_CREATIVE, false);
    let _ = std::fs::remove_file(&file);
    assert!(!joined);
    assert_eq!((w.world_seed(), w.debug_block_at(x + 2, y, z + 2)), (777, world::BRICK));
    let toast = frames(&mut w, 1).hud.achievement_toast;
    assert!(String::from_utf8_lossy(&toast).contains("could not be saved, so you stayed."));
}

/// And while they are at home, the two worlds have nothing to do with each other.
#[test]
fn a_player_who_could_not_leave_shares_nothing_with_the_host() {
    let c = registry();
    let file = std::env::temp_dir().join(format!("bf-stayed-{}", std::process::id()));
    std::fs::write(&file, b"").unwrap();
    let (mut host, mut guest) = (new_world(&c), new_world(&c));
    host.init_world(SEED);
    guest.init_world(777);
    guest.set_save_dir(file.join("world").to_str().unwrap());
    let (x, _, z) = home(&guest);
    let mut p = Pair::ask_to_join(host, guest);
    assert!(!p.gs.joined(), "control: they stayed");
    p.guest.debug_edit(x + 2, 60, z + 2, world::BRICK);
    p.host.debug_edit(x + 4, 60, z + 2, world::GLOW);
    p.pump(60);
    let _ = std::fs::remove_file(&file);
    let at = |w: &World| [2, 4].map(|dx| w.debug_block_at(x + dx, 60, z + 2));
    assert_eq!(at(&p.guest), [world::BRICK, world::AIR], "at home");
    assert_eq!(at(&p.host), [world::AIR, world::GLOW], "in the host's world");
    let seen = frames(&mut p.host, 1);
    let players = unsafe { std::slice::from_raw_parts(seen.entities, seen.entity_count as usize) };
    assert!(!players.iter().any(|e| e.kind == 100), "the host sees someone who is not there");
}

/// The same promise through the app's own calls, over a real socket: the world is saved
/// on joining, and no save after that touches the folder.
#[test]
fn nothing_is_written_to_a_guests_folder_while_they_visit() {
    use bfcore::ffi::*;
    let d = std::env::temp_dir().join(format!("bf-visit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let content = std::ffi::CString::new(CONTENT).unwrap();
    let save = std::ffi::CString::new(d.to_str().unwrap()).unwrap();
    let ip = std::ffi::CString::new("127.0.0.1").unwrap();
    let cfg = bf_engine_config {
        abi_version: BF_ABI_VERSION,
        world_seed: 0,
        role: bf_session_role::BF_ROLE_SINGLEPLAYER,
        start_mode: bf_game_mode::BF_MODE_SURVIVAL,
        render_distance_chunks: 4,
        memory_budget_bytes: 0,
        content_dir: content.as_ptr(),
        save_dir: save.as_ptr(),
        player_name: ip.as_ptr(),
    };
    let folder = || -> Vec<(std::path::PathBuf, Vec<u8>)> {
        let Ok(rd) = std::fs::read_dir(&d) else { return Vec::new() };
        let mut v: Vec<_> =
            rd.flatten().map(|e| (e.path(), std::fs::read(e.path()).unwrap())).collect();
        v.sort();
        v
    };
    let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.set_nonblocking(true).unwrap();
    let out: Wire = Default::default();
    let (mut host, inbox) = endpoint(&out);
    let input: bf_frame_input = unsafe { std::mem::zeroed() };
    unsafe {
        let mut err = bf_result::BF_OK;
        let e = bf_engine_create(&cfg, &mut err);
        assert_eq!(bf_world_new(e, 777), bf_result::BF_OK);
        assert!(folder().is_empty(), "control: nothing saved yet");
        let port = sock.local_addr().unwrap().port();
        assert_eq!(bf_net_client_connect(e, ip.as_ptr(), port), bf_result::BF_OK);
        let mut guest_addr = None;
        for i in 0..400 {
            bf_frame_begin(e, &input, 0.016);
            let mut buf = [0u8; 2048];
            while let Ok((n, from)) = sock.recv_from(&mut buf) {
                guest_addr = Some(from);
                host.on_datagram(&buf[..n]);
            }
            for (_, payload) in std::mem::take(&mut *inbox.borrow_mut()) {
                if payload.starts_with(&1u16.to_le_bytes()) {
                    let mut welcome = 2u16.to_le_bytes().to_vec();
                    welcome.extend_from_slice(&SEED.to_le_bytes());
                    welcome.push(1);
                    welcome.extend_from_slice(&[0; 17]); // no chunks, visit 0, and in colour
                    host.send(NetChannel::ReliableOrdered, &welcome);
                }
            }
            host.update(i as f64 * 0.016);
            for dg in std::mem::take(&mut *out.borrow_mut()) {
                if let Some(to) = guest_addr {
                    let _ = sock.send_to(&dg, to);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let own = folder();
        let saved = bf_world_save(e);
        let after = folder();
        bf_engine_destroy(e);
        let mut back = new_world(Box::leak(Box::new(registry())));
        let loaded = back.load(d.to_str().unwrap());
        let _ = std::fs::remove_dir_all(&d);
        assert!(loaded, "the guest's own world was never saved");
        assert_eq!(back.world_seed(), 777);
        assert_eq!(saved, bf_result::BF_OK);
        assert!(own == after, "a save while visiting changed the guest's folder");
    }
}

/// While a guest waits for the host they asked, somebody else on the wifi says "welcome",
/// knowing everything about the link there is to know. Only the host's word counts. After
/// that, not even the host can move them to another world.
#[test]
fn only_the_host_that_was_asked_can_let_a_guest_in() {
    use bfcore::ffi::*;
    let d = std::env::temp_dir().join(format!("bf-asked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let content = std::ffi::CString::new(CONTENT).unwrap();
    let save = std::ffi::CString::new(d.to_str().unwrap()).unwrap();
    let ip = std::ffi::CString::new("127.0.0.1").unwrap();
    let cfg = bf_engine_config {
        abi_version: BF_ABI_VERSION,
        world_seed: 0,
        role: bf_session_role::BF_ROLE_SINGLEPLAYER,
        start_mode: bf_game_mode::BF_MODE_CREATIVE,
        render_distance_chunks: 4,
        memory_budget_bytes: 0,
        content_dir: content.as_ptr(),
        save_dir: save.as_ptr(),
        player_name: ip.as_ptr(),
    };
    let sockets = [(); 2].map(|_| {
        let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        s.set_nonblocking(true).unwrap();
        s
    });
    let outs: [Wire; 2] = Default::default();
    let mut ends = [endpoint(&outs[0]), endpoint(&outs[1])];
    let welcome = |seed: u64| {
        let mut d = 2u16.to_le_bytes().to_vec();
        d.extend_from_slice(&seed.to_le_bytes());
        d.push(1);
        d.extend_from_slice(&[0; 17]);
        d
    };
    unsafe {
        let mut err = bf_result::BF_OK;
        let e = bf_engine_create(&cfg, &mut err);
        assert_eq!(bf_world_new(e, 777), bf_result::BF_OK);
        let port = sockets[0].local_addr().unwrap().port();
        assert_eq!(bf_net_client_connect(e, ip.as_ptr(), port), bf_result::BF_OK);
        let mut guest = None;
        let mut play = |ends: &mut [(ReliableEndpoint, Inbox); 2], frames: i32| {
            for i in 0..frames {
                bf_frame_begin(e, &std::mem::zeroed(), 0.016);
                let mut buf = [0u8; 2048];
                while let Ok((n, from)) = sockets[0].recv_from(&mut buf) {
                    guest = Some(from);
                    ends.iter_mut().for_each(|end| end.0.on_datagram(&buf[..n]));
                }
                for (end, (socket, out)) in ends.iter_mut().zip(sockets.iter().zip(&outs)) {
                    end.0.update(i as f64 * 0.016);
                    for d in std::mem::take(&mut *out.borrow_mut()) {
                        guest.map(|to| socket.send_to(&d, to));
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            let mut status = std::mem::zeroed();
            bf_net_status_get(e, &mut status);
            (status.state, world_of_engine(e).world_seed())
        };
        assert_eq!(play(&mut ends, 50), (bf_net_state::BF_NET_ASKING, 777));
        ends[1].0.send(NetChannel::ReliableOrdered, &welcome(999));
        let stranger = play(&mut ends, 100);
        ends[0].0.send(NetChannel::ReliableOrdered, &welcome(SEED));
        let host = play(&mut ends, 100);
        ends[0].0.send(NetChannel::ReliableOrdered, &welcome(999));
        let again = play(&mut ends, 100);
        bf_engine_destroy(e);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(stranger, (bf_net_state::BF_NET_ASKING, 777), "after a stranger's welcome");
        assert_eq!(host, (bf_net_state::BF_NET_JOINED, SEED), "control: the host's own welcome");
        assert_eq!(again, (bf_net_state::BF_NET_JOINED, SEED), "a second welcome in the middle of the game");
    }
}

/// Blocks from the guest's own world must not appear inside the host's world.
#[test]
fn guests_old_blocks_do_not_leak_into_the_hosts_world() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (hx, hy, hz) = home(&host);
    let mut guest = new_world(&c);
    guest.init_world(777);
    guest.debug_edit(hx + 40, hy + 6, hz + 4, world::BRICK); // same spot, guest's own world
    let p = Pair::join(host, guest);
    let (h, g) = (
        p.host.debug_block_at(hx + 40, hy + 6, hz + 4),
        p.guest.debug_block_at(hx + 40, hy + 6, hz + 4),
    );
    assert_eq!(h, g, "guest still shows a block from its old world (host {h}, guest {g})");
}

fn solid_count(w: &World, x0: i32, y0: i32, z0: i32) -> i32 {
    let mut n = 0;
    for x in 0..16 {
        for y in 0..16 {
            for z in 0..16 {
                n += i32::from(w.debug_block_at(x0 + x, y0 + y, z0 + z) != world::AIR);
            }
        }
    }
    n
}

/// Players split up. The guest breaks ONE block where the host has no terrain loaded.
#[test]
fn one_block_mined_far_from_the_host_does_not_delete_a_whole_chunk() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    frames(&mut host, 200);
    let (x, _, z) = home(&host);
    let mut p = Pair::join(host, new_world(&c));
    // Next chunk boundary 640 blocks east, the chunk just under the surface.
    let cx = (x + 640).div_euclid(16) * 16;
    let cz = z.div_euclid(16) * 16;
    let s = worldgen::worldgen_surface_height(cx + 8, cz + 8, SEED);
    let cy = (s - 16).div_euclid(16) * 16;
    let mut control = new_world(&c);
    control.init_world(SEED);
    control.debug_generate_chunk_at(cx + 8, cy + 8, cz + 8);
    let expect = solid_count(&control, cx, cy, cz);

    p.guest.debug_generate_chunk_at(cx + 8, cy + 8, cz + 8);
    stand(&mut p.guest, cx + 8, s + 2, cz + 8);
    let y = (cy..cy + 16).find(|&y| p.guest.debug_block_at(cx + 8, y, cz + 8) != world::AIR).unwrap();
    p.guest.debug_edit(cx + 8, y, cz + 8, world::AIR);
    p.pump(60);
    // Now the host walks over to look.
    p.host.debug_set_camera(cx as f32 + 8.0, s as f32 + 4.0, cz as f32 + 8.0, 0.0, 0.0);
    frames(&mut p.host, 400);
    let got = solid_count(&p.host, cx, cy, cz);
    assert!(
        got >= expect - 60,
        "host has {got} solid blocks in that 16x16x16 chunk, terrain has {expect}"
    );
}

/// The same thing on one screen: guest digs a cave 45 blocks from the host.
#[test]
fn guest_digging_down_45_blocks_away_does_not_open_a_void_for_the_host() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    frames(&mut host, 1500);
    let (x, _, z) = home(&host);
    let mut p = Pair::join(host, new_world(&c));
    let mut worst = (0, 0, String::new());
    for (dx, dz) in [(56, 0), (-56, 0), (0, 56), (0, -56), (72, 0), (0, 72)] {
        let cx = (x + dx).div_euclid(16) * 16;
        let cz = (z + dz).div_euclid(16) * 16;
        let s = worldgen::worldgen_surface_height(cx + 8, cz + 8, SEED);
        for cy in [-16, 0, 16] {
            if cy + 16 > s - 2 {
                continue;
            }
            let mut control = new_world(&c);
            control.init_world(SEED);
            control.debug_generate_chunk_at(cx + 8, cy + 8, cz + 8);
            let expect = solid_count(&control, cx, cy, cz);
            p.guest.debug_generate_chunk_at(cx + 8, cy + 8, cz + 8);
            p.guest.debug_edit(cx + 8, cy + 8, cz + 8, world::AIR);
            p.pump(20);
            let got = solid_count(&p.host, cx, cy, cz);
            println!("probe ({dx},{dz}) y {cy}: surface {s}, terrain {expect}, host {got}");
            if expect - got > worst.0 - worst.1 {
                worst = (expect, got, format!("({dx},{dz}) y {cy}..{}", cy + 16));
            }
        }
    }
    assert!(
        worst.0 - worst.1 < 60,
        "one mined block emptied the host's chunk at {}: terrain {} solid, host {}",
        worst.2, worst.0, worst.1
    );
}

/// Put a diamond in a chest for the other player.
#[test]
fn both_players_see_the_same_things_in_a_chest() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (x, y, z) = home(&host);
    let mut p = Pair::join(host, new_world(&c));
    p.host.debug_edit(x + 2, y, z + 2, world::CHEST);
    p.pump(60);
    let pos = bfcore::types::IVec3 { x: x + 2, y, z: z + 2 };
    for i in 0..9 {
        while p.host.chest_take(pos, i) {}
    }
    p.host.debug_clear_inventory();
    let gem = p.host.debug_item_id("crystal_shard");
    p.host.debug_give(gem, 5);
    assert!(p.host.chest_deposit(pos, 0));
    p.pump(60);
    let h: Vec<_> = (0..9).map(|i| p.host.debug_chest_slot(x + 2, y, z + 2, i)).collect();
    let g: Vec<_> = (0..9).map(|i| p.guest.debug_chest_slot(x + 2, y, z + 2, i)).collect();
    assert_eq!(h, g, "host and guest see different chest contents");
}

/// How many of an item there are: in both backpacks, in the chest, and on the host's side of
/// a chest that is gone.
fn count_everywhere(p: &mut Pair, at: (i32, i32, i32), item: u16) -> i32 {
    let in_chest: i32 = (0..9)
        .map(|i| p.host.debug_chest_slot(at.0, at.1, at.2, i))
        .filter(|s| s.0 == item)
        .map(|s| i32::from(s.1))
        .sum();
    p.host.debug_item_count(item) + p.guest.debug_item_count(item) + in_chest
}

fn slot_of(w: &World, item: u16) -> usize {
    (0..36).find(|&i| w.debug_inventory_slot(i).0 == item).unwrap_or(35)
}

/// Both rummage in one chest as fast as they can, over a link that loses one packet in five.
#[test]
fn two_people_at_one_chest_never_lose_or_double_an_item() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (x, y, z) = home(&host);
    let at = (x + 2, y, z + 2);
    let pos = bfcore::types::IVec3 { x: at.0, y: at.1, z: at.2 };
    let mut p = Pair::join(host, new_world(&c));
    p.guest.debug_edit(at.0, at.1, at.2, world::CHEST); // the guest puts it there
    p.pump(30);
    while (0..9).any(|i| p.host.chest_take(pos, i)) {}
    p.host.debug_clear_inventory();
    p.guest.debug_clear_inventory();
    let (gem, coal) = (p.host.debug_item_id("crystal_shard"), p.host.debug_item_id("coal"));
    p.host.debug_give(gem, 100);
    p.guest.debug_give(coal, 90);
    (p.loss, p.delay) = (0.2, 2);
    let mut dice = 7919u64;
    let mut moves = [0, 0];
    for _ in 0..3000 {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        let who = (dice % 2) as usize;
        let w = if who == 0 { &mut p.host } else { &mut p.guest };
        let item = if dice >> 8 & 1 == 0 { gem } else { coal };
        let moved = if dice >> 9 & 1 == 0 {
            w.chest_take(pos, (dice >> 16) as usize % 9)
        } else {
            let slot = slot_of(w, item);
            w.chest_deposit(pos, slot)
        };
        moves[who] += i32::from(moved);
        p.pump((dice >> 24) as usize % 3);
    }
    p.loss = 0.0;
    p.pump(300);
    assert!(moves[0] > 100 && moves[1] > 100, "control: both were busy, {moves:?}");
    let slots = |w: &mut World| (0..9).map(|i| w.debug_chest_slot(at.0, at.1, at.2, i)).collect::<Vec<_>>();
    assert_eq!(slots(&mut p.host), slots(&mut p.guest), "they see different things in it");
    assert_eq!((count_everywhere(&mut p, at, gem), count_everywhere(&mut p, at, coal)), (100, 90));
}

/// The link breaks after the host gave the guest something, and before they heard of it.
/// Asked again over the new link, the host gives the same answer, not the same thing twice.
#[test]
fn what_the_host_gave_just_before_the_link_broke_is_given_once() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (x, y, z) = home(&host);
    let at = (x + 2, y, z + 2);
    let pos = bfcore::types::IVec3 { x: at.0, y: at.1, z: at.2 };
    host.debug_edit(at.0, at.1, at.2, world::CHEST);
    while (0..9).any(|i| host.chest_take(pos, i)) {}
    host.debug_clear_inventory();
    let (gem, coal) = (host.debug_item_id("crystal_shard"), host.debug_item_id("coal"));
    host.debug_give(gem, 40);
    assert!(host.chest_deposit(pos, 0));
    let mut p = Pair::join(host, new_world(&c));
    p.guest.debug_clear_inventory();
    p.guest.debug_give(coal, 20);
    p.pump(5);
    // Everything to the guest gets lost from here on.
    p.delay = 100_000;
    assert!(p.guest.chest_take(pos, 0));
    let slot = slot_of(&p.guest, coal);
    assert!(p.guest.chest_deposit(pos, slot));
    p.guest.debug_edit(x + 5, y, z, world::BRICK);
    p.pump(3);
    let to_host: Vec<_> = p.air.drain(..).flat_map(|(a, _)| a).collect();
    to_host.iter().for_each(|d| p.he.on_datagram(d));
    p.delay = 0;
    for (ch, d) in std::mem::take(&mut *p.hi.borrow_mut()) {
        p.hs.on_payload(1, ch, &d, &mut p.host);
    }
    let slots = |w: &mut World| (0..9).map(|i| w.debug_chest_slot(at.0, at.1, at.2, i)).collect::<Vec<_>>();
    assert_eq!(slots(&mut p.host)[0], (coal, 20), "control: the host has done both");
    assert_eq!((p.guest.debug_item_count(gem), p.guest.debug_item_count(coal)), (0, 0), "control: the guest has not heard");
    p.ho.borrow_mut().clear();
    p.relink();
    p.guest.debug_edit(x + 6, y, z, world::BRICK); // built while the link is down
    p.pump(60);
    assert_eq!((count_everywhere(&mut p, at, gem), count_everywhere(&mut p, at, coal)), (40, 20));
    assert_eq!(p.guest.debug_item_count(gem), 40);
    assert_eq!(slots(&mut p.host), slots(&mut p.guest));
    for x in [x + 5, x + 6] {
        assert_eq!(p.host.debug_block_at(x, y, z), world::BRICK);
    }
    assert_eq!(p.hs.peer_count(), 1, "the old link is forgotten");
}

/// Both break it in the same moment. What was in it goes to one of them.
#[test]
fn a_chest_that_both_break_gives_its_things_once() {
    let c = registry();
    for guest_first in [0, 1, 3, 6] {
        let mut host = new_world(&c);
        host.init_world(SEED);
        let (x, y, z) = home(&host);
        let at = (x + 2, y, z + 2);
        let pos = bfcore::types::IVec3 { x: at.0, y: at.1, z: at.2 };
        host.debug_edit(at.0, at.1, at.2, world::CHEST);
        while (0..9).any(|i| host.chest_take(pos, i)) {}
        host.debug_clear_inventory();
        let gem = host.debug_item_id("crystal_shard");
        host.debug_give(gem, 40);
        assert!(host.chest_deposit(pos, 0));
        let mut p = Pair::join(host, new_world(&c));
        p.guest.debug_clear_inventory();
        p.delay = 2;
        p.guest.debug_break(at.0, at.1, at.2);
        p.pump(guest_first);
        p.host.debug_break(at.0, at.1, at.2);
        p.pump(100);
        let has = [&p.host, &p.guest].map(|w| w.debug_item_count(gem));
        assert_eq!(has.iter().sum::<i32>(), 40, "host and guest have {has:?}, the guest was {guest_first} frames ahead");
        for w in [&p.host, &p.guest] {
            assert_eq!(w.debug_block_at(at.0, at.1, at.2), world::AIR);
        }
    }
}

/// No room in the backpack, no room in the chest, and a chest far from the host.
#[test]
fn a_guest_with_a_full_backpack_loses_nothing_at_a_chest() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (x, _, z) = home(&host);
    let at = (x + 3000, 50, z);
    let pos = bfcore::types::IVec3 { x: at.0, y: at.1, z: at.2 };
    let mut p = Pair::join(host, new_world(&c));
    stand(&mut p.guest, at.0, at.1, at.2);
    p.guest.debug_edit(at.0, at.1, at.2, world::CHEST);
    p.guest.debug_clear_inventory();
    let (gem, dirt) = (p.guest.debug_item_id("crystal_shard"), p.guest.debug_item_id("dirt"));
    p.pump(30);
    for _ in 0..9 {
        for i in 0..9 {
            p.guest.chest_take(pos, i);
        }
        p.pump(30);
    }
    assert!((0..9).all(|i| p.guest.debug_chest_slot(at.0, at.1, at.2, i).1 == 0), "the guest can empty it");
    p.guest.debug_clear_inventory();
    p.guest.debug_give(gem, 50);
    assert!(p.guest.chest_deposit(pos, 0));
    p.pump(30);
    assert_eq!((p.guest.debug_item_count(gem), p.host.debug_chest_slot(at.0, at.1, at.2, 0)), (0, (gem, 50)));
    // Full: it stays in the chest.
    p.guest.debug_fill_inventory(dirt, 64);
    p.guest.chest_take(pos, 0);
    p.pump(30);
    assert_eq!(p.host.debug_chest_slot(at.0, at.1, at.2, 0), (gem, 50));
    // It fills up while the answer is on its way: they get it when there is room again.
    p.guest.debug_clear_inventory();
    assert!(p.guest.chest_take(pos, 0));
    p.guest.debug_fill_inventory(dirt, 64);
    p.pump(30);
    frames(&mut p.guest, 5);
    p.guest.debug_clear_inventory();
    frames(&mut p.guest, 5);
    assert_eq!((p.guest.debug_item_count(gem), p.host.debug_chest_slot(at.0, at.1, at.2, 0).1), (50, 0));
}

/// The guest leaves and joins again: new UDP port, so the host sees a new peer id.
#[test]
fn rejoining_does_not_leave_a_frozen_twin_behind() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (mut hs, _ho) = session(NetRole::Host, &mut host);
    let mut state = 6u16.to_le_bytes().to_vec();
    state.extend_from_slice(&0u16.to_le_bytes());
    for v in [100.0f32, 40.0, 100.0, 0.0] {
        state.extend_from_slice(&v.to_le_bytes());
    }
    state.extend_from_slice(&[1u8; 10]);
    state.extend_from_slice(&[0u8; 8]); // standing still, without armor
    for peer in [1u16, 2] {
        hs.on_payload(peer, NetChannel::ReliableOrdered, &hello(peer.into()), &mut host);
        // ten minutes with nothing from the other peer
        for _ in 0..(600 * 20) {
            hs.on_payload(peer, NetChannel::Unreliable, &state, &mut host);
            hs.update(0.05, &mut host);
        }
    }
    let f = frames(&mut host, 1);
    let ents = unsafe { std::slice::from_raw_parts(f.entities, f.entity_count as usize) };
    let avatars = ents.iter().filter(|e| e.kind == 100).count();
    assert_eq!(avatars, 1, "one sibling is playing but the host shows {avatars} of them");
    assert_eq!(hs.peer_count(), 1, "the departed peer is still being sent everything");
}

/// Lid closed on one Mac for a while; the other keeps playing.
#[test]
fn co_op_recovers_after_one_mac_sleeps() {
    let wire: Wire = Default::default();
    let back: Wire = Default::default();
    let (mut a, _) = endpoint(&wire);
    let (mut b, got) = endpoint(&back);
    let mut now = 0.0;
    for i in 0..8300u32 {
        a.send(NetChannel::ReliableOrdered, &i.to_le_bytes());
        if i % 50 == 0 {
            now += 0.016;
            a.update(now);
        }
        wire.borrow_mut().clear(); // asleep: nothing arrives
    }
    for _ in 0..2000 {
        now += 0.016;
        a.update(now);
        b.update(now);
        let w = std::mem::take(&mut *wire.borrow_mut());
        w.iter().for_each(|d| b.on_datagram(d));
        let w = std::mem::take(&mut *back.borrow_mut());
        w.iter().for_each(|d| a.on_datagram(d));
    }
    let n = got.borrow().len();
    assert_eq!(n, 8300, "awake for 32 s of frames: {} still queued", a.unacked_count());
}

/// Time the host loses per frame once a guest has gone and edits pile up unacked.
#[test]
fn departed_guest_does_not_cost_the_host_frame_time() {
    let sent = Rc::new(RefCell::new(0u64));
    let s = sent.clone();
    let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let dead = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let to = dead.local_addr().unwrap();
    drop(dead);
    let mut e = ReliableEndpoint::new(
        Box::new(move |d| {
            let _ = sock.send_to(d, to);
            *s.borrow_mut() += 1;
        }),
    );
    for i in 0..8192u32 {
        e.send(NetChannel::ReliableOrdered, &[(i & 255) as u8; 16]);
    }
    *sent.borrow_mut() = 0;
    let t = std::time::Instant::now();
    let mut worst = 0.0f64;
    for i in 1..=120 {
        let f = std::time::Instant::now();
        e.update(i as f64 * 0.016 + 1.0);
        worst = worst.max(f.elapsed().as_secs_f64() * 1000.0);
    }
    let total = t.elapsed().as_secs_f64() * 1000.0;
    println!("120 frames: {} datagrams, {total:.1} ms total, worst frame {worst:.1} ms", sent.borrow());
    assert!(worst < 8.0, "worst frame spends {worst:.1} ms resending to a player who left");
}

/// Anyone else on the Wi-Fi can send a guest a datagram.
#[test]
fn a_stranger_cannot_restart_the_guests_world() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let mut p = Pair::join(host, new_world(&c));
    let mut welcome = 2u16.to_le_bytes().to_vec();
    welcome.extend_from_slice(&999u64.to_le_bytes());
    welcome.push(1);
    welcome.extend_from_slice(&[0; 17]);
    p.gs.on_payload(2, NetChannel::ReliableOrdered, &welcome, &mut p.guest);
    assert_eq!(p.guest.world_seed(), SEED, "a packet from peer 2 (not the host) replaced the world");
}

/// Hostile or newer-version payloads must never panic (release aborts on panic).
#[test]
fn odd_payloads_never_panic() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (mut hs, _o) = session(NetRole::Host, &mut host);
    hs.on_payload(1, NetChannel::ReliableOrdered, &hello(1), &mut host);
    let (x, y, z) = home(&host);
    let mut edits = vec![
        (x + 1, y, z, 65535u16),
        (x + 1, y + 1, z, 900),
        (x, i32::MAX, z, 3),
        (x, i32::MIN, z, 3),
        (i32::MIN, y, i32::MAX, 31),
        (x, 100_000, z, 6),
    ];
    for b in 64..90u16 {
        edits.push((x + 2, y, z + b as i32 - 64, b));
    }
    for (i, (ex, ey, ez, b)) in edits.into_iter().enumerate() {
        // A deed: number, where they stand, an edit, where, what was there, what is now.
        let mut d = 11u16.to_le_bytes().to_vec();
        d.extend_from_slice(&(i as u32 + 1).to_le_bytes());
        [ex, ey, ez].iter().for_each(|v| d.extend_from_slice(&v.to_le_bytes()));
        d.push(0);
        [ex, ey, ez].iter().for_each(|v| d.extend_from_slice(&v.to_le_bytes()));
        d.extend_from_slice(&host.debug_block_at(ex, ey, ez).to_le_bytes());
        d.extend_from_slice(&b.to_le_bytes());
        hs.on_payload(1, NetChannel::ReliableOrdered, &d, &mut host);
    }
    assert_eq!(host.debug_block_at(x + 2, y, z + 25), 89, "control: the host does what is in reach");
    assert_eq!((host.debug_block_at(x, i32::MAX, z), host.debug_block_at(x, 100_000, z)), (0, 0));
    for bad in [f32::NAN, f32::INFINITY, f32::MIN] {
        let mut d = 6u16.to_le_bytes().to_vec();
        d.extend_from_slice(&0u16.to_le_bytes());
        for _ in 0..4 {
            d.extend_from_slice(&bad.to_le_bytes());
        }
        d.extend_from_slice(&[255u8; 12]);
        d.extend_from_slice(&bad.to_le_bytes());
        d.extend_from_slice(&[255, 255]);
        hs.on_payload(1, NetChannel::Unreliable, &d, &mut host);
        frames(&mut host, 5);
    }
    // Every kind of message with junk in it, to a host and to a guest.
    let mut rng = 88172645463325252u64;
    let mut p = Pair::join(host, new_world(&c));
    for i in 0..30_000usize {
        let mut d = ((i % 24) as u16).to_le_bytes().to_vec();
        for _ in 0..(rng >> 40) % 90 {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            // Mostly small numbers: they get further.
            d.push(if rng & 3 == 0 { (rng >> 8) as u8 } else { (rng >> 8) as u8 & 1 });
        }
        if i % 24 == 2 {
            continue; // a welcome starts the world over, which takes long
        }
        p.hs.on_payload(1, NetChannel::ReliableOrdered, &d, &mut p.host);
        p.gs.on_payload(1, NetChannel::ReliableOrdered, &d, &mut p.guest);
    }
    frames(&mut p.host, 5);
    frames(&mut p.guest, 5);
    let mut e = ReliableEndpoint::new(Box::new(|_| {}));
    e.set_receiver(Box::new(|_, _| {}));
    for _ in 0..200_000 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let mut d = vec![0u8; 42 + (rng >> 40) as usize % 24];
        d[..4].copy_from_slice(b"BFNW");
        d[4] = 2;
        d[6] = (rng % 5) as u8;
        d[7] = (rng >> 8) as u8 & 3;
        let seq = if rng & 1 == 0 { u32::MAX - (rng >> 50) as u32 % 4 } else { (rng >> 16) as u32 };
        d[8..12].copy_from_slice(&seq.to_le_bytes());
        d[12..16].copy_from_slice(&((rng >> 20) as u32).to_le_bytes());
        d[16..24].copy_from_slice(&rng.to_le_bytes());
        d[32] = 1; // from the same end every time, or it would not listen
        d[40] = (rng >> 30) as u8 % 40;
        e.on_datagram(&d);
    }
    e.update(1.0);
}

/// How fast do edits pile up for a sleeping or departed guest with NOBODY touching
/// anything? (Regrowth alone.) Measurement, prints only.
#[test]
#[ignore = "a measurement"]
fn measure_idle_edit_rate() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    frames(&mut host, 1500);
    let (mut hs, out) = session(NetRole::Host, &mut host);
    hs.on_payload(1, NetChannel::ReliableOrdered, &hello(1), &mut host);
    let mut total = 0;
    for minute in 1..=10 {
        for _ in 0..3600 {
            let input: bf_frame_input = unsafe { std::mem::zeroed() };
            host.update(&input, 1.0 / 60.0);
            hs.update(1.0 / 60.0, &mut host);
        }
        total += out.borrow_mut().drain(..).filter(|(_, ch, _)| *ch == NetChannel::ReliableOrdered).count();
        println!("minute {minute}: {total} edits queued for the guest, standing still");
    }
}

/// How often are two random worlds' homes close enough that a guest's old terrain
/// (render distance 24 each) overlaps the host's home? Measurement, prints only.
#[test]
#[ignore = "a measurement"]
fn measure_home_overlap() {
    let homes: Vec<(f32, f32)> = (1..=120u64)
        .map(|i| {
            let seed = i.wrapping_mul(0x9E3779B97F4A7C15);
            let (_, x, z) = worldgen::worldgen_city_near(0, 0, 4096, seed).unwrap_or((0, 0, 0));
            (x as f32, z as f32)
        })
        .collect();
    let (mut near, mut n) = (0, 0);
    for i in 0..homes.len() {
        for j in 0..i {
            n += 1;
            let (dx, dz) = (homes[i].0 - homes[j].0, homes[i].1 - homes[j].1);
            near += i32::from(dx.abs().max(dz.abs()) < 768.0);
        }
    }
    println!("{near} of {n} random world pairs overlap ({:.0}%)", near as f32 * 100.0 / n as f32);
}

/// Guest was standing where the host's home is, in its own world, then joins.
#[test]
fn guest_gets_the_hosts_terrain_not_a_patchwork() {
    let c = registry();
    let mut host = new_world(&c);
    host.init_world(SEED);
    let (hx, hy, hz) = home(&host);
    frames(&mut host, 300);
    let mut guest = new_world(&c);
    guest.init_world(777);
    guest.debug_set_camera(hx as f32, hy as f32 + 10.0, hz as f32, 0.0, 0.0);
    frames(&mut guest, 300);
    let mut p = Pair::join(host, guest);
    frames(&mut p.guest, 300);
    let (mut diff, mut n) = (0, 0);
    for dx in (-48..=48).step_by(4) {
        for dz in (-48..=48).step_by(4) {
            let s = worldgen::worldgen_surface_height(hx + dx, hz + dz, SEED);
            n += 1;
            diff += i32::from(
                p.host.debug_collide_solid(hx + dx, s, hz + dz) != p.guest.debug_collide_solid(hx + dx, s, hz + dz)
                    || p.host.debug_collide_solid(hx + dx, s + 3, hz + dz)
                        != p.guest.debug_collide_solid(hx + dx, s + 3, hz + dz),
            );
        }
    }
    assert!(diff * 20 < n, "{diff} of {n} ground columns near the host's home differ on the guest");
}

/// Control for the sleep test: naps under the 8192-packet cap do recover, in order.
#[test]
fn shorter_sleeps_do_recover() {
    for total in [3000u32, 5000, 8000] {
        let wire: Wire = Default::default();
        let back: Wire = Default::default();
        let (mut a, _) = endpoint(&wire);
        let (mut b, got) = endpoint(&back);
        for i in 0..total {
            a.send(NetChannel::ReliableOrdered, &i.to_le_bytes());
        }
        wire.borrow_mut().clear();
        let mut now = 0.0;
        for _ in 0..200 {
            now += 0.016;
            a.update(now);
            b.update(now);
            let w = std::mem::take(&mut *wire.borrow_mut());
            w.iter().for_each(|d| b.on_datagram(d));
            let w = std::mem::take(&mut *back.borrow_mut());
            w.iter().for_each(|d| a.on_datagram(d));
        }
        let want: Vec<Vec<u8>> = (0..total).map(|i| i.to_le_bytes().to_vec()).collect();
        let have: Vec<Vec<u8>> = got.borrow().iter().map(|(_, d)| d.clone()).collect();
        assert!(have == want, "{total} sent, {} delivered", have.len());
    }
}
