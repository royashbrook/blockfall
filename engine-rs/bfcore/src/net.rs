//! bfcore: reliable messages over UDP, for playing together on one home network.
//!
//!   (A) `ReliableEndpoint`: one link to one other player, over anything that carries
//!       datagrams. Tests run it without sockets.
//!   (B) `UdpTransport`: a socket and one endpoint per player.
//!
//! Every datagram starts with a 42 byte header, all little-endian:
//!   char    magic[4]  = 'B','F','N','W'
//!   uint16  version   = NET_VERSION
//!   uint8   channel
//!   uint8   flags
//!   uint32  seq
//!   uint32  ack       (every reliable packet up to this one has arrived)
//!   uint128 ack_bits  (bit k: ack + k + 1 has arrived too)
//!   uint32  from      (the sender's end of the link, a random number)
//!   uint32  to        (the receiver's end, 0 while the sender does not know it)
//!   uint16  payload_len
//!   ... payload ...
//! The first 8 bytes stay like this in every version, so that any two versions can tell
//! each other apart.

use std::collections::{BTreeMap, VecDeque};
use std::hash::{BuildHasher, Hasher};
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::Instant;

pub const NET_MAGIC: [u8; 4] = [b'B', b'F', b'N', b'W'];
/// Goes up when anything on the wire changes, and when the world generator does: both
/// players make the untouched land themselves.
pub const NET_VERSION: u16 = 2;
pub const NET_HEADER_SIZE: usize = 42;
/// Only the header counts.
pub const FLAG_ACK_ONLY: u8 = 0x01;
/// The next packet carries more of the same message.
const FLAG_MORE: u8 = 0x02;
/// "I don't know you (any more)", in answer to someone who thinks we have a link.
const FLAG_NO_LINK: u8 = 0x04;
/// "I speak this version", in answer to another one. Never answered itself.
const FLAG_OTHER_VERSION: u8 = 0x80;

/// Reliable packets on their way at once: as many as one ack can speak of. It is also what
/// keeps a big message from flooding the network.
const WINDOW: u32 = 128;
/// 1200 bytes with the header go through any home network in one piece.
const MAX_PART: usize = 1200 - NET_HEADER_SIZE;
/// The longest message there is. A peer that sends more is not one of us.
pub const MAX_MESSAGE: usize = 64 * 1024;
/// Packets that may wait for one player, up to 19 MB. Ten seconds of silence, after which
/// someone counts as gone, is far less.
const MOST_WAITING: usize = 16 * 1024;
/// Links at once, with those who only knock. The session decides how many may come in.
const MOST_LINKS: usize = 64;
/// Seconds somebody has to come in.
const KNOCKING: f64 = 5.0;
/// Messages kept for somebody who has not shown yet that they hear us.
const MOST_HELD: usize = 4;
/// Datagrams read in one go, so a flood of them can't stop the game.
const MAX_PER_POLL: usize = 2048;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetChannel {
    ReliableOrdered = 0,
    ReliableUnordered = 1,
    Unreliable = 2,
}

impl NetChannel {
    fn from_u8(v: u8) -> Option<NetChannel> {
        match v {
            0 => Some(NetChannel::ReliableOrdered),
            1 => Some(NetChannel::ReliableUnordered),
            2 => Some(NetChannel::Unreliable),
            _ => None,
        }
    }
}

/// Takes a whole datagram, header and all.
pub type DatagramSink = Box<dyn FnMut(&[u8])>;

/// Called with every message that arrives.
pub type Receiver = Box<dyn FnMut(NetChannel, &[u8])>;

/// A random number that is not 0. The standard library seeds its hash maps from the system.
pub(crate) fn random() -> u64 {
    std::collections::hash_map::RandomState::new().build_hasher().finish() | 1
}

/// The version of a datagram of ours, whichever it is.
fn version_of(d: &[u8]) -> Option<u16> {
    (d.len() >= 8 && d[..4] == NET_MAGIC).then(|| u16::from_le_bytes([d[4], d[5]]))
}

struct Header {
    channel: u8,
    flags: u8,
    seq: u32,
    ack: u32,
    ack_bits: u128,
    from: u32,
    to: u32,
    payload_len: u16,
}

impl Header {
    fn read(d: &[u8]) -> Option<Header> {
        if d.len() < NET_HEADER_SIZE || version_of(d) != Some(NET_VERSION) {
            return None;
        }
        let u32_at = |i: usize| u32::from_le_bytes(d[i..i + 4].try_into().unwrap());
        let h = Header {
            channel: d[6],
            flags: d[7],
            seq: u32_at(8),
            ack: u32_at(12),
            ack_bits: u128::from_le_bytes(d[16..32].try_into().unwrap()),
            from: u32_at(32),
            to: u32_at(36),
            payload_len: u16::from_le_bytes([d[40], d[41]]),
        };
        (NET_HEADER_SIZE + h.payload_len as usize <= d.len()).then_some(h)
    }

    fn write(&self) -> Vec<u8> {
        let mut d = Vec::with_capacity(NET_HEADER_SIZE + self.payload_len as usize);
        d.extend_from_slice(&NET_MAGIC);
        d.extend_from_slice(&NET_VERSION.to_le_bytes());
        d.extend_from_slice(&[self.channel, self.flags]);
        d.extend_from_slice(&self.seq.to_le_bytes());
        d.extend_from_slice(&self.ack.to_le_bytes());
        d.extend_from_slice(&self.ack_bits.to_le_bytes());
        d.extend_from_slice(&self.from.to_le_bytes());
        d.extend_from_slice(&self.to.to_le_bytes());
        d.extend_from_slice(&self.payload_len.to_le_bytes());
        d
    }
}

// ===========================================================================
// (A) ReliableEndpoint
// ===========================================================================

/// A reliable packet on its way.
struct Sent {
    seq: u32,
    sent_at: f64,
    next_then: u32, // the first packet that left after it
    tries: i32,
    datagram: Vec<u8>,
}

/// One end of a link to another player.
pub struct ReliableEndpoint {
    sink: DatagramSink,
    receiver: Option<Receiver>,
    now: f64,
    me: u32,
    them: u32, // 0 until something from them arrives
    both_ways: bool, // they know our end, so they are where they say they are
    said_at: f64, // when we last told them that we hear them
    heard_at: f64,
    given_up: bool, // they told us that they don't know this link any more

    // Going out. The reliable channels share one count; the unreliable one has its own, or
    // its lost packets would leave gaps that ordered delivery waits for.
    next_seq: u32,
    next_unreliable: u32,
    waiting: VecDeque<(NetChannel, u8, Vec<u8>)>, // until there is room in the window
    on_the_way: VecDeque<Sent>,                   // in the order of seq
    round_trip: f64,
    newest_arrived: u32, // of ours, at the other end

    // Coming in: the next packet to deliver, and those that overtook it. One that was
    // delivered already, being unordered, is None.
    expected: u32,
    early: BTreeMap<u32, Option<(u8, Vec<u8>)>>,
    message: Vec<u8>, // the parts so far
    newest_unreliable: u32,
    ack_due: bool,
}

impl ReliableEndpoint {
    pub fn new(sink: DatagramSink) -> ReliableEndpoint {
        ReliableEndpoint {
            sink,
            receiver: None,
            now: 0.0,
            me: random() as u32 | 1,
            them: 0,
            both_ways: false,
            said_at: 0.0,
            heard_at: 0.0,
            given_up: false,
            next_seq: 1,
            next_unreliable: 1,
            waiting: VecDeque::new(),
            on_the_way: VecDeque::new(),
            round_trip: 0.05,
            newest_arrived: 0,
            expected: 1,
            early: BTreeMap::new(),
            message: Vec::new(),
            newest_unreliable: 0,
            ack_due: false,
        }
    }

    pub fn set_receiver(&mut self, cb: Receiver) {
        self.receiver = Some(cb);
    }

    /// Reliable packets that are not confirmed yet.
    pub fn unacked_count(&self) -> usize {
        self.waiting.len() + self.on_the_way.len()
    }

    fn datagram(&self, ch: NetChannel, flags: u8, seq: u32, payload: &[u8]) -> Vec<u8> {
        let ack_bits = self
            .early
            .keys()
            .fold(0u128, |bits, seq| bits | 1 << (seq - self.expected));
        let mut d = Header {
            channel: ch as u8,
            flags,
            seq,
            ack: self.expected - 1,
            ack_bits,
            from: self.me,
            to: self.them,
            payload_len: payload.len() as u16,
        }
        .write();
        d.extend_from_slice(payload);
        d
    }

    /// Send a message. A reliable one arrives, once. An unreliable one has to fit in one
    /// packet, and may be lost.
    pub fn send(&mut self, ch: NetChannel, payload: &[u8]) {
        debug_assert!(payload.len() <= if ch == NetChannel::ReliableOrdered { MAX_MESSAGE } else { MAX_PART });
        if ch == NetChannel::Unreliable {
            let d = self.datagram(ch, 0, self.next_unreliable, payload);
            self.next_unreliable = self.next_unreliable.wrapping_add(1).max(1);
            (self.sink)(&d);
            self.ack_due = false;
            return;
        }
        let mut parts = payload.chunks(MAX_PART).peekable();
        while let Some(part) = parts.next() {
            let flags = if parts.peek().is_some() { FLAG_MORE } else { 0 };
            self.waiting.push_back((ch, flags, part.to_vec()));
        }
        self.fill_window();
    }

    fn fill_window(&mut self) {
        while self.on_the_way.front().is_none_or(|oldest| self.next_seq - oldest.seq < WINDOW) {
            let Some((ch, flags, part)) = self.waiting.pop_front() else { return };
            let datagram = self.datagram(ch, flags, self.next_seq, &part);
            (self.sink)(&datagram);
            self.ack_due = false;
            self.on_the_way.push_back(Sent {
                seq: self.next_seq,
                sent_at: self.now,
                next_then: self.next_seq + 1,
                tries: 0,
                datagram,
            });
            self.next_seq += 1;
        }
    }

    /// Feed in a datagram from the other end.
    pub fn on_datagram(&mut self, d: &[u8]) {
        let Some(h) = Header::read(d) else { return };
        // From before this link, or not meant for it.
        if h.from == 0 || (self.them != 0 && h.from != self.them) || (h.to != 0 && h.to != self.me) {
            return;
        }
        self.heard_at = self.now;
        if self.them == 0 {
            self.them = h.from;
            self.ack_due = true; // so they learn that we hear them
        }
        self.both_ways |= h.to == self.me;

        let before = self.on_the_way.len();
        let (now, mut round_trip, mut newest) = (self.now, self.round_trip, self.newest_arrived);
        self.on_the_way.retain(|p| {
            let arrived = p.seq <= h.ack
                || (p.seq - h.ack <= WINDOW && h.ack_bits >> (p.seq - h.ack - 1) & 1 == 1);
            if arrived {
                newest = newest.max(p.seq);
                // Sent more than once, there is no telling which one this answers. If that
                // is because we are too impatient, this ends it.
                round_trip = if p.tries == 0 {
                    round_trip + (now - p.sent_at - round_trip) / 8.0
                } else {
                    (round_trip * 1.1).min(1.0)
                };
            }
            !arrived
        });
        (self.round_trip, self.newest_arrived) = (round_trip, newest);
        if self.on_the_way.len() < before {
            self.fill_window();
        }

        let payload = &d[NET_HEADER_SIZE..NET_HEADER_SIZE + h.payload_len as usize];
        if h.flags & FLAG_ACK_ONLY != 0 || payload.is_empty() || h.seq == 0 {
            return;
        }
        match NetChannel::from_u8(h.channel) {
            None => {}
            Some(NetChannel::Unreliable) => {
                if h.seq > self.newest_unreliable {
                    self.newest_unreliable = h.seq;
                    self.deliver(NetChannel::Unreliable, payload);
                }
            }
            Some(ch) => {
                self.ack_due = true; // also when it came before: our ack may have been lost
                if h.seq < self.expected || h.seq - self.expected >= WINDOW || self.early.contains_key(&h.seq) {
                    return;
                }
                let ordered = ch == NetChannel::ReliableOrdered;
                self.early.insert(h.seq, ordered.then(|| (h.flags, payload.to_vec())));
                if !ordered {
                    self.deliver(ch, payload);
                }
                while let Some(packet) = self.early.remove(&self.expected) {
                    self.expected += 1;
                    if let Some((flags, part)) = packet {
                        self.take_part(flags, &part);
                    }
                }
            }
        }
    }

    fn take_part(&mut self, flags: u8, part: &[u8]) {
        if self.message.len() + part.len() <= MAX_MESSAGE {
            self.message.extend_from_slice(part);
        }
        if flags & FLAG_MORE == 0 {
            let message = std::mem::take(&mut self.message);
            self.deliver(NetChannel::ReliableOrdered, &message);
        }
    }

    fn deliver(&mut self, ch: NetChannel, message: &[u8]) {
        if let Some(receiver) = self.receiver.as_mut() {
            receiver(ch, message);
        }
    }

    /// Send again what got lost, and confirm what arrived.
    pub fn update(&mut self, now: f64) {
        self.now = now;
        let patience = (self.round_trip * 1.5 + 0.05).clamp(0.1, 1.0);
        let fresh = self.datagram(NetChannel::Unreliable, FLAG_ACK_ONLY, 0, &[]);
        for p in self.on_the_way.iter_mut() {
            let waited = now - p.sent_at;
            // Later ones have arrived, so this one is lost.
            let overtaken = self.newest_arrived > p.next_then + 1;
            if overtaken || waited >= (patience * f64::from(1 << p.tries.min(3))).min(1.0) {
                p.sent_at = now;
                p.next_then = self.next_seq;
                p.tries += 1;
                p.datagram[12..40].copy_from_slice(&fresh[12..40]); // the newest acks
                (self.sink)(&p.datagram);
                self.ack_due = false;
            }
        }
        // We asked, they hear us, and still have nothing to say: our end of it may have got
        // lost, and they wait for that.
        let asking = self.next_seq > 1 && self.them != 0 && self.expected == 1;
        if self.ack_due || (asking && now - self.said_at >= 0.2) {
            self.ack_due = false;
            self.said_at = now;
            (self.sink)(&fresh);
        }
    }
}

// ===========================================================================
// (B) UdpTransport
// ===========================================================================

/// Called with every message that arrives, and who sent it.
pub type ReceiveCallback = Box<dyn FnMut(u32, NetChannel, &[u8])>;

type Shared<T> = std::rc::Rc<std::cell::RefCell<Vec<T>>>;

struct Peer {
    addr: SocketAddr,
    id: u32,
    since: f64,
    is_in: bool, // the session knows them
    held: Vec<(NetChannel, Vec<u8>)>, // what arrived, until the link works both ways
    endpoint: ReliableEndpoint,
}

/// The socket, and a link to every other player. The endpoints' closures write to two
/// shared queues, so that none of them has to hold the socket.
pub struct UdpTransport {
    socket: Option<UdpSocket>,
    started: Instant,
    peers: Vec<Peer>,
    next_peer_id: u32,
    is_host: bool,
    port: u16,                // ours as a host
    host: Option<SocketAddr>, // as a guest
    link_lost: bool,
    dropped: Vec<u32>,
    receiver: Option<ReceiveCallback>,
    outbox: Shared<(SocketAddr, Vec<u8>)>,
    inbox: Shared<(u32, NetChannel, Vec<u8>)>,
    other_version: Option<(u16, f64)>, // and when
    answered_at: f64, // the last time we told another version which one we speak
}

impl UdpTransport {
    pub fn new() -> UdpTransport {
        UdpTransport {
            socket: None,
            started: Instant::now(),
            peers: Vec::new(),
            next_peer_id: 1,
            is_host: false,
            port: 0,
            host: None,
            link_lost: false,
            dropped: Vec::new(),
            receiver: None,
            outbox: Default::default(),
            inbox: Default::default(),
            other_version: None,
            answered_at: f64::MIN,
        }
    }

    pub fn set_receive_callback(&mut self, cb: ReceiveCallback) {
        self.receiver = Some(cb);
    }

    pub fn is_host(&self) -> bool {
        self.is_host
    }

    fn open(port: u16) -> Option<UdpSocket> {
        let socket = UdpSocket::bind(("0.0.0.0", port)).ok()?;
        socket.set_nonblocking(true).ok()?;
        Some(socket)
    }

    pub fn start_host(&mut self, port: u16) -> bool {
        self.is_host = true;
        self.port = port;
        self.socket = Self::open(port);
        self.socket.is_some()
    }

    /// The host becomes peer 1.
    pub fn connect(&mut self, host: &str, port: u16) -> bool {
        self.is_host = false;
        self.host = Self::find(host, port);
        self.reconnect();
        self.host.is_some() && self.socket.is_some()
    }

    /// As a guest: a new socket and a new link to the same host.
    pub fn reconnect(&mut self) {
        self.socket = Self::open(0);
        self.peers.clear();
        self.next_peer_id = 1;
        if let Some(host) = self.host {
            self.add_peer(host);
        }
    }

    /// As a guest: the host has answered on this link, a moment ago. On a slow wifi what they
    /// have to say may still be on its way.
    pub fn is_answering(&self) -> bool {
        let now = self.started.elapsed().as_secs_f64();
        self.peers.first().is_some_and(|p| {
            let e = &p.endpoint;
            !self.is_host && e.them != 0 && !e.given_up && now - e.heard_at < KNOCKING
        })
    }

    /// iPadOS may take the socket of an app in the background, and never says so. So it is
    /// closed on the way there.
    pub fn close(&mut self) {
        self.socket = None;
    }

    /// Who was dropped since the last call, because they never confirm what we send.
    pub fn take_dropped(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.dropped)
    }

    /// Has the host told us that it does not know us any more?
    pub fn take_link_lost(&mut self) -> bool {
        std::mem::take(&mut self.link_lost)
    }

    pub fn stop(&mut self) {
        *self = UdpTransport::new();
    }

    pub fn peer_count(&self) -> u32 {
        self.peers.len() as u32
    }

    /// The version someone spoke in the last half minute who can't play with us because of it.
    pub fn other_version(&self) -> Option<u16> {
        let now = self.started.elapsed().as_secs_f64();
        self.other_version.filter(|&(_, at)| now - at < 30.0).map(|(version, _)| version)
    }

    /// As a guest: ask for the host at another address from now on.
    pub fn set_host(&mut self, host: &str, port: u16) {
        if let Some(addr) = Self::find(host, port) {
            self.host = Some(addr);
        }
    }

    fn find(host: &str, port: u16) -> Option<SocketAddr> {
        (host, port).to_socket_addrs().ok()?.find(SocketAddr::is_ipv4)
    }

    /// As a host: who of them the session let in. Others have a few seconds for that.
    pub fn sort_out(&mut self, is_in: impl Fn(u32) -> bool) {
        let now = self.started.elapsed().as_secs_f64();
        self.peers.iter_mut().for_each(|p| p.is_in = is_in(p.id));
        self.peers.retain(|p| p.is_in || now - p.since < KNOCKING);
    }

    /// Someone left. If they come back, they are somebody new.
    pub fn drop_peer(&mut self, peer: u32) {
        self.peers.retain(|p| p.id != peer);
    }

    /// Send a message to one player, or to all with 0.
    pub fn send(&mut self, ch: NetChannel, payload: &[u8], peer: u32) {
        for p in self.peers.iter_mut().filter(|p| peer == 0 || p.id == peer) {
            p.endpoint.send(ch, payload);
        }
        self.flush();
    }

    /// Once a frame: read the socket, hand on what arrived, confirm it, and send again what
    /// got lost.
    pub fn poll(&mut self) {
        let now = self.started.elapsed().as_secs_f64();
        if self.socket.is_none() {
            // Closed in the background, or the port was not free again yet.
            self.socket = Self::open(if self.is_host { self.port } else { 0 });
        }
        let mut buf = [0u8; 2048];
        for _ in 0..MAX_PER_POLL {
            let Some(Ok((n, from))) = self.socket.as_ref().map(|s| s.recv_from(&mut buf)) else { break };
            self.on_datagram(&buf[..n], from, now);
        }
        self.dropped.extend(self.peers.iter().filter(|p| p.endpoint.waiting.len() > MOST_WAITING).map(|p| p.id));
        self.peers.retain(|p| p.endpoint.waiting.len() <= MOST_WAITING);
        for p in self.peers.iter_mut() {
            p.endpoint.update(now);
        }
        self.flush();
        for (peer, ch, message) in std::mem::take(&mut *self.inbox.borrow_mut()) {
            if let Some(p) = self.peers.iter_mut().find(|p| p.id == peer) {
                if p.endpoint.both_ways || p.held.len() < MOST_HELD {
                    p.held.push((ch, message));
                }
            }
        }
        let Some(receiver) = self.receiver.as_mut() else { return };
        // Anybody can claim to be anywhere. Only who answers from there is let through.
        for p in self.peers.iter_mut().filter(|p| p.endpoint.both_ways) {
            p.held.drain(..).for_each(|(ch, message)| receiver(p.id, ch, &message));
        }
    }

    fn on_datagram(&mut self, d: &[u8], from: SocketAddr, now: f64) {
        let known = self.peers.iter().position(|p| p.addr == from);
        if !self.is_host && known.is_none() {
            return; // a guest talks to nobody but the host
        }
        match version_of(d) {
            None => return,
            Some(NET_VERSION) => {}
            Some(other) => {
                self.other_version = Some((other, now));
                if d[7] & FLAG_OTHER_VERSION == 0 && now - self.answered_at > 0.2 {
                    self.answered_at = now;
                    self.answer(from, FLAG_ACK_ONLY | FLAG_OTHER_VERSION, 0);
                }
                return;
            }
        }
        let Some(h) = Header::read(d) else { return };
        if h.flags & FLAG_NO_LINK != 0 {
            if let Some(i) = known.filter(|&i| !self.is_host && self.peers[i].endpoint.me == h.to) {
                self.peers[i].endpoint.given_up = true;
                self.link_lost = true;
            }
            return;
        }
        if known.is_none() {
            if h.to != 0 {
                // They were asleep for so long that we gave them up.
                self.answer(from, FLAG_ACK_ONLY | FLAG_NO_LINK, h.from);
                return;
            }
            if self.peers.len() >= MOST_LINKS {
                // The one who has been knocking the longest makes way.
                let Some(i) = self.peers.iter().position(|p| !p.is_in) else { return };
                self.peers.remove(i);
            }
            self.add_peer(from);
        }
        let i = known.unwrap_or(self.peers.len() - 1);
        self.peers[i].endpoint.on_datagram(d);
    }

    /// A bare header, to someone we have no link with.
    fn answer(&self, to: SocketAddr, flags: u8, their_end: u32) {
        let h = Header { channel: 2, flags, seq: 0, ack: 0, ack_bits: 0, from: 0, to: their_end, payload_len: 0 };
        self.outbox.borrow_mut().push((to, h.write()));
    }

    fn flush(&mut self) {
        for (addr, d) in std::mem::take(&mut *self.outbox.borrow_mut()) {
            if let Some(socket) = &self.socket {
                let _ = socket.send_to(&d, addr); // what gets lost is sent again
            }
        }
    }

    fn add_peer(&mut self, addr: SocketAddr) {
        let id = self.next_peer_id;
        self.next_peer_id += 1;
        let outbox = self.outbox.clone();
        let mut endpoint =
            ReliableEndpoint::new(Box::new(move |d| outbox.borrow_mut().push((addr, d.to_vec()))));
        endpoint.now = self.started.elapsed().as_secs_f64();
        let inbox = self.inbox.clone();
        endpoint.set_receiver(Box::new(move |ch, message| {
            inbox.borrow_mut().push((id, ch, message.to_vec()));
        }));
        self.peers.push(Peer { addr, id, since: endpoint.now, is_in: false, held: Vec::new(), endpoint });
    }
}

impl Default for UdpTransport {
    fn default() -> Self {
        UdpTransport::new()
    }
}
