/* ============================================================================
 * Blockfall — Engine C ABI  (contract/engine_c_api.h)
 * ----------------------------------------------------------------------------
 * FROZEN after Phase 0. This is the ONLY surface across which an Apple Swift
 * shell (window/event loop/Metal/HUD) talks to the Rust core (`bfcore`).
 *
 * RULES (hard):
 *   - Pure C. No C++ types, no STL, no exceptions cross this boundary.
 *   - All structs are POD with explicit, fixed-width fields and fixed layout.
 *   - The engine is the authority. Swift injects input and consumes render +
 *     HUD data; it never mutates world state directly.
 *   - Any change to a struct layout or function signature bumps BF_ABI_VERSION
 *     and requires an ADR (see /docs/adr). Additive callbacks may be appended.
 *
 * THREADING (see /contract/threading.md for the full model):
 *   - The "main thread" is the Swift thread that owns the window + Metal queue.
 *   - Functions marked [MAIN] must be called from that thread only.
 *   - The engine runs its own internal job pool + 20 Hz fixed-step sim thread;
 *     callbacks (bf_event_fn etc.) may fire from those threads — see each.
 * ========================================================================== */
#ifndef BLOCKFALL_ENGINE_C_API_H
#define BLOCKFALL_ENGINE_C_API_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Bumped on ANY breaking change to this header. App refuses to run on a
 * mismatch (engine reports its compiled-in value via bf_abi_version()). */
#define BF_ABI_VERSION 34u  /* v33: the terminal (#368), v34: and bf_light_box (#362) */

#if defined(_WIN32)
#  define BF_API __declspec(dllexport)
#else
#  define BF_API __attribute__((visibility("default")))
#endif

/* --------------------------------------------------------------------------
 * Primitive types
 * ------------------------------------------------------------------------ */
typedef uint8_t  bf_bool;   /* 0 = false, 1 = true */
typedef uint64_t bf_handle; /* opaque, engine-assigned; 0 = invalid/none     */
typedef uint16_t bf_block_id;
typedef uint16_t bf_item_id;

/* Row-major 4x4 (matches simd_float4x4 column data passed straight to Metal;
 * the engine writes whichever convention the renderer doc specifies — see
 * render-data.md. Stored column-major to drop straight into a MTLBuffer.) */
typedef struct { float m[16]; } bf_mat4;
typedef struct { float x, y, z; } bf_vec3;
typedef struct { int32_t x, y, z; } bf_ivec3;

/* --------------------------------------------------------------------------
 * Opaque handles
 * ------------------------------------------------------------------------ */
typedef struct bf_engine_s* bf_engine;

/* ==========================================================================
 * 1. LIFECYCLE
 * ======================================================================== */

/* Result codes. Non-zero = failure; see bf_last_error() for detail. */
typedef enum bf_result {
    BF_OK = 0,
    BF_ERR_ABI_MISMATCH      = 1,
    BF_ERR_BAD_ARG           = 2,
    BF_ERR_IO                = 3,   /* save/load/disk                       */
    BF_ERR_CORRUPT_SAVE      = 4,   /* magic/version/checksum bad           */
    BF_ERR_CONTENT_INVALID   = 5,   /* /content failed schema validation    */
    BF_ERR_OUT_OF_MEMORY     = 6,
    BF_ERR_NET               = 7,
    BF_ERR_NOT_READY         = 8,   /* called before world loaded           */
    BF_ERR_BUSY              = 9,   /* another copy of the game has it open */
    BF_ERR_INTERNAL          = 99
} bf_result;

typedef enum bf_game_mode {
    BF_MODE_SURVIVAL = 0,
    BF_MODE_CREATIVE = 1
} bf_game_mode;

typedef enum bf_session_role {
    BF_ROLE_SINGLEPLAYER = 0, /* local client + local authoritative server */
    BF_ROLE_HOST         = 1, /* authoritative server + local client + LAN */
    BF_ROLE_CLIENT       = 2  /* remote client, no local authority         */
} bf_session_role;

/* Memory/feel knobs. The Air is the target: defaults here MUST be Air-safe.
 * (See spec §2/§10 — budget against 16 GB UMA, not the dev box.) */
typedef struct bf_engine_config {
    uint32_t        abi_version;     /* caller sets BF_ABI_VERSION           */
    uint64_t        world_seed;      /* 0 = derive from save or random       */
    bf_session_role role;
    bf_game_mode    start_mode;
    uint32_t        render_distance_chunks; /* default 10 (Air perf gate)    */
    uint64_t        memory_budget_bytes;    /* soft cap; default ~10 GiB     */
    const char*     content_dir;     /* absolute path to bundled /content    */
    const char*     save_dir;        /* absolute; created if absent          */
    const char*     player_name;     /* UTF-8, <= 32 bytes                   */
} bf_engine_config;

BF_API uint32_t    bf_abi_version(void);
/* [MAIN] Validates config + content, allocates arenas, spins up job pool +
 * sim thread (paused). Returns NULL on failure (check bf_last_error_global).*/
BF_API bf_engine   bf_engine_create(const bf_engine_config* cfg, bf_result* out_err);
/* [MAIN] Stops threads, flushes save, frees everything. Safe on NULL.      */
BF_API void        bf_engine_destroy(bf_engine e);

/* Thread-local last-error string for the most recent failed call on this
 * thread. Valid until the next API call on the same thread. Never NULL. */
BF_API const char* bf_last_error(bf_engine e);
BF_API const char* bf_last_error_global(void); /* for create() failures      */

/* World lifecycle. [MAIN]. From the first load or save an engine holds its save folder
 * until it is destroyed or its process ends. In a folder that another one holds, load and
 * save return BF_ERR_BUSY and nothing is written there.                      */
BF_API bf_result   bf_world_new (bf_engine e, uint64_t seed);
/* From cfg.save_dir; an empty folder starts a new world. A damaged file does not stop
 * this: what can be read is loaded, and bf_world_lost says what is missing. On failure
 * there is no world to play or save, the files are untouched, and bf_last_error names
 * the one that could not be read (BF_ERR_IO), or world.meta, without which there is no
 * telling which world it is (BF_ERR_CORRUPT_SAVE).                           */
BF_API bf_result   bf_world_load(bf_engine e);
/* What the last bf_world_load could not bring back because files were damaged, in words
 * for the player, one thing per line. "" when it is all there. Valid until the next
 * load. The next save first keeps each damaged file as "<name>.damaged-<n>". */
BF_API const char* bf_world_lost(bf_engine e);
/* Explicit checkpoint, all of it or nothing: after a failure or a crash the folder
 * still holds the save before it. BF_ERR_NOT_READY when no world is loaded. As a
 * guest in someone else's world this writes nothing and returns BF_OK: the player's
 * own world was saved when they joined.                                      */
BF_API bf_result   bf_world_save(bf_engine e);

/* iPadOS may end an app that holds a file lock while it is suspended, so the iPad app lets
 * go of the save folder in the background. Until bf_world_take_back returns BF_OK the world
 * stands still, and others who play in it hear nothing: the engine closes its socket, which
 * iPadOS would take anyway, and gets back to them afterwards.
 * A bf_world_save in between holds the folder only while it writes. When
 * another copy has the world open or changed anything in the folder meanwhile, taking it
 * back gives BF_ERR_BUSY, and this engine never saves that world again. [MAIN] */
BF_API void        bf_world_let_go(bf_engine e);
BF_API bf_result   bf_world_take_back(bf_engine e);

/* ==========================================================================
 * 2. FRAME TICK
 * --------------------------------------------------------------------------
 * The Swift run loop does, per displayed frame:
 *   bf_frame_begin(e, &input, real_dt);   // inject input, advance render view
 *   bf_frame_acquire_render(e, &frame);   // read draw list + HUD + dim state
 *   ... encode Metal draws from `frame` ...
 *   bf_frame_end(e);                       // release borrowed render data
 * The authoritative sim advances on the engine's own 20 Hz thread; the
 * interpolation factor for smooth rendering is returned in bf_render_frame.
 * ======================================================================== */

/* Per-frame input snapshot. Swift fills this from NSEvent/GameController. */
typedef struct bf_frame_input {
    /* Continuous look/move (camera-relative; engine resolves to world).     */
    float    move_forward;   /* -1..1 (W/S)                                  */
    float    move_strafe;    /* -1..1 (A/D)                                  */
    float    look_yaw_delta; /* radians, this frame                          */
    float    look_pitch_delta;
    bf_bool  jump;           /* space (held)                                 */
    bf_bool  sneak;          /* shift (held)                                 */
    bf_bool  sprint;
    bf_bool  fly_ascend;     /* creative                                     */
    bf_bool  fly_descend;
    /* Discrete actions are delivered via bf_input_action() below, NOT here,
     * so a click is never lost to frame aliasing. This struct is sampled.   */
    uint8_t  _pad[3];
} bf_frame_input;

/* NOTE: the frame-tick functions (bf_frame_begin / _acquire_render / _end) are
 * declared at the end of §4, after bf_render_frame is fully defined — so the
 * Swift importer sees a complete struct, not an opaque pointer. */

/* ==========================================================================
 * 3. DISCRETE INPUT / ACTIONS  (mine / place / hotbar / inventory / craft)
 * --------------------------------------------------------------------------
 * Queued, processed by the sim at the next tick, replicated to the server in
 * co-op. Ordering within a frame is preserved. [MAIN]
 * ======================================================================== */
typedef enum bf_action_kind {
    BF_ACT_MINE_START   = 0,  /* begin holding to break the targeted block   */
    BF_ACT_MINE_STOP    = 1,
    BF_ACT_PLACE        = 2,  /* place selected hotbar block at target face  */
    BF_ACT_INTERACT     = 3,  /* open chest/door/crafting table at target    */
    BF_ACT_HOTBAR_SELECT= 4,  /* arg_i = slot 0..8                           */
    BF_ACT_HOTBAR_SCROLL= 5,  /* arg_i = +1 / -1                             */
    BF_ACT_INV_OPEN     = 6,
    BF_ACT_INV_CLOSE    = 7,
    BF_ACT_INV_MOVE     = 8,  /* arg_i=from_slot, arg_j=to_slot, arg_k=count */
    BF_ACT_CRAFT        = 9,  /* arg_i = recipe grid commit (see crafting)   */
    BF_ACT_DROP_ITEM    = 10,
    BF_ACT_MODE_TOGGLE  = 11, /* survival<->creative (creative requires perm) */
    BF_ACT_ATTACK       = 12, /* swing at targeted creature (calm-not-kill)   */
    BF_ACT_GIVE_ITEM    = 13, /* creative only: arg_i = item id to grant      */
    BF_ACT_SET_TIME_MODE= 14, /* arg_i = 0 auto, 1 always-day, 2 always-night */
    BF_ACT_SET_HYPERSPEED=15, /* v24: arg_i 0/1, creative-only 100x flight (testing) */
    BF_ACT_EQUIP        = 16, /* v30: arg_i=inventory slot; arg_i<0 unequips arg_j */
    /* v31: temporary ray direction for touch interaction without moving camera.
     * arg_i=1 sets it; arg_j/arg_k are camera-right/up tangent offsets * 1e6.
     * arg_i=0 clears it. App queues set, interaction, clear in that order. */
    BF_ACT_TOUCH_AIM    = 17
} bf_action_kind;

typedef struct bf_action {
    bf_action_kind kind;
    int32_t        arg_i, arg_j, arg_k; /* meaning per kind (see comments)   */
} bf_action;

/* [MAIN] Enqueue one discrete action. Returns BF_ERR_NOT_READY pre-world.   */
BF_API bf_result bf_input_action(bf_engine e, const bf_action* act);

/* ==========================================================================
 * 4. RENDER DATA HANDOFF  (per-frame, borrowed)
 * --------------------------------------------------------------------------
 * UMA zero-copy: the engine does NOT own MTLBuffers. Swift registers an
 * allocator (§6); the engine writes mesh/uniform bytes into Swift-provided
 * storageModeShared buffers and references them here by `buffer` handle.
 * Swift maps handle -> MTLBuffer for the draw call. Nothing is copied.
 * ======================================================================== */

/* One draw: a chunk mesh (or other batch) already resident in a GPU buffer. */
typedef struct bf_draw_item {
    bf_handle vertex_buffer;  /* Swift-side MTLBuffer handle (see §6)        */
    bf_handle index_buffer;   /* 0 if non-indexed                            */
    uint32_t  vertex_offset;  /* bytes                                       */
    uint32_t  index_offset;   /* bytes                                       */
    uint32_t  index_count;    /* draw count (or vertex_count if non-indexed) */
    uint32_t  material_id;    /* index into the material/atlas table         */
    bf_ivec3  chunk_origin;   /* world coords of chunk min corner            */
    float     dim_saturation; /* 0=fully Dim/grey ... 1=full colour (min corner) */
    /* Region saturation at the chunk's +X, +Z and +XZ corners, so the shader can
     * bilinearly blend the Dim->colour transition across region seams (v9). */
    float     dim_sat_px;
    float     dim_sat_pz;
    float     dim_sat_pxz;
} bf_draw_item;

/* Per-region restoration state, supplied so the post-effect can blend the
 * Dim->colour transition smoothly. Regions are 8x8 chunk areas (see
 * region-format.md). Only regions overlapping the frustum are reported. */
typedef struct bf_region_dim {
    bf_ivec3 region_coord;    /* in region units                            */
    float    saturation;      /* 0..1 authoritative restoration progress     */
    float    fog_density;     /* 0..1 cheap distance/Dim fog                  */
} bf_region_dim;

/* #364 (v32): colour that came back in a circle, around a torch or going through a village.
 * It is all there up to `full` blocks from the middle and ends at `radius`. x and z are near
 * the camera, like everything that is drawn. */
typedef struct bf_colour_circle {
    float x, z;
    float full;
    float radius;
} bf_colour_circle;

/* One creature/entity to draw (ABI v2, ADR 0005). Engine-owned, borrowed. */
typedef struct bf_entity_draw {
    bf_vec3  position;
    float    yaw;
    bf_vec3  color;       /* base tint                                       */
    float    scale;       /* model scale (world units)                       */
    uint32_t kind;        /* archetype id (renderer may vary the model)      */
    float    sat;         /* Dim saturation at the entity; below 0 it glows  */
    uint32_t _pad;        /* stable renderer animation identity; 0 = unavailable */
} bf_entity_draw;

/* #254 (v28): profession + deterministic routine action, index-aligned with
 * bf_render_frame.entities. role/action 0 means no metadata. The draw struct
 * above remains frozen at 44 bytes. action: 1 idle, 2 travel, 3 work, 4 home,
 * 5 look, 6 gesture, 7 greet, 8 chat, 9 sit, 10 sweep. */
typedef struct bf_entity_role_action {
    uint32_t role;
    uint32_t action;
    float    progress;       /* 0..1 within the current action */
    uint32_t _pad;           /* bit 0: engine locomotion is active */
} bf_entity_role_action;

typedef struct bf_entity_role_action_view {
    const bf_entity_role_action* entries;
    uint32_t                     count;
    uint32_t                     _pad;
} bf_entity_role_action_view;

/* #264 (v29): all character-editor choices. These compact indices are the
 * source of truth for local and replicated player models. */
typedef struct bf_player_appearance {
    uint8_t skin, shirt, hair_color, hair_style;
    uint8_t nose, mouth, eye_style, eye_color;
    uint8_t head_shape, body_shape;
    uint8_t _reserved[2];
} bf_player_appearance;

typedef struct bf_entity_appearance_view {
    const bf_player_appearance* entries;
    uint32_t                    count;
    uint32_t                    _pad;
} bf_entity_appearance_view;

/* One decorative prop the renderer draws as a detailed small-cuboid toy model
 * (#51 sub-voxel detail). The engine emits one per prop block in view; the
 * renderer looks `type` up in its model table and builds the geometry. */
typedef struct bf_prop_instance {
    bf_vec3  position;    /* world position of the block's min corner          */
    uint32_t type;        /* prop block id (e.g. flower 36/37, mushroom 39…)   */
    uint32_t seed;        /* per-prop hash → small rotation/colour variation   */
    float    sat;         /* region saturation here (drains prop colour in Grey)*/
} bf_prop_instance;

typedef struct bf_camera {
    bf_mat4 view;
    bf_mat4 proj;
    bf_vec3 position;
    float   biome_cold;       /* 0..1: 1 = snowy/cold area (precip falls as snow) */
    bf_vec3 forward;
    float   time_of_day;      /* 0..1, 0=midnight 0.5=noon                   */
    bf_vec3 sun_dir;
    float   underwater;       /* 1 when the eye is submerged (for water tint)  */
    float   weather;          /* 0=clear, 1=rain, 2=snow (drives the overlay)  */
    float   underground;      /* 0..1: how deep below the surface the eye is;   */
                              /* 1 = deep cave. Darkens the sky so unstreamed   */
                              /* far-underground doesn't show as bright daylight */
    float   local_sat;        /* 0..1 saturation of the player's region: 1=full */
                              /* colour, <1 = drained (The Grey). Drives the     */
                              /* grey ash-mote ambience so being in the Grey     */
                              /* reads viscerally, not just by guesswork. (v15)  */
} bf_camera;

/* ---- HUD state (read-only snapshot for the SwiftUI/Metal overlay) ------- */
typedef struct bf_hud_slot {
    bf_item_id item;          /* 0 = empty                                   */
    uint16_t   count;
    uint16_t   durability;    /* 0xFFFF = N/A                                */
    uint16_t   _pad;
} bf_hud_slot;

#define BF_MESSAGE_BYTES 128 /* room for any message to the player */
#define BF_HOTBAR_SLOTS    9
#define BF_INVENTORY_SLOTS 36   /* 9 hotbar + 27 main, Minecraft-faithful    */

typedef struct bf_hud_state {
    bf_game_mode mode;
    uint8_t      selected_slot;     /* 0..8                                  */
    uint8_t      inventory_open;    /* bf_bool                               */
    float        health;            /* 0..20                                 */
    float        hunger;            /* 0..20 (hunger-lite)                   */
    bf_hud_slot  hotbar[BF_HOTBAR_SLOTS];
    bf_hud_slot  inventory[BF_INVENTORY_SLOTS]; /* full grid when open       */
    /* Active quest (one tracked at a time on the HUD). */
    uint32_t     active_quest_id;   /* 0 = none                              */
    char         quest_title[64];   /* UTF-8, NUL-terminated                 */
    char         quest_objective[96];
    float        quest_progress;    /* 0..1                                  */
    /* Crosshair target feedback. */
    bf_bool      has_target;
    bf_ivec3     target_block;
    float        mine_progress;     /* 0..1 of current break                 */
    /* Recipes craftable right now (result item+count); shown in inventory,
     * craft with number keys (first 9) or click -> BF_ACT_CRAFT arg_i.       */
    bf_hud_slot  craftable[24];
    uint8_t      craftable_count;
    /* v4 additions */
    float        oxygen;            /* 0..1 air remaining underwater (1 = full) */
    char         look_name[40];     /* name of the block/creature under the crosshair, "" if none */
    /* v5 additions */
    char         achievement_toast[BF_MESSAGE_BYTES]; /* the message on screen, "" if none */
    uint8_t      achievements_done;
    uint8_t      achievements_total;
    uint8_t      weather;          /* 0=clear, 1=rain, 2=snow (for the HUD label) */
    char         biome_name[24];   /* current biome, e.g. "Meadow", "Desert"       */
    uint8_t      in_dim;           /* 1 = standing in an unrestored "Grey" region   */
    bf_hud_slot  equipment[3];     /* v30: head, body, feet                           */
} bf_hud_state;

/* One quest in the full progression list (for the quest/achievement screen). */
typedef enum bf_quest_state {
    BF_QUEST_UPCOMING = 0,   /* not yet started (locked behind earlier quests) */
    BF_QUEST_ACTIVE   = 1,   /* currently tracked                              */
    BF_QUEST_DONE     = 2,   /* completed                                      */
} bf_quest_state;

typedef struct bf_quest_entry {
    char     title[64];       /* UTF-8, NUL-terminated                         */
    char     objective[96];   /* current/next objective text                   */
    uint8_t  state;           /* bf_quest_state                                */
    float    progress;        /* 0..1 (meaningful for the active quest)        */
} bf_quest_entry;

/* The live objective the player should reach. Active creature-quest targets take
 * priority; otherwise an incomplete settlement can point to its next growth artisan
 * while the player remains local. Powers the shared quest-target compass (#41).
 * `active` is 0 when no applicable target is currently loaded near the player. */
typedef struct bf_quest_target {
    uint8_t  active;          /* 1 = a matching live target is loaded; fields valid */
    uint8_t  is_boss;         /* 1 = fight (calm_boss), 0 = befriend/find/help     */
    bf_vec3  position;        /* world position of the nearest matching target     */
    float    distance;        /* metres from the player                          */
    char     label[48];       /* display name, e.g. "Gloom Stag"                 */
} bf_quest_target;

/* The whole frame, borrowed from the engine between acquire/end. */
typedef struct bf_render_frame {
    bf_camera             camera;
    float                 interp_alpha;  /* 0..1 sim interpolation factor    */
    const bf_draw_item*   draws;         /* engine-owned array               */
    uint32_t              draw_count;
    const bf_region_dim*  regions;       /* engine-owned array               */
    uint32_t              region_count;
    const bf_entity_draw* entities;      /* engine-owned array (ABI v2)       */
    uint32_t              entity_count;
    bf_hud_state          hud;           /* value copy, always valid         */
    /* Shadow occluders: like `draws` but WITHOUT the view-cone cull, so geometry
     * behind/beside the camera still casts shadows into view (#46 turn-stability).
     * Bounded to the shadow cascades' radius. (ABI v14) */
    const bf_draw_item*   shadow_draws;
    uint32_t              shadow_draw_count;
    /* Sub-voxel props (#51): decorative blocks the renderer draws as detailed
     * small-cuboid toy models instead of cubes. The engine emits one instance per
     * prop block within view; the renderer builds the geometry from a model table.
     * (ABI v16) */
    const bf_prop_instance* prop_instances;
    uint32_t                prop_instance_count;
} bf_render_frame;

/* ---- Frame-tick functions (defined here so bf_render_frame is complete) -- */
/* [MAIN] Sample continuous input + advance camera/interp. real_dt seconds.
 * Also saves the world after every minute of play, and a few seconds after a guest
 * moved things or gave a gift. It writes on another thread, and reports it with
 * BF_EVT_SAVE_DONE.                                                         */
BF_API bf_result bf_frame_begin(bf_engine e, const bf_frame_input* in, double real_dt);
/* [MAIN] Fill `out` with a borrowed view of this frame's render data.
 * Pointers inside remain valid until bf_frame_end(). DO NOT free.           */
BF_API bf_result bf_frame_acquire_render(bf_engine e, bf_render_frame* out);
/* [MAIN] Borrow the v28 role/action array for the acquired frame. The entry at
 * i describes frame.entities[i]; valid until bf_frame_end. */
BF_API bf_result bf_entity_role_actions(bf_engine e, bf_entity_role_action_view* out);
/* [MAIN] Borrow v29 appearance records aligned with frame.entities. */
BF_API bf_result bf_entity_appearances(bf_engine e, bf_entity_appearance_view* out);
/* [MAIN] v32: up to `cap` circles of colour near the player, the nearest first. Returns how
 * many were written. Draw items, props, entities and the camera have their colour already
 * (a draw item only at its corners). What draws the ground takes the most colourful of the
 * corners and these circles at each point. */
BF_API uint32_t bf_colour_circles(bf_engine e, bf_colour_circle* out, uint32_t cap);

/* Fill `out` (capacity `cap`) with the FULL quest progression list and return the
 * total quest count (may exceed cap; only min(count,cap) are written). Only those of this
 * world: one that begins grey has other first quests (#364). Powers the
 * quest/achievement overview screen. Order = the quest chain; states reflect what's
 * done / active / upcoming. */
BF_API uint32_t bf_quest_list(bf_engine e, bf_quest_entry* out, uint32_t cap);
/* Fill `out` with the active creature-quest target (nearest loaded match), or the
 * next local settlement growth artisan when no creature target is loaded. Returns
 * 0 and zeroes `out` when neither applies. Powers the quest-target compass (#41). */
BF_API uint8_t bf_quest_target_get(bf_engine e, bf_quest_target* out);
/* #324: accept/inspect/turn in a side quest through the villager currently
 * held by dialogue. Returns 0 for main-arc IDs or invalid dialogue state. */
BF_API uint8_t bf_side_quest_talk(bf_engine e, uint32_t quest_id);
/* v32: how far a side quest is: 0 nobody asked yet, 1 the player is on it, 2 they have all
 * of it and can come back, 3 done. */
BF_API uint8_t bf_side_quest_state(bf_engine e, uint32_t quest_id);
/* [MAIN] Release the borrow. After this, pointers from acquire are invalid. */
BF_API void      bf_frame_end(bf_engine e);

/* ==========================================================================
 * 5. GPU BUFFER ALLOCATOR  (Swift -> engine)
 * --------------------------------------------------------------------------
 * The renderer owns the MTLDevice. It hands the engine a way to allocate +
 * free storageModeShared buffers so the mesher can write directly into UMA
 * memory the GPU will read. Called from engine worker threads -> the
 * implementation MUST be thread-safe (MTLDevice.makeBuffer is). See §10.
 * ======================================================================== */
typedef struct bf_gpu_buffer {
    bf_handle handle;   /* Swift-side opaque id mapping to a MTLBuffer        */
    void*     contents; /* CPU pointer = MTLBuffer.contents (UMA shared)     */
    uint32_t  bytes;
} bf_gpu_buffer;

typedef struct bf_gpu_allocator {
    void* user; /* opaque Swift context (e.g. the Renderer)                  */
    /* Allocate >= bytes of storageModeShared memory. Thread-safe.           */
    bf_gpu_buffer (*alloc)(void* user, uint32_t bytes);
    /* Return a buffer for reuse/free. Engine guarantees the GPU is no longer
     * reading it (respects triple-buffer fences — see threading.md).        */
    void          (*free_)(void* user, bf_handle handle);
} bf_gpu_allocator;

/* [MAIN] Register before the first frame. Engine retains the struct by value
 * and the `user` pointer for its lifetime. */
BF_API bf_result bf_set_gpu_allocator(bf_engine e, const bf_gpu_allocator* a);

/* ==========================================================================
 * 6. EVENT CALLBACKS  (engine -> Swift)
 * --------------------------------------------------------------------------
 * For things the app must react to outside the render snapshot: sounds to
 * play, particles spawned, a quest completing, a peer joining. Callbacks may
 * fire from sim/net threads; the app must marshal to main as needed. Keep
 * handlers short + non-blocking. Set NULL to ignore an event class.
 * ======================================================================== */
typedef enum bf_event_kind {
    BF_EVT_BLOCK_BROKEN   = 0,  /* i=block_id; pos in ivec; spawn particles   */
    BF_EVT_BLOCK_PLACED   = 1,
    BF_EVT_SFX            = 2,  /* i=sound_id; pos for spatialization         */
    BF_EVT_QUEST_UPDATED  = 3,  /* i=quest_id                                 */
    BF_EVT_QUEST_COMPLETE = 4,  /* i=quest_id; j=reward summary handle        */
    BF_EVT_CREATURE_CALMED= 5,  /* i=creature_id -> sparkle puff             */
    BF_EVT_REGION_RESTORED= 6,  /* a Dim region flipped to colour            */
    BF_EVT_PEER_JOINED    = 7,  /* co-op                                      */
    BF_EVT_PEER_LEFT      = 8,
    BF_EVT_SAVE_DONE      = 9,  /* i=0 saved, 1 failed (see bf_last_error)    */
    BF_EVT_ERROR          = 10  /* i=bf_result; non-fatal notice              */
} bf_event_kind;

typedef struct bf_event {
    bf_event_kind kind;
    int32_t       i, j;
    bf_ivec3      pos;
    float         fx, fy, fz; /* extra payload (e.g. volume, pitch)          */
} bf_event;

typedef void (*bf_event_fn)(void* user, const bf_event* ev);
/* [MAIN] Register the sink. `user` retained for engine lifetime. */
BF_API bf_result bf_set_event_callback(bf_engine e, bf_event_fn fn, void* user);

/* ==========================================================================
 * 7. NETWORK (co-op) — thin control surface; transport lives in core (§H)
 * ======================================================================== */
/* [MAIN] The app advertises and finds games with Bonjour; what goes over the network is
 * in formats.md §3. All of it runs in bf_frame_begin, also with real_dt 0, so the others
 * think a game is gone that does not call it for 10 seconds. Joining saves the player's
 * own world first and leaves it alone from then on. */
/* Lets others in. When it does already, nothing changes. BF_ERR_NET when the port is taken,
 * or when this is somebody else's world. */
BF_API bf_result bf_net_host_start(bf_engine e, uint16_t port);
/* Asks to join. bf_net_status_get says how it goes. In a friend's world already this
 * changes nothing, except where to look for the host when it is lost. BF_ERR_NET while
 * others are in this player's own world. */
BF_API bf_result bf_net_client_connect(bf_engine e, const char* host, uint16_t port);
/* Says goodbye to the others. bf_engine_destroy does too. */
BF_API bf_result bf_net_stop(bf_engine e);
/* How many others are in this world now. */
BF_API uint32_t  bf_net_peer_count(bf_engine e);

typedef enum bf_net_state {
    BF_NET_OFF         = 0,
    BF_NET_HOSTING     = 1,   /* others can join, `others` of them are here       */
    BF_NET_ASKING      = 2,   /* no answer from the host yet                      */
    BF_NET_JOINED      = 3,   /* in the host's world, `arrived` of it is here     */
    BF_NET_LOST        = 4,   /* the host is silent; the engine keeps asking, and */
                              /* what the player builds meanwhile gets there later */
    /* It is over, or never began, and the game goes on alone. Stays until the next try. */
    BF_NET_HOST_LEFT   = 10,
    BF_NET_NO_ANSWER   = 11,
    BF_NET_STAYED_HOME = 12,  /* the player's own world could not be saved        */
    BF_NET_OTHER_WORLD = 13,  /* the host came back with another world            */
    BF_NET_OTHER_VERSION = 14 /* of the game: both should update                  */
} bf_net_state;

typedef struct bf_net_status {
    bf_net_state state;
    uint32_t     others;
    float        arrived;     /* 0 to 1                                           */
    bf_bool      other_version; /* as a host: somebody with another version of   */
                                /* the game tried to join in the last half minute */
} bf_net_status;
BF_API void      bf_net_status_get(bf_engine e, bf_net_status* out);
BF_API bf_result bf_player_appearance_set(bf_engine e, const bf_player_appearance* appearance);

/* Change the horizontal render/stream distance at runtime (pause-menu slider, #85).
 * `chunks` is clamped to [4, 28]. Re-streams immediately. */
BF_API void      bf_set_render_distance(bf_engine e, uint32_t chunks);

/* ==========================================================================
 * 8. WORLD SHADOW VOLUME  (world-space voxel sun shadows, ABI v19)
 * --------------------------------------------------------------------------
 * Export a compact occupancy grid (1 byte per voxel: 1 = casts sun shadow,
 * 0 = does not) for an axis-aligned region of the RESIDENT world around the
 * player. The renderer uploads this to a 3D texture and DDA-marches each
 * fragment toward the sun to decide sun occlusion. The shadow is therefore a
 * property of the WORLD, identical for every camera position and view angle.
 *
 * The grid is TOROIDAL (wrap-addressed): the buffer cell for a world voxel w is
 * at (w mod dim) on each axis, a mapping that does NOT depend on the origin. So
 * when the player walks and the valid window scrolls, only the newly-exposed edge
 * slabs change in the buffer; the rest stay put. `origin` is the world min corner
 * of the currently-valid window: a world voxel w is inside the grid iff
 * origin <= w < origin+dim on every axis; outside that the grid is "not loaded"
 * (treat as not casting). The renderer wraps the lookup modulo dim.
 * Layout is X-fastest, then Y, then Z:  cell = gx + dim_x*(gy + dim_y*gz),
 * where gx = ((w.x mod dim_x)+dim_x)%dim_x, etc. (Y does not scroll.)
 * "Casts" = opaque solid blocks AND leaves (foliage casts like today); air,
 * water, and most plants do NOT cast.
 *
 * Caller supplies a persistent buffer (reused across frames). The engine fills
 * `origin`/`dim_*`/`revision` and a small LIST of DIRTY BOXES (`dirty_count` +
 * `dirty_lo[i]`/`dirty_hi[i]`, in WORLD voxel coords) describing exactly which
 * voxels changed since the caller's last successful fill, so the app re-uploads
 * ONLY those sub-regions (handling the toroidal wrap by splitting each box at the
 * seam). A LIST (not one AABB) is used because a diagonal scroll changes two thin
 * perpendicular edge strips whose single bounding box would cover most of the
 * volume; reporting the strips separately keeps the upload proportional to the
 * movement. dirty_count == 0 means nothing changed (skip the upload). When more
 * regions change than fit (rare, e.g. a teleport), the engine reports a single
 * box covering the whole window (dirty_count == 1, full). `revision` still bumps
 * on any change so the app can detect "unchanged" cheaply. If `voxels` is NULL or
 * `voxel_cap` is too small, the engine writes the dims it WANTS and returns
 * BF_ERR_BAD_ARG (and the next fill reports the full window dirty). [MAIN] */
#define BF_SHADOW_MAX_DIRTY 4
typedef struct bf_shadow_volume {
    /* IN: caller's occupancy buffer + its capacity in bytes. */
    uint8_t* voxels;        /* caller-owned; engine fills voxel_cap bytes      */
    uint32_t voxel_cap;     /* capacity of `voxels` in bytes                   */
    /* OUT: the region the engine filled (or wants, on a too-small buffer).    */
    bf_ivec3 origin;        /* world min corner of the valid window            */
    uint32_t dim_x, dim_y, dim_z; /* grid dimensions in voxels (toroidal ring) */
    uint32_t revision;      /* bumps when the occupancy bytes change           */
    /* OUT: up to BF_SHADOW_MAX_DIRTY world-voxel AABBs of changed cells.       */
    uint32_t dirty_count;   /* 0 = nothing changed this call                   */
    uint32_t _pad;          /* keep 8-byte alignment                           */
    bf_ivec3 dirty_lo[BF_SHADOW_MAX_DIRTY];
    bf_ivec3 dirty_hi[BF_SHADOW_MAX_DIRTY];
    /* v22 (#163): engine-maintained coarse occupancy mip (1 byte per 4x4x4 fine
     * cell, same toroidal wrap). The engine updates it incrementally per stamped
     * column, so the app no longer scans millions of fine voxels per frame to
     * rebuild it. NULL coarse skips the copy (older callers keep working). */
    uint8_t* coarse;         /* caller-owned; engine fills coarse_cap bytes     */
    uint32_t coarse_cap;     /* capacity of `coarse` in bytes                   */
    uint32_t coarse_dim_x, coarse_dim_y, coarse_dim_z; /* OUT: mip dimensions   */
} bf_shadow_volume;

/* [MAIN] Fill `vol->voxels` with the resident-world occupancy grid (toroidal),
 * write back origin/dims/revision and the dirty AABB. Returns BF_ERR_BAD_ARG when
 * the buffer is too small (dims are still written so the caller can resize),
 * BF_ERR_NOT_READY pre-world, BF_OK otherwise. Cheap on movement: only the edge
 * slabs that scrolled in are rewritten, never the whole volume. */
BF_API bf_result bf_world_shadow_volume(bf_engine e, bf_shadow_volume* vol);

/* ==========================================================================
 * 9. CHESTS  (openable containers, #109, ABI v20)
 * --------------------------------------------------------------------------
 * A chest is a block (id 31) that owns a fixed-size list of item stacks. Each
 * chest's contents are keyed by its world block position, generated lazily and
 * deterministically from the world seed the first time the chest is opened, and
 * persisted to chests.dat so they survive chunk unload/reload and saves.
 *
 * The app drives this from the existing block-interaction path: send a normal
 * BF_ACT_INTERACT while looking at a chest, then poll bf_chest_open_pos to learn
 * which chest (if any) the engine opened, query its slots with bf_chest_query,
 * and move items with bf_chest_take / bf_chest_deposit. All append-only: no
 * existing struct layout changes. */
#define BF_CHEST_SLOTS 9

/* One chest's contents: a fixed BF_CHEST_SLOTS-long slot array (same bf_hud_slot
 * shape the inventory uses) plus the chest's world position. `present` is 1 when a
 * chest block exists at the queried position, 0 otherwise (slots then zeroed). */
typedef struct bf_chest_view {
    bf_ivec3    pos;                     /* chest block world position           */
    uint8_t     present;                 /* 1 = chest exists here, 0 = none       */
    uint8_t     _pad[3];
    bf_hud_slot slots[BF_CHEST_SLOTS];   /* the chest's contents (item/count/dur) */
} bf_chest_view;

/* [MAIN] Return the world position of the chest the last BF_ACT_INTERACT opened
 * via the app's right-click, writing it to `out_pos` and returning 1. Returns 0
 * (and leaves `out_pos` untouched) when no chest is open or the open chest block
 * is gone (broken/unloaded). Interacting the same open chest again toggles it
 * closed. The app shows its chest panel while this returns 1. */
BF_API uint8_t bf_chest_open_pos(bf_engine e, bf_ivec3* out_pos);

/* [MAIN] Fill `out` with the contents of the chest at world position `pos`. Rolls
 * the chest's deterministic loot on first query. Sets out->present=0 (slots
 * zeroed) when no chest block is at `pos`. Returns BF_OK, or BF_ERR_BAD_ARG on a
 * null/invalid argument, BF_ERR_NOT_READY pre-world. */
BF_API bf_result bf_chest_query(bf_engine e, bf_ivec3 pos, bf_chest_view* out);

/* [MAIN] Take the whole stack in chest slot `slot` (0..BF_CHEST_SLOTS-1) at `pos`
 * into the player inventory. Adds as much as fits; anything that does NOT fit
 * stays in the chest (items are never destroyed on a full inventory). Returns 1
 * if anything moved, 0 otherwise. */
BF_API uint8_t bf_chest_take(bf_engine e, bf_ivec3 pos, uint32_t slot);

/* [MAIN] Deposit the stack in player inventory slot `inv_slot` (0..35) into the
 * chest at `pos` (top up a matching stack, else the first empty chest slot). Adds
 * as much as fits; the remainder stays in the inventory. Returns 1 if anything
 * moved, 0 otherwise. */
BF_API uint8_t bf_chest_deposit(bf_engine e, bf_ivec3 pos, uint32_t inv_slot);

/* [MAIN] Close the chest panel (clears the open-chest state). The app also calls
 * this on ESC; interacting the same chest again toggles it closed too. */
BF_API void bf_chest_close(bf_engine e);

/* --------------------------------------------------------------------------
 * Living villages (#95, v21, append-only)
 * A walled settlement upgrades through donation tiers:
 *   tier 0 -> donate WOOD  to the Woodcutter (a wooden palisade goes up)
 *   tier 1 -> donate STONE to the Stone Mason (wall + huts become stone)
 *   tier 2 -> donate IRON  to the Blacksmith  (iron gate + lit lamps)
 *   tier 3 -> complete
 * Tier state is per-settlement PLAYER PROGRESS, persisted in villages.dat. The
 * HUD polls bf_village_query each frame to show what the nearest village wants
 * and its progress, so the app needs no engine struct-layout change.
 * ------------------------------------------------------------------------ */
typedef struct bf_village_view {
    bf_ivec3 anchor;          /* settlement anchor: x in .x, z in .z, .y = 0   */
    uint8_t  present;         /* 1 = a village is in range, 0 = none (rest 0). Not to be   */
                              /* shown while the quest is to wake one (v32): 2 = the next */
                              /* torch goes somewhere close by, 3 = it is a walk away     */
    uint8_t  tier;            /* 0 none, 1 wood, 2 stone, 3 iron (complete)    */
    uint8_t  lights;          /* nearby torches counted toward the 8-light ward */
    uint8_t  ward_active;     /* 1 once the ward has restored the settlement    */
    uint32_t wood_cells;      /* palisade wall cells built so far              */
    uint32_t wood_total;      /* palisade wall cells in a complete ring        */
    uint32_t progress;        /* units donated toward the CURRENT tier upgrade */
    uint32_t progress_needed; /* units required to finish the current tier (0  */
                              /* for the wood tier, which uses wood_cells)     */
    char     want[16];        /* what the next villager wants: "wood","stone", */
                              /* "iron", or "" when the town is complete       */
} bf_village_view;

/* [MAIN] Fill `out` with the tier/donation status of the village nearest the
 * player (within an engine-chosen radius). Sets out->present=0 (rest zeroed) when
 * no village is near. Returns BF_OK, BF_ERR_BAD_ARG on a null arg, or
 * BF_ERR_NOT_READY before the world exists. Pure read; never mutates the world. */
BF_API bf_result bf_village_query(bf_engine e, bf_village_view* out);

/* ==========================================================================
 * 10. WORLD MAP + WARP TOTEMS  (#182, ABI v23, append-only)
 * --------------------------------------------------------------------------
 * The world is a 32768^2-block torus; the map covers the WHOLE planet. The
 * engine keeps a coarse explored bitmask (one bit per 64x64-block cell, so
 * 512x512 cells = 32 KiB) plus a small fixed set of markers: the world spawn
 * ("home"), settlements the player has visited (within ~48 blocks of the
 * anchor), and warp totems the player crafted and placed (block id 55,
 * auto-named Totem 1, 2, ...; capped at 16; breaking one removes it and
 * refunds the item through the normal drop path). All of it is player
 * progress, persisted in map.dat alongside the save.
 *
 * The app opens the map (M / pause-menu button), queries this view once,
 * draws it centred on the player (nearest-image on both axes so the torus
 * wraps naturally), and on a marker tap runs its own charge-up flourish, then
 * calls bf_map_teleport. Teleport is instant engine-side: the player lands on
 * the destination surface (never inside solid; land markers never arrive in
 * open water) with velocity reset and streaming recentred so the destination
 * drops in surface-first. */
#define BF_MAP_EXPLORED_BYTES 32768u /* 512*512 cells, one bit per cell */
#define BF_MAP_MAX_MARKERS 49        /* 1 home + 32 villages + 16 totems */

typedef struct bf_map_marker {
    bf_ivec3 pos;      /* world block position (y = surface hint / totem y)   */
    uint32_t kind;     /* 0 home, 1 village, 2 totem, 3 city, 4 town, 5 fort */
    uint32_t id;       /* stable marker id for bf_map_teleport                */
    char     name[24]; /* UTF-8, NUL-terminated ("Home", "Totem 3", ...)      */
} bf_map_marker;

typedef struct bf_map_view {
    /* IN: caller's explored-bit buffer (>= BF_MAP_EXPLORED_BYTES) + capacity.
     * Bit index cz*512+cx (byte idx/8, bit idx%8) = cell (cx, cz) explored,
     * where cx = wx/64, cz = wz/64 in canonical [0, 32768) coords. NULL (or a
     * too-small cap) skips the copy; the dims below are still written. */
    uint8_t* explored;
    uint32_t explored_cap;
    uint32_t world_period;   /* OUT: torus period in blocks (32768)           */
    uint32_t cell_size;      /* OUT: explored-cell size in blocks (64)        */
    uint32_t cells_per_axis; /* OUT: cells per axis (512)                     */
    uint32_t marker_count;   /* OUT: valid entries in markers[]               */
    bf_map_marker markers[BF_MAP_MAX_MARKERS]; /* home, villages, totems      */
} bf_map_view;

/* [MAIN] Fill `out` with the explored mask + markers. Returns BF_OK,
 * BF_ERR_BAD_ARG on a null arg, BF_ERR_NOT_READY pre-world. Pure read. */
BF_API bf_result bf_map_query(bf_engine e, bf_map_view* out);

/* [MAIN] Teleport the player to marker `marker_id` (from bf_map_view). Lands
 * on the surface, resets velocity, recentres streaming. Returns 1 on success,
 * 0 for an unknown id / pre-world. */
BF_API uint8_t bf_map_teleport(bf_engine e, uint32_t marker_id);

/* #224 (v25): fill `out` with the dominant biome index of every map cell
 * (row-major, cells_per_axis^2 bytes; indices 0 plains, 1 forest, 2 mountains,
 * 3 desert, 4 snowy, 5 swamp, 6 beach). Pure seeded worldgen, no streaming.  */
BF_API bf_result bf_map_biomes(bf_engine e, uint8_t* out, uint32_t cap);

/* ---- #203 (v26): kid-friendly money + trade -------------------------------
 * Coins are a plain item. Each trade-capable villager profession (npc_id:
 * 1 Elder, 3 Herbalist, 4 Woodcutter, 5 Stone Mason, 6 Blacksmith) carries a
 * small fixed offer sheet; the player pays give_item x give_count and gets
 * get_item x get_count. Stateless: query the sheet, execute by index.        */
typedef struct bf_trade_offer {
    uint16_t give_item;   /* what the player PAYS                              */
    uint16_t give_count;
    uint16_t get_item;    /* what the player RECEIVES                          */
    uint16_t get_count;
} bf_trade_offer;

typedef struct bf_trade_view {
    uint32_t active;      /* 0 = this profession does not trade                */
    uint32_t npc_id;
    uint32_t offer_count; /* filled entries in offers[]                        */
    uint32_t _pad;
    bf_trade_offer offers[6];
} bf_trade_view;

BF_API bf_result bf_trade_offers(bf_engine e, int32_t npc_id, bf_trade_view* out);
BF_API uint8_t   bf_trade_execute(bf_engine e, int32_t npc_id, uint32_t idx);

/* ---- #238 (v27): difficulty ------------------------------------------------
 * 0 easy = no hostiles at all (night, cave and ruin bad guys are neither
 * spawned nor kept), 1 normal, 2 hard = more frequent night monsters.
 * Runtime-only: the app persists the pick per world and re-applies it after
 * bf_world_create/load. Out-of-range values clamp to normal.               */
BF_API void bf_set_difficulty(bf_engine e, int32_t difficulty);

/* ---- #368 (v33): the terminal ----------------------------------------------
 * The player types commands and the engine does them, so that every app knows the same ones.
 * They reach this world and nothing else. [MAIN]                             */

/* A line the player typed, UTF-8. What comes of it is in bf_terminal_read, at once or in one of
 * the next frames: it is done while bf_frame_begin runs, also in a paused game. */
BF_API void     bf_terminal_type(bf_engine e, const char* line);
/* The lines after number `after`, each as one digit, the text and a newline. The digit: 0 an
 * answer, 1 what the player typed, 2 something went wrong, 3 a note, 4 wipe the screen first.
 * Returns the number of the last line given, for the next call: there may be more. */
BF_API uint64_t bf_terminal_read(bf_engine e, uint64_t after, char* out, uint32_t cap);
/* Tab: `line` is what is before the cursor. Gives it back with as much of the last word as is
 * certain, then a line for each word that it could be. Returns how many those are. */
BF_API uint32_t bf_terminal_complete(bf_engine e, const char* line, char* out, uint32_t cap);

typedef struct bf_terminal_status {
    uint32_t changed;   /* numbers that are not normal in this world           */
    uint32_t offered;   /* numbers that are off since the game died with them  */
    bf_bool  calm;      /* 1: whoever paints this world has to look out that nothing flashes */
    bf_bool  busy;      /* 1: something that was typed is still going on       */
    bf_bool  guest;     /* 1: a friend's world, commands only read             */
    uint8_t  time_mode; /* the pin of BF_ACT_SET_TIME_MODE: `time night` lets go of it */
} bf_terminal_status;
BF_API void     bf_terminal_status_get(bf_engine e, bf_terminal_status* out);
/* [MAIN] #362: light around a place, for everything that Fresh Morning, Honey
 * Light and Picture Book draw there: land, people, plants, the hand. Two bytes
 * for every cell from `origin` up: light from the sky and light from lamps,
 * each 0 to 255. x runs first, then y, then z. `cap` must be at least
 * BF_LIGHT_BOX_BYTES. A pure read.                                          */
#define BF_LIGHT_BOX_XZ 64
#define BF_LIGHT_BOX_Y 32
#define BF_LIGHT_BOX_BYTES 262144u
BF_API bf_result bf_light_box(bf_engine e, bf_ivec3 origin, uint8_t* out, uint32_t cap);

/* [MAIN][DEBUG] Move the camera/player for deterministic screenshots/perf.
 * The next frame recentres streaming normally. No-op before a world is ready. */
BF_API void bf_debug_set_camera(bf_engine e, float px, float py, float pz,
                                float yaw, float pitch);

/* [MAIN][DEBUG] Current async streaming state for deterministic capture gates.
 * Returns 0 before a world exists; output pointers may be NULL. */
BF_API uint8_t bf_debug_stream_status(bf_engine e, int32_t* active_radius,
                                      int32_t* target_radius, uint32_t* backlog);

#ifdef __cplusplus
} /* extern "C" */
#endif
#endif /* BLOCKFALL_ENGINE_C_API_H */
