//! bfcore: playing together in one world.
//!
//! The HOST owns the world. Clients make the untouched land themselves, from the same seed,
//! so only what players changed goes over the network: every changed chunk after joining,
//! nearest to home first, and every block from then on.
//!
//! What a client's player does is a `Deed`: a block, a chest, something for a villager. It has
//! a number, and says what the player saw there. The host does each one once, in order, if
//! it still fits what is there, tells everybody else, and answers. So everyone ends up with
//! the host's world, and after a broken link both sides know what is done and what is not.
//! What the land and the villages do by themselves happens in the host's game alone.
//!
//! Chunks travel in the same ordered stream as the edits and are read at the moment they are
//! sent, so a chunk never brings back an older block.
//!
//! `NetSession` sends through a callback and is fed through `on_payload()`. The app wires
//! it to the `UdpTransport` in net.rs, tests to a link in memory. The messages are listed at
//! `PktType`. Nothing that arrives is trusted.
//!
//! The session does NOT hold on to the World: every method that needs it takes `&mut World`.
//! What happens in it reaches the session through a queue, see `install_edit_callback()`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use crate::abi::{
    bf_entity_draw, bf_entity_role_action, bf_game_mode, bf_player_appearance, bf_vec3,
};
use crate::net::{random, NetChannel};
use crate::types::{BlockId, ChunkCoord, IVec3, ItemStack};
use crate::world::{Answer, Deed, News, World, AIR, CHEST_SLOTS};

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
    /// the visit they want back into (0 for a new one), 2x f32 where they are there, and u32
    /// the last deed they have an answer to.
    Hello = 1,
    /// Host: u64 seed, u8 mode, u32 how many chunks are coming, u64 a random number for
    /// this visit, u32 the last deed of theirs that the host has done, u8 1 if the world
    /// began at a grey village.
    Welcome = 2,
    /// Host: a block is another one now. 3x i32 position, u16 block.
    BlockEdit = 3,
    PlayerState = 6,
    /// Host: a changed chunk, see PaletteChunk::pack.
    Chunk = 7,
    /// Client: u32 how many bytes of chunks it has taken in so far, u32 the last deed it has
    /// an answer to.
    Got = 8,
    /// Host: villages and places, see World::pack_places.
    Places = 9,
    /// Host: what is in some chests. For each one 3x i32 position, u8 1, and the 9 slots,
    /// or u8 0 and 9 empty slots when it is as nobody has touched it.
    Chests = 10,
    /// Client: something the player did. u32 its number, counting up, 3x i32 where they
    /// stood, u8 what, 3x i32 where, and what goes with it. See World's Deed.
    Deed = 11,
    /// Host: what came of a deed. u32 its number, u8 1 and u16 the block there now or u8 0
    /// and u16 0, u8 how many stacks, those, and the rest is text for the screen.
    Answer = 12,
    /// Both: I am leaving.
    Bye = 13,
    /// Host: u16 which other client has left.
    Left = 14,
    /// Host: every number of its world that is not normal, see World::pack_numbers (#368).
    Numbers = 15,
}

/// Whoever is silent for this many seconds is gone. Everyone says 20 times a second where
/// they are.
const GONE_AFTER: f64 = 10.0;
/// Figures on the screen, whatever a host claims.
const MOST_PLAYERS: usize = 16;
/// How often a client who lost the host asks to be let in again.
const ASK_AGAIN: f64 = 2.0;
/// Deeds on their way to the host, or whose answers are on their way back. Later ones wait.
const DEEDS_AHEAD: usize = 64;
/// Clients whose answers the host keeps, in case one got lost with the link. In one evening
/// there are not that many in a family.
const MOST_VISITORS: usize = 4096;
/// Others in one world.
const MOST_GUESTS: usize = 8;
/// Chunks nobody has changed yet that guests may change at once, and per second. Enough for
/// anything a player does, and a stranger can't cover the planet.
const NEW_CHUNKS: f64 = 500.0;
const NEW_CHUNKS_PER_SECOND: f64 = 5.0;

/// When a village grows, more blocks than this in one chunk at once go as the whole chunk.
const BLOCKS_ONE_BY_ONE: usize = 16;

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
            11 => Some(PktType::Deed),
            12 => Some(PktType::Answer),
            13 => Some(PktType::Bye),
            14 => Some(PktType::Left),
            15 => Some(PktType::Numbers),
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
    waiting: VecDeque<(u32, IVec3, Deed)>, // for the next frame
    gave: bool, // something to a village in this frame, which can be a lot of work
}

/// What the host remembers of a client, also after the link broke.
struct Visitor {
    who: u64,
    last: u32, // the last deed that was done
    answers: VecDeque<(u32, Vec<u8>)>, // to the deeds after the last one they told us about
}

/// See the top of this file.
pub struct NetSession {
    role: NetRole,
    sender: Option<Sender>,
    remote: HashMap<u16, RemotePlayer>,
    news: Rc<RefCell<Vec<News>>>, // from the World's callback
    snap_timer: f64,
    local_appearance: bf_player_appearance,
    /// As a host the number of this visit, as a client the one of the visit they are on.
    visit: u64,

    // As a host.
    guests: HashMap<u16, Guest>,
    places: Vec<u8>, // as the guests know them
    numbers: Vec<u8>, // the same
    places_timer: f64,
    gone: Vec<u16>, // guests who left, for the transport to forget
    visitors: Vec<Visitor>, // whoever did something last is last
    new_chunks: f64,        // see NEW_CHUNKS
    whole: HashSet<ChunkCoord>, // the guests have got these whole since they came

    // As a client.
    who: u64,
    host: Option<u16>,
    host_silent: f64,
    ended: Option<Ended>,
    joined: bool,
    lost: Option<f64>, // seconds until asking again. They are still in the host's world.
    relink: bool,
    deeds: VecDeque<(u32, IVec3, Deed)>, // without an answer: number, where we stood, what
    sent: usize,                         // so many of them are on their way
    next_deed: u32,
    /// The blocks that `deeds` changes: how often, and to what in the end.
    changing: HashMap<(i32, i32, i32), (u32, BlockId)>,
    answered: u32, // the last deed with an answer
    /// A host who was started again may have done the deeds up to this one, and not know it.
    unsure: u32,
    answered_told: u32,
    chunks_coming: u32,
    chunks_here: u32,
    got: u32, // bytes, see PktType::Got
    got_told: u32,
}

impl NetSession {
    pub fn new(role: NetRole) -> NetSession {
        NetSession {
            role,
            sender: None,
            remote: HashMap::new(),
            news: Default::default(),
            snap_timer: 0.0,
            local_appearance: bf_player_appearance::default(),
            visit: if role == NetRole::Host { random() } else { 0 },
            guests: HashMap::new(),
            places: Vec::new(),
            numbers: Vec::new(),
            places_timer: 0.0,
            gone: Vec::new(),
            visitors: Vec::new(),
            new_chunks: NEW_CHUNKS,
            whole: HashSet::new(),
            who: random(),
            host: None,
            host_silent: 0.0,
            ended: None,
            joined: false,
            lost: None,
            relink: false,
            deeds: VecDeque::new(),
            sent: 0,
            next_deed: 1,
            changing: HashMap::new(),
            answered: 0,
            unsure: 0,
            answered_told: 0,
            chunks_coming: 0,
            chunks_here: 0,
            got: 0,
            got_told: 0,
        }
    }

    pub fn set_local_appearance(&mut self, appearance: bf_player_appearance) {
        self.local_appearance = appearance;
    }

    /// Hear from the World what happens in it. Must be called once after construction (the
    /// FFI layer does this).
    pub fn install_edit_callback(&self, world: &mut World) {
        let news = self.news.clone();
        world.set_news_callback(Box::new(move |n| news.borrow_mut().push(n)));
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

    /// As a host: is this one in our world?
    pub fn is_here(&self, peer: u16) -> bool {
        self.guests.contains_key(&peer)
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
        if self.role == NetRole::Client && !self.joined {
            // They heard us, and gave us up while this Mac was busy. Ask anew.
            self.relink = true;
            self.ask_to_join((0.0, 0.0));
            return;
        }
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
        w.put_u32(self.answered);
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
        // What was on its way to the host goes back into the backpack.
        for (_, _, deed) in std::mem::take(&mut self.deeds) {
            if let Deed::Put { stack, .. } | Deed::Give { stack, .. } = deed {
                world.take_answer(deed, Answer { stacks: vec![stack], ..Answer::default() });
            }
        }
        self.changing.clear();
        self.sent = 0;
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
        self.hear_news(world);
        // A message that is cut short does nothing: the readers below all return None.
        let _ = match (self.role, kind) {
            (NetRole::Host, PktType::Hello) => self.on_hello(peer, r, world),
            (NetRole::Client, PktType::Welcome) => self.on_welcome(r, world),
            (NetRole::Host, _) if !self.guests.contains_key(&peer) => None,
            (NetRole::Client, _) if !self.in_the_same_world() => None,
            (NetRole::Client, PktType::BlockEdit) => self.on_block_edit(r, world),
            (_, PktType::PlayerState) => self.on_player_state(peer, r, world),
            (NetRole::Host, PktType::Got) => self.on_got(peer, r),
            (NetRole::Host, PktType::Deed) => self.on_deed(peer, r, world),
            (NetRole::Client, PktType::Answer) => self.on_answer(r, world),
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
                let cc = world.take_chunk(r.p);
                // The host read it before it heard of what we just built there.
                for (&(x, y, z), &(_, b)) in &self.changing {
                    if cc == Some(World::to_chunk(IVec3 { x, y, z })) {
                        world.keep_edit(IVec3 { x, y, z }, b);
                    }
                }
                self.chunks_here += 1;
                self.got = self.got.wrapping_add(r.p.len() as u32);
                Some(())
            }
            (NetRole::Client, PktType::Places) => {
                world.take_places(r.p);
                Some(())
            }
            (NetRole::Client, PktType::Numbers) => {
                world.take_numbers(r.p);
                Some(())
            }
            _ => None,
        };
    }

    fn on_hello(&mut self, peer: u16, mut r: PktReader, world: &mut World) -> Option<()> {
        let (who, visit) = (r.get_u64()?, r.get_u64()?);
        let at = (r.get_f32()?, r.get_f32()?);
        let answered = r.get_u32()?;
        if self.guests.contains_key(&peer) {
            return None; // said once is enough
        }
        // Back already, before we noticed they were gone.
        let before: Vec<u16> = self.guests.iter().filter(|(&p, g)| p != peer && g.who == who).map(|(&p, _)| p).collect();
        for p in before {
            self.on_peer_leave(p, world);
        }
        if self.guests.len() >= MOST_GUESTS {
            return None;
        }
        let mut answers = Vec::new();
        let mut done = 0;
        if let Some(v) = self.visitors.iter_mut().find(|v| v.who == who) {
            v.answers.retain(|a| a.0 > answered);
            answers.extend(v.answers.iter().map(|a| a.1.clone()));
            done = v.last;
        }
        let to_send = world.changed_chunks((visit == self.visit).then_some(at));
        let guest = Guest { who, to_send, ..Guest::default() };
        let mut w = PktWriter::new(PktType::Welcome);
        w.put_u64(world.world_seed());
        w.put_u8(world.mode() as u8);
        w.put_u32(guest.to_send.len() as u32);
        w.put_u64(self.visit);
        w.put_u32(done);
        w.put_u8(u8::from(world.began_grey()));
        self.guests.insert(peer, guest);
        self.send_to(peer, NetChannel::ReliableOrdered, &w.buf);
        self.send_to(peer, NetChannel::ReliableOrdered, &Self::places(world));
        self.send_to(peer, NetChannel::ReliableOrdered, &Self::numbers(world));
        for some in world.known_chests().chunks(500) {
            self.send_to(peer, NetChannel::ReliableOrdered, &Self::chests(some, world));
        }
        // These got lost with the link, or may have.
        for answer in answers {
            self.send_to(peer, NetChannel::ReliableOrdered, &answer);
        }
        Some(())
    }

    fn on_welcome(&mut self, mut r: PktReader, world: &mut World) -> Option<()> {
        if self.joined && self.lost.is_none() {
            return None; // we are in, and did not ask
        }
        let (seed, mode, coming, visit, done) = (r.get_u64()?, r.get_u8()?, r.get_u32()?, r.get_u64()?, r.get_u32()?);
        let began_grey = r.get_u8()? != 0;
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
            self.changing.iter().for_each(|(&(x, y, z), &(_, b))| world.keep_edit(IVec3 { x, y, z }, b));
            self.unsure = self.unsure.max(self.sent.checked_sub(1).map_or(0, |last| self.deeds[last].0));
        }
        if !back {
            self.joined = world.join_world(seed, Self::game_mode_from_u8(mode), began_grey);
            // Built a moment ago, but at home.
            self.news.borrow_mut().clear();
        }
        self.visit = visit;
        (self.chunks_coming, self.chunks_here) = (coming, 0);
        (self.got, self.got_told) = (0, 0);
        if !self.joined {
            self.say_goodbye();
            self.end(Ended::StayedHome, world);
            return Some(());
        }
        // The host has done these already, and the answers follow. The others it has to hear,
        // for the first time or again.
        self.sent = self.deeds.iter().take_while(|d| d.0 <= done).count();
        self.send_deeds();
        Some(())
    }

    fn on_block_edit(&mut self, mut r: PktReader, world: &mut World) -> Option<()> {
        let (w, b) = (r.get_ivec3()?, r.get_u16()?);
        // The host has not come to what we did there. The answer to that says how it ends.
        if !self.changing.contains_key(&(w.x, w.y, w.z)) {
            world.apply_remote_edit(w, b);
        }
        Some(())
    }

    fn on_got(&mut self, peer: u16, mut r: PktReader) -> Option<()> {
        let guest = self.guests.get_mut(&peer)?;
        guest.got = r.get_u32()?;
        let answered = r.get_u32()?;
        let v = self.visitors.iter_mut().find(|v| v.who == guest.who)?;
        v.answers.retain(|a| a.0 > answered);
        Some(())
    }

    fn on_deed(&mut self, peer: u16, mut r: PktReader, world: &mut World) -> Option<()> {
        let (number, from, what, at) = (r.get_u32()?, r.get_ivec3()?, r.get_u8()?, World::canon_block(r.get_ivec3()?));
        let deed = match what {
            0 => Deed::Edit { at, was: r.get_u16()?, now: r.get_u16()?, paid: 0 },
            1 => Deed::Take { at, slot: r.get_u8()?, stack: r.get_stack()? },
            2 => Deed::Put { at, slot: 0, stack: r.get_stack()? },
            3 => Deed::Break { at },
            4 => Deed::Give { at, slot: 0, npc: r.get_u8()?, stack: r.get_stack()? },
            5 => Deed::Find { at },
            _ => return None,
        };
        // One gift a frame, and what comes after it waits for its turn.
        let guest = self.guests.get_mut(&peer)?;
        if !guest.waiting.is_empty() || (guest.gave && matches!(deed, Deed::Give { .. })) {
            if guest.waiting.len() < DEEDS_AHEAD * 4 {
                guest.waiting.push_back((number, from, deed));
            }
            return Some(());
        }
        self.do_deed(peer, number, from, deed, world)
    }

    /// As the host: what had to wait for this frame.
    fn go_on_with_deeds(&mut self, world: &mut World) {
        for peer in self.guests.keys().copied().collect::<Vec<_>>() {
            let Some(guest) = self.guests.get_mut(&peer) else { continue };
            guest.gave = false;
            while let Some(guest) = self.guests.get_mut(&peer) {
                let gift = matches!(guest.waiting.front(), Some((_, _, Deed::Give { .. })));
                if gift && guest.gave {
                    break;
                }
                let Some((number, from, deed)) = guest.waiting.pop_front() else { break };
                self.do_deed(peer, number, from, deed, world);
            }
        }
    }

    fn do_deed(&mut self, peer: u16, number: u32, from: IVec3, deed: Deed, world: &mut World) -> Option<()> {
        let guest = self.guests.get_mut(&peer)?;
        guest.gave |= matches!(deed, Deed::Give { .. });
        let who = guest.who;
        let mut v = match self.visitors.iter().position(|v| v.who == who) {
            Some(i) => self.visitors.remove(i),
            None => Visitor { who, last: 0, answers: VecDeque::new() },
        };
        if number > v.last && v.answers.len() < DEEDS_AHEAD * 4 {
            let answer = world.do_for_guest(from, deed, &mut self.new_chunks);
            v.last = number;
            let mut w = PktWriter::new(PktType::Answer);
            w.put_u32(number);
            w.put_u8(if answer.changed { 2 } else { u8::from(answer.block.is_some()) });
            w.put_u16(answer.block.unwrap_or(0));
            w.put_u8(answer.stacks.len() as u8);
            answer.stacks.iter().for_each(|&s| w.put_stack(s));
            w.buf.extend_from_slice(answer.text.as_bytes());
            v.answers.push_back((number, w.buf.clone()));
            // Everyone hears what is different now, and then the guest what came of it.
            self.hear_news(world);
            if let (Some(b), Deed::Edit { at, .. } | Deed::Break { at }, true) = (answer.block, deed, answer.changed) {
                self.tell_block(at, b, Some(peer));
            }
            self.send_to(peer, NetChannel::ReliableOrdered, &w.buf);
            self.places_timer = 1.0; // a village may have grown
        }
        if self.visitors.len() >= MOST_VISITORS {
            self.visitors.remove(0);
        }
        self.visitors.push(v);
        Some(())
    }

    fn on_answer(&mut self, mut r: PktReader, world: &mut World) -> Option<()> {
        let (number, what, block) = (r.get_u32()?, r.get_u8()?, r.get_u16()?);
        let stacks = (0..r.get_u8()?.min(CHEST_SLOTS as u8)).map(|_| r.get_stack()).collect::<Option<Vec<_>>>()?;
        let text = String::from_utf8_lossy(&r.p[..r.p.len().min(crate::abi::BF_MESSAGE_BYTES - 1)]).into_owned();
        if self.deeds.front()?.0 != number {
            return None;
        }
        let (_, _, deed) = self.deeds.pop_front()?;
        self.sent = self.sent.saturating_sub(1);
        self.answered = number;
        let mut changed = what == 2;
        if let Some((at, now)) = Self::changes(deed) {
            changed |= number <= self.unsure && block == now;
            let left = self.changing.get_mut(&(at.x, at.y, at.z))?;
            left.0 -= 1;
            if left.0 == 0 {
                self.changing.remove(&(at.x, at.y, at.z));
                if what != 0 {
                    world.keep_edit(at, block);
                }
            }
        }
        world.take_answer(deed, Answer { stacks, text, changed, ..Answer::default() });
        self.send_deeds();
        Some(())
    }

    /// The block that this deed changes, and to what.
    fn changes(deed: Deed) -> Option<(IVec3, BlockId)> {
        match deed {
            Deed::Edit { at, now, .. } => Some((at, now)),
            Deed::Break { at } => Some((at, AIR)),
            _ => None,
        }
    }

    /// As a client: what the host has not heard yet, as long as not too much is on its way.
    fn send_deeds(&mut self) {
        while self.in_the_same_world() && self.sent < self.deeds.len().min(DEEDS_AHEAD) {
            let (number, from, deed) = self.deeds[self.sent];
            self.sent += 1;
            let mut w = PktWriter::new(PktType::Deed);
            w.put_u32(number);
            w.put_ivec3(from);
            let mut start = |what: u8, at: IVec3| {
                w.put_u8(what);
                w.put_ivec3(at);
            };
            match deed {
                Deed::Edit { at, was, now, .. } => {
                    start(0, at);
                    w.put_u16(was);
                    w.put_u16(now);
                }
                Deed::Take { at, slot, stack } => {
                    start(1, at);
                    w.put_u8(slot);
                    w.put_stack(stack);
                }
                Deed::Put { at, stack, .. } => {
                    start(2, at);
                    w.put_stack(stack);
                }
                Deed::Break { at } => start(3, at),
                Deed::Give { at, npc, stack, .. } => {
                    start(4, at);
                    w.put_u8(npc);
                    w.put_stack(stack);
                }
                Deed::Find { at } => start(5, at),
            }
            self.send_to_all(NetChannel::ReliableOrdered, &w.buf);
        }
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
        self.hear_news(world);
        self.notice_silence(dt, world);
        if !self.in_the_same_world() {
            return;
        }
        self.go_on_with_deeds(world);
        self.send_chunks(world);
        self.send_places(dt, world);
        self.new_chunks = (self.new_chunks + dt * NEW_CHUNKS_PER_SECOND).min(NEW_CHUNKS);
        if (self.got, self.answered) != (self.got_told, self.answered_told) {
            (self.got_told, self.answered_told) = (self.got, self.answered);
            let mut w = PktWriter::new(PktType::Got);
            w.put_u32(self.got);
            w.put_u32(self.answered);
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

    /// Tell the guests when a village has grown, a place was found or a number was changed.
    fn send_places(&mut self, dt: f64, world: &World) {
        self.places_timer += dt;
        if self.guests.is_empty() || self.places_timer < 1.0 {
            return;
        }
        self.places_timer = 0.0;
        let numbers = Self::numbers(world);
        if numbers != self.numbers {
            self.send_to_all(NetChannel::ReliableOrdered, &numbers);
            self.numbers = numbers;
        }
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

    fn numbers(world: &World) -> Vec<u8> {
        let mut w = PktWriter::new(PktType::Numbers);
        w.buf.extend_from_slice(&world.pack_numbers());
        w.buf
    }

    /// Take in what the World has told, and pass it on.
    pub fn hear_news(&mut self, world: &mut World) {
        let news = std::mem::take(&mut *self.news.borrow_mut());
        if self.role == NetRole::Client {
            if !self.joined {
                return;
            }
            for n in news {
                let News::Deed(from, deed) = n else { continue };
                if let Some((at, now)) = Self::changes(deed) {
                    let c = self.changing.entry((at.x, at.y, at.z)).or_insert((0, now));
                    *c = (c.0 + 1, now);
                }
                self.deeds.push_back((self.next_deed, from, deed));
                self.next_deed += 1;
            }
            self.send_deeds();
            return;
        }
        // Every block takes a packet, and so does nearly every whole chunk.
        let mut blocks: HashMap<ChunkCoord, usize> = HashMap::new();
        for n in &news {
            if let News::Deed(_, Deed::Edit { at, .. }) = n {
                *blocks.entry(World::to_chunk(*at)).or_default() += 1;
            }
        }
        blocks.retain(|cc, n| *n > BLOCKS_ONE_BY_ONE || !self.whole.contains(cc));
        for n in news {
            match n {
                News::Deed(_, Deed::Edit { at, now, .. }) if !blocks.contains_key(&World::to_chunk(at)) => {
                    self.tell_block(at, now, None);
                }
                News::Deed(..) => {}
                News::Chest(at) => self.send_to_all(NetChannel::ReliableOrdered, &Self::chests(&[at], world)),
                News::Chunk(cc) => *blocks.entry(cc).or_default() += 1,
            }
        }
        for cc in blocks.into_keys() {
            self.send_whole(cc);
        }
    }

    /// As the host: this chunk to everyone, before anything else that is different in it.
    fn send_whole(&mut self, cc: ChunkCoord) {
        self.whole.insert(cc);
        for guest in self.guests.values_mut().filter(|g| !g.to_send.contains(&cc)) {
            guest.to_send.push(cc);
        }
    }

    // ---- internals --------------------------------------------------------

    /// A client is still in their own world until the host answers, and stays there when
    /// that world cannot be saved. Then nothing goes from one world to the other. Neither
    /// does it while the link is lost: it waits here.
    fn in_the_same_world(&self) -> bool {
        self.role == NetRole::Host || (self.joined && self.lost.is_none())
    }

    /// To everyone, but not to who did it: they get an answer. The first time somebody
    /// changes a chunk it goes to all of them whole, so it does not matter what they thought
    /// was there, a new road for example.
    fn tell_block(&mut self, w: IVec3, b: BlockId, except: Option<u16>) {
        if !self.whole.contains(&World::to_chunk(w)) {
            return self.send_whole(World::to_chunk(w));
        }
        let mut pw = PktWriter::new(PktType::BlockEdit);
        pw.put_ivec3(w);
        pw.put_u16(b);
        let others: Vec<u16> = self.guests.keys().copied().filter(|&p| Some(p) != except).collect();
        for p in others {
            self.send_to(p, NetChannel::ReliableOrdered, &pw.buf);
        }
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

    /// The first thing a guest does, standing right there.
    fn edit_packet(w: IVec3, was: BlockId, now: BlockId) -> Vec<u8> {
        let mut p = PktWriter::new(PktType::Deed);
        p.put_u32(1);
        p.put_ivec3(w);
        p.put_u8(0);
        p.put_ivec3(w);
        p.put_u16(was);
        p.put_u16(now);
        p.buf
    }

    fn welcome_packet(seed: u64) -> Vec<u8> {
        let mut p = PktWriter::new(PktType::Welcome);
        p.put_u64(seed);
        p.put_u8(bf_game_mode::BF_MODE_CREATIVE as u8);
        p.put_u32(0);
        p.put_u64(5);
        p.put_u32(0);
        p.put_u8(0);
        p.buf
    }

    fn hello_packet(who: u64) -> Vec<u8> {
        let mut p = PktWriter::new(PktType::Hello);
        p.put_u64(who);
        p.put_u64(0);
        p.put_f32(0.0);
        p.put_f32(0.0);
        p.put_u32(0);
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
            &edit_packet(pos, before, 42),
            &mut world,
        );

        assert_eq!(world.debug_block_at(pos.x, pos.y, pos.z), before);
        session.on_payload(7, NetChannel::ReliableOrdered, &hello_packet(7), &mut world);
        session.on_payload(7, NetChannel::ReliableOrdered, &edit_packet(pos, before, 42), &mut world);
        assert_eq!(world.debug_block_at(pos.x, pos.y, pos.z), 42, "control: after it");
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
        let mut built = edit_packet(there, 0, 42);
        let (x, y, z, _) = world.get_player();
        for (i, v) in [x, y, z].into_iter().enumerate() {
            built[6 + i * 4..10 + i * 4].copy_from_slice(&(v.floor() as i32).to_le_bytes());
        }
        assert_eq!(sent.borrow()[1..], [built], "control: a block built there");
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
