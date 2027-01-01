//! bfcore: the `bf_*` C ABI implementation (the Swift app's only entry point).
//!
//! Every function declared in the frozen `contract/engine_c_api.h` is exported
//! as a `#[no_mangle] pub extern "C"` symbol. It wraps the pure-Rust
//! `world::World` simulation behind a stable POD ABI so Swift/Metal shells can
//! consume the same Rust engine on macOS and iPadOS.
//!
//! Networking (co-op) is implemented: the reliable-UDP transport lives in
//! `net.rs` and the replication session in `session.rs`. The `bf_net_*` calls
//! create/wire/tear them down on the Engine (see the NETWORK section below) and
//! `bf_frame_begin` pumps both each frame.
//!
//! ## Ownership and the self-reference problem
//!
//! `world::World<'c>` borrows `&'c ContentRegistry` + `&'c ContentExtra` for its
//! whole lifetime (it mirrors the C++ `const ContentRegistry*`). The engine must
//! own those, AND own the `World` that borrows them, in one struct. That is the
//! classic self-referential-struct problem.
//!
//! We solve it the standard FFI way: the content, extra, and worldgen live in
//! `Box`es (so their addresses are stable for the life of the `Engine`), and the
//! `World` is built borrowing them with the borrow lifetime widened to `'static`
//! via a single documented `unsafe` transmute. This is sound because:
//!   - the boxes are never moved or reallocated after construction (they sit
//!     behind a stable heap pointer), and
//!   - we control drop order: `world` is wrapped in `ManuallyDrop` and dropped
//!     FIRST in an explicit `Drop for Engine`, before the boxes it borrows. So
//!     the `World` never outlives the data it points at.
//! The transmuted references are only ever observed by the `World` itself, which
//! cannot outlive the `Engine`, so no `'static` reference escapes.

#![allow(clippy::missing_safety_doc)]

use core::ffi::{c_char, c_void};
use std::cell::RefCell;
use std::ffi::CStr;
use std::mem::ManuallyDrop;

use crate::abi::*;
use crate::content::{ContentExtra, ContentRegistry};
use crate::session::Ended;
use crate::types::IVec3;
use crate::world::World;
use crate::worldgen::TerrainGen;

// ---------------------------------------------------------------------------
// Error strings (mirror the C++ thread_local + global).
// ---------------------------------------------------------------------------

thread_local! {
    /// Most recent failed call on this thread. Mirrors C++ `thread_local std::string`.
    static T_LAST_ERROR: RefCell<std::ffi::CString> =
        RefCell::new(std::ffi::CString::new("ok").unwrap());
}

/// Create-time error (used by bf_engine_create, read via bf_last_error_global).
/// Single-threaded create path, like the C++ global std::string.
static mut G_CREATE_ERROR: Option<std::ffi::CString> = None;

fn set_err(m: &str) {
    let c = std::ffi::CString::new(m).unwrap_or_else(|_| std::ffi::CString::new("err").unwrap());
    T_LAST_ERROR.with(|e| *e.borrow_mut() = c);
}

fn set_create_err(m: &str) {
    let c = std::ffi::CString::new(m).unwrap_or_else(|_| std::ffi::CString::new("err").unwrap());
    // SAFETY: bf_engine_create is [MAIN]-only (single thread), matching the C++
    // non-atomic global. No concurrent access. Use a raw pointer write to avoid
    // forming a reference to the mutable static.
    unsafe { core::ptr::write(core::ptr::addr_of_mut!(G_CREATE_ERROR), Some(c)) };
}

// ---------------------------------------------------------------------------
// The engine: the Rust analogue of `struct bf_engine_s`.
// ---------------------------------------------------------------------------

/// Owns the content/extra/worldgen (boxed for stable addresses) and the `World`
/// that borrows them. See the module docs for the lifetime/drop-order argument.
struct Engine {
    cfg: bf_engine_config,

    // Boxed so their heap address is stable for the World's borrow. Never moved
    // or reallocated after construction. Held only as owning anchors for the
    // 'static borrows inside `world`; not read directly (hence dead_code).
    #[allow(dead_code)]
    content: Box<ContentRegistry>,
    #[allow(dead_code)]
    extra: Box<ContentExtra>,
    #[allow(dead_code)]
    worldgen: Box<TerrainGen>, // owned for symmetry with the C++; World owns its own gen copy

    /// The sim. Borrows `content`/`extra` with the borrow widened to `'static`
    /// (see module docs). Dropped FIRST via the explicit Drop impl below.
    world: ManuallyDrop<World<'static>>,
    world_ready: bool,
    folder: Option<std::fs::File>, // our lock on the save folder, see open_elsewhere
    left: Option<FolderState>,     // how the folder was when bf_world_let_go gave it up
    lost: std::ffi::CString, // see bf_world_lost
    clock: f64,

    evt_fn: bf_event_fn,
    evt_user: *mut c_void,

    // Backing storage for the borrowed render frame. The bf_render_frame handed
    // to Swift points INTO these vectors; they must stay alive (and not realloc)
    // for the whole acquire..end borrow, so we cache them on the Engine.
    draws: Vec<bf_draw_item>,
    shadow_draws: Vec<bf_draw_item>,
    prop_instances: Vec<bf_prop_instance>,
    frame: bf_render_frame,
    borrowed: bool,

    // Co-op networking (Track H). Both are None in single-player. See bf_net_*.
    // The transport owns the socket + per-peer reliability; the session owns the
    // replication protocol. They are decoupled via two shared queues so neither
    // closure has to capture the other (or the World):
    //   - session.sender pushes outgoing payloads into `net_outbox`; the frame
    //     loop drains it into transport.send.
    //   - transport.recv_cb pushes delivered payloads into `net_inbox`; the frame
    //     loop drains it into session.on_payload(&mut world).
    // This keeps the session/World borrow purely call-scoped (no self-reference)
    // with zero unsafe in the net seam.
    transport: Option<crate::net::UdpTransport>,
    session: Option<crate::session::NetSession>,
    net_outbox: NetQueue,
    net_inbox: NetQueue,
    net_pumped: std::time::Instant, // the last time; a paused game goes on hearing others
    net_ended: Option<Ended>,       // how the last visit to a friend ended
    net_other_version: bool,        // someone can't play with us because of theirs
    player_appearance: bf_player_appearance,
}

/// A shared queue of session-level payloads: (peer_id, channel, bytes).
type NetQueue = std::rc::Rc<RefCell<Vec<(u16, crate::net::NetChannel, Vec<u8>)>>>;

impl Drop for Engine {
    fn drop(&mut self) {
        teardown_net(self); // the others hear it at once
        // The app may quit or delete the folder next.
        let _ = self.world.finish_saving();
        self.world.close_numbers();
        // Drop the World (and the 'static borrows it holds) BEFORE the boxes it
        // borrows from. After this, the boxes drop normally in field order.
        // SAFETY: world is live (constructed in bf_engine_create) and dropped
        // exactly once here.
        unsafe { ManuallyDrop::drop(&mut self.world) };
    }
}

fn empty_frame() -> bf_render_frame {
    // All-zero is a valid initial frame (the C++ uses `bf_render_frame f{}`).
    // SAFETY: bf_render_frame is a #[repr(C)] POD whose all-zero bit pattern is
    // valid (null pointers, zero counts, zeroed camera/hud).
    unsafe { core::mem::zeroed() }
}

// ---------------------------------------------------------------------------
// 1. LIFECYCLE
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn bf_abi_version() -> u32 {
    BF_ABI_VERSION
}

#[no_mangle]
pub unsafe extern "C" fn bf_engine_create(
    cfg: *const bf_engine_config,
    out_err: *mut bf_result,
) -> bf_engine {
    let fail = |r: bf_result, m: &str, out_err: *mut bf_result| -> bf_engine {
        set_create_err(m);
        if !out_err.is_null() {
            unsafe { *out_err = r };
        }
        std::ptr::null_mut()
    };

    if cfg.is_null() {
        return fail(bf_result::BF_ERR_BAD_ARG, "null config", out_err);
    }
    let cfg = unsafe { *cfg };
    if cfg.abi_version != BF_ABI_VERSION {
        return fail(
            bf_result::BF_ERR_ABI_MISMATCH,
            "ABI version mismatch",
            out_err,
        );
    }

    // Resolve the content dir (default "." like the C++).
    let content_dir = cstr_or(cfg.content_dir, ".");

    // Build the owned pieces on the heap (stable addresses for the World borrow).
    let mut content = Box::new(ContentRegistry::new());
    content.load(&content_dir);
    let mut extra = Box::new(ContentExtra::new());
    extra.load(&content_dir);
    let worldgen = Box::new(TerrainGen::new());

    // Construct the World borrowing the boxed content/extra. The C++ World ctor
    // takes (IMesher&, IWorldGen*); the Rust World owns its mesher and an
    // optional TerrainGen, so we hand it a fresh gen here.
    let mut world = World::new(Some(TerrainGen::new()));
    world.set_mode(cfg.start_mode);

    // Widen the borrows to 'static. SOUND because the Engine owns `content`/
    // `extra` in boxes that outlive `world` (Drop drops `world` first), and the
    // boxes are never moved after this point. See module docs.
    let content_ref: &'static ContentRegistry =
        unsafe { &*(content.as_ref() as *const ContentRegistry) };
    let extra_ref: &'static ContentExtra = unsafe { &*(extra.as_ref() as *const ContentExtra) };
    world.set_content(content_ref);
    world.set_extra(extra_ref);

    let mut cfg = cfg;
    if cfg.render_distance_chunks == 0 {
        cfg.render_distance_chunks = 10;
    }

    let engine = Box::new(Engine {
        cfg,
        content,
        extra,
        worldgen,
        world: ManuallyDrop::new(world),
        world_ready: false,
        folder: None,
        left: None,
        lost: Default::default(),
        clock: 0.0,
        evt_fn: None,
        evt_user: std::ptr::null_mut(),
        draws: Vec::new(),
        shadow_draws: Vec::new(),
        prop_instances: Vec::new(),
        frame: empty_frame(),
        borrowed: false,
        transport: None,
        session: None,
        net_outbox: std::rc::Rc::new(RefCell::new(Vec::new())),
        net_inbox: std::rc::Rc::new(RefCell::new(Vec::new())),
        net_pumped: std::time::Instant::now(),
        net_ended: None,
        net_other_version: false,
        player_appearance: bf_player_appearance::default(),
    });
    let raw = Box::into_raw(engine);

    // Forward gameplay fx (audio/particles) to the app's event callback. The
    // closure captures the raw engine pointer; it is only ever called while the
    // Engine is alive (the World, which fires it, is dropped before the Engine).
    // Mirrors the C++ set_fx_callback lambda that emits a BF_EVT_SFX.
    // SAFETY: `raw` points at a live, pinned Engine for the whole World lifetime.
    {
        let e: &mut Engine = unsafe { &mut *raw };
        e.world
            .set_fx_callback(Box::new(move |code: i32, p: IVec3, extra: i32| {
                // SAFETY: see above; `raw` is live whenever the World fires fx.
                let e: &Engine = unsafe { &*raw };
                if let Some(fn_) = e.evt_fn {
                    let ev = bf_event {
                        kind: bf_event_kind::BF_EVT_SFX,
                        i: code,
                        j: extra,
                        pos: bf_ivec3 {
                            x: p.x,
                            y: p.y,
                            z: p.z,
                        },
                        fx: 0.0,
                        fy: 0.0,
                        fz: 0.0,
                    };
                    fn_(e.evt_user, &ev as *const bf_event);
                }
            }));
    }

    set_create_err("ok");
    if !out_err.is_null() {
        unsafe { *out_err = bf_result::BF_OK };
    }
    raw as bf_engine
}

#[no_mangle]
pub unsafe extern "C" fn bf_engine_destroy(e: bf_engine) {
    if e.is_null() {
        return;
    }
    // Reclaim ownership and drop (runs Drop for Engine -> drops World, then boxes).
    let _ = unsafe { Box::from_raw(e as *mut Engine) };
}

#[no_mangle]
pub extern "C" fn bf_last_error(_e: bf_engine) -> *const c_char {
    T_LAST_ERROR.with(|er| er.borrow().as_ptr())
}

#[no_mangle]
pub extern "C" fn bf_last_error_global() -> *const c_char {
    // SAFETY: single-threaded create path; initialized lazily below. Access via
    // raw pointer to avoid forming a reference to the mutable static.
    unsafe {
        let p = core::ptr::addr_of_mut!(G_CREATE_ERROR);
        if (*p).is_none() {
            core::ptr::write(p, Some(std::ffi::CString::new("ok").unwrap()));
        }
        (*p).as_ref().unwrap().as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn bf_world_new(e: bf_engine, seed: u64) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => {
            set_err("null engine");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    let s = if seed != 0 {
        seed
    } else if e.cfg.world_seed != 0 {
        e.cfg.world_seed
    } else {
        1337
    };
    e.cfg.world_seed = s;
    teardown_net(e); // whoever is here was in the other world
    e.world
        .set_render_distance(e.cfg.render_distance_chunks as i32);
    e.world.new_world(s);
    world_is_ready(e);
    bf_result::BF_OK
}

/// A world was made or loaded: it may be played, and it belongs in the save folder.
fn world_is_ready(e: &mut Engine) {
    let dir = cstr_or(e.cfg.save_dir, "");
    if !dir.is_empty() {
        let _ = std::fs::create_dir_all(&dir); // if this fails, saving says so
        if !open_elsewhere(e) {
            e.world.set_save_dir(&dir);
        }
    }
    e.world_ready = true;
}

/// Is the save folder in use by another copy of the game? Two of them saving there would
/// mix two worlds into one. If it is free, it is ours from here on. The system drops the
/// lock when the process ends, however it ends, so a crash never keeps a world shut.
fn open_elsewhere(e: &mut Engine) -> bool {
    if e.folder.is_some() {
        return false;
    }
    let dir = cstr_or(e.cfg.save_dir, "");
    let mut folder = std::fs::File::open(&dir).ok(); // None: not there yet
    match folder.as_ref().map(|f| f.try_lock()) {
        Some(Err(std::fs::TryLockError::WouldBlock)) => {
            set_err("another copy of the game has this world open");
            return true;
        }
        // Some network disks know no locks. Playing there without one beats not playing.
        Some(Err(std::fs::TryLockError::Error(_))) => folder = None,
        _ => {}
    }
    if e.left.as_ref().is_some_and(|left| *left != folder_state(&dir)) {
        set_err("another copy of the game changed this world");
        return true;
    }
    e.left = None;
    e.folder = folder;
    false
}

/// Every file in a save folder, with what changes when it is written: which file it is on
/// the disk, when it changed, and its size.
type FolderState = Vec<(std::ffi::OsString, u64, i64, i64, u64)>;

fn folder_state(dir: &str) -> FolderState {
    use std::os::unix::fs::MetadataExt;
    let mut files: FolderState = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|f| {
            let m = f.metadata().ok()?;
            Some((f.file_name(), m.ino(), m.mtime(), m.mtime_nsec(), m.size()))
        })
        .collect();
    files.sort();
    files
}

#[no_mangle]
pub unsafe extern "C" fn bf_world_let_go(e: bf_engine) {
    let Some(e) = engine_mut(e) else { return };
    let _ = e.world.finish_saving(); // if it fails, its chunks go in the next save
    e.world.close_numbers(); // iPadOS may end the app from here on, and that is no accident
    if e.left.is_none() {
        e.left = Some(folder_state(&cstr_or(e.cfg.save_dir, "")));
    }
    if let Some(transport) = e.transport.as_mut() {
        transport.close();
    }
    e.folder = None;
}

#[no_mangle]
pub unsafe extern "C" fn bf_world_take_back(e: bf_engine) -> bf_result {
    let Some(e) = engine_mut(e) else {
        set_err("null engine");
        return bf_result::BF_ERR_BAD_ARG;
    };
    // Once it was not ours to take back, it stays that way, also when the other one is gone.
    let was_away = e.left.is_some();
    if was_away && (!e.world_ready || open_elsewhere(e)) {
        e.world_ready = false;
        teardown_net(e);
        return bf_result::BF_ERR_BUSY;
    }
    if was_away {
        e.world.open_numbers_again();
    }
    // A guest asks to be let in again at once, instead of waiting for the silence.
    if let Some(session) = e.session.as_mut().filter(|_| was_away) {
        session.on_link_lost(&mut e.world);
    }
    bf_result::BF_OK
}

#[no_mangle]
pub unsafe extern "C" fn bf_world_load(e: bf_engine) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => {
            set_err("null engine");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    let dir = cstr_or(e.cfg.save_dir, "");
    e.world
        .set_render_distance(e.cfg.render_distance_chunks as i32);
    teardown_net(e); // whoever is here was in the other world
    // Until this works there is no world, so nothing can be saved over the files.
    e.world_ready = false;
    e.left = None; // what is there now is what gets loaded
    if open_elsewhere(e) {
        return bf_result::BF_ERR_BUSY;
    }
    match e.world.try_load(&dir) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::InvalidData => {
            set_err(&err.to_string());
            return bf_result::BF_ERR_CORRUPT_SAVE;
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let seed = if e.cfg.world_seed != 0 {
                e.cfg.world_seed
            } else {
                1337
            };
            e.world.new_world(seed);
        }
        Err(err) => {
            set_err(&err.to_string());
            return bf_result::BF_ERR_IO;
        }
    }
    e.lost = std::ffi::CString::new(e.world.lost().join("\n")).unwrap_or_default();
    world_is_ready(e);
    bf_result::BF_OK
}

#[no_mangle]
pub unsafe extern "C" fn bf_world_lost(e: bf_engine) -> *const c_char {
    engine_ref(e).map_or(c"".as_ptr(), |e| e.lost.as_ptr())
}

#[no_mangle]
pub unsafe extern "C" fn bf_world_save(e: bf_engine) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => {
            set_err("null engine");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    if !e.world_ready {
        set_err("no world is loaded");
        return bf_result::BF_ERR_NOT_READY;
    }
    let in_background = e.left.is_some();
    if open_elsewhere(e) {
        tell_save_done(e, false);
        return bf_result::BF_ERR_BUSY;
    }
    let saved = e.world.try_save(&cstr_or(e.cfg.save_dir, ""));
    if in_background {
        bf_world_let_go(e as *mut Engine as bf_engine);
    }
    let ok = saved.is_ok();
    if let Err(err) = saved {
        set_err(&err.to_string());
    }
    tell_save_done(e, ok);
    if ok {
        bf_result::BF_OK
    } else {
        bf_result::BF_ERR_IO
    }
}

/// After a failure the reason is in bf_last_error.
fn tell_save_done(e: &Engine, ok: bool) {
    if let Some(fn_) = e.evt_fn {
        let ev = bf_event {
            kind: bf_event_kind::BF_EVT_SAVE_DONE,
            i: if ok { 0 } else { 1 },
            j: 0,
            pos: bf_ivec3 { x: 0, y: 0, z: 0 },
            fx: 0.0,
            fy: 0.0,
            fz: 0.0,
        };
        fn_(e.evt_user, &ev as *const bf_event);
    }
}

// ---------------------------------------------------------------------------
// 2. FRAME TICK
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn bf_frame_begin(
    e: bf_engine,
    input: *const bf_frame_input,
    real_dt: f64,
) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => {
            set_err("null arg");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    if input.is_null() {
        set_err("null arg");
        return bf_result::BF_ERR_BAD_ARG;
    }
    if e.left.is_some() {
        set_err("the save folder is let go");
        return bf_result::BF_ERR_NOT_READY;
    }
    let input = unsafe { *input };
    e.clock += real_dt;
    if e.world_ready {
        e.world.update(&input, real_dt);
        if let Some(saved) = e.world.autosave(real_dt) {
            if let Err(err) = &saved {
                set_err(&err.to_string());
            }
            tell_save_done(e, saved.is_ok());
        }
        let armor = [e.world.armor_mask(), e.world.armor_tier_bits()];
        if e.player_appearance._reserved != armor {
            e.player_appearance._reserved = armor;
            if let Some(session) = e.session.as_mut() {
                session.set_local_appearance(e.player_appearance);
            }
        }
    }

    pump_net(e);
    bf_result::BF_OK
}

/// Once a frame, also while the game is paused. The transport and the session only know the
/// two queues between them, see the Engine struct.
fn pump_net(e: &mut Engine) {
    let (Some(transport), Some(session)) = (e.transport.as_mut(), e.session.as_mut()) else { return };
    // After a long stop (another app was busy, the window was dragged) what the others sent
    // meanwhile is still waiting here. They were not silent all that time.
    let dt = e.net_pumped.elapsed().as_secs_f64().min(0.5);
    e.net_pumped = std::time::Instant::now();
    transport.poll();
    for (peer, ch, payload) in std::mem::take(&mut *e.net_inbox.borrow_mut()) {
        session.on_payload(peer, ch, &payload, &mut e.world);
    }
    if transport.other_version().is_some() != e.net_other_version {
        e.net_other_version = !e.net_other_version;
        if e.net_other_version {
            session.on_other_version(&mut e.world);
        }
    }
    for peer in transport.take_dropped() {
        session.on_peer_leave(peer as u16, &mut e.world);
        session.on_link_lost(&mut e.world);
    }
    if transport.take_link_lost() {
        session.on_link_lost(&mut e.world);
    }
    session.update(dt, &mut e.world);
    // Whoever asks again does so on a new link, but not while this one leads somewhere.
    if session.take_relink() && !transport.is_answering() {
        transport.reconnect();
    }
    for (peer, ch, payload) in std::mem::take(&mut *e.net_outbox.borrow_mut()) {
        transport.send(ch, &payload, u32::from(peer));
    }
    for peer in session.take_gone() {
        transport.drop_peer(u32::from(peer));
    }
    if transport.is_host() {
        transport.sort_out(|peer| session.is_here(peer as u16));
    }
    if let Some(why) = session.ended() {
        teardown_net(e);
        e.net_ended = Some(why);
    }
}

#[no_mangle]
pub unsafe extern "C" fn bf_frame_acquire_render(
    e: bf_engine,
    out: *mut bf_render_frame,
) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => {
            set_err("null arg");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    if out.is_null() {
        set_err("null arg");
        return bf_result::BF_ERR_BAD_ARG;
    }
    // Double-acquire: hand back the SAME already-built frame. Rebuilding would
    // realloc e.draws/etc and dangle the pointers a prior acquire gave Swift.
    // (Mirrors the C++ borrowed-frame guard verbatim.)
    if e.borrowed {
        unsafe { *out = e.frame };
        return bf_result::BF_OK;
    }
    e.frame = empty_frame();
    // build_frame writes the draws/shadow_draws/props vectors AND sets the
    // bf_render_frame pointers to point into them. The vectors live on the
    // Engine, so the pointers stay valid until the next rebuild (after end).
    e.world.build_frame(
        &mut e.frame,
        &mut e.draws,
        &mut e.shadow_draws,
        &mut e.prop_instances,
        e.clock,
    );
    e.borrowed = true;
    unsafe { *out = e.frame };
    bf_result::BF_OK
}

/// #254 (v28): borrow the role/action sidecar aligned with the currently
/// acquired frame's entity array. No existing render struct changes layout.
#[no_mangle]
pub unsafe extern "C" fn bf_entity_role_actions(
    e: bf_engine,
    out: *mut bf_entity_role_action_view,
) -> bf_result {
    let e = match engine_ref(e) {
        Some(e) => e,
        None => {
            set_err("null engine");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    if out.is_null() {
        set_err("null arg");
        return bf_result::BF_ERR_BAD_ARG;
    }
    if !e.world_ready || !e.borrowed {
        unsafe { *out = bf_entity_role_action_view::default() };
        set_err("render frame not acquired");
        return bf_result::BF_ERR_NOT_READY;
    }
    let entries = e.world.entity_role_actions();
    unsafe {
        *out = bf_entity_role_action_view {
            entries: if entries.is_empty() { core::ptr::null() } else { entries.as_ptr() },
            count: entries.len() as u32,
            _pad: 0,
        };
    }
    bf_result::BF_OK
}

#[no_mangle]
pub unsafe extern "C" fn bf_entity_appearances(
    e: bf_engine,
    out: *mut bf_entity_appearance_view,
) -> bf_result {
    let e = match engine_ref(e) {
        Some(e) => e,
        None => return bf_result::BF_ERR_BAD_ARG,
    };
    if out.is_null() {
        return bf_result::BF_ERR_BAD_ARG;
    }
    if !e.world_ready || !e.borrowed {
        unsafe { *out = bf_entity_appearance_view::default() };
        return bf_result::BF_ERR_NOT_READY;
    }
    let entries = e.world.entity_appearances();
    unsafe {
        *out = bf_entity_appearance_view {
            entries: if entries.is_empty() { core::ptr::null() } else { entries.as_ptr() },
            count: entries.len() as u32,
            _pad: 0,
        };
    }
    bf_result::BF_OK
}

/// #364 (v32): the circles of colour near the player, the nearest first. Returns how many
/// were written. The draw items and entities of the frame have their colour already; only
/// what draws the ground between the corners of a chunk needs these.
#[no_mangle]
pub unsafe extern "C" fn bf_colour_circles(e: bf_engine, out: *mut bf_colour_circle, cap: u32) -> u32 {
    let Some(e) = engine_ref(e).filter(|e| e.world_ready && !out.is_null()) else { return 0 };
    let circles = e.world.colour_circles();
    let n = circles.len().min(cap as usize);
    for (i, &[x, z, full, radius]) in circles[..n].iter().enumerate() {
        // SAFETY: the caller guarantees room for `cap` circles.
        unsafe { *out.add(i) = bf_colour_circle { x, z, full, radius } };
    }
    n as u32
}

#[no_mangle]
pub unsafe extern "C" fn bf_frame_end(e: bf_engine) {
    if let Some(e) = engine_mut(e) {
        e.borrowed = false;
    }
}

#[no_mangle]
pub unsafe extern "C" fn bf_quest_list(e: bf_engine, out: *mut bf_quest_entry, cap: u32) -> u32 {
    let e = match engine_ref(e) {
        Some(e) => e,
        None => return 0,
    };
    if !e.world_ready {
        return 0;
    }
    let cap = if out.is_null() { 0 } else { cap };
    if cap == 0 {
        // Still return the total count (fill_quest_list takes a slice; an empty
        // slice yields the count with nothing written).
        return e.world.fill_quest_list(&mut []);
    }
    // SAFETY: caller guarantees `out` points at `cap` writable bf_quest_entry.
    let slice = unsafe { std::slice::from_raw_parts_mut(out, cap as usize) };
    e.world.fill_quest_list(slice)
}

#[no_mangle]
pub unsafe extern "C" fn bf_quest_target_get(e: bf_engine, out: *mut bf_quest_target) -> u8 {
    let e = match engine_ref(e) {
        Some(e) => e,
        None => return 0,
    };
    if !e.world_ready || out.is_null() {
        return 0;
    }
    // SAFETY: caller guarantees `out` is a writable bf_quest_target.
    let out = unsafe { &mut *out };
    if e.world.fill_quest_target(out) {
        1
    } else {
        0
    }
}

/// #324: accept, inspect, or turn in a side quest through the villager held by
/// the current dialogue. Main-arc IDs and invalid dialogue state return 0.
#[no_mangle]
pub unsafe extern "C" fn bf_side_quest_talk(e: bf_engine, quest_id: u32) -> u8 {
    let e = match engine_mut(e) {
        Some(e) if e.world_ready => e,
        _ => return 0,
    };
    if e.world.side_quest_talk(quest_id) {
        1
    } else {
        0
    }
}

/// #364 (v32): a side quest: 0 nobody asked yet, 1 the player is on it, 2 they have all of it
/// and can come back, 3 done.
#[no_mangle]
pub unsafe extern "C" fn bf_side_quest_state(e: bf_engine, quest_id: u32) -> u8 {
    engine_ref(e).filter(|e| e.world_ready).map_or(0, |e| e.world.side_quest_state(quest_id))
}

// ---------------------------------------------------------------------------
// 3. DISCRETE INPUT / ACTIONS
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn bf_input_action(e: bf_engine, act: *const bf_action) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => {
            set_err("null arg");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    if act.is_null() {
        set_err("null arg");
        return bf_result::BF_ERR_BAD_ARG;
    }
    if !e.world_ready {
        set_err("world not ready");
        return bf_result::BF_ERR_NOT_READY;
    }
    let act = unsafe { *act };
    e.world.action(&act);
    if let Some(fn_) = e.evt_fn {
        if act.kind == bf_action_kind::BF_ACT_PLACE || act.kind == bf_action_kind::BF_ACT_MINE_STOP
        {
            let kind = if act.kind == bf_action_kind::BF_ACT_PLACE {
                bf_event_kind::BF_EVT_BLOCK_PLACED
            } else {
                bf_event_kind::BF_EVT_BLOCK_BROKEN
            };
            let ev = bf_event {
                kind,
                i: 0,
                j: 0,
                pos: bf_ivec3 { x: 0, y: 0, z: 0 },
                fx: 0.0,
                fy: 0.0,
                fz: 0.0,
            };
            fn_(e.evt_user, &ev as *const bf_event);
        }
    }
    bf_result::BF_OK
}

// ---------------------------------------------------------------------------
// 5. GPU BUFFER ALLOCATOR
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn bf_set_gpu_allocator(
    e: bf_engine,
    a: *const bf_gpu_allocator,
) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => {
            set_err("null arg");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    if a.is_null() {
        set_err("null arg");
        return bf_result::BF_ERR_BAD_ARG;
    }
    e.world.set_allocator(unsafe { *a });
    bf_result::BF_OK
}

// ---------------------------------------------------------------------------
// 6. EVENT CALLBACKS
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn bf_set_event_callback(
    e: bf_engine,
    fn_: bf_event_fn,
    user: *mut c_void,
) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => {
            set_err("null engine");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    e.evt_fn = fn_;
    e.evt_user = user;
    bf_result::BF_OK
}

// ---------------------------------------------------------------------------
// 7. NETWORK (co-op) — reliable-UDP transport + replication session (Track H).
//
// Mirrors engine_stub.cpp's wire_net + bf_net_*. The transport and session are
// created on the Engine as Options; they are wired together through the Engine's
// shared net_inbox/net_outbox queues (rather than C++'s mutually-capturing
// lambdas) so neither closure references the World or the other half:
//   - transport.recv_cb pushes (peer, ch, payload) into net_inbox.
//   - session.sender    pushes (peer, ch, payload) into net_outbox.
// bf_frame_begin pumps both and bridges the queues across the World borrow.
// ---------------------------------------------------------------------------

/// Build the transport + session for `role`, wire the recv/sender queues, and
/// install the World edit callback. Leaves start_host/connect to the caller.
fn wire_net(e: &mut Engine, role: crate::session::NetRole) {
    use crate::net::{NetChannel, UdpTransport};
    use crate::session::NetSession;

    let mut transport = UdpTransport::new();
    let inbox = e.net_inbox.clone();
    transport.set_receive_callback(Box::new(
        move |peer: u32, ch: NetChannel, payload: &[u8]| {
            inbox.borrow_mut().push((peer as u16, ch, payload.to_vec()));
        },
    ));

    let mut session = NetSession::new(role);
    session.set_local_appearance(e.player_appearance);
    let outbox = e.net_outbox.clone();
    session.set_sender(Box::new(
        move |peer: u16, ch: NetChannel, payload: &[u8]| {
            outbox.borrow_mut().push((peer, ch, payload.to_vec()));
        },
    ));
    // Funnel local edits (NOT remote ones) into the session's replication queue.
    session.install_edit_callback(&mut e.world);

    e.net_pumped = std::time::Instant::now();
    e.transport = Some(transport);
    e.session = Some(session);
}

/// Tear down any active co-op session: say goodbye, stop the transport, drop both
/// halves, clear the queues, and remove the World callbacks so single-player edits
/// no longer queue.
fn teardown_net(e: &mut Engine) {
    if let (Some(session), Some(transport)) = (e.session.as_mut(), e.transport.as_mut()) {
        if session.ended().is_none() {
            session.say_goodbye();
        }
        for (peer, ch, payload) in std::mem::take(&mut *e.net_outbox.borrow_mut()) {
            transport.send(ch, &payload, u32::from(peer));
        }
        session.leave(&mut e.world);
    }
    e.net_ended = None;
    e.net_other_version = false;
    e.session = None;
    e.transport = None;
    e.net_inbox.borrow_mut().clear();
    e.net_outbox.borrow_mut().clear();
    // Drop the edit callback the session installed (no closure, no replication).
    e.world.clear_news_callback();
}

#[no_mangle]
pub unsafe extern "C" fn bf_net_host_start(e: bf_engine, port: u16) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return bf_result::BF_ERR_BAD_ARG,
    };
    let hosting = e.transport.as_ref().is_some_and(|t| t.is_host());
    if hosting {
        return bf_result::BF_OK; // whoever is here stays
    }
    if e.world.is_guest() {
        set_err("this is the world of a friend");
        return bf_result::BF_ERR_NET;
    }
    teardown_net(e);
    wire_net(e, crate::session::NetRole::Host);
    let ok = e.transport.as_mut().unwrap().start_host(port);
    if !ok {
        teardown_net(e);
        set_err("host bind failed");
        return bf_result::BF_ERR_NET;
    }
    bf_result::BF_OK
}

#[no_mangle]
pub unsafe extern "C" fn bf_net_client_connect(
    e: bf_engine,
    host: *const c_char,
    port: u16,
) -> bf_result {
    if host.is_null() {
        return bf_result::BF_ERR_BAD_ARG;
    }
    let host_str = cstr_or(host, "");
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return bf_result::BF_ERR_BAD_ARG,
    };
    if let (Some(session), Some(transport)) = (e.session.as_mut(), e.transport.as_mut()) {
        if transport.is_host() && session.peer_count() > 0 {
            set_err("others are in this world");
            return bf_result::BF_ERR_NET;
        }
        if session.joined() {
            if session.lost() {
                transport.set_host(&host_str, port);
                session.ask_again_now();
            }
            return bf_result::BF_OK;
        }
    }
    teardown_net(e);
    wire_net(e, crate::session::NetRole::Client);
    let ok = e.transport.as_mut().unwrap().connect(&host_str, port);
    if !ok {
        teardown_net(e);
        set_err("client connect failed");
        return bf_result::BF_ERR_NET;
    }
    // Host is peer 1; sends HELLO -> WELCOME(seed). The session sender queues the
    // HELLO into net_outbox; flush it through the transport right away so the
    // handshake starts without waiting for the first frame.
    e.session.as_mut().unwrap().on_peer_join(1);
    let outbound: Vec<(u16, crate::net::NetChannel, Vec<u8>)> = {
        let mut ob = e.net_outbox.borrow_mut();
        std::mem::take(&mut *ob)
    };
    let transport = e.transport.as_mut().unwrap();
    for (peer, ch, payload) in outbound {
        transport.send(ch, &payload, peer as u32);
    }
    bf_result::BF_OK
}

#[no_mangle]
pub unsafe extern "C" fn bf_net_stop(e: bf_engine) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return bf_result::BF_ERR_BAD_ARG,
    };
    teardown_net(e);
    bf_result::BF_OK
}

#[no_mangle]
pub extern "C" fn bf_net_peer_count(e: bf_engine) -> u32 {
    match engine_ref(e) {
        Some(e) => e.session.as_ref().map_or(0, |s| s.peer_count()),
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn bf_net_status_get(e: bf_engine, out: *mut bf_net_status) {
    use bf_net_state::*;
    let (Some(e), Some(out)) = (engine_ref(e), out.as_mut()) else { return };
    let Some(s) = &e.session else {
        let state = match e.net_ended {
            None => BF_NET_OFF,
            Some(Ended::HostLeft) => BF_NET_HOST_LEFT,
            Some(Ended::NoAnswer) => BF_NET_NO_ANSWER,
            Some(Ended::StayedHome) => BF_NET_STAYED_HOME,
            Some(Ended::OtherWorld) => BF_NET_OTHER_WORLD,
            Some(Ended::OtherVersion) => BF_NET_OTHER_VERSION,
        };
        *out = bf_net_status { state, others: 0, arrived: 0.0, other_version: 0 };
        return;
    };
    let state = match (e.transport.as_ref().is_some_and(|t| t.is_host()), s.joined()) {
        (true, _) => BF_NET_HOSTING,
        _ if s.lost() => BF_NET_LOST,
        (false, true) => BF_NET_JOINED,
        (false, false) => BF_NET_ASKING,
    };
    *out = bf_net_status { state, others: s.peer_count(), arrived: s.arrived(), other_version: e.net_other_version.into() };
}

#[no_mangle]
pub unsafe extern "C" fn bf_player_appearance_set(
    e: bf_engine,
    appearance: *const bf_player_appearance,
) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return bf_result::BF_ERR_BAD_ARG,
    };
    if appearance.is_null() {
        return bf_result::BF_ERR_BAD_ARG;
    }
    e.player_appearance = unsafe { *appearance };
    e.player_appearance._reserved = [e.world.armor_mask(), e.world.armor_tier_bits()];
    if let Some(session) = e.session.as_mut() {
        session.set_local_appearance(e.player_appearance);
    }
    bf_result::BF_OK
}

#[no_mangle]
pub unsafe extern "C" fn bf_set_render_distance(e: bf_engine, chunks: u32) {
    if let Some(e) = engine_mut(e) {
        e.world.apply_render_distance(chunks as i32);
    }
}

// ---------------------------------------------------------------------------
// 8. WORLD SHADOW VOLUME (world-space voxel sun shadows, ABI v19)
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn bf_world_shadow_volume(
    e: bf_engine,
    vol: *mut bf_shadow_volume,
) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => {
            set_err("null engine");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    if vol.is_null() {
        set_err("null shadow volume");
        return bf_result::BF_ERR_BAD_ARG;
    }
    if !e.world_ready {
        set_err("world not ready");
        return bf_result::BF_ERR_NOT_READY;
    }
    // SAFETY: caller guarantees `vol` points at a writable bf_shadow_volume; its
    // `voxels`/`voxel_cap` describe the caller-owned output buffer.
    let vref = unsafe { &mut *vol };
    e.world.fill_shadow_volume(vref)
}

// ---------------------------------------------------------------------------
// 9. CHESTS (openable containers, ABI v20)
// ---------------------------------------------------------------------------

/// One bf_hud_slot built from an ItemStack (the chest view reuses the inventory
/// slot shape). Empty stacks become an all-zero slot.
fn hud_slot_from(s: crate::types::ItemStack) -> bf_hud_slot {
    if s.is_empty() {
        bf_hud_slot {
            item: 0,
            count: 0,
            durability: 0,
            _pad: 0,
        }
    } else {
        bf_hud_slot {
            item: s.item,
            count: s.count,
            durability: s.durability,
            _pad: 0,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn bf_chest_open_pos(e: bf_engine, out_pos: *mut bf_ivec3) -> u8 {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return 0,
    };
    if !e.world_ready {
        return 0;
    }
    match e.world.chest_open_pos() {
        Some(p) => {
            if !out_pos.is_null() {
                // SAFETY: caller guarantees out_pos is a writable bf_ivec3.
                unsafe {
                    *out_pos = bf_ivec3 {
                        x: p.x,
                        y: p.y,
                        z: p.z,
                    }
                };
            }
            1
        }
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn bf_chest_query(
    e: bf_engine,
    pos: bf_ivec3,
    out: *mut bf_chest_view,
) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => {
            set_err("null engine");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    if out.is_null() {
        set_err("null arg");
        return bf_result::BF_ERR_BAD_ARG;
    }
    if !e.world_ready {
        set_err("world not ready");
        return bf_result::BF_ERR_NOT_READY;
    }
    let w = IVec3 {
        x: pos.x,
        y: pos.y,
        z: pos.z,
    };
    // SAFETY: caller guarantees `out` is a writable bf_chest_view.
    let view = unsafe { &mut *out };
    view.pos = pos;
    view._pad = [0; 3];
    match e.world.chest_slots(w) {
        Some(slots) => {
            view.present = 1;
            for (i, s) in slots.iter().enumerate() {
                view.slots[i] = hud_slot_from(*s);
            }
        }
        None => {
            view.present = 0;
            view.slots = [bf_hud_slot {
                item: 0,
                count: 0,
                durability: 0,
                _pad: 0,
            }; BF_CHEST_SLOTS];
        }
    }
    bf_result::BF_OK
}

#[no_mangle]
pub unsafe extern "C" fn bf_chest_take(e: bf_engine, pos: bf_ivec3, slot: u32) -> u8 {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return 0,
    };
    if !e.world_ready {
        return 0;
    }
    let w = IVec3 {
        x: pos.x,
        y: pos.y,
        z: pos.z,
    };
    if e.world.chest_take(w, slot as usize) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn bf_chest_deposit(e: bf_engine, pos: bf_ivec3, inv_slot: u32) -> u8 {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return 0,
    };
    if !e.world_ready {
        return 0;
    }
    let w = IVec3 {
        x: pos.x,
        y: pos.y,
        z: pos.z,
    };
    if e.world.chest_deposit(w, inv_slot as usize) {
        1
    } else {
        0
    }
}

#[no_mangle]
pub unsafe extern "C" fn bf_chest_close(e: bf_engine) {
    if let Some(e) = engine_mut(e) {
        e.world.close_chest();
    }
}

// ---------------------------------------------------------------------------
// Living villages (#95, v21)
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn bf_village_query(e: bf_engine, out: *mut bf_village_view) -> bf_result {
    let e = match engine_ref(e) {
        Some(e) => e,
        None => {
            set_err("null engine");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    if out.is_null() {
        set_err("null arg");
        return bf_result::BF_ERR_BAD_ARG;
    }
    if !e.world_ready {
        set_err("world not ready");
        return bf_result::BF_ERR_NOT_READY;
    }
    // SAFETY: caller guarantees `out` is a writable bf_village_view.
    let view = unsafe { &mut *out };
    *view = bf_village_view {
        anchor: bf_ivec3 { x: 0, y: 0, z: 0 },
        present: 0,
        tier: 0,
        lights: 0,
        ward_active: 0,
        wood_cells: 0,
        wood_total: 0,
        progress: 0,
        progress_needed: 0,
        want: [0; 16],
    };
    if let Some((ax, az, tier, wood_cells, wood_total, progress, progress_needed, lights)) =
        e.world.village_view_nearest()
    {
        view.anchor = bf_ivec3 { x: ax, y: 0, z: az };
        view.present = 1;
        view.tier = tier;
        view.wood_cells = wood_cells.max(0) as u32;
        view.wood_total = wood_total.max(0) as u32;
        view.progress = progress.max(0) as u32;
        view.progress_needed = progress_needed.max(0) as u32;
        view.lights = lights;
        view.ward_active = u8::from(lights >= 8);
        // What the next villager wants, by tier.
        let want: &[u8] = match tier {
            0 => b"wood",
            1 if wood_cells < wood_total => b"wood",
            1 => b"stone",
            2 => b"iron",
            3 if !e.world.city_is_fortified(ax, az) => b"garrison",
            _ => b"",
        };
        let n = want.len().min(15);
        view.want[..n].copy_from_slice(&want[..n]);
    }
    // One thing at a time (#364): while villages have to wake, that is on the screen.
    match e.world.wake_step() {
        0 => {}
        step => view.present = step,
    }
    bf_result::BF_OK
}

// ---------------------------------------------------------------------------
// 10. WORLD MAP + WARP TOTEMS (#182, v23)
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn bf_map_query(e: bf_engine, out: *mut bf_map_view) -> bf_result {
    let e = match engine_ref(e) {
        Some(e) => e,
        None => {
            set_err("null engine");
            return bf_result::BF_ERR_BAD_ARG;
        }
    };
    if out.is_null() {
        set_err("null arg");
        return bf_result::BF_ERR_BAD_ARG;
    }
    if !e.world_ready {
        set_err("world not ready");
        return bf_result::BF_ERR_NOT_READY;
    }
    // SAFETY: caller guarantees `out` is a writable bf_map_view; its
    // explored/explored_cap describe the caller-owned explored buffer.
    let view = unsafe { &mut *out };
    view.world_period = crate::worldgen::WORLD_PERIOD as u32;
    view.cell_size = crate::world::MAP_CELL as u32;
    view.cells_per_axis = crate::world::MAP_CELLS as u32;
    if !view.explored.is_null() && view.explored_cap as usize >= BF_MAP_EXPLORED_BYTES {
        let bits = e.world.map_explored_bits();
        // SAFETY: checked non-null + capacity above; engine bits are exactly
        // BF_MAP_EXPLORED_BYTES long.
        unsafe {
            core::ptr::copy_nonoverlapping(bits.as_ptr(), view.explored, BF_MAP_EXPLORED_BYTES)
        };
    }
    let markers = e.world.map_markers();
    let n = markers.len().min(BF_MAP_MAX_MARKERS);
    view.marker_count = n as u32;
    for (i, m) in markers.iter().take(n).enumerate() {
        let mut name = [0u8; 24];
        let src = m.name.as_bytes();
        let len = src.len().min(23);
        name[..len].copy_from_slice(&src[..len]);
        view.markers[i] = bf_map_marker {
            pos: bf_ivec3 {
                x: m.pos.x,
                y: m.pos.y,
                z: m.pos.z,
            },
            kind: m.kind,
            id: m.id,
            name,
        };
    }
    bf_result::BF_OK
}

#[no_mangle]
pub unsafe extern "C" fn bf_map_teleport(e: bf_engine, marker_id: u32) -> u8 {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return 0,
    };
    if !e.world_ready {
        return 0;
    }
    if e.world.map_teleport(marker_id) {
        1
    } else {
        0
    }
}

/// #224 (v25): fill `out` with the dominant biome index of every map cell
/// (row-major, cells_per_axis^2 bytes: 0 plains, 1 forest, 2 mountains, 3 desert,
/// 4 snowy, 5 swamp, 6 beach). Pure worldgen (seeded hash), no world streaming.
/// Returns BF_ERR_BAD_ARG if the buffer is too small or null.
#[no_mangle]
pub unsafe extern "C" fn bf_map_biomes(e: bf_engine, out: *mut u8, cap: u32) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return bf_result::BF_ERR_BAD_ARG,
    };
    if !e.world_ready {
        return bf_result::BF_ERR_BAD_ARG;
    }
    let cells = crate::world::MAP_CELLS as usize;
    let need = cells * cells;
    if out.is_null() || (cap as usize) < need {
        return bf_result::BF_ERR_BAD_ARG;
    }
    let seed = e.world.debug_seed();
    let cell = crate::world::MAP_CELL;
    let buf = core::slice::from_raw_parts_mut(out, need);
    for cz in 0..cells {
        for cx in 0..cells {
            let wx = cx as i32 * cell + cell / 2;
            let wz = cz as i32 * cell + cell / 2;
            buf[cz * cells + cx] = crate::worldgen::worldgen_biome_at(wx, wz, seed);
        }
    }
    bf_result::BF_OK
}

/// #203 (v26): the trade offer sheet for a villager profession (npc_id from
/// bf_hud_state dialogue / the interact fx). Pure data, no session state.
#[no_mangle]
pub unsafe extern "C" fn bf_trade_offers(e: bf_engine, npc_id: i32, out: *mut bf_trade_view) -> bf_result {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return bf_result::BF_ERR_BAD_ARG,
    };
    if out.is_null() || !e.world_ready {
        return bf_result::BF_ERR_BAD_ARG;
    }
    e.world.trade_offers(npc_id, &mut *out);
    bf_result::BF_OK
}

/// #203 (v26): execute offer `idx` of the profession's sheet. Returns 1 when the
/// swap happened, 0 when payment was short / no room / bad index (no change).
#[no_mangle]
pub unsafe extern "C" fn bf_trade_execute(e: bf_engine, npc_id: i32, idx: u32) -> u8 {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return 0,
    };
    if !e.world_ready {
        return 0;
    }
    if e.world.trade_execute(npc_id, idx) { 1 } else { 0 }
}

/// #238 (v27): difficulty. 0 easy = no hostiles at all, 1 normal, 2 hard =
/// more frequent night monsters. Runtime-only; the app persists per world and
/// re-applies after create/load. Out-of-range values clamp to normal.
#[no_mangle]
pub unsafe extern "C" fn bf_set_difficulty(e: bf_engine, difficulty: i32) {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return,
    };
    if e.world_ready {
        e.world.set_difficulty(difficulty);
    }
}

/// Light around a place, for what is not part of the land (#362). A pure read.
#[no_mangle]
pub unsafe extern "C" fn bf_light_box(e: bf_engine, origin: bf_ivec3, out: *mut u8, cap: u32) -> bf_result {
    let Some(e) = engine_ref(e) else {
        set_err("null engine");
        return bf_result::BF_ERR_BAD_ARG;
    };
    if out.is_null() || (cap as usize) < crate::world::LIGHT_BOX_BYTES {
        set_err("light box: no room");
        return bf_result::BF_ERR_BAD_ARG;
    }
    if !e.world_ready {
        return bf_result::BF_ERR_NOT_READY;
    }
    // SAFETY: the caller gives `cap` writable bytes at `out`, checked against the size above.
    let out = std::slice::from_raw_parts_mut(out, cap as usize);
    e.world.fill_light_box(IVec3 { x: origin.x, y: origin.y, z: origin.z }, out);
    bf_result::BF_OK
}

// ---------------------------------------------------------------------------
// 11. THE TERMINAL (#368, v33)
// ---------------------------------------------------------------------------

#[no_mangle]
pub unsafe extern "C" fn bf_terminal_type(e: bf_engine, line: *const c_char) {
    let Some(e) = engine_mut(e).filter(|e| e.world_ready && e.left.is_none()) else { return };
    e.world.terminal_type(&cstr_or(line, ""));
}

/// Text into a buffer of the caller's, always with a 0 at the end and never half a letter.
/// Returns how many bytes there are of it.
unsafe fn give_text(text: &str, out: *mut c_char, cap: u32) -> u32 {
    if out.is_null() || cap == 0 {
        return 0;
    }
    let mut n = text.len().min(cap as usize - 1);
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    // SAFETY: the caller guarantees `cap` writable bytes, and n + 1 <= cap.
    core::ptr::copy_nonoverlapping(text.as_ptr(), out as *mut u8, n);
    *out.add(n) = 0;
    n as u32
}

#[no_mangle]
pub unsafe extern "C" fn bf_terminal_read(e: bf_engine, after: u64, out: *mut c_char, cap: u32) -> u64 {
    let Some(e) = engine_ref(e).filter(|e| e.world_ready) else {
        give_text("", out, cap);
        return after;
    };
    let (mut text, mut last) = (String::new(), after);
    for line in e.world.terminal_lines(after) {
        if text.len() + line.text.len() + 3 > cap as usize {
            break; // the next call has it
        }
        text.push((b'0' + line.kind as u8) as char);
        text.push_str(&line.text);
        text.push('\n');
        last = line.number;
    }
    give_text(&text, out, cap);
    last
}

#[no_mangle]
pub unsafe extern "C" fn bf_terminal_complete(e: bf_engine, line: *const c_char, out: *mut c_char, cap: u32) -> u32 {
    let Some(e) = engine_ref(e).filter(|e| e.world_ready) else { return give_text("", out, cap) * 0 };
    let (line, could) = e.world.terminal_complete(&cstr_or(line, ""));
    let mut text = line;
    for word in &could {
        if text.len() + word.len() + 2 > cap as usize {
            break;
        }
        text.push('\n');
        text.push_str(word);
    }
    give_text(&text, out, cap);
    could.len() as u32
}

#[no_mangle]
pub unsafe extern "C" fn bf_terminal_status_get(e: bf_engine, out: *mut bf_terminal_status) {
    let (Some(e), Some(out)) = (engine_ref(e), out.as_mut()) else { return };
    *out = bf_terminal_status::default();
    if e.world_ready {
        *out = bf_terminal_status {
            changed: e.world.numbers_changed() as u32,
            offered: e.world.numbers_offered() as u32,
            calm: e.world.must_be_calm().into(),
            busy: e.world.terminal_is_busy().into(),
            guest: e.world.is_guest().into(),
            time_mode: e.world.time_mode() as u8,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn bf_debug_set_camera(
    e: bf_engine,
    px: f32,
    py: f32,
    pz: f32,
    yaw: f32,
    pitch: f32,
) {
    let e = match engine_mut(e) {
        Some(e) => e,
        None => return,
    };
    if e.world_ready {
        e.world.debug_set_camera(px, py, pz, yaw, pitch);
    }
}

/// Report whether deterministic screenshot streaming has fully converged.
/// Returns 0 before a world exists, otherwise fills any non-null outputs and
/// returns 1. Debug/harness-only; gameplay never waits on this gate.
#[no_mangle]
pub unsafe extern "C" fn bf_debug_stream_status(
    e: bf_engine,
    active_radius: *mut i32,
    target_radius: *mut i32,
    backlog: *mut u32,
) -> u8 {
    let e = match engine_ref(e) {
        Some(e) if e.world_ready => e,
        _ => return 0,
    };
    if let Some(out) = active_radius.as_mut() {
        *out = e.world.debug_stream_active_radius();
    }
    if let Some(out) = target_radius.as_mut() {
        *out = e.world.debug_stream_target_radius();
    }
    if let Some(out) = backlog.as_mut() {
        *out = e.world.debug_stream_backlog().min(u32::MAX as usize) as u32;
    }
    1
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// The world itself, for tests that go through the real calls. Not part of the C API.
#[doc(hidden)]
pub unsafe fn world_of_engine<'a>(e: bf_engine) -> &'a mut World<'static> {
    &mut engine_mut(e).expect("an engine").world
}

/// Borrow the Engine immutably from a `bf_engine`. None if null.
fn engine_ref<'a>(e: bf_engine) -> Option<&'a Engine> {
    if e.is_null() {
        None
    } else {
        // SAFETY: the app holds a live handle from bf_engine_create and does not
        // call API methods concurrently with destroy ([MAIN] contract).
        Some(unsafe { &*(e as *const Engine) })
    }
}

/// Borrow the Engine mutably from a `bf_engine`. None if null.
fn engine_mut<'a>(e: bf_engine) -> Option<&'a mut Engine> {
    if e.is_null() {
        None
    } else {
        // SAFETY: see engine_ref; the ABI is [MAIN]-single-threaded per call.
        Some(unsafe { &mut *(e as *mut Engine) })
    }
}

/// A `*const c_char` -> owned String, or `default` if null. UTF-8 lossy.
fn cstr_or(p: *const c_char, default: &str) -> String {
    if p.is_null() {
        return default.to_string();
    }
    // SAFETY: the app passes a NUL-terminated, persistent C string (see
    // Renderer.swift persistentCString); valid for the duration of this call.
    let s = unsafe { CStr::from_ptr(p) };
    s.to_string_lossy().into_owned()
}
