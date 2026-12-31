//! bfcore: playing together in one world.
//!
//! The HOST owns the world. Clients make the untouched land themselves, from the same seed,
//! so only what players changed goes over the network: every changed chunk after joining,
//! nearest to home first, and every block from then on.
//!
//! Every block edit goes through the host, which applies them in the order they arrive and
//! sends the result to ALL clients, so two clients who edit the same block end up with the
//! host's order. Chunks travel in the same ordered stream as the edits and are read at the
//! moment they are sent, so a chunk never brings back an older block.
//!
//! `NetSession` sends through a callback and is fed through `on_payload()`. The app wires
//! it to the `UdpTransport` in net.rs, tests to a link in memory. The messages are listed at
//! `PktType`. Nothing that arrives is trusted.
//!
//! The session does NOT hold on to the World: every method that needs it takes `&mut World`.
//! Local edits reach it through a shared queue that the World's edit callback fills, see
//! `install_edit_callback()`.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use crate::abi::{
    bf_entity_draw, bf_entity_role_action, bf_game_mode, bf_player_appearance, bf_vec3,
};
use crate::net::{random, NetChannel};
use crate::types::{BlockId, ChunkCoord, IVec3, ItemStack};
use crate::world::{ChestNews, ChestWish, World, CHEST_SLOTS};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetRole {
    Host,
    Client,
}

/// The first two bytes of every message.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u16)]
enum PktType {
    /// Client: may I join? u64 a random number that says who this is until they leave, u64
    /// the visit they want back into (0 for a new one), and 2x f32 where they are there.
    Hello = 1,
    /// Host: u64 seed, u8 mode, u32 how many chunks are coming, u64 a random number for
    /// this visit.
    Welcome = 2,
    /// 3x i32 position, u16 block.
    BlockEdit = 3,
    PlayerState = 6,
    /// Host: a changed chunk, see PaletteChunk::pack.
    Chunk = 7,
    /// Client: u32 how many bytes of chunks it has taken in so far.
    Got = 8,
    /// Host: villages and places, see World::pack_places.
    Places = 9,
    /// Host: what is in some chests. For each one 3x i32 position, u8 1, and the 9 slots,
    /// or u8 0 and 9 empty slots when it is as nobody has touched it.
    Chests = 10,
    /// Client: u32 number, 3x i32 position, u8 0 take, 1 put or 2 empty it, u8 slot, and
    /// what. See ChestWish.
    ChestWish = 11,
    /// Host: u32 number of the wish, then what the client gets for it.
    ChestGrant = 12,
    /// Both: I am leaving.
    Bye = 13,
    /// Host: u16 which other client has left.
    Left = 14,
}

/// Whoever is silent for this many seconds is gone. Everyone says 20 times a second where
/// they are.
const GONE_AFTER: f64 = 10.0;
/// Figures on the screen, whatever a host claims.
const MOST_PLAYERS: usize = 16;
/// How often a client who lost the host asks to be let in again.
const ASK_AGAIN: f64 = 2.0;
/// Answers the host keeps for each client, in case one got lost with the link.
const KEPT_GRANTS: usize = 64;
/// Clients it keeps them for.
const KEPT_CLIENTS: usize = 32;

/// Why a client is not in the host's world, or not any more.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ended {
    HostLeft,
    NoAnswer,
    /// Their own world could not be saved, so they stayed in it.
    StayedHome,
    /// The host was away and is in another world now.
    OtherWorld,
    /// The host's game speaks another version, see net.rs.
    OtherVersion,
}

/// Bytes of chunks on their way to one client. The next ones wait until it has taken these
/// in, so a slow network or a slow Mac gets them slowly, and edits never queue behind more
/// than this.
const CHUNKS_AHEAD: u32 = 64 * 1024;

impl PktType {
    fn from_u16(v: u16) -> Option<PktType> {
        match v {
            1 => Some(PktType::Hello),
            2 => Some(PktType::Welcome),
            3 => Some(PktType::BlockEdit),
            6 => Some(PktType::PlayerState),
            7 => Some(PktType::Chunk),
            8 => Some(PktType::Got),
            9 => Some(PktType::Places),
            10 => Some(PktType::Chests),
            11 => Some(PktType::ChestWish),
            12 => Some(PktType::ChestGrant),
            13 => Some(PktType::Bye),
            14 => Some(PktType::Left),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Little-endian writer and reader.
// ---------------------------------------------------------------------------
struct PktWriter {
    buf: Vec<u8>,
}
impl PktWriter {
    fn new(t: PktType) -> PktWriter {
        PktWriter { buf: (t as u16).to_le_bytes().to_vec() }
    }
    fn put_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    fn put_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn put_ivec3(&mut self, v: IVec3) {
        for n in [v.x, v.y, v.z] {
            self.buf.extend_from_slice(&n.to_le_bytes());
        }
    }
    fn put_stack(&mut self, s: ItemStack) {
        for n in [s.item, s.count, s.durability] {
            self.put_u16(n);
        }
    }
}

struct PktReader<'a> {
    p: &'a [u8],
}
impl<'a> PktReader<'a> {
    fn new(s: &'a [u8]) -> PktReader<'a> {
        PktReader { p: s }
    }
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.p.split_first_chunk::<N>()?;
        self.p = rest;
        Some(*head)
    }
    fn get_u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }
    fn get_u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }
    fn get_u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_le_bytes)
    }
    fn get_u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|b| b[0])
    }
    /// A number that is one: these end up as positions on the screen.
    fn get_f32(&mut self) -> Option<f32> {
        self.take().map(f32::from_le_bytes).filter(|v| v.is_finite())
    }
    fn get_ivec3(&mut self) -> Option<IVec3> {
        let mut n = || self.take().map(i32::from_le_bytes);
        Some(IVec3 { x: n()?, y: n()?, z: n()? })
    }
    fn get_stack(&mut self) -> Option<ItemStack> {
        Some(ItemStack { item: self.get_u16()?, count: self.get_u16()?, durability: self.get_u16()? })
    }
    fn pkt_type(&mut self) -> Option<PktType> {
        PktType::from_u16(self.get_u16()?)
    }
}

/// Sender: emits a payload toward a peer on a channel.
pub type Sender = Box<dyn FnMut(u16, NetChannel, &[u8])>;

/// What this player did, as the World's callbacks tell it.
enum Local {
    Edit(IVec3, BlockId),
    Chest(ChestNews),
}

#[derive(Clone, Copy)]
struct RemotePlayer {
    x: f32,
    y: f32,
    z: f32,
    yaw: f32,
    appearance: bf_player_appearance,
    moving: bool,
    action: u32,
    action_progress: f32,
    silent: f64, // seconds since we heard of them
}

/// What the host keeps about a client who joined.
#[derive(Default)]
struct Guest {
    who: u64,
    to_send: Vec<ChunkCoord>, // the last one goes first
    sent: u32,                // bytes of chunks, wrapping
    got: u32,
    silent: f64, // seconds since the last message
}

/// See the top of this file.
pub struct NetSession {
    role: NetRole,
    sender: Option<Sender>,
    remote: HashMap<u16, RemotePlayer>,
    local_edits: Rc<RefCell<Vec<Local>>>,
    snap_timer: f64,
    local_appearance: bf_player_appearance,
    /// As a host the number of this visit, as a client the one of the visit they are on.
    visit: u64,

    // As a host.
    guests: HashMap<u16, Guest>,
    places: Vec<u8>, // as the guests know them
    places_timer: f64,
    gone: Vec<u16>, // guests who left, for the transport to forget
    grants: Vec<(u64, VecDeque<(u32, Vec<u8>)>)>, // by who asked, the newest last

    // As a client.
    who: u64,
    host: Option<u16>,
    host_silent: f64,
    ended: Option<Ended>,
    joined: bool,
    lost: Option<f64>, // seconds until asking again. They are still in the host's world.
    relink: bool,
    unheard: VecDeque<(IVec3, BlockId)>, // our edits that the host has not sent back yet
    chunks_coming: u32,
    chunks_here: u32,
    got: u32, // bytes, see PktType::Got
    got_told: u32,
    wishes: VecDeque<(u32, IVec3, ChestWish)>, // not answered yet
    next_wish: u32,
}

impl NetSession {
    pub fn new(role: NetRole) -> NetSession {
        NetSession {
            role,
            sender: None,
            remote: HashMap::new(),
            local_edits: Rc::new(RefCell::new(Vec::new())),
            snap_timer: 0.0,
            local_appearance: bf_player_appearance::default(),
            visit: if role == NetRole::Host { random() } else { 0 },
            guests: HashMap::new(),
            places: Vec::new(),
            places_timer: 0.0,
            gone: Vec::new(),
            grants: Vec::new(),
            who: random(),
            host: None,
            host_silent: 0.0,
            ended: None,
            joined: false,
            lost: None,
            relink: false,
            unheard: VecDeque::new(),
            chunks_coming: 0,
            chunks_here: 0,
            got: 0,
            got_told: 0,
            wishes: VecDeque::new(),
            next_wish: 1,
        }
    }

    pub fn set_local_appearance(&mut self, appearance: bf_player_appearance) {
        self.local_appearance = appearance;
    }

    /// Install the World callbacks that funnel local edits into our queue.
    /// Must be called once after construction (the FFI layer does this).
    pub fn install_edit_callback(&self, world: &mut World) {
        let q = self.local_edits.clone();
        world.set_edit_callback(Box::new(move |w, b| q.borrow_mut().push(Local::Edit(w, b))));
        let q = self.local_edits.clone();
        world.set_chest_callback(Box::new(move |news| q.borrow_mut().push(Local::Chest(news))));
    }

    pub fn set_sender(&mut self, s: Sender) {
        self.sender = Some(s);
    }

    pub fn joined(&self) -> bool {
        self.joined
    }

    /// How much of the host's world a client has, 0 to 1.
    pub fn arrived(&self) -> f32 {
        if self.chunks_here >= self.chunks_coming {
            return 1.0;
        }
        self.chunks_here as f32 / self.chunks_coming as f32
    }

    /// How many others are in this world.
    pub fn peer_count(&self) -> u32 {
        match self.role {
            NetRole::Host => self.guests.len() as u32,
            NetRole::Client if self.in_the_same_world() => self.remote.len().max(1) as u32,
            NetRole::Client => 0,
        }
    }

    /// A client who can't hear the host any more, and is trying to get back.
    pub fn lost(&self) -> bool {
        self.lost.is_some()
    }

    /// True once whenever the link has to be made anew before anything else is sent.
    pub fn take_relink(&mut self) -> bool {
        std::mem::take(&mut self.relink)
    }

    /// The link to the host is of no use any more. Ask again, on a new one.
    pub fn on_link_lost(&mut self, world: &mut World) {
        if !self.joined || self.lost.is_some() {
            return;
        }
        world.toast("Getting back to your friend...");
        self.lost = Some(0.0);
        self.remote.clear();
        self.rebuild_avatars(world);
    }

    /// Set once playing together is over for a client. Whoever owns the session should then
    /// drop it.
    pub fn ended(&self) -> Option<Ended> {
        self.ended
    }

    /// Guests who left since the last call.
    pub fn take_gone(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.gone)
    }

    /// The host can be reached as `peer`: ask to join. (Guests announce themselves.)
    pub fn on_peer_join(&mut self, peer: u16) {
        if self.role == NetRole::Client {
            self.host = Some(peer);
            self.host_silent = 0.0;
            self.ask_to_join((0.0, 0.0));
        }
    }

    fn ask_to_join(&mut self, at: (f32, f32)) {
        let mut w = PktWriter::new(PktType::Hello);
        w.put_u64(self.who);
        w.put_u64(self.visit);
        w.put_f32(at.0);
        w.put_f32(at.1);
        self.send_to_all(NetChannel::ReliableOrdered, &w.buf);
    }

    /// A guest is not here any more: take them out of the world, and tell the others.
    pub fn on_peer_leave(&mut self, peer: u16, world: &mut World) {
        if self.guests.remove(&peer).is_none() {
            return;
        }
        self.gone.push(peer);
        let mut w = PktWriter::new(PktType::Left);
        w.put_u16(peer);
        self.send_to_all(NetChannel::ReliableOrdered, &w.buf);
        self.on_left(peer, world);
    }

    fn on_left(&mut self, who: u16, world: &mut World) {
        if self.remote.remove(&who).is_some() {
            world.toast("A friend left.");
            self.rebuild_avatars(world);
        }
    }

    /// This player leaves. It may get lost, so it is said three times; if all are lost, the
    /// others find out by the silence.
    pub fn say_goodbye(&mut self) {
        for _ in 0..3 {
            self.send_to_all(NetChannel::Unreliable, &PktWriter::new(PktType::Bye).buf);
        }
    }

    /// Nobody else is in this player's world any more.
    pub fn leave(&mut self, world: &mut World) {
        self.joined = false;
        self.lost = None;
        self.guests.clear();
        self.remote.clear();
        self.rebuild_avatars(world);
        self.give_wishes_back(world);
    }

    /// What was on its way into a chest goes back where it came from.
    fn give_wishes_back(&mut self, world: &mut World) {
        for (_, _, wish) in std::mem::take(&mut self.wishes) {
            if let ChestWish::Put(stack) = wish {
                world.take_from_host(wish, vec![stack]);
            }
        }
    }

    /// The host's game is of another version.
    pub fn on_other_version(&mut self, world: &mut World) {
        if self.role == NetRole::Host {
            world.toast("Update Blockfall on both to play together.");
        } else if self.ended.is_none() {
            self.end(Ended::OtherVersion, world);
        }
    }

    /// The host can be reached at another address now.
    pub fn ask_again_now(&mut self) {
        if self.lost.is_some() {
            self.lost = Some(0.0);
        }
    }

    /// It is over for this client. They are alone in what they have of the host's world.
    fn end(&mut self, why: Ended, world: &mut World) {
        self.ended = Some(why);
        self.leave(world);
        match why {
            Ended::HostLeft => world.toast("Your friend stopped the game."),
            Ended::NoAnswer => world.toast("Could not join. Nobody answered."),
            Ended::StayedHome => {} // the world has said why
            Ended::OtherWorld => world.toast("Your friend is in another world now."),
            Ended::OtherVersion => world.toast("Update Blockfall on both to play together."),
        }
    }

    /// Feed a delivered payload from `peer` into the session.
    pub fn on_payload(&mut self, peer: u16, _ch: NetChannel, data: &[u8], world: &mut World) {
        let mut r = PktReader::new(data);
        let Some(kind) = r.pkt_type() else { return };
        // A client listens to the host they asked, and to nobody else.
        if self.ended.is_some() || (self.role == NetRole::Client && self.host != Some(peer)) {
            return;
        }
        self.host_silent = 0.0;
        if let Some(guest) = self.guests.get_mut(&peer) {
            guest.silent = 0.0;
        }
        // What was built here before this arrived was built first, so it goes out first.
        self.drain_local_edits(world);
        // A message that is cut short does nothing: the readers below all return None.
        let _ = match (self.role, kind) {
            (NetRole::Host, PktType::Hello) => self.on_hello(peer, r, world),
            (NetRole::Client, PktType::Welcome) => self.on_welcome(r, world),
            (NetRole::Host, _) if !self.guests.contains_key(&peer) => None,
            (NetRole::Client, _) if !self.in_the_same_world() => None,
            (_, PktType::BlockEdit) => self.on_block_edit(r, world),
            (_, PktType::PlayerState) => self.on_player_state(peer, r, world),
            (NetRole::Host, PktType::Got) => self.on_got(peer, r),
            (NetRole::Host, PktType::ChestWish) => self.on_chest_wish(peer, r, world),
            (NetRole::Client, PktType::ChestGrant) => self.on_chest_grant(r, world),
            (NetRole::Client, PktType::Chests) => Self::on_chests(r, world),
            (NetRole::Host, PktType::Bye) => {
                self.on_peer_leave(peer, world);
                Some(())
            }
            (NetRole::Client, PktType::Bye) => {
                self.end(Ended::HostLeft, world);
                Some(())
            }
            (NetRole::Client, PktType::Left) => r.get_u16().map(|who| self.on_left(who, world)),
            (NetRole::Client, PktType::Chunk) => {
                world.take_chunk(r.p);
                // The host may have read it before it heard of our last edits.
                self.unheard.iter().for_each(|&(w, b)| world.keep_edit(w, b));
                self.chunks_here += 1;
                self.got = self.got.wrapping_add(r.p.len() as u32);
                Some(())
            }
            (NetRole::Client, PktType::Places) => {
                world.take_places(r.p);
                Some(())
            }
            _ => None,
        };
    }

    fn on_hello(&mut self, peer: u16, mut r: PktReader, world: &mut World) -> Option<()> {
        let (who, visit) = (r.get_u64()?, r.get_u64()?);
        let at = (r.get_f32()?, r.get_f32()?);
        // Back already, before we noticed they were gone.
        let before: Vec<u16> = self.guests.iter().filter(|(&p, g)| p != peer && g.who == who).map(|(&p, _)| p).collect();
        for p in before {
            self.on_peer_leave(p, world);
        }
        let to_send = world.changed_chunks((visit == self.visit).then_some(at));
        let guest = Guest { who, to_send, ..Guest::default() };
        let mut w = PktWriter::new(PktType::Welcome);
        w.put_u64(world.world_seed());
        w.put_u8(world.mode() as u8);
        w.put_u32(guest.to_send.len() as u32);
        w.put_u64(self.visit);
        self.guests.insert(peer, guest);
        self.send_to(peer, NetChannel::ReliableOrdered, &w.buf);
        self.send_to(peer, NetChannel::ReliableOrdered, &Self::places(world));
        for some in world.known_chests().chunks(500) {
            self.send_to(peer, NetChannel::ReliableOrdered, &Self::chests(some, world));
        }
        Some(())
    }

    fn on_welcome(&mut self, mut r: PktReader, world: &mut World) -> Option<()> {
        if self.joined && self.lost.is_none() {
            return None; // we are in, and did not ask
        }
        let (seed, mode, coming, visit) = (r.get_u64()?, r.get_u8()?, r.get_u32()?, r.get_u64()?);
        let back = self.lost.take().is_some();
        if back && seed != world.world_seed() {
            self.say_goodbye();
            self.end(Ended::OtherWorld, world);
            return Some(());
        }
        if back {
            world.toast("You are together again!");
        }
        if back && visit != self.visit {
            // The host's game was started again, and may know less than we do.
            world.enter_again();
            self.give_wishes_back(world);
        }
        if !back {
            self.joined = world.join_world(seed, Self::game_mode_from_u8(mode));
            // Built a moment ago, but at home.
            self.local_edits.borrow_mut().clear();
        }
        self.visit = visit;
        (self.chunks_coming, self.chunks_here) = (coming, 0);
        (self.got, self.got_told) = (0, 0);
        if !self.joined {
            self.say_goodbye();
            self.end(Ended::StayedHome, world);
            return Some(());
        }
        // What we did meanwhile. The host knows the wishes by their numbers.
        for (number, at, wish) in self.wishes.clone() {
            self.send_wish(number, at, wish);
        }
        for (w, b) in self.unheard.clone() {
            self.broadcast_edit(w, b);
        }
        Some(())
    }

    fn on_block_edit(&mut self, mut r: PktReader, world: &mut World) -> Option<()> {
        let (w, b) = (r.get_ivec3()?, r.get_u16()?);
        // Our own edit back from the host, which has heard everything before it too.
        if let Some(i) = self.unheard.iter().position(|&mine| mine == (w, b)) {
            self.unheard.drain(..=i);
        }
        // One that is still on its way there comes after this one.
        if self.unheard.iter().any(|mine| mine.0 == w) {
            return Some(());
        }
        if world.apply_remote_edit(w, b) && self.role == NetRole::Host {
            self.broadcast_edit(w, b); // to everyone, also to who made it: this is the order
        }
        Some(())
    }

    fn on_got(&mut self, peer: u16, mut r: PktReader) -> Option<()> {
        self.guests.get_mut(&peer)?.got = r.get_u32()?;
        Some(())
    }

    fn on_chest_wish(&mut self, peer: u16, mut r: PktReader, world: &mut World) -> Option<()> {
        let (number, at, kind, slot, stack) = (r.get_u32()?, r.get_ivec3()?, r.get_u8()?, r.get_u8()?, r.get_stack()?);
        let wish = match kind {
            0 => ChestWish::Take(slot, stack),
            1 => ChestWish::Put(stack),
            _ => ChestWish::Empty,
        };
        // Asked again after the link broke: it is done already, only the answer got lost.
        let who = self.guests.get(&peer)?.who;
        if !self.grants.iter().any(|g| g.0 == who) {
            if self.grants.len() >= KEPT_CLIENTS {
                self.grants.remove(0);
            }
            self.grants.push((who, VecDeque::new()));
        }
        let given = &mut self.grants.iter_mut().find(|g| g.0 == who)?.1;
        if let Some((_, grant)) = given.iter().find(|g| g.0 == number) {
            let grant = grant.clone();
            self.send_to(peer, NetChannel::ReliableOrdered, &grant);
            return Some(());
        }
        let mut w = PktWriter::new(PktType::ChestGrant);
        w.put_u32(number);
        world.grant_chest_wish(at, wish).into_iter().for_each(|s| w.put_stack(s));
        given.push_back((number, w.buf.clone()));
        if given.len() > KEPT_GRANTS {
            given.pop_front();
        }
        self.drain_local_edits(world); // everyone hears what is in the chest now
        self.send_to(peer, NetChannel::ReliableOrdered, &w.buf);
        Some(())
    }

    fn on_chest_grant(&mut self, mut r: PktReader, world: &mut World) -> Option<()> {
        let number = r.get_u32()?;
        let i = self.wishes.iter().position(|w| w.0 == number)?;
        let (_, _, wish) = self.wishes.remove(i)?;
        let gets = std::iter::from_fn(|| r.get_stack()).take(CHEST_SLOTS).collect();
        world.take_from_host(wish, gets);
        Some(())
    }

    fn on_chests(mut r: PktReader, world: &mut World) -> Option<()> {
        loop {
            let (at, touched) = (r.get_ivec3()?, r.get_u8()? != 0);
            let mut slots = [ItemStack::default(); CHEST_SLOTS];
            for s in slots.iter_mut() {
                *s = r.get_stack()?;
            }
            world.set_chest_contents(at, touched.then_some(slots));
        }
    }

    fn chests(which: &[IVec3], world: &World) -> Vec<u8> {
        let mut w = PktWriter::new(PktType::Chests);
        for &at in which {
            let slots = world.chest_contents(at);
            w.put_ivec3(at);
            w.put_u8(u8::from(slots.is_some()));
            slots.unwrap_or_default().into_iter().for_each(|s| w.put_stack(s));
        }
        w.buf
    }

    fn on_player_state(&mut self, peer: u16, mut r: PktReader, world: &mut World) -> Option<()> {
        let claimed_origin = r.get_u16()?;
        let (x, y, z, yaw) = (r.get_f32()?, r.get_f32()?, r.get_f32()?, r.get_f32()?);
        if [x, y, z].iter().any(|v| v.abs() > 100_000.0) {
            return None; // nowhere in this world
        }
        let mut appearance = Self::read_appearance(&mut r)?;
        let moving = r.get_u8()? != 0;
        let action = u32::from(r.get_u8()?);
        let action_progress = r.get_f32()?.clamp(0.0, 1.0);
        appearance._reserved = [r.get_u8()?, r.get_u8()?]; // armor
        // Clients can't speak for each other: the host goes by who sent it, and passes it
        // on to all others.
        let origin = if self.role == NetRole::Host { peer } else { claimed_origin };
        if self.remote.len() >= MOST_PLAYERS && !self.remote.contains_key(&origin) {
            return None;
        }
        let player = RemotePlayer { x, y, z, yaw, appearance, moving, action, action_progress, silent: 0.0 };
        if self.remote.insert(origin, player).is_none() {
            // To a client the host is player 0, and was there first.
            world.toast(if self.role == NetRole::Client && origin == 0 {
                "You are in your friend's world!"
            } else {
                "A friend joined!"
            });
        }
        if self.role == NetRole::Host {
            let relay = Self::player_state(origin, player);
            let others: Vec<u16> = self.guests.keys().copied().filter(|&p| p != peer).collect();
            for p in others {
                self.send_to(p, NetChannel::Unreliable, &relay);
            }
        }
        self.rebuild_avatars(world);
        Some(())
    }

    /// Per-frame tick, `dt` in seconds: local edits, chunks a guest still misses, and at
    /// 20 Hz where this player is.
    pub fn update(&mut self, dt: f64, world: &mut World) {
        self.drain_local_edits(world);
        self.notice_silence(dt, world);
        if !self.in_the_same_world() {
            return;
        }
        self.send_chunks(world);
        self.send_places(dt, world);
        if self.got != self.got_told {
            self.got_told = self.got;
            let mut w = PktWriter::new(PktType::Got);
            w.put_u32(self.got);
            self.send_to_all(NetChannel::ReliableOrdered, &w.buf);
        }

        self.snap_timer += dt;
        if self.snap_timer < 0.05 {
            return;
        }
        self.snap_timer = 0.0;
        let (x, y, z, yaw) = world.get_player();
        let (moving, action, action_progress) = world.player_animation_state();
        let me = RemotePlayer {
            x, y, z, yaw, appearance: self.local_appearance, moving, action, action_progress, silent: 0.0,
        };
        self.send_to_all(NetChannel::Unreliable, &Self::player_state(0, me));
    }

    fn notice_silence(&mut self, dt: f64, world: &mut World) {
        self.guests.values_mut().for_each(|g| g.silent += dt);
        let quiet = |g: &Guest| g.silent > GONE_AFTER;
        let left: Vec<u16> = self.guests.iter().filter(|(_, g)| quiet(g)).map(|(&p, _)| p).collect();
        for peer in left {
            self.on_peer_leave(peer, world);
        }
        if self.role == NetRole::Host || self.host.is_none() || self.ended.is_some() {
            return;
        }
        // A client hears of the other clients through the host.
        self.remote.values_mut().for_each(|p| p.silent += dt);
        let left: Vec<u16> = self.remote.iter().filter(|(_, p)| p.silent > GONE_AFTER).map(|(&p, _)| p).collect();
        self.host_silent += dt;
        if let Some(wait) = self.lost.as_mut() {
            *wait -= dt;
            if *wait <= 0.0 {
                *wait = ASK_AGAIN;
                self.relink = true;
                let (x, _, z, _) = world.get_player();
                self.ask_to_join((x, z));
            }
        } else if self.host_silent > GONE_AFTER && self.joined {
            self.on_link_lost(world);
        } else if self.host_silent > GONE_AFTER {
            self.end(Ended::NoAnswer, world);
        } else {
            left.into_iter().for_each(|who| self.on_left(who, world));
        }
    }

    /// The next chunks for every guest who misses some.
    fn send_chunks(&mut self, world: &World) {
        let Some(send) = self.sender.as_mut() else { return };
        for (&peer, guest) in self.guests.iter_mut() {
            while guest.sent.wrapping_sub(guest.got) < CHUNKS_AHEAD {
                let Some(cc) = guest.to_send.pop() else { break };
                let Some(chunk) = world.pack_chunk(cc) else { continue };
                guest.sent = guest.sent.wrapping_add(chunk.len() as u32);
                let mut w = PktWriter::new(PktType::Chunk);
                w.buf.extend_from_slice(&chunk);
                send(peer, NetChannel::ReliableOrdered, &w.buf);
            }
        }
    }

    /// Tell the guests when a village has grown or a place was found.
    fn send_places(&mut self, dt: f64, world: &World) {
        self.places_timer += dt;
        if self.guests.is_empty() || self.places_timer < 1.0 {
            return;
        }
        self.places_timer = 0.0;
        let places = Self::places(world);
        if places != self.places {
            self.send_to_all(NetChannel::ReliableOrdered, &places);
            self.places = places;
        }
    }

    fn places(world: &World) -> Vec<u8> {
        let mut w = PktWriter::new(PktType::Places);
        w.buf.extend_from_slice(&world.pack_places());
        w.buf
    }

    /// Flush the local-edit queue, replicating each edit. Public so the FFI
    /// layer (and tests) can force a drain right after a local edit.
    pub fn drain_local_edits(&mut self, world: &mut World) {
        let edits = std::mem::take(&mut *self.local_edits.borrow_mut());
        if self.role == NetRole::Client && !self.joined {
            return;
        }
        for local in edits {
            match local {
                Local::Edit(w, b) => {
                    if self.role == NetRole::Client {
                        if self.lost.is_some() {
                            self.unheard.retain(|mine| mine.0 != w); // only the last one counts
                        }
                        self.unheard.push_back((w, b));
                    }
                    if self.in_the_same_world() {
                        self.broadcast_edit(w, b); // a client has one peer, the host
                    }
                }
                Local::Chest(ChestNews::Changed(at)) => {
                    self.send_to_all(NetChannel::ReliableOrdered, &Self::chests(&[at], world));
                }
                Local::Chest(ChestNews::Wish(at, wish)) => {
                    let number = self.next_wish;
                    self.next_wish = number.wrapping_add(1);
                    self.wishes.push_back((number, at, wish));
                    if self.in_the_same_world() {
                        self.send_wish(number, at, wish);
                    }
                }
            }
        }
    }

    fn send_wish(&mut self, number: u32, at: IVec3, wish: ChestWish) {
        let (kind, slot, stack) = match wish {
            ChestWish::Take(slot, stack) => (0, slot, stack),
            ChestWish::Put(stack) => (1, 0, stack),
            ChestWish::Empty => (2, 0, ItemStack::default()),
        };
        let mut w = PktWriter::new(PktType::ChestWish);
        w.put_u32(number);
        w.put_ivec3(at);
        w.put_u8(kind);
        w.put_u8(slot);
        w.put_stack(stack);
        self.send_to_all(NetChannel::ReliableOrdered, &w.buf);
    }

    // ---- internals --------------------------------------------------------

    /// A client is still in their own world until the host answers, and stays there when
    /// that world cannot be saved. Then nothing goes from one world to the other. Neither
    /// does it while the link is lost: it waits here.
    fn in_the_same_world(&self) -> bool {
        self.role == NetRole::Host || (self.joined && self.lost.is_none())
    }

    fn broadcast_edit(&mut self, w: IVec3, b: BlockId) {
        let mut pw = PktWriter::new(PktType::BlockEdit);
        pw.put_ivec3(w);
        pw.put_u16(b);
        self.send_to_all(NetChannel::ReliableOrdered, &pw.buf);
    }

    fn put_appearance(w: &mut PktWriter, a: bf_player_appearance) {
        for v in [a.skin, a.shirt, a.hair_color, a.hair_style, a.nose,
                  a.mouth, a.eye_style, a.eye_color, a.head_shape, a.body_shape] {
            w.put_u8(v);
        }
    }

    fn read_appearance(r: &mut PktReader<'_>) -> Option<bf_player_appearance> {
        Some(bf_player_appearance {
            skin: r.get_u8()?, shirt: r.get_u8()?, hair_color: r.get_u8()?,
            hair_style: r.get_u8()?, nose: r.get_u8()?, mouth: r.get_u8()?,
            eye_style: r.get_u8()?, eye_color: r.get_u8()?,
            head_shape: r.get_u8()?, body_shape: r.get_u8()?, _reserved: [0; 2],
        })
    }

    fn player_state(origin: u16, p: RemotePlayer) -> Vec<u8> {
        let mut w = PktWriter::new(PktType::PlayerState);
        w.put_u16(origin);
        for v in [p.x, p.y, p.z, p.yaw] {
            w.put_f32(v);
        }
        Self::put_appearance(&mut w, p.appearance);
        w.put_u8(u8::from(p.moving));
        w.put_u8(p.action.min(u8::MAX as u32) as u8);
        w.put_f32(p.action_progress.clamp(0.0, 1.0));
        w.put_u8(p.appearance._reserved[0]);
        w.put_u8(p.appearance._reserved[1]);
        w.buf
    }

    fn send_to(&mut self, peer: u16, ch: NetChannel, d: &[u8]) {
        if let Some(s) = self.sender.as_mut() {
            s(peer, ch, d);
        }
    }

    /// To every guest, or as a client to the host.
    fn send_to_all(&mut self, ch: NetChannel, d: &[u8]) {
        let all: Vec<u16> = match self.role {
            NetRole::Host => self.guests.keys().copied().collect(),
            NetRole::Client => self.host.into_iter().collect(),
        };
        for p in all {
            self.send_to(p, ch, d);
        }
    }

    fn rebuild_avatars(&self, world: &mut World) {
        let mut av: Vec<bf_entity_draw> = Vec::new();
        let mut appearances = Vec::new();
        let mut actions = Vec::new();
        for (&peer_id, rp) in &self.remote {
            av.push(bf_entity_draw {
                position: bf_vec3 {
                    x: rp.x,
                    y: rp.y - 1.0,
                    z: rp.z,
                },
                yaw: rp.yaw,
                color: bf_vec3 {
                    x: 0.95,
                    y: 0.75,
                    z: 0.85,
                },
                // kind 100 = REMOTE PLAYER: the renderer draws a humanoid avatar
                // and the HUD compass points to it (distinct from animals).
                scale: 1.2,
                kind: 100,
                sat: 1.0,
                _pad: u32::from(peer_id).wrapping_add(1),
            });
            appearances.push(rp.appearance);
            actions.push(bf_entity_role_action {
                role: 0,
                action: rp.action,
                progress: rp.action_progress,
                _pad: u32::from(rp.moving),
            });
        }
        world.set_remote_avatars(av, appearances, actions);
    }

    fn game_mode_from_u8(m: u8) -> bf_game_mode {
        match m {
            0 => bf_game_mode::BF_MODE_SURVIVAL,
            _ => bf_game_mode::BF_MODE_CREATIVE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit_packet(w: IVec3, b: BlockId) -> Vec<u8> {
        let mut p = PktWriter::new(PktType::BlockEdit);
        p.put_ivec3(w);
        p.put_u16(b);
        p.buf
    }

    fn welcome_packet(seed: u64) -> Vec<u8> {
        let mut p = PktWriter::new(PktType::Welcome);
        p.put_u64(seed);
        p.put_u8(bf_game_mode::BF_MODE_CREATIVE as u8);
        p.put_u32(0);
        p.put_u64(5);
        p.buf
    }

    fn hello_packet(who: u64) -> Vec<u8> {
        let mut p = PktWriter::new(PktType::Hello);
        p.put_u64(who);
        p.put_u64(0);
        p.put_f32(0.0);
        p.put_f32(0.0);
        p.buf
    }

    fn player(appearance: bf_player_appearance, action_progress: f32) -> RemotePlayer {
        RemotePlayer { x: 1.0, y: 2.0, z: 3.0, yaw: 4.0, appearance, moving: true, action: 11, action_progress, silent: 0.0 }
    }

    #[test]
    fn host_ignores_inbound_welcome() {
        let mut world = World::new(None);
        world.init_world(123);
        let mut session = NetSession::new(NetRole::Host);

        session.on_payload(
            7,
            NetChannel::ReliableOrdered,
            &welcome_packet(999),
            &mut world,
        );

        assert_eq!(world.world_seed(), 123);
        assert!(!session.joined());
    }

    #[test]
    fn host_ignores_block_edit_before_hello() {
        let mut world = World::new(None);
        world.init_world(123);
        let pos = IVec3 { x: 1, y: 1, z: 1 };
        let before = world.debug_block_at(pos.x, pos.y, pos.z);
        let mut session = NetSession::new(NetRole::Host);

        session.on_payload(
            7,
            NetChannel::ReliableOrdered,
            &edit_packet(pos, 42),
            &mut world,
        );

        assert_eq!(world.debug_block_at(pos.x, pos.y, pos.z), before);
    }

    #[test]
    fn player_state_roundtrips_every_appearance_trait() {
        let appearance = bf_player_appearance {
            skin: 9, shirt: 8, hair_color: 7, hair_style: 6, nose: 5,
            mouth: 4, eye_style: 3, eye_color: 2, head_shape: 1,
            body_shape: 9, _reserved: [0; 2],
        };
        let packet = NetSession::player_state(42, player(appearance, 0.625));
        let mut reader = PktReader::new(&packet);
        assert_eq!(reader.pkt_type(), Some(PktType::PlayerState));
        assert_eq!(reader.get_u16(), Some(42));
        for expected in [1.0, 2.0, 3.0, 4.0] {
            assert_eq!(reader.get_f32(), Some(expected));
        }
        assert_eq!(NetSession::read_appearance(&mut reader), Some(appearance));
        assert_eq!(reader.get_u8(), Some(1));
        assert_eq!(reader.get_u8(), Some(11));
        assert_eq!(reader.get_f32(), Some(0.625));
    }

    #[test]
    fn host_canonicalizes_and_relays_client_appearance() {
        let mut world = World::new(None);
        world.init_world(123);
        let mut session = NetSession::new(NetRole::Host);
        let sent = Rc::new(RefCell::new(Vec::<(u16, Vec<u8>)>::new()));
        let captured = sent.clone();
        session.set_sender(Box::new(move |peer, _, data| {
            captured.borrow_mut().push((peer, data.to_vec()));
        }));
        session.on_payload(7, NetChannel::ReliableOrdered, &hello_packet(7), &mut world);
        session.on_payload(8, NetChannel::ReliableOrdered, &hello_packet(8), &mut world);
        sent.borrow_mut().clear();

        let appearance = bf_player_appearance {
            skin: 2, shirt: 3, hair_color: 4, hair_style: 5, nose: 6,
            mouth: 7, eye_style: 8, eye_color: 9, head_shape: 1,
            body_shape: 2, _reserved: [0x7, 0x2A],
        };
        let spoofed = NetSession::player_state(999, player(appearance, 0.5));
        session.on_payload(7, NetChannel::Unreliable, &spoofed, &mut world);

        assert_eq!(session.remote.get(&7).unwrap().appearance, appearance);
        assert!(session.remote.get(&7).unwrap().moving);
        assert_eq!(session.remote.get(&7).unwrap().action, 11);
        assert!(session.remote.get(&999).is_none());
        let outbound = sent.borrow();
        assert_eq!(outbound.len(), 1);
        assert_eq!(outbound[0].0, 8);
        let mut reader = PktReader::new(&outbound[0].1);
        assert_eq!(reader.pkt_type(), Some(PktType::PlayerState));
        assert_eq!(reader.get_u16(), Some(7));
    }

    /// Until the host has let us in, all it hears is that we would like to come. That also
    /// goes for what was built at home in the very frame its answer arrives.
    #[test]
    fn nothing_from_home_is_sent_to_the_host() {
        let mut world = World::new(None);
        world.init_world(123);
        let mut session = NetSession::new(NetRole::Client);
        session.install_edit_callback(&mut world);
        let sent = Rc::new(RefCell::new(Vec::<Vec<u8>>::new()));
        let captured = sent.clone();
        session.set_sender(Box::new(move |_, _, data| captured.borrow_mut().push(data.to_vec())));
        session.on_peer_join(1);
        world.debug_edit(1, 20, 1, 42);
        session.update(0.05, &mut world);
        assert_eq!(*sent.borrow(), [hello_packet(session.who)], "before the host answers");

        world.debug_edit(2, 20, 1, 42);
        session.on_payload(1, NetChannel::ReliableOrdered, &welcome_packet(999), &mut world);
        assert!(session.joined());
        session.update(0.0, &mut world);
        assert_eq!(sent.borrow().len(), 1, "the block from home went along");
        let there = IVec3 { x: 3, y: 20, z: 1 };
        world.debug_edit(there.x, there.y, there.z, 42);
        session.update(0.0, &mut world);
        assert_eq!(sent.borrow()[1..], [edit_packet(there, 42)], "control: a block built there");
    }

    #[test]
    fn changed_local_appearance_is_sent_on_next_snapshot() {
        let mut world = World::new(None);
        world.init_world(123);
        let mut session = NetSession::new(NetRole::Client);
        session.host = Some(1);
        session.joined = true;
        let sent = Rc::new(RefCell::new(Vec::<Vec<u8>>::new()));
        let captured = sent.clone();
        session.set_sender(Box::new(move |_, _, data| captured.borrow_mut().push(data.to_vec())));
        let appearance = bf_player_appearance {
            skin: 8, shirt: 7, hair_color: 6, hair_style: 5, nose: 4,
            mouth: 3, eye_style: 2, eye_color: 1, head_shape: 9,
            body_shape: 8, _reserved: [0; 2],
        };
        session.set_local_appearance(appearance);
        session.update(0.05, &mut world);
        let packets = sent.borrow();
        let mut reader = PktReader::new(&packets[0]);
        assert_eq!(reader.pkt_type(), Some(PktType::PlayerState));
        assert_eq!(reader.get_u16(), Some(0));
        for _ in 0..4 { reader.get_f32().unwrap(); }
        assert_eq!(NetSession::read_appearance(&mut reader), Some(appearance));
    }
}
