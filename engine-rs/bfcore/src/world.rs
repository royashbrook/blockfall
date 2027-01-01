//! bf::World, ported from engine/include/blockcore/world.hpp.
//!
//! The single player sim orchestrator: owns the chunk store, streams procedural
//! chunks around the player, runs movement/physics/collision, the mine/place loop,
//! the creature system (spawn/AI/collision/pets/villages/regrowth/doors/befriend),
//! quests + achievements, the Grey region saturation, save/load, and build_frame
//! (meshes visible chunks through the GPU allocator and fills the abi render frame).
//!
//! Faithful behavioural port. Where C++ pointer patterns fight the borrow checker
//! (neighbour reads while mutating, callbacks borrowing self) the code gathers reads
//! first or passes data explicitly. The fx/edit callbacks are Option<Box<dyn FnMut>>;
//! the GPU allocator is the raw abi::bf_gpu_allocator (C function pointers), used only
//! in build_frame's buffer alloc (the one unsafe FFI boundary).
//!
//! Streaming: the live game uses worker threads (#25); the tests all run with
//! synchronous inline gen (debug_set_sync_streaming(true)). This port implements the
//! synchronous path faithfully and treats the async/JobScheduler path as a no-op
//! fallback that also generates inline (no worker pool), so behaviour is deterministic.

use crate::abi::*;
use crate::chunk::PaletteChunk;
use crate::content::{ContentExtra, ContentRegistry, CreatureDefX};
use crate::creature_ai;
use crate::inventory::Inventory;
use crate::lighting;
use crate::mesher::{self, GreedyMesher};
use crate::numbers::{Numbers, Own};
use crate::store::ChunkStore;
use crate::types::{BlockId, ChunkCoord, IVec3, ItemId, ItemStack, CHUNK_DIM, REGION_CHUNKS};
use crate::worldgen::{self, TerrainGen};

use std::collections::{HashMap, HashSet};

mod actions;
mod biomes;
mod blocks;
mod calm;
mod chests;
mod combat;
mod coords;
mod crafting;
mod creature_spawning;
mod creature_update;
mod danger_sites;
mod debris;
mod equipment;
mod debug;
mod falling;
mod interaction;
mod lifecycle;
mod light_box;
mod map;
mod trade;
mod meshing;
mod own_numbers;
mod persistence;
mod player_update;
mod quests;
mod regions;
mod regrowth;
mod render_frame;
mod roads;
mod save_files;
mod shadows;
mod streaming;
mod terminal;
mod time;
mod together;
mod villages;
mod wake;

pub(crate) use self::coords::WRAP_CHUNKS;
pub use self::terminal::{Line, LineKind};

use self::chests::ChestData;
pub use self::together::{Answer, Deed, News};
use self::debris::Debris;
use self::falling::FallingBlock;
use self::map::TotemMark;
pub use self::light_box::{LIGHT_BOX_BYTES, LIGHT_BOX_XZ, LIGHT_BOX_Y};
pub use self::map::{
    MapMarkerInfo, HOME_CLEARING_CELLS, MAP_CELL, MAP_CELLS, MAP_EXPLORED_BYTES, WARP_TOTEM,
};
use self::quests::K_ACHIEVEMENT_COUNT;
use self::regions::RegionKey;
use self::roads::RoadRoute;
use self::shadows::ShadowVol;
use self::villages::{FortressGateAnimation, VillageState};

// M1 block ids (engine/include/blockcore/world.hpp enum M1Block).
pub const AIR: BlockId = 0;
pub const GRASS: BlockId = 1;
pub const DIRT: BlockId = 2;
pub const STONE: BlockId = 3;
pub const WOOD: BlockId = 4;
pub const LEAF: BlockId = 5;
pub const SAND: BlockId = 6;
pub const GLOW: BlockId = 7;
pub const BRICK: BlockId = 8;
pub const WATER: BlockId = 9;
// #118 snow overlay / #117 footprints: snow is a thin blanket block, not a cube.
// Stepping on fresh snow (SNOW_LAYER) compacts it to TRODDEN_SNOW (a footprint).
pub const SNOW_LAYER: BlockId = 12;
pub const TRODDEN_SNOW: BlockId = 54;

// #109 chests: the chest block id (content/blocks/functional.json id 31) and the
// fixed per-chest slot count. A small fixed number keeps the panel kid-simple and
// avoids a generic container framework (ponytail). 9 slots = one panel row.
pub const CHEST: BlockId = 31;
pub const BED: BlockId = 52;
pub const CHEST_SLOTS: usize = 9;

const KCHUNK_DIM: i32 = CHUNK_DIM as i32;
const KREGION_CHUNKS: i32 = REGION_CHUNKS;
const RENDER_DISTANCE_UNIT_BLOCKS: i32 = 16;
const RENDER_DISTANCE_MIN_UNITS: i32 = 4;
const RENDER_DISTANCE_MAX_UNITS: i32 = 40;
const FULL_STACK_RADIUS_BLOCKS: i32 = 32;

fn block_radius_to_chunk_radius(blocks: i32) -> i32 {
    ((blocks.max(KCHUNK_DIM) + KCHUNK_DIM - 1) / KCHUNK_DIM).max(2)
}

fn full_stack_radius_chunks() -> i32 {
    ((FULL_STACK_RADIUS_BLOCKS + KCHUNK_DIM - 1) / KCHUNK_DIM).max(1)
}

fn render_units_to_chunk_radius(units: i32) -> i32 {
    let blocks = units.clamp(RENDER_DISTANCE_MIN_UNITS, RENDER_DISTANCE_MAX_UNITS)
        * RENDER_DISTANCE_UNIT_BLOCKS;
    block_radius_to_chunk_radius(blocks)
}

// ============================================================================
// Small vector / matrix math (mirrors mathx.hpp V3/M4 + look_at/perspective).
// ============================================================================

#[derive(Clone, Copy, Default)]
struct V3 {
    x: f32,
    y: f32,
    z: f32,
}
impl V3 {
    fn new(x: f32, y: f32, z: f32) -> V3 {
        V3 { x, y, z }
    }
}
impl std::ops::Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        V3::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl std::ops::Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        V3::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl std::ops::Mul<f32> for V3 {
    type Output = V3;
    fn mul(self, s: f32) -> V3 {
        V3::new(self.x * s, self.y * s, self.z * s)
    }
}
fn dot(a: V3, b: V3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}
fn cross(a: V3, b: V3) -> V3 {
    V3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}
fn normalize(v: V3) -> V3 {
    let l = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    if l > 1e-8 {
        V3::new(v.x / l, v.y / l, v.z / l)
    } else {
        v
    }
}

// Column-major 4x4, matching M4 in mathx.hpp (m[16]).
fn look_at(eye: V3, ctr: V3, up: V3) -> [f32; 16] {
    let f = normalize(ctr - eye);
    let s = normalize(cross(f, up));
    let u = cross(s, f);
    [
        s.x,
        u.x,
        -f.x,
        0.0,
        s.y,
        u.y,
        -f.y,
        0.0,
        s.z,
        u.z,
        -f.z,
        0.0,
        -dot(s, eye),
        -dot(u, eye),
        dot(f, eye),
        1.0,
    ]
}
fn perspective(fovy: f32, aspect: f32, znear: f32, zfar: f32) -> [f32; 16] {
    let t = (fovy * 0.5).tan();
    let mut m = [0.0f32; 16];
    m[0] = 1.0 / (aspect * t);
    m[5] = 1.0 / t;
    m[10] = zfar / (znear - zfar);
    m[11] = -1.0;
    m[14] = (znear * zfar) / (znear - zfar);
    m
}

// ============================================================================
// Bridges: worldgen + mesher traits over PaletteChunk / ChunkStore.
// ============================================================================

// worldgen uses i32 local coords (0..16).
impl worldgen::Chunk for PaletteChunk {
    fn get(&self, lx: i32, ly: i32, lz: i32) -> BlockId {
        PaletteChunk::get(self, lx as usize, ly as usize, lz as usize)
    }
    fn set(&mut self, lx: i32, ly: i32, lz: i32, b: BlockId) {
        PaletteChunk::set(self, lx as usize, ly as usize, lz as usize, b);
    }
}

// mesher uses usize local coords + sky/block light + is_uniform.
impl mesher::Chunk for PaletteChunk {
    fn get(&self, x: usize, y: usize, z: usize) -> BlockId {
        PaletteChunk::get(self, x, y, z)
    }
    fn sky_light(&self, x: usize, y: usize, z: usize) -> u8 {
        PaletteChunk::sky_light(self, x, y, z)
    }
    fn block_light(&self, x: usize, y: usize, z: usize) -> u8 {
        PaletteChunk::block_light(self, x, y, z)
    }
    fn is_uniform(&self) -> bool {
        PaletteChunk::is_uniform(self)
    }
    fn may_hold(&self, id: BlockId) -> bool {
        self.palette().contains(&id)
    }
    fn packed_light(&self, x: usize, y: usize, z: usize) -> u8 {
        self.light_row(y, z).map_or(mesher::OPEN_SKY, |row| row[x])
    }
    fn read_row(&self, y: usize, z: usize, out: &mut [BlockId; 16]) {
        PaletteChunk::read_row(self, y, z, out);
    }
    fn read_light_row(&self, y: usize, z: usize, out: &mut [u8; 16]) {
        match self.light_row(y, z) {
            Some(row) => *out = *row,
            None => out.fill(mesher::OPEN_SKY),
        }
    }
}

impl mesher::ChunkStore for ChunkStore {
    type Chunk = PaletteChunk;
    fn get(&self, c: ChunkCoord) -> Option<&PaletteChunk> {
        ChunkStore::get(self, c)
    }
}

// ============================================================================
// Async streaming support (#25): a read-only chunk snapshot + worker results.
// ============================================================================

// A read-only store holding owned COPIES of a chunk + its 6 face neighbours, so
// a worker thread can greedy-mesh it without touching (or racing) the live store.
// Mirrors the C++ SnapStore. The mesher only ever calls get(); it resolves the
// cross-chunk lookups it needs from these seven entries.
struct SnapStore {
    chunks: HashMap<ChunkCoord, PaletteChunk>,
    filled_loot_barrels: HashSet<(i32, i32, i32)>,
}
impl mesher::ChunkStore for SnapStore {
    type Chunk = PaletteChunk;
    fn get(&self, c: ChunkCoord) -> Option<&PaletteChunk> {
        self.chunks.get(&c)
    }
    fn loot_barrel_filled(&self, c: ChunkCoord, x: usize, y: usize, z: usize) -> bool {
        self.filled_loot_barrels.contains(&(
            c.x * KCHUNK_DIM + x as i32,
            c.y * KCHUNK_DIM + y as i32,
            c.z * KCHUNK_DIM + z as i32,
        ))
    }
}

// Where the player was and looked when a batch of chunks was chosen for meshing, and how many
// frames it has been used since.
#[derive(Clone, Copy, Default)]
struct MeshBatchView {
    chunk: ChunkCoord,
    forward: V3,
    frames: u32,
}

// A chunk generated on a worker, handed back to the frame thread to insert.
struct GenResult {
    cc: ChunkCoord,
    chunk: PaletteChunk,
}

// A meshed snapshot, handed back to the frame thread to upload through the GPU
// allocator. Carries the packed CPU buffers (the allocator is frame-thread only).
struct MeshJobResult {
    cc: ChunkCoord,
    version: u64,
    vbytes: Vec<u8>,
    ibytes: Vec<u8>,
    index_count: u32,
    empty: bool,
}

// ============================================================================
// Supporting POD types (mirror Creature / FallingBlock / MeshRec / RegionKey).
// ============================================================================

// Animals + bosses + villagers. Render/sim params are carried per creature so the
// roster is content driven.
#[derive(Clone)]
struct Creature {
    pos: V3,
    yaw: f32,
    vy: f32,
    color: V3,
    scale: f32,
    speed: f32,
    hp: i32,
    is_boss: bool,
    friendly: bool,
    hostile: bool,
    // Passive animals normally flee or graze. A few sturdy species retaliate
    // after being struck without becoming monsters for spawning/loot purposes.
    provoked: bool,
    skittish: bool,
    aquatic: bool,
    atk_cd: f32,
    hit_flash: f32,
    wander: f32,
    shape: i32,
    model: i32,
    npc_id: i32,
    home_x: i32,
    home_z: i32,
    // Dedicated fortress guards use stable posts 0..3. Transient with the
    // resident roster, which is deterministically rebuilt after load.
    guard_post: u8,
    // Set for hostiles spawned at a procedural danger site. These ignore the
    // night/quest gate and are capped separately so they never overwhelm the world.
    from_ruin: bool,
    // Night attackers aimed at a developed settlement. The home anchor identifies
    // the threatened settlement; guards only engage attackers from their own home.
    from_assault: bool,
    // Optional settlement prop objective used by Grey swarmers. y == NO_FLOOR means
    // the normal settlement-center assault goal. All fields are transient AI state.
    assault_goal: IVec3,
    assault_goal_is_light: bool,
    carrying_light: bool,
    light_exposure: f32,
    uncanny_cycle: f32,
    siege_charge: f32,
    // Vertical distance still to be climbed when the creature is stepping up onto
    // a ledge it bumped into. While this is > 0 the creature raises its Y toward
    // the ledge top over several ticks (a smooth clamber) instead of snapping up a
    // whole block in one tick, and gravity is suppressed so it does not fight the
    // climb. Deterministic: advanced by a fixed climb speed times the fixed dt.
    climb: f32,
    name: String,
    // #240: villager given name ("Pip", "Juno"), derived from the stable
    // villager hash at spawn so it never changes across sessions. Empty for
    // non-villagers; the look-at nameplate composes "Pip the Woodcutter".
    given: String,
    // Locomotion + AI state (epic #131). Holds the smooth heading/speed, the
    // behaviour state machine, and the throttled A* path. Logic lives in
    // creature_ai.rs; this is just the per creature data riding along.
    ai: creature_ai::CreatureAi,
    // Seconds of being glad that the village is awake (#364): run to the player and wave.
    cheer: f32,
    // Called with the terminal (#368): stays by day, on Easy and near home, where the ones
    // that come by themselves would not be.
    called: bool,
    // #254 deterministic profession routine. This is transient like every other
    // creature field: villagers are repopulated after load, so old saves need no
    // migration and a missing workstation simply falls back to home.
    routine: VillagerRoutine,
    // #251 transient social action. Villagers are reconstructed after load, so
    // pairing/pose/cooldown state needs no save migration or global scheduler.
    social: VillagerSocial,
    // #305 transient UI conversation hold. Only the addressed villager pauses;
    // the rest of the simulation keeps running behind the dialogue overlay.
    dialogue_held: bool,
    // Renderer-only guard pose state. Combat remains engine-authored and this is
    // transient with the rest of the creature AI state.
    guarding: bool,
    guard_progress: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VillagerRoutineState {
    Idle,
    TravelToStation,
    Work,
    ReturnHome,
}

impl VillagerRoutineState {
    fn action(self) -> u32 {
        match self {
            VillagerRoutineState::Idle => 1,
            VillagerRoutineState::TravelToStation => 2,
            VillagerRoutineState::Work => 3,
            VillagerRoutineState::ReturnHome => 4,
        }
    }
}

#[derive(Clone)]
struct VillagerRoutine {
    state: VillagerRoutineState,
    timer: f32,
    station_y: i32,
}

impl Default for VillagerRoutine {
    fn default() -> Self {
        Self {
            state: VillagerRoutineState::Idle,
            timer: 3.0, // the first rest
            station_y: NO_FLOOR,
        }
    }
}

impl VillagerRoutine {
    fn progress(&self, numbers: &Numbers) -> f32 {
        let total = match self.state {
            VillagerRoutineState::Idle => numbers.rest_time,
            VillagerRoutineState::TravelToStation => VILLAGER_TRAVEL_SECONDS,
            VillagerRoutineState::Work => numbers.work_time,
            VillagerRoutineState::ReturnHome => VILLAGER_RETURN_SECONDS,
        };
        (1.0 - self.timer / total).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Debug)]
struct VillagerSocial {
    action: u32,
    timer: f32,
    total: f32,
    cooldown: f32,
    sequence: u32,
    target_y: i32,
    target_x: i32,
    target_z: i32,
    partner: u64,
    initialized: bool,
    arrived: bool,
}

impl Default for VillagerSocial {
    fn default() -> Self {
        Self {
            action: 0,
            timer: 0.0,
            total: 1.0,
            cooldown: 0.0,
            sequence: 0,
            target_y: NO_FLOOR,
            target_x: 0,
            target_z: 0,
            partner: 0,
            initialized: false,
            arrived: false,
        }
    }
}

impl VillagerSocial {
    fn progress(&self) -> f32 {
        (1.0 - self.timer / self.total.max(0.001)).clamp(0.0, 1.0)
    }

    fn visible_action(&self) -> u32 {
        if (matches!(self.action, 8..=10) || self.action == 12) && !self.arrived {
            2
        } else {
            self.action
        }
    }
}

impl Default for Creature {
    fn default() -> Creature {
        Creature {
            pos: V3::default(),
            yaw: 0.0,
            vy: 0.0,
            color: V3::new(0.9, 0.8, 0.5),
            scale: 0.8,
            speed: 1.6,
            hp: 3,
            is_boss: false,
            friendly: false,
            hostile: false,
            provoked: false,
            skittish: false,
            aquatic: false,
            atk_cd: 0.0,
            hit_flash: 0.0,
            wander: 0.0,
            shape: 0,
            model: -1,
            npc_id: 0,
            home_x: 0,
            home_z: 0,
            guard_post: 0,
            from_ruin: false,
            from_assault: false,
            assault_goal: IVec3 {
                x: 0,
                y: NO_FLOOR,
                z: 0,
            },
            assault_goal_is_light: false,
            carrying_light: false,
            light_exposure: 0.0,
            uncanny_cycle: 0.0,
            siege_charge: 0.0,
            climb: 0.0,
            name: String::new(),
            given: String::new(),
            ai: creature_ai::CreatureAi::default(),
            routine: VillagerRoutine::default(),
            social: VillagerSocial::default(),
            dialogue_held: false,
            guarding: false,
            guard_progress: 0.0,
            cheer: 0.0,
            called: false,
        }
    }
}

// Per-landmark danger state so an encounter is CLEARABLE rather than an endless spawner.
// Keyed in the world by its structure anchor (ax, az). A site spawns a small fixed number
// of defenders exactly once. Once the player kills them the site is marked cleared and
// does NOT respawn while the player stays put; it only re-arms after a long cooldown
// AND once the player has moved well away (so you cannot farm it by camping on top of
// it, and a cleared ruin you walked away from can become dangerous again much later).
#[derive(Clone, Default)]
struct RuinSite {
    // Number of defenders spawned for this site so far in the current (armed) cycle.
    spawned: i32,
    // True once this site's defenders have all been killed. Blocks respawns until the
    // re-arm conditions below are met.
    cleared: bool,
    // Seconds remaining before a cleared site may re-arm. Counts down only while the
    // player is far from the site.
    rearm_cd: f32,
    // True once the clear reward has been granted for this site. The reward fires only
    // the first time the ruin is cleared, never again (even after a re-arm + reclear).
    rewarded: bool,
}

// A meshed chunk's GPU buffers + cached prop instances (#51).
#[derive(Clone)]
struct MeshRec {
    vbuf: bf_gpu_buffer,
    ibuf: bf_gpu_buffer,
    index_count: u32,
    has_buffers: bool,
    has_water: bool,
    props: Vec<bf_prop_instance>,
}
impl Default for MeshRec {
    fn default() -> MeshRec {
        MeshRec {
            vbuf: bf_gpu_buffer {
                handle: 0,
                contents: std::ptr::null_mut(),
                bytes: 0,
            },
            ibuf: bf_gpu_buffer {
                handle: 0,
                contents: std::ptr::null_mut(),
                bytes: 0,
            },
            index_count: 0,
            has_buffers: false,
            has_water: false,
            props: Vec::new(),
        }
    }
}

// ============================================================================
// World
// ============================================================================

// fx: (code, pos, extra).
type FxCb = Box<dyn FnMut(i32, IVec3, i32)>;


const WORLD_Y_MIN_BLOCK: i32 = -16;
const WORLD_Y_MAX_BLOCK: i32 = worldgen::WORLD_TOP_Y;
const CY_MIN: i32 = floor_div_const(WORLD_Y_MIN_BLOCK, KCHUNK_DIM);
const CY_MAX: i32 = floor_div_const(WORLD_Y_MAX_BLOCK, KCHUNK_DIM);
const GEN_BUDGET: i32 = 6;
const MESH_BUDGET: usize = 12;
/// Main-thread time one frame may give to streaming in live play: taking in generated chunks,
/// uploading finished meshes, lighting, and handing out the next jobs. These were counts of
/// chunks, which a slower machine paid for with longer frames. Now it does fewer chunks a frame
/// instead, down to STREAM_FLOOR (#361). Player edits come first and are never held back; their
/// time comes out of this too.
const STREAM_BUDGET: std::time::Duration = std::time::Duration::from_micros(500);
/// Meshes shown and jobs handed out in every frame that has them, even with no time left, so that
/// a slow machine still fills the view.
const STREAM_FLOOR: usize = 8;
const NO_FLOOR: i32 = -1000000;
const VILLAGER_TRAVEL_SECONDS: f32 = 24.0;
const VILLAGER_RETURN_SECONDS: f32 = 18.0;

const fn floor_div_const(a: i32, b: i32) -> i32 {
    let q = a / b;
    let r = a % b;
    if r != 0 && ((r < 0) != (b < 0)) {
        q - 1
    } else {
        q
    }
}

/// The single player sim. Borrows content/extra for its lifetime (`'c`), mirroring
/// the C++ `const ContentRegistry*` / `const ContentExtra*`. The mesher + worldgen
/// are owned (the C++ takes references; here owning them is simpler and equivalent
/// since the tests construct them alongside the world).
pub struct World<'c> {
    mesher: GreedyMesher,
    gen: Option<TerrainGen>,
    store: ChunkStore,
    alloc: bf_gpu_allocator,
    has_alloc: bool,
    meshes: HashMap<ChunkCoord, MeshRec>,
    dirty: HashSet<ChunkCoord>,
    // Player-visible edits (block break/place) jump the mesh queue. The main dirty
    // scoring favors FRESH meshes and caps remeshes per tick so streaming fill wins;
    // with continuous streaming that starved edit remeshes for so long that a broken
    // block stayed visible indefinitely. Urgent chunks remesh first, outside the caps.
    urgent_dirty: HashSet<ChunkCoord>,
    region_sat: HashMap<RegionKey, f32>,
    // How everything here works (#368). They belong to this world, see numbers.rs.
    numbers: Numbers,
    terminal: terminal::Terminal,
    sky: calm::Sky,
    sounds_left: f32,
    /// Every thing that can be in a chest exists, see chest_has_contents.
    all_loot_exists: bool,
    // Waking a village (#364), see world/wake.rs. The first one is where this world began, all
    // grey. None: a world from before that, or one that began beside a city, in colour.
    first_village: Option<(i32, i32)>,
    trail: std::sync::Arc<worldgen::Trail>, // what there is to wake on the way to the next one
    next_village: Option<Option<(i32, i32)>>, // the grey one to go to after it, once looked for
    patches: Vec<wake::Circle>,               // colour around the torches of grey villages
    waves: Vec<wake::Circle>,                 // colour going through villages that just woke
    colour_here: f32,                         // for the light and the air: follows the player slowly
    sparkle: f32,                             // seconds, for how the sparks move
    sparks_at: Option<IVec3>,                 // the place for the next torch
    host_told: bool,                          // as a guest: we know the host's villages
    places_waiting: Option<Vec<u8>>,          // what the host told, until we know the way (#364)
    edited: HashSet<ChunkCoord>,
    gen_queue: Vec<ChunkCoord>,
    last_center: ChunkCoord,
    first_stream: bool,
    seed: u64,
    // The folder this world is saved in. None until it is made or loaded, and for a guest.
    save_dir: Option<String>,
    // The world on screen belongs to the host this player joined: never save it here.
    guest: bool,
    // Edited chunks that `saved_in` does not have yet. Everything else is in there, so
    // a save only writes these and the few small files.
    unsaved: HashSet<ChunkCoord>,
    saved_in: Option<String>,
    // A save still being written on its own thread, and the chunks it holds.
    saving: Option<(std::thread::JoinHandle<std::io::Result<()>>, Vec<ChunkCoord>)>,
    // How many saves were begun, and how the last one that is done went: its number, and why
    // not if it failed.
    saves: u64,
    last_save: (u64, Result<(), String>),
    since_autosave: f64,
    // Files the last load found damaged, as they were, until a save has put them aside.
    // And what the player lost with them.
    damaged: save_files::SaveFiles,
    lost: Vec<&'static str>,

    pos: V3,
    yaw: f32,
    pitch: f32,
    mode: bf_game_mode,
    health: f32,
    hunger: f32,
    selected: u8,
    mining: bool,
    vy: f32,
    on_ground: bool,
    bob_phase: f32,
    bob_amt: f32,
    world_clock: f64,
    // Day/night pin for lighting tests: 0 = auto (clock advances normally),
    // 1 = always-day, 2 = always-night. Set via BF_ACT_SET_TIME_MODE.
    time_mode: i32,
    weather: i32,
    spawn: V3,
    hurt_cd: f32,
    regen_cd: f32,
    oxygen: f32,
    drown_cd: f32,

    // Track J content + gameplay state.
    content: Option<&'c ContentRegistry>,
    inv: Option<Inventory<'c>>,
    equipment: [ItemStack; 3],
    glow_id: BlockId,
    beacon_id: BlockId,
    inv_open: bool,

    // Creatures + quest state.
    creatures: Vec<Creature>,
    falling: Vec<FallingBlock>,
    // #170 blockfall debris: physical fragments from broken blocks (transient,
    // never persisted). See world/debris.rs.
    debris: Vec<Debris>,
    entities: Vec<bf_entity_draw>,
    // #254 ABI v28 sidecar, index-aligned with `entities` for the current frame.
    entity_role_actions: Vec<bf_entity_role_action>,
    // #264 ABI v29 sidecar, index-aligned with `entities`.
    entity_appearances: Vec<bf_player_appearance>,
    creature_timer: f32,
    // Global transient spacing between settlement assault waves. One settlement is
    // active around the local player at a time, so a world-wide timer is sufficient.
    assault_cooldown: f32,
    assault_wave_serial: u32,
    villager_timer: f32,
    danger_timer: f32,
    // Per-landmark danger-site state, keyed by the structure anchor. A site is
    // clearable: it spawns its encounter once, and once the player clears it, it does
    // not immediately respawn. See RuinSite / maintain_danger_sites.
    ruin_sites: HashMap<(i32, i32), RuinSite>,
    // #109 per-chest container contents, keyed by the chest block's world position.
    // Lazily filled on first open (deterministic from seed+pos); persisted to chests.dat.
    chests: HashMap<(i32, i32, i32), ChestData>,
    // #109 the chest block position the last INTERACT opened (right-click on a chest),
    // or None. The app polls this via bf_chest_interacted to open/close the chest panel.
    // Interacting on the SAME open chest again clears it (toggle closed).
    last_chest_open: Option<IVec3>,
    // Living-villages (#95): per-settlement upgrade progress keyed by the settlement
    // anchor (ax, az). Player progress, persisted to villages.dat. See VillageState.
    villages: HashMap<(i32, i32), VillageState>,
    fortress_gate_animation: Option<FortressGateAnimation>,
    // #255 roads are derived from seed + persisted settlement tiers. They are never
    // saved independently and are applied only as chunks become resident.
    road_routes: Vec<RoadRoute>,
    home_city: Option<Option<(i32, i32)>>, // once somebody asked, see rebuild_road_routes
    unpaved: Vec<(i32, i32)>, // columns of chunks that new roads lead through, the next one last
    regrow_timer: f32,
    rng: u32,
    regions_restored: i32,
    creatures_befriended: i32,
    creatures_calmed: i32,

    // Content roster + quest engine.
    extra: Option<&'c ContentExtra>,
    active_quest: usize,
    obj_progress: Vec<u32>,
    all_quests_done: bool,
    quests_completed: i32,
    // #324: side quests are villager-owned, not extra steps in the main arc.
    // One active local errand keeps the interaction and marker rules legible.
    active_side_quest: Option<usize>,
    side_obj_progress: Vec<u32>,
    side_quests_done: HashSet<u32>,
    side_quest_giver_npc: i32,
    side_quest_home_x: i32,
    side_quest_home_z: i32,
    // #238 difficulty: 0 easy (no hostiles at all), 1 normal, 2 hard (more
    // frequent night monsters). Runtime-only; the app persists it per world
    // and re-applies on load via bf_set_difficulty.
    difficulty: i32,
    ach_progress: [i32; K_ACHIEVEMENT_COUNT],
    ach_done: [bool; K_ACHIEVEMENT_COUNT],
    ach_done_count: i32,
    ach_toast: String,
    ach_toast_timer: f32,
    toasts_next: std::collections::VecDeque<String>, // shown after the one on screen

    // Co-op + fx.
    news_cb: Option<together::NewsCb>,
    // As a guest: villages the host has been told we found.
    finds_told: HashSet<(i32, i32)>,
    // As a guest: things out of a chest that found no room in the backpack yet.
    owed: Vec<ItemStack>,
    paying: ItemId, // while the player places a block: what they gave for it
    fx_cb: Option<FxCb>,
    step_timer: f32,
    remote_avatars: Vec<bf_entity_draw>,
    remote_avatar_appearances: Vec<bf_player_appearance>,
    remote_avatar_actions: Vec<bf_entity_role_action>,
    mine_progress: f32,
    player_action_timer: f32,
    has_target: bool,
    target: IVec3,
    place: IVec3,
    // #352 iPad touch interaction ray. These are camera-right/up tangent
    // offsets, so touch can target the visible point without rotating the camera.
    touch_aim: Option<(f32, f32)>,

    // Streaming.
    stream_r: i32,
    view_setting: i32, // what the settings of the app say, see the number view.far
    stream_active_r: i32,
    // #184: creative hyperspeed flight (100x sprint) for circumnavigation testing.
    pub(super) hyperspeed: bool,
    surf_cy_cache: HashMap<i64, i32>,
    sync_stream: bool,
    moving: bool,

    // Async streaming (#25): worker pool + result channels. Created lazily on the
    // first live (sync_stream == false) stream_tick and torn down on Drop. The
    // sync test path never creates these (so it stays deterministic + inline).
    pool: Option<crate::jobs::WorkerPool>,
    gen_tx: Option<std::sync::mpsc::Sender<GenResult>>,
    gen_rx: Option<std::sync::mpsc::Receiver<GenResult>>,
    mesh_tx: Option<std::sync::mpsc::Sender<MeshJobResult>>,
    mesh_rx: Option<std::sync::mpsc::Receiver<MeshJobResult>>,
    // Chunks currently being generated / meshed on a worker (do not re-enqueue).
    gen_inflight: HashSet<ChunkCoord>,
    mesh_inflight: HashSet<ChunkCoord>,
    // Finished worker results waiting for the frame thread. Completion order is not
    // visual priority: simple far chunks can finish before nearby ocean/shore chunks,
    // so the frame thread buffers a small batch and consumes nearest-first.
    pending_gen_results: Vec<GenResult>,
    pending_mesh_results: Vec<MeshJobResult>,
    // The next chunks to mesh, best last, and what they were chosen for.
    mesh_batch: Vec<ChunkCoord>,
    mesh_batch_view: MeshBatchView,
    // What streaming took from this frame before meshing: it comes out of STREAM_BUDGET.
    stream_spent: std::time::Duration,
    // Far chunks can be meshed once without frame-thread lighting, then promoted
    // to a fully lit mesh when the player approaches.
    unlit_far_meshes: HashSet<ChunkCoord>,
    // Monotonic dirty stamps for async meshing. Worker results carry the stamp
    // from submit time; if a chunk changed while the worker was meshing, the old
    // snapshot is discarded instead of overwriting the newer edit for a frame.
    mesh_versions: HashMap<ChunkCoord, u64>,
    mesh_next_version: u64,

    // #182 world map + warp totems: explored bitmask (one bit per 64x64-block
    // cell over the torus), placed totem markers, visited settlement anchors,
    // and the monotonically increasing totem number. Persisted in map.dat.
    explored: Vec<u8>,
    totems: Vec<TotemMark>,
    totem_next: u32,
    visited_villages: Vec<(i32, i32)>,
    // #233: where the last movement reveal stamped, so fast flight sweeps the
    // travelled segment instead of leaving gaps. Not persisted; re-anchored by
    // the load/teleport reveals.
    last_reveal_pos: Option<(i32, i32)>,

    // World-space voxel sun-shadow occupancy (ABI v19). A persistent occupancy
    // grid (1 byte/voxel: 1 = casts sun shadow) covering a fixed-size region
    // centred on the player chunk. Rebuilt only when the region origin moves or
    // resident chunks change; copied into the caller buffer by the FFI export.
    shadow: ShadowVol,
}

// Lets the creature AI pathfinder (creature_ai.rs) query terrain without seeing any
// World internals. Both methods are thin shims over existing helpers (epic #131).
impl<'c> creature_ai::WorldQuery for World<'c> {
    fn is_solid(&self, x: i32, y: i32, z: i32) -> bool {
        self.ai_is_solid(x, y, z)
    }
    fn floor(&self, x: i32, y_top: i32, z: i32) -> Option<i32> {
        self.ai_floor(x, y_top, z)
    }
}

#[cfg(test)]
mod numbers_tests;
#[cfg(test)]
mod time_mode_tests;
