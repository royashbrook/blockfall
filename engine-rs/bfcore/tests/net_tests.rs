//! Reliability tests for bfcore::net::ReliableEndpoint, ported 1:1 from the C++
//! tests/unit/test_net.cpp. In-memory lossy links (deterministic PRNG), no real
//! sockets. Same scenarios, same assertions.

use bfcore::net::{NetChannel, ReliableEndpoint};
use std::cell::RefCell;
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Deterministic PRNG matching std::mt19937's role: we only need a reproducible
// stream of doubles in [0,1). A simple xorshift gives stable, seedable output;
// the C++ tests just need *some* deterministic loss pattern, not bit-identical
// mt19937 draws (they assert eventual convergence, not specific drop indices).
// ---------------------------------------------------------------------------
struct Rng {
    state: u64,
}
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng {
            state: seed | 1, // avoid all-zero state
        }
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }
    fn unit(&mut self) -> f64 {
        // 53-bit mantissa worth of randomness mapped to [0,1).
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

// ---------------------------------------------------------------------------
// In-memory lossy link: buffers queued datagrams; on deliver() feeds each to the
// destination endpoint after optionally dropping or delaying one round.
// ---------------------------------------------------------------------------
struct LossyLink {
    rng: Rng,
    drop_rate: f64,
    reorder_rate: f64,
    pending: Vec<Vec<u8>>,
}
impl LossyLink {
    fn new(seed: u64, drop_rate: f64, reorder_rate: f64) -> LossyLink {
        LossyLink {
            rng: Rng::new(seed),
            drop_rate,
            reorder_rate,
            pending: Vec::new(),
        }
    }
    fn set_lossless(&mut self) {
        self.drop_rate = 0.0;
        self.reorder_rate = 0.0;
    }
    /// Deliver: returns datagrams that should reach the destination this round.
    /// Dropped datagrams vanish; reordered ones are held for a later round.
    fn deliver(&mut self) -> Vec<Vec<u8>> {
        let batch = std::mem::take(&mut self.pending);
        let mut out = Vec::new();
        for dg in batch {
            if self.rng.unit() < self.drop_rate {
                continue; // drop
            }
            if self.rng.unit() < self.reorder_rate {
                self.pending.push(dg); // delay one round
                continue;
            }
            out.push(dg);
        }
        out
    }
}

/// A shared queue handle the endpoint sink writes into.
type LinkHandle = Rc<RefCell<LossyLink>>;

fn make_sink(link: LinkHandle) -> Box<dyn FnMut(&[u8])> {
    Box::new(move |dg: &[u8]| {
        link.borrow_mut().pending.push(dg.to_vec());
    })
}

/// One round: deliver both directions, update both ends, deliver standalone acks.
/// Mirrors test_net.cpp `pump`.
fn pump(
    a: &mut ReliableEndpoint,
    b: &mut ReliableEndpoint,
    ab: &LinkHandle,
    ba: &LinkHandle,
    clock: &mut f64,
) {
    *clock += 0.050;
    for dg in ab.borrow_mut().deliver() {
        b.on_datagram(&dg);
    }
    for dg in ba.borrow_mut().deliver() {
        a.on_datagram(&dg);
    }
    a.update(*clock);
    b.update(*clock);
    for dg in ab.borrow_mut().deliver() {
        b.on_datagram(&dg);
    }
    for dg in ba.borrow_mut().deliver() {
        a.on_datagram(&dg);
    }
}

// ===========================================================================
// Test 1 — ReliableOrdered: 200 messages A->B, 30% drop + 30% reorder.
//           B must receive ALL 200 in exact send order.
// ===========================================================================
#[test]
fn reliable_ordered() {
    const MSGS: i32 = 200;
    let link_ab: LinkHandle = Rc::new(RefCell::new(LossyLink::new(0xDEAD_BEEF, 0.30, 0.30)));
    let link_ba: LinkHandle = Rc::new(RefCell::new(LossyLink::new(0xCAFE_BABE, 0.30, 0.30)));

    let mut ep_b = ReliableEndpoint::new(make_sink(link_ba.clone()));
    let mut ep_a = ReliableEndpoint::new(make_sink(link_ab.clone()));

    let received: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
    let rx = received.clone();
    ep_b.set_receiver(Box::new(move |_ch, pl: &[u8]| {
        if pl.len() >= 4 {
            rx.borrow_mut()
                .push(i32::from_le_bytes(pl[..4].try_into().unwrap()));
        }
    }));

    for i in 0..MSGS {
        ep_a.send(NetChannel::ReliableOrdered, &i.to_le_bytes());
    }

    let mut clock = 0.0;
    let mut r = 0;
    while r < 2000 && (received.borrow().len() as i32) < MSGS {
        pump(&mut ep_a, &mut ep_b, &link_ab, &link_ba, &mut clock);
        r += 1;
    }

    let rec = received.borrow();
    assert_eq!(rec.len() as i32, MSGS, "all 200 messages received");
    for (i, &v) in rec.iter().enumerate() {
        assert_eq!(v, i as i32, "messages delivered in exact send order");
    }
}

// ===========================================================================
// Test 2 — ReliableUnordered: 30% drop; all 100 eventually arrive; no dups.
// ===========================================================================
#[test]
fn reliable_unordered() {
    const MSGS: i32 = 100;
    let link_ab: LinkHandle = Rc::new(RefCell::new(LossyLink::new(0x1234_5678, 0.30, 0.0)));
    let link_ba: LinkHandle = Rc::new(RefCell::new(LossyLink::new(0x8765_4321, 0.30, 0.0)));

    let mut ep_b = ReliableEndpoint::new(make_sink(link_ba.clone()));
    let mut ep_a = ReliableEndpoint::new(make_sink(link_ab.clone()));

    let received: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
    let rx = received.clone();
    ep_b.set_receiver(Box::new(move |_ch, pl: &[u8]| {
        if pl.len() >= 4 {
            rx.borrow_mut()
                .push(i32::from_le_bytes(pl[..4].try_into().unwrap()));
        }
    }));

    for i in 0..MSGS {
        ep_a.send(NetChannel::ReliableUnordered, &i.to_le_bytes());
    }

    let mut clock = 0.0;
    let mut r = 0;
    while r < 2000 && (received.borrow().len() as i32) < MSGS {
        pump(&mut ep_a, &mut ep_b, &link_ab, &link_ba, &mut clock);
        r += 1;
    }

    let mut sorted = received.borrow().clone();
    assert_eq!(
        sorted.len() as i32,
        MSGS,
        "all 100 messages eventually received"
    );
    sorted.sort_unstable();
    for i in 1..sorted.len() {
        assert_ne!(sorted[i], sorted[i - 1], "no message delivered twice");
    }
}

// ===========================================================================
// Test 3 — Unreliable: 40% drop; B gets a subset; never delivers an older seq
//           after a newer one (newest-wins monotone).
// ===========================================================================
#[test]
fn unreliable() {
    const MSGS: i32 = 150;
    let link_ab: LinkHandle = Rc::new(RefCell::new(LossyLink::new(0xFEED_FACE, 0.40, 0.0)));

    // B's sink is a no-op (no acks needed for the unreliable test).
    let mut ep_b = ReliableEndpoint::new(Box::new(|_dg: &[u8]| {}));
    let mut ep_a = ReliableEndpoint::new(make_sink(link_ab.clone()));

    let received: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
    let monotone: Rc<RefCell<bool>> = Rc::new(RefCell::new(true));
    let last_val: Rc<RefCell<i32>> = Rc::new(RefCell::new(-1));
    let rx = received.clone();
    let mono = monotone.clone();
    let last = last_val.clone();
    ep_b.set_receiver(Box::new(move |_ch, pl: &[u8]| {
        if pl.len() >= 4 {
            let v = i32::from_le_bytes(pl[..4].try_into().unwrap());
            rx.borrow_mut().push(v);
            if v < *last.borrow() {
                *mono.borrow_mut() = false;
            }
            *last.borrow_mut() = v;
        }
    }));

    for i in 0..MSGS {
        ep_a.send(NetChannel::Unreliable, &i.to_le_bytes());
    }

    let mut clock = 0.0;
    for _ in 0..30 {
        clock += 0.050;
        for dg in link_ab.borrow_mut().deliver() {
            ep_b.on_datagram(&dg);
        }
        ep_a.update(clock);
        ep_b.update(clock);
    }

    let n = received.borrow().len() as i32;
    assert!(n > 0, "at least some messages delivered");
    assert!(n < MSGS, "not all messages delivered (drops expected)");
    assert!(
        *monotone.borrow(),
        "delivered sequence is monotonically non-decreasing (newest-wins)"
    );
}

// ===========================================================================
// Test 4 — Acks clear unacked: after lossless convergence the sender's
//           unacked_count returns to 0 (no infinite resend).
// ===========================================================================
#[test]
fn acks_clear_unacked() {
    const MSGS: i32 = 50;
    let link_ab: LinkHandle = Rc::new(RefCell::new(LossyLink::new(0x9999_AAAA, 0.30, 0.0)));
    let link_ba: LinkHandle = Rc::new(RefCell::new(LossyLink::new(0xBBBB_CCCC, 0.30, 0.0)));

    let mut ep_b = ReliableEndpoint::new(make_sink(link_ba.clone()));
    let mut ep_a = ReliableEndpoint::new(make_sink(link_ab.clone()));
    ep_b.set_receiver(Box::new(|_ch, _pl: &[u8]| {}));

    for i in 0..MSGS {
        ep_a.send(NetChannel::ReliableOrdered, &i.to_le_bytes());
    }

    let mut clock = 0.0;
    // Phase 1: lossy convergence.
    for _ in 0..500 {
        pump(&mut ep_a, &mut ep_b, &link_ab, &link_ba, &mut clock);
    }
    // Phase 2: lossless drain.
    link_ab.borrow_mut().set_lossless();
    link_ba.borrow_mut().set_lossless();
    let mut r = 0;
    while r < 500 && ep_a.unacked_count() > 0 {
        pump(&mut ep_a, &mut ep_b, &link_ab, &link_ba, &mut clock);
        r += 1;
    }

    assert_eq!(
        ep_a.unacked_count(),
        0,
        "after lossless convergence sender unacked_count == 0"
    );
}

// ===========================================================================
// Test 5: two versions of the game meet. Both notice, and that is all that happens.
// ===========================================================================
#[test]
fn another_version_is_noticed_on_both_sides() {
    use bfcore::net::{UdpTransport, NET_VERSION};
    use std::net::UdpSocket;
    let port = UdpSocket::bind("0.0.0.0:0").unwrap().local_addr().unwrap().port();
    let mut host = UdpTransport::new();
    let heard = Rc::new(RefCell::new(0));
    let h = heard.clone();
    host.set_receive_callback(Box::new(move |_, _, _| *h.borrow_mut() += 1));
    assert!(host.start_host(port));
    let other = UdpSocket::bind("127.0.0.1:0").unwrap();
    other.set_read_timeout(Some(std::time::Duration::from_millis(50))).unwrap();
    let poll = |host: &mut UdpTransport| {
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(2));
            host.poll();
        }
    };
    // What version 1 sends to join, header and all, and what a later one might.
    let mut hello = b"BFNW\x01\x00\x00\x00\x01\x00\x00\x00".to_vec();
    hello.resize(24, 0);
    hello[20] = 1;
    hello[22] = 2;
    hello.extend_from_slice(&[1, 0]);
    let mut later = hello.clone();
    later[4] = NET_VERSION as u8 + 1;
    for (bytes, version) in [(&hello, 1), (&later, NET_VERSION + 1)] {
        std::thread::sleep(std::time::Duration::from_millis(210)); // it answers now and then
        assert!(other.send_to(bytes, ("127.0.0.1", port)).is_ok());
        poll(&mut host);
        assert_eq!(host.other_version(), Some(version));
        let mut buf = [0u8; 100];
        let (n, _) = other.recv_from(&mut buf).expect("the other one must hear which version this is");
        assert_eq!((&buf[..4], buf[4]), (&b"BFNW"[..], NET_VERSION as u8));
        // The other one's own such answer is not answered again.
        buf[4] = version as u8;
        std::thread::sleep(std::time::Duration::from_millis(210));
        other.send_to(&buf[..n], ("127.0.0.1", port)).unwrap();
        poll(&mut host);
        assert!(other.recv_from(&mut buf).is_err(), "two versions must not keep answering each other");
    }
    assert_eq!((host.peer_count(), *heard.borrow()), (0, 0), "nobody has joined");
}

// ===========================================================================
// Test 6: someone goes on talking and never confirms a thing. What waits for them must
// not fill the memory.
// ===========================================================================
#[test]
fn whoever_never_confirms_is_dropped() {
    use bfcore::net::UdpTransport;
    use std::net::UdpSocket;
    let port = UdpSocket::bind("0.0.0.0:0").unwrap().local_addr().unwrap().port();
    let mut host = UdpTransport::new();
    assert!(host.start_host(port));
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    // Nothing is ever fed to this end, so it confirms nothing.
    let mut deaf = ReliableEndpoint::new(Box::new(move |d| drop(socket.send_to(d, ("127.0.0.1", port)))));
    let mut frames = 0;
    while host.take_dropped().is_empty() {
        frames += 1;
        assert!(frames < 100, "after {frames} frames with 1000 messages each it still waits for them");
        deaf.send(NetChannel::Unreliable, b"here I am");
        std::thread::sleep(std::time::Duration::from_millis(1));
        host.poll();
        (0..1000).for_each(|_| host.send(NetChannel::ReliableOrdered, &[7; 100], 1));
    }
    assert_eq!(host.peer_count(), 0);
}
