//! Real engines through the C calls, over loopback UDP with a bad wifi between them (#359).
#![allow(dead_code)]
use bfcore::abi::*;
use bfcore::ffi::*;
use bfcore::types::IVec3;
use bfcore::world::World;
use std::collections::HashMap;
use std::ffi::CString;
use std::net::{SocketAddr, UdpSocket};
use std::os::raw::c_void;
use std::time::{Duration, Instant};

pub const CONTENT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../content");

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

pub struct Dice(pub u64);
impl Dice {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 { (self.next() >> 16) % n }
    pub fn one_in(&mut self, n: u64) -> bool { self.below(n) == 0 }
}

pub struct Game { pub e: bf_engine, pub dir: String, pub worst: Duration }
impl Game {
    pub fn open(dir: &str, mode: bf_game_mode, distance: u32) -> Game {
        let content = CString::new(CONTENT).unwrap();
        let save = CString::new(dir).unwrap();
        let cfg = bf_engine_config {
            abi_version: BF_ABI_VERSION, world_seed: 0, role: bf_session_role::BF_ROLE_SINGLEPLAYER,
            start_mode: mode, render_distance_chunks: distance, memory_budget_bytes: 0,
            content_dir: content.as_ptr(), save_dir: save.as_ptr(), player_name: save.as_ptr(),
        };
        let mut err = bf_result::BF_OK;
        // The engine keeps the pointers.
        std::mem::forget(content.clone());
        let e = unsafe { bf_engine_create(&bf_engine_config { content_dir: Box::leak(Box::new(content)).as_ptr(), save_dir: Box::leak(Box::new(save)).as_ptr(), ..cfg }, &mut err) };
        assert_eq!(err, bf_result::BF_OK);
        let gpu = bf_gpu_allocator { user: std::ptr::null_mut(), alloc: Some(alloc_fn), free_: Some(free_fn) };
        unsafe { bf_set_gpu_allocator(e, &gpu); }
        Game { e, dir: dir.into(), worst: Duration::ZERO }
    }
    pub fn new_world(dir: &str, seed: u64) -> Game {
        let g = Game::open(dir, bf_game_mode::BF_MODE_CREATIVE, 4);
        assert_eq!(unsafe { bf_world_new(g.e, seed) }, bf_result::BF_OK);
        g
    }
    pub fn load(dir: &str) -> Game {
        let g = Game::open(dir, bf_game_mode::BF_MODE_CREATIVE, 4);
        assert_eq!(unsafe { bf_world_load(g.e) }, bf_result::BF_OK);
        g
    }
    pub fn w(&self) -> &'static mut World<'static> { unsafe { world_of_engine(self.e) } }
    pub fn frame(&mut self) { self.frame_dt(1.0 / 60.0) }
    pub fn frame_dt(&mut self, dt: f64) {
        let t = Instant::now();
        unsafe {
            let input: bf_frame_input = std::mem::zeroed();
            bf_frame_begin(self.e, &input, dt);
            let mut f = std::mem::zeroed();
            bf_frame_acquire_render(self.e, &mut f);
            bf_frame_end(self.e);
        }
        self.worst = self.worst.max(t.elapsed());
    }
    pub fn host(&self) -> u16 {
        loop {
            let port = UdpSocket::bind("0.0.0.0:0").unwrap().local_addr().unwrap().port();
            if unsafe { bf_net_host_start(self.e, port) } == bf_result::BF_OK { return port; }
        }
    }
    pub fn join(&self, port: u16) -> bf_result {
        let ip = CString::new("127.0.0.1").unwrap();
        unsafe { bf_net_client_connect(self.e, ip.as_ptr(), port) }
    }
    pub fn stop(&self) { unsafe { bf_net_stop(self.e); } }
    pub fn status(&self) -> bf_net_status {
        unsafe { let mut s = std::mem::zeroed(); bf_net_status_get(self.e, &mut s); s }
    }
    pub fn save(&self) -> bf_result { unsafe { bf_world_save(self.e) } }
    pub fn home(&self) -> (i32, i32, i32) { let (x, y, z, _) = self.w().get_player(); (x as i32, y as i32, z as i32) }
    pub fn close(self) { unsafe { bf_engine_destroy(self.e) } }
    pub fn count(&self, item: u16) -> i32 { self.w().debug_item_count(item) + self.w().debug_owed(item) }
}

pub fn at(x: i32, y: i32, z: i32) -> IVec3 { IVec3 { x, y, z } }

/// Every file in a folder with its bytes and when it was changed. A game may be saving there
/// right now, so this looks until nothing changes.
pub fn folder(dir: &str) -> Vec<(String, Vec<u8>, std::time::SystemTime)> {
    let look = || {
        let mut v: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten()
            .map(|f| (f.file_name().into_string().unwrap(), std::fs::read(f.path()).ok(), f.metadata().ok().and_then(|m| m.modified().ok()))).collect();
        v.sort();
        v
    };
    loop {
        let (seen, again) = (look(), look());
        if seen == again && seen.iter().all(|f| f.1.is_some() && f.2.is_some()) {
            return seen.into_iter().map(|(name, bytes, at)| (name, bytes.unwrap(), at.unwrap())).collect();
        }
    }
}

pub fn scratch(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("bf-party-{}-{name}", std::process::id()));
    d.to_str().unwrap().into()
}

/// Between one guest and the host: loses, delays, repeats and reorders.
pub struct Wifi {
    front: UdpSocket, host: u16,
    backs: HashMap<SocketAddr, UdpSocket>,
    air: Vec<(Instant, SocketAddr, bool, Vec<u8>)>,
    pub loss: u64, pub dup: u64, pub delay_ms: u64, pub jitter_ms: u64,
    pub cut_to_host: bool, pub cut_to_guest: bool,
    pub port: u16, pub dice: Dice, pub carried: usize,
    /// Where the host is after it started again, and which packet of each way gets lost.
    pub to: Option<u16>, pub lose_to_host: usize, pub lose_to_guest: usize, sent: [usize; 2],
}
impl Wifi {
    pub fn new(host: u16, seed: u64) -> Wifi {
        let front = UdpSocket::bind("127.0.0.1:0").unwrap();
        front.set_nonblocking(true).unwrap();
        Wifi { to: None, lose_to_host: 0, lose_to_guest: 0, sent: [0; 2], port: front.local_addr().unwrap().port(), front, host, backs: HashMap::new(), air: Vec::new(), loss: 0, dup: 0, delay_ms: 0, jitter_ms: 0, cut_to_host: false, cut_to_guest: false, dice: Dice(seed | 1), carried: 0 }
    }
    pub fn host(&self) -> u16 { self.host }
    pub fn bad(mut self) -> Wifi { self.loss = 15; self.dup = 5; self.delay_ms = 10; self.jitter_ms = 60; self }
    fn fly(&mut self, guest: SocketAddr, to_host: bool, d: &[u8]) {
        if (to_host && self.cut_to_host) || (!to_host && self.cut_to_guest) || self.dice.below(100) < self.loss { return; }
        self.sent[to_host as usize] += 1;
        if self.sent[to_host as usize] == if to_host { self.lose_to_host } else { self.lose_to_guest } { return; }
        let times = if self.dice.below(100) < self.dup { 2 } else { 1 };
        for _ in 0..times {
            let ms = self.delay_ms + if self.jitter_ms > 0 { self.dice.below(self.jitter_ms) } else { 0 };
            self.air.push((Instant::now() + Duration::from_millis(ms), guest, to_host, d.to_vec()));
        }
    }
    pub fn pump(&mut self) {
        let mut buf = [0u8; 2048];
        while let Ok((n, from)) = self.front.recv_from(&mut buf) {
            self.backs.entry(from).or_insert_with(|| { let s = UdpSocket::bind("127.0.0.1:0").unwrap(); s.set_nonblocking(true).unwrap(); s });
            let d = buf[..n].to_vec();
            self.fly(from, true, &d);
        }
        let mut back = Vec::new();
        for (&g, s) in &self.backs {
            while let Ok((n, _)) = s.recv_from(&mut buf) { back.push((g, buf[..n].to_vec())); }
        }
        for (g, d) in back { self.fly(g, false, &d); }
        let now = Instant::now();
        let mut i = 0;
        while i < self.air.len() {
            if self.air[i].0 <= now {
                let (_, g, to_host, d) = self.air.swap_remove(i);
                self.carried += 1;
                if to_host { let _ = self.backs[&g].send_to(&d, ("127.0.0.1", self.to.unwrap_or(self.host))); }
                else { let _ = self.front.send_to(&d, g); }
            } else { i += 1; }
        }
    }
}

pub fn rss_mb() -> f64 {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output().unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse::<f64>().unwrap_or(0.0) / 1024.0
}

/// A host and guests, with a wifi each.
pub struct Party { pub games: Vec<Game>, pub wifi: Vec<Wifi> }
impl Party {
    pub fn step(&mut self) {
        let t = Instant::now();
        for w in &mut self.wifi { w.pump(); }
        for g in &mut self.games { g.frame(); }
        for w in &mut self.wifi { w.pump(); }
        std::thread::sleep(Duration::from_millis(8).saturating_sub(t.elapsed()));
    }
    pub fn play(&mut self, seconds: f64) { let t = Instant::now(); while t.elapsed().as_secs_f64() < seconds { self.step(); } }
    /// Until a block that `from` places now is there for `to`. All they say arrives in order,
    /// so by then everything `from` said before has arrived too, however slow this Mac is.
    pub fn until_heard(&mut self, from: usize, to: usize) {
        static HEIGHT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
        let up = HEIGHT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 40;
        let (x, y, z) = self.games[from].home();
        let mark = ((x + 9) & 32767, y + 60 + up, (z + 9) & 32767);
        let b = if self.games[to].w().debug_block_at(mark.0, mark.1, mark.2) == bfcore::world::GLOW { bfcore::world::BRICK } else { bfcore::world::GLOW };
        self.games[from].w().debug_edit(mark.0, mark.1, mark.2, b);
        self.until(40.0, "heard", |p| p.games[to].w().debug_block_at(mark.0, mark.1, mark.2) == b);
    }
    /// Until the host has done all that the guest did, and the guest has every answer.
    pub fn settle(&mut self) {
        self.until_heard(1, 0);
        self.until_heard(0, 1);
    }
    pub fn until(&mut self, at_most: f64, what: &str, f: impl Fn(&Party) -> bool) -> f64 {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed().as_secs_f64() < at_most, "never: {what}; states {:?}", self.games.iter().map(|g| { let s = g.status(); (s.state, s.others, s.arrived) }).collect::<Vec<_>>());
            self.step();
        }
        t.elapsed().as_secs_f64()
    }
    pub fn new(name: &str, guests: usize, seed: u64) -> Party {
        let mut games = vec![Game::new_world(&scratch(&format!("{name}-host")), seed)];
        let port = games[0].host();
        let mut wifi = Vec::new();
        for i in 0..guests {
            let g = Game::new_world(&scratch(&format!("{name}-guest{i}")), 777 + i as u64);
            wifi.push(Wifi::new(port, 99 + i as u64));
            assert_eq!(g.join(wifi[i].port), bf_result::BF_OK);
            games.push(g);
        }
        let mut p = Party { games, wifi };
        p.until(20.0, "all in", |p| p.games.iter().skip(1).all(|g| { let s = g.status(); s.state == bf_net_state::BF_NET_JOINED && s.arrived >= 1.0 }));
        p
    }
    pub fn end(self) {
        for g in self.games { let d = g.dir.clone(); g.close(); let _ = std::fs::remove_dir_all(d); }
    }
}
