mod party;
use bfcore::abi::*;
use bfcore::world;
use party::*;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

fn header(channel: u8, flags: u8, seq: u32, ack: u32, bits: u128, from: u32, to: u32, len: u16) -> Vec<u8> {
    let mut d = b"BFNW".to_vec();
    d.extend_from_slice(&bfcore::net::NET_VERSION.to_le_bytes());
    d.extend_from_slice(&[channel, flags]);
    for v in [seq, ack] { d.extend_from_slice(&v.to_le_bytes()); }
    d.extend_from_slice(&bits.to_le_bytes());
    for v in [from, to] { d.extend_from_slice(&v.to_le_bytes()); }
    d.extend_from_slice(&len.to_le_bytes());
    d
}
fn packet(channel: u8, flags: u8, seq: u32, from: u32, payload: &[u8]) -> Vec<u8> {
    let mut d = header(channel, flags, seq, u32::MAX, 0, from, 0, payload.len() as u16);
    d.extend_from_slice(payload);
    d
}
fn msg(kind: u16, parts: &[&[u8]]) -> Vec<u8> { let mut d = kind.to_le_bytes().to_vec(); parts.iter().for_each(|p| d.extend_from_slice(p)); d }
fn with_end(mut d: Vec<u8>, end: [u8; 4]) -> Vec<u8> { d[36..40].copy_from_slice(&end); d }
fn hello(who: u64) -> Vec<u8> { msg(1, &[&who.to_le_bytes(), &[0; 20]]) }
fn deed(number: u32, what: u8, (x, y, z): (i32, i32, i32), more: &[u8]) -> Vec<u8> {
    let at = [x.to_le_bytes(), y.to_le_bytes(), z.to_le_bytes()].concat();
    msg(11, &[&number.to_le_bytes(), &at, &[what], &at, more])
}
/// Into the air, from right there.
fn edit(number: u32, x: i32, y: i32, z: i32, b: u16) -> Vec<u8> { deed(number, 0, (x, y, z), &[[0, 0], b.to_le_bytes()].concat()) }

struct Bad { s: UdpSocket, seq: u32, from: u32, to: std::cell::Cell<u32> }
impl Bad {
    fn new(port: u16, from: u32) -> Bad { let s = UdpSocket::bind("127.0.0.1:0").unwrap(); s.connect(("127.0.0.1", port)).unwrap(); s.set_nonblocking(true).unwrap(); Bad { s, seq: 0, from, to: 0.into() } }
    /// With the host's end on it, once we have heard of it: nobody else gets in.
    fn send(&self, mut d: Vec<u8>) { d[36..40].copy_from_slice(&self.to.get().to_le_bytes()); let _ = self.s.send(&d); }
    fn say(&mut self, m: &[u8]) { self.seq += 1; self.send(packet(0, 0, self.seq, self.from, m)); }
    fn drain(&self) -> usize {
        let mut b = [0u8; 2048];
        let mut n = 0;
        while let Ok(k) = self.s.recv(&mut b) { n += k; if k >= 42 && b[32..36] != [0; 4] { self.to.set(u32::from_le_bytes(b[32..36].try_into().unwrap())); } }
        n
    }
    /// Until the host has let us in.
    fn enter(&mut self, host: &mut Game, who: u64) {
        let before = host.status().others;
        self.say(&hello(who));
        for _ in 0..200 { host.frame(); self.drain(); self.send(header(2, 1, 0, 0, 0, self.from, 0, 0)); if host.status().others > before { return; } std::thread::sleep(Duration::from_millis(2)); }
        panic!("the host did not let anybody in");
    }
}

fn number(d: &mut Dice) -> i32 {
    match d.below(8) { 0 => i32::MAX, 1 => i32::MIN, 2 => -1, 3 => d.next() as i32, 4 => 32767, 5 => 32768, _ => d.below(300) as i32 }
}
fn float(d: &mut Dice) -> f32 {
    match d.below(8) { 0 => f32::NAN, 1 => f32::INFINITY, 2 => f32::NEG_INFINITY, 3 => f32::MAX, 4 => 99_999.0, 5 => -99_999.0, 6 => f32::from_bits(d.next() as u32), _ => d.below(3000) as f32 }
}
fn some_message(d: &mut Dice, near: (i32, i32, i32)) -> Vec<u8> {
    let kind = if d.one_in(400) { 13 } else { [1u16, 2, 3, 3, 3, 6, 6, 7, 7, 8, 9, 10, 10, 11, 11, 11, 12, 12, 14, 0, 5, 999][d.below(22) as usize] };
    let mut m = kind.to_le_bytes().to_vec();
    let place = |d: &mut Dice, m: &mut Vec<u8>| {
        let p = if d.one_in(3) { [number(d), number(d), number(d)] } else { [near.0 + d.below(6) as i32, near.1 - 2 + d.below(6) as i32, near.2 + d.below(6) as i32] };
        p.iter().for_each(|v| m.extend_from_slice(&v.to_le_bytes()));
    };
    let stack = |d: &mut Dice, m: &mut Vec<u8>| for _ in 0..3 { let v = match d.below(4) { 0 => 65535u16, 1 => 0, 2 => d.next() as u16, _ => d.below(120) as u16 }; m.extend_from_slice(&v.to_le_bytes()); };
    match kind {
        1 => { m.extend_from_slice(&d.next().to_le_bytes()); m.extend_from_slice(&d.next().to_le_bytes()); for _ in 0..2 { m.extend_from_slice(&float(d).to_le_bytes()); } }
        2 => { m.extend_from_slice(&d.below(3).to_le_bytes()); m.push(d.next() as u8); m.extend_from_slice(&(d.next() as u32).to_le_bytes()); m.extend_from_slice(&d.below(2).to_le_bytes()); m.extend_from_slice(&[0; 4]); m.push(d.below(2) as u8); }
        3 => { place(d, &mut m); let b = match d.below(4) { 0 => d.next() as u16, 1 => world::CHEST, _ => d.below(80) as u16 }; m.extend_from_slice(&b.to_le_bytes()); }
        6 => { m.extend_from_slice(&(d.below(40) as u16).to_le_bytes()); for _ in 0..4 { m.extend_from_slice(&float(d).to_le_bytes()); } for _ in 0..12 { m.push(d.next() as u8); } m.extend_from_slice(&float(d).to_le_bytes()); m.push(d.next() as u8); m.push(d.next() as u8); }
        7 => {
            let c = if d.one_in(3) { [number(d), number(d), number(d)] } else { [near.0 / 16 + d.below(3) as i32, near.1 / 16, near.2 / 16 + d.below(3) as i32] };
            c.iter().for_each(|v| m.extend_from_slice(&v.to_le_bytes()));
            for _ in 0..d.below(40) + if d.one_in(2) { 0 } else { 16 } { m.extend_from_slice(&(d.next() as u16).to_le_bytes()); m.push(if d.one_in(4) { d.next() as u8 } else { 255 }); if d.one_in(17) { break; } }
        }
        8 => m.extend_from_slice(&(d.next() as u32).to_le_bytes()),
        9 => { m.extend_from_slice(&(if d.one_in(2) { d.below(20) as u32 } else { u32::MAX }).to_le_bytes()); for _ in 0..d.below(60) { m.extend_from_slice(&number(d).to_le_bytes()); } }
        10 => for _ in 0..d.below(6) { place(d, &mut m); m.push(d.below(3) as u8); for _ in 0..9 { stack(d, &mut m); } },
        11 => {
            // Counting up, or the host has done it already.
            m.extend_from_slice(&(if d.one_in(50) { d.next() as u32 % 1000 } else { NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed) }).to_le_bytes());
            place(d, &mut m);
            let what = d.below(7) as u8;
            m.push(what);
            place(d, &mut m);
            if what == 0 { let v = match d.below(4) { 0 => d.next() as u16, 1 => world::CHEST, _ => d.below(80) as u16 }; m.extend_from_slice(&(if d.one_in(3) { v } else { 0 }).to_le_bytes()); m.extend_from_slice(&v.to_le_bytes()); }
            if what == 1 { m.push(d.below(12) as u8); }
            if what == 4 { m.push(d.below(9) as u8); }
            stack(d, &mut m);
        }
        12 => { m.extend_from_slice(&(d.below(40) as u32).to_le_bytes()); m.push(d.below(2) as u8); m.extend_from_slice(&(d.next() as u16).to_le_bytes()); m.push(d.below(12) as u8); for _ in 0..d.below(12) { stack(d, &mut m); } }
        14 => m.extend_from_slice(&(d.below(40) as u16).to_le_bytes()),
        _ => for _ in 0..d.below(60) { m.push(d.next() as u8); },
    }
    if d.one_in(6) { let n = d.below(m.len() as u64 + 1) as usize; m.truncate(n); }
    if d.one_in(6) { for _ in 0..d.below(30) { m.push(d.next() as u8); } }
    m
}

static NUMBER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

fn rounds() -> u64 { std::env::var("ROUNDS").map_or(3000, |r| r.parse().unwrap()) }

/// Junk of every kind to a host that draws, with a real guest in it, for a long time.
#[test]
fn a_host_survives_anything() {
    let seed = std::env::var("SEED0").map_or(11, |r| r.parse().unwrap());
    let mut d = Dice(seed);
    let mut host = Game::new_world(&scratch("fuzz-host"), 4242);
    let near = host.home();
    let port = host.host();
    let mut bads: Vec<Bad> = (0..3).map(|i| Bad::new(port, 1000 + i)).collect();
    let mut from = 5000;
    let mut got = 0u64;
    let mem = rss_mb();
    for b in &mut bads { b.enter(&mut host, b.from.into()); }
    for n in 0..rounds() {
        for i in 0..bads.len() {
            for _ in 0..d.below(12) {
                let m = some_message(&mut d, near);
                if m.is_empty() || m.starts_with(&[13, 0]) { continue; }
                // Mostly in order, or nothing would get to the session.
                match d.below(12) {
                    0 => { let mut p = packet(d.next() as u8, d.next() as u8, d.next() as u32, bads[i].from, &m); let k = d.below(p.len() as u64) as usize; p[k] ^= d.next() as u8; bads[i].send(p); }
                    1 => { let junk: Vec<u8> = (0..d.below(1500)).map(|_| d.next() as u8).collect(); let _ = bads[i].s.send(&junk); }
                    2 => { let q = bads[i].seq + 1 + d.below(300) as u32; bads[i].send(packet(d.below(4) as u8, d.below(8) as u8, q, bads[i].from, &m)); }
                    3 if d.one_in(20) => { bads[i].seq += 1; bads[i].send(packet(0, 2, bads[i].seq, bads[i].from, &vec![7u8; 1158])); } // never finished
                    4 => { let q = d.next() as u32; bads[i].send(packet(2, 0, q, bads[i].from, &m)); }
                    _ => { bads[i].say(&m); got += 1; }
                }
                // After a goodbye the link is forgotten: knock again on a new one.
                if d.one_in(8000) { from += 1; bads[i].say(&[13, 0]); bads[i] = Bad::new(port, from); let h = d.next(); for _ in 0..3 { host.frame(); } bads[i].enter(&mut host, h); }
            }
            bads[i].drain();
            if d.one_in(12000) { from += 1; bads[i] = Bad::new(port, from); let h = 100_000 + from as u64; if host.status().others < 8 { bads[i].enter(&mut host, h); } }
        }
        host.frame();
        if n % 500 == 0 { let ok: Vec<bool> = (0..3).map(|i| { let q = (near.0 + 300 + i as i32, 60, near.2 + (n / 500) as i32); let n = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed); bads[i].say(&edit(n, q.0, q.1, q.2, 35)); std::thread::sleep(Duration::from_millis(3)); host.frame(); host.w().debug_block_at(q.0, q.1, q.2) == 35 }).collect(); println!("heard {ok:?} near {near:?} barrels {}", (0..6).flat_map(|x| (-2..4).flat_map(move |y| (0..6).map(move |z| (x, y, z)))).filter(|p| host.w().debug_block_at(near.0 + p.0, near.1 + p.1, near.2 + p.2) == world::CHEST).count()); println!("{n}: {:.0} MB, {} edited, {} chests, worst {:?}, others {}", rss_mb(), host.w().debug_edit_count(), host.w().debug_chests().len(), std::mem::take(&mut host.worst), host.status().others); }
    }
    for (x, y, z) in host.w().debug_edited().keys() { assert!((0..2048).contains(x) && (0..2048).contains(z) && (-16..256).contains(y), "outside the world {x} {y} {z}"); }
    assert_eq!(host.save(), bf_result::BF_OK);
    let dir = host.dir.clone();
    let (e, c) = (host.w().debug_edited(), host.w().debug_chests());
    host.close();
    let mut again = Game::load(&dir);
    assert!(again.w().debug_edited() == e && again.w().debug_chests() == c, "saved and loaded it is another world");
    assert!(again.w().lost().is_empty());
    for _ in 0..50 { again.frame(); }
    again.close();
    println!("{got} messages, {} grants of barrels", c.len());
    println!("memory {mem:.0} -> {:.0} MB", rss_mb());
    let _ = std::fs::remove_dir_all(dir);
}

/// The same to a guest, from the host they asked.
#[test]
fn a_guest_survives_any_host() {
    let seed = std::env::var("SEED0").map_or(11, |r| r.parse().unwrap());
    let mut d = Dice(seed);
    for round in 0..4 {
        let mut guest = Game::new_world(&scratch(&format!("fuzz-guest{round}")), 777);
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        s.set_nonblocking(true).unwrap();
        assert_eq!(guest.join(s.local_addr().unwrap().port()), bf_result::BF_OK);
        let mut buf = [0u8; 2048];
        guest.frame();
        let mut to = None;
        let (mut seq, mut end) = (0, [0u8; 4]);
        let mut near = guest.home();
        let own = guest.dir.clone();
        let mut home = Vec::new();
        for n in 0..rounds() / 4 {
            guest.frame();
            while let Ok((_, from)) = s.recv_from(&mut buf) { end.copy_from_slice(&buf[32..36]); if to != Some(from) { to = Some(from); seq = 0; } }
            let Some(to) = to else { continue };
            if n == 3 || (guest.status().state == bf_net_state::BF_NET_LOST && d.one_in(20)) {
                seq += 1;
                let _ = s.send_to(&with_end(packet(0, 0, seq, 9, &msg(2, &[&4242u64.to_le_bytes(), &[1], &7u32.to_le_bytes(), &(1 + d.below(2)).to_le_bytes(), &0u32.to_le_bytes(), &[d.below(2) as u8]])), end), to);
                std::thread::sleep(Duration::from_millis(5));
                guest.frame();
                near = guest.home();
                if n == 3 { assert_eq!(guest.status().state, bf_net_state::BF_NET_JOINED); home = folder(&own); }
            }
            if guest.status().state as i32 >= 10 { guest.join(s.local_addr().unwrap().port()); }
            for _ in 0..if n <= 3 { 0 } else { d.below(20) } {
                if guest.w().debug_guest() && d.one_in(4) { let b = at(near.0 + d.below(20) as i32, near.1, near.2 + d.below(20) as i32); guest.w().chest_take(b, d.below(9) as usize); guest.w().chest_deposit(b, d.below(9) as usize); guest.w().debug_break(b.x, b.y, b.z); }
                let m = some_message(&mut d, near);
                if m.len() > 1 && m[0] == 2 && m[1] == 0 && !d.one_in(40) { continue; } // each makes a world anew
                if m.is_empty() || (m.len() > 1 && m[0] == 13 && !d.one_in(60)) { continue; }
                match d.below(10) {
                    0 => { let mut p = packet(d.next() as u8, d.next() as u8, d.next() as u32, 9, &m); let k = d.below(p.len() as u64) as usize; p[k] ^= d.next() as u8; let _ = s.send_to(&with_end(p, end), to); }
                    1 => { let q = d.next() as u32; let _ = s.send_to(&with_end(packet(2, 0, q, 9, &m), end), to); }
                    _ => { seq += 1; let _ = s.send_to(&with_end(packet(0, 0, seq, 9, &m), end), to); }
                }
            }
        }
        for (x, y, z) in guest.w().debug_edited().keys() { assert!((0..2048).contains(x) && (0..2048).contains(z) && (-16..256).contains(y), "outside {x} {y} {z}"); }
        println!("round {round}: {:.0} MB, {} edited, {} chests, worst {:?}, seed {}", rss_mb(), guest.w().debug_edit_count(), guest.w().debug_chests().len(), guest.worst, guest.w().world_seed());
        guest.save();
        assert!(!home.is_empty() && folder(&own) == home, "the guest's own folder changed");
        guest.close();
        assert!(folder(&own) == home, "the guest's own folder changed on closing");
        let _ = std::fs::remove_dir_all(own);
    }
}

fn flood(name: &str, seconds: u64, per_frame: usize, mut make: impl FnMut(u64) -> Vec<u8>) -> Game {
    let mut host = Game::new_world(&scratch(name), 4242);
    for _ in 0..60 { host.frame(); }
    let port = host.host();
    let mut bad = Bad::new(port, 77);
    bad.enter(&mut host, 1);
    let (mem, t) = (rss_mb(), Instant::now());
    let (mut n, mut frames, mut out) = (0u64, 0u64, 0usize);
    host.worst = Duration::ZERO;
    while t.elapsed().as_secs() < seconds {
        for _ in 0..per_frame { bad.say(&make(n)); n += 1; if n % 32 == 0 { bad.say(&msg(8, &[&[0; 4], &(n as u32).to_le_bytes()])); } if n % 64 == 0 { out += bad.drain(); } }
        host.frame();
        frames += 1;
        out += bad.drain();
    }
    println!("{name}: {n} messages in {frames} frames ({:.0} ms each, worst {:?}), {:.0} -> {:.0} MB, {} edited, {} chests, {out} bytes back, others {}",
        t.elapsed().as_millis() as f64 / frames as f64, host.worst, mem, rss_mb(), host.w().debug_edit_count(), host.w().debug_chests().len(), host.status().others);
    host
}
fn end(g: Game) { let d = g.dir.clone(); g.close(); let _ = std::fs::remove_dir_all(d); }

#[test]
fn flood_of_far_blocks() {
    let host = flood("flood-far", 20, 100, |n| { let i = n as i32; edit(n as u32 + 1, i % 2048 * 16, 70, i / 2048 * 16, world::BRICK) });
    let t = Instant::now();
    assert_eq!(host.save(), bf_result::BF_OK);
    let files = std::fs::read_dir(&host.dir).unwrap().count();
    println!("   saving it takes {:?}, {files} files", t.elapsed());
    end(host);
    assert!(files < 1500, "a stranger made {files} files");
}
#[test]
fn flood_of_hellos() { end(flood("flood-hello", 10, 100, |_| hello(1))); }
#[test]
fn flood_of_hellos_to_a_big_world() {
    let mut host = Game::new_world(&scratch("flood-hello-big"), 4242);
    let (x, y, z) = host.home();
    for i in 0..2000 { host.w().debug_edit((x + i % 40 * 16) & 32767, y + 20, (z + i / 40 * 16) & 32767, world::CHEST); host.w().chest_slots(at((x + i % 40 * 16) & 32767, y + 20, (z + i / 40 * 16) & 32767)); }
    let port = host.host();
    let mut bad = Bad::new(port, 77);
    bad.enter(&mut host, 1);
    let mem = rss_mb();
    host.worst = Duration::ZERO;
    for f in 0..20 {
        for _ in 0..200 { bad.say(&hello(1)); }
        host.frame();
        bad.drain();
        if f < 3 { println!("frame {f}: {:?}, {:.0} -> {:.0} MB", host.worst, mem, rss_mb()); }
    }
    println!("worst {:?}, {:.0} -> {:.0} MB, others {}", host.worst, mem, rss_mb(), host.status().others);
    end(host);
}
#[test]
fn flood_of_barrels() {
    let host = flood("flood-barrels", 20, 200, |n| { let i = (n / 2) as i32; let (x, y, z) = (i % 16 + i / 4096 * 16, 60 + i / 256 % 16, i / 16 % 16); if n % 2 == 0 { edit(n as u32 + 1, x, y, z, world::CHEST) } else { deed(n as u32 + 1, 3, (x, y, z), &[]) } });
    let barrels = host.w().debug_chests().len();
    end(host);
    assert!(barrels <= 10_000, "a stranger opened {barrels} barrels");
}
/// Somebody knocks from many doors, and a friend wants in.
#[test]
fn a_friend_among_strangers() {
    let mut host = Game::new_world(&scratch("doors-host"), 4242);
    let port = host.host();
    let mut guest = Game::new_world(&scratch("doors-guest"), 777);
    let mut bads: Vec<Bad> = (0..8).map(|i| Bad::new(port, 100 + i)).collect();
    for b in &mut bads { let _ = b.s.send(&packet(0, 0, 9, b.from, b"xx")); }
    host.frame();
    assert_eq!(guest.join(port), bf_result::BF_OK);
    let t = Instant::now();
    while t.elapsed().as_secs() < 14 && guest.status().state == bf_net_state::BF_NET_ASKING {
        for b in &mut bads { let _ = b.s.send(&packet(0, 0, 9, b.from, b"xx")); b.drain(); }
        host.frame(); guest.frame();
        std::thread::sleep(Duration::from_millis(10));
    }
    let state = guest.status().state;
    println!("with 8 strangers knocking: {state:?} after {:?}; host shows {} others", t.elapsed(), host.status().others);
    end(host); end(guest);
    assert_eq!(state, bf_net_state::BF_NET_JOINED, "strangers keep a friend out");
}
