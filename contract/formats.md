# Blockfall — Binary & Wire Formats (FROZEN, Phase 0)

All multi-byte integers little-endian (arm64 native). Every persisted blob
starts with a 4-byte magic + `uint16 version` + `uint16 flags`; loaders reject
mismatched magic/version (`BF_ERR_CORRUPT_SAVE`). Round-trip tests
(serialize→deserialize byte-identical) are an exit-gate for Tracks B/C.

## 1. On-disk chunk  (magic `BFCK`, version 1)

Palette-compressed bit-packing (spec §4.3). Air / single-block chunks are
~free.

```
struct ChunkBlobHeader {
  char     magic[4];      // 'B','F','C','K'
  uint16   version;       // 1
  uint16   flags;         // bit0 uniform (single block, no block data follows)
  int32    cx, cy, cz;    // chunk coord
  uint32   revision;      // edit counter (matches IChunk::revision())
  uint16   palette_count; // N distinct block ids in this chunk
  uint8    bits_per_index;// ceil(log2(palette_count)), 0 if uniform
  uint8    _pad;
}
// then: BlockId palette[palette_count]          (uint16 each)
// then: if !uniform: packed indices, kChunkVol * bits_per_index bits,
//       row-major y,z,x, padded to 8 bytes
// then: uint32 crc32  (over everything above)
```
Uniform chunk = header + palette[0] + crc only (≈14 bytes).

## 2. Region / save file  (magic `BFRG`, version 1)

One region = 8×8×(full Y column) of chunks (spec: `kRegionChunks=8`). A save
directory holds region files + one `player.dat` + `world.meta`.

`world.meta` (magic `BFWM`): seed, ABI version, game mode, day/time,
total play-time, and the **per-region restoration progress** table
(`region_coord → saturation 0..1`) so Dim/colour state persists.
The current legacy-compatible writer appends the clock as an optional tagged
trailer: `BFTM` followed by a little-endian `f64 world_clock`. Readers accept
older files with no trailer and use the fresh-world phase-zero fallback.
A world that began grey (#364) has one more: `BFGV`, then `int32 x, z` of the village it began
in, or twice `INT32_MIN` for a world that began in colour. A file without it is from an older
game: then a home at the edge of that village, or a quest that only such a world has, tells how
it began. An older game ignores this part. It then shows the land around home in colour, and once
it has saved the world stays that way.

`player.dat` (magic `BFPL`): position, look, **inventory (all 36 slots)**,
selected hotbar slot, **game mode**, **health/hunger**, and **active +
completed quest state**. This satisfies the spec's "persists world edits,
player inventory, position, mode, health, quest + region-restoration progress."

`villages.dat` (magic `BFV3`): `uint32 n`, then per village `int32 x, z, uint8 tier, lights,
int32 wood, progress, uint8 fortified`. After those a trailer (#364) says where the torches are
that brought back colour: `BFTO`, `uint32 n`, then per village that has any `int32 x, z, uint8
count` and per torch `int8 dx, dz` from there. An older game stops reading before it.

`player.dat` holds the active quest as its place in the list of all quests by id, so a new
quest gets an id above all others. The ones that only a world that began grey has are 201 and
202; it does not have quest 2. Its last part (#364) is what waits until there is room in the
backpack: `BFOW`, `uint32 n`, then per stack `uint16 item, count, durability`.

On the way from the first village to the next one stand small things to wake, all of drained
stone and dirt. While they sleep they are in no file: they follow from the seed, like the filled
cave openings there and in both villages. One that was woken is an entry in `villages.dat` at the
place of its torch, with one light and one torch, and its blocks are changed like by a player.

`numbers.dat` (magic `BFNU`, #368) is there once a player has changed a number of the game in the
terminal, or made a command of their own: `uint32 n` and n numbers that are on, `uint32 n` and n
that are only offered, because the game died while they were on, then `uint32 n` commands, each
`uint8 length, name, uint16 length, text`. A number is `uint8 length, name, float64`. A name that
the table (`numbers.rs`) does not have, or a value that is not a number, is left out, and any
other is fitted into the range of the table. An older game ignores this file, plays with normal
numbers and leaves it as it is. Creatures are in no save, however many somebody calls.

`numbers.on` has the same format and is not a part of the save: it is in the folder exactly while
a world with changed numbers is open. It is written before a number counts and removed when the
world is closed, or let go in the background. A game that finds it when it opens a world died with
those numbers on. It leaves them off, says so, and offers to put them back. It goes away with the
first save after that, which has them in `numbers.dat` as offered. When all numbers are reset and
`numbers.dat` still has the old ones, `numbers.on` stays until the next save and has none in it:
where both exist, `numbers.on` counts.

`undo.dat` (magic `BFUN`, #368) has the last steps that `undo` in the terminal can take back, so
that it also works after leaving the world: the `uint64` seed of the world, as a file from another
one is refused, `int32 n`, then per step a name, and what is different before and after it. That is n chunks (`uint8` 1 if only the land made it, then both as they are
sent to a guest, each after its `uint32` length), n villages, n regions with their colour and n
totems. It is written with the save that holds what the step did, and only when the steps have
changed, for at most 1000 chunks in all. `undo` only touches what is still as the command left
it, so an older file does no harm. A damaged one costs the undo and nothing else. An older game
ignores it.

`save.journal` (magic `BFSJ`) only exists while a save is being written, or after one
was cut short: `uint32` file count, then per file `uint32` name length, name, `uint32`
length, bytes. It holds complete new versions of the files a save replaces. A loader
that finds it uses those versions in place of the files of the same name; the next save
puts them there first (#358).

A damaged file does not keep a world shut. What comes before the damage counts, a damaged
chunk is made again from the seed, and only a `world.meta` without a seed stops a load. The
next save keeps what was in each damaged file beside it, as `<name>.damaged-1`, `-2` and so
on, and never over an earlier copy. No loader reads those names (#358).

Region file body: directory of present chunk coords → file offsets, then the
chunk blobs (§1). Only edited/generated-then-touched chunks are stored; pure
procedural chunks regenerate from seed (saves space, verified by determinism
hash, Track C).

## 3. Wire protocol  (UDP, magic per-datagram `BFNW`, version 5)

The host owns the world (`session.rs`), over custom reliability on UDP (`net.rs`), on the
home network only. Bonjour discovery (`_blockfall._udp`). Three channels (`NetChannel`):

| Channel | Reliability | Carries |
|---|---|---|
| 0 ReliableOrdered | ack+resend, in-order | everything but the two below |
| 1 ReliableUnordered | ack+resend | nothing yet |
| 2 Unreliable | newest-wins, seq-gated | where the players are (20 Hz) |

Datagram header, 42 bytes, little-endian like everything here:
```
char magic[4]='BFNW'; uint16 version; uint8 channel; uint8 flags;
uint32 seq; uint32 ack; uint128 ack_bits; // every packet up to ack, and bit k: ack+k+1
uint32 from; uint32 to;                   // the two ends of this link, 0 = not known yet
uint16 payload_len;                       // then payload
```
Flags: 1 only the acks count, 2 the message goes on in the next packet, 4 "I have no link
with you", 128 "I speak this version".

The first 8 bytes are the same in every version. A datagram of another version is answered
with a bare header with flag 128 and does nothing else, so both players can be told to
update. **Raise the version when anything here changes, and when the world generator does**:
each side makes the untouched land itself.

Bonjour's TXT record holds `id`, a random number for this copy of the game while it runs, so
nobody joins themselves. Version 1 (Blockfall 0.1.0) has no such record, which is how it is
told apart. Version 3 has where the colour is (#364): one byte more in Welcome, and more in
Places. Version 4 has the host's changed numbers (#368). It says nothing itself when versions differ, so only the newer side tells its
player.

At most 128 reliable packets of at most 1200 bytes are on their way per link. A message is
at most 64 KiB.

| Message (`uint16 type` first) | From | Then |
|---|---|---|
| 1 Hello | guest | `uint64 who`, a random number until the guest leaves, `uint64 visit` to get back into or 0, `float x,z` there, `uint32` the last deed with an answer |
| 2 Welcome | host | `uint64 seed, uint8 mode, uint32 chunks` that will follow, `uint64 visit`, a random number, `uint32` the last deed of this guest that is done, `uint8` 1 if the world began grey: then the guest finds its first village from the seed |
| 3 BlockEdit | host | `int32 x,y,z, uint16 block` that is there now. The first time a chunk changes, and when more than 16 of its blocks do at once, the whole chunk is sent instead |
| 6 PlayerState | both | `uint16 who, float x,y,z,yaw, uint8 looks[10], uint8 moving, action, float progress, uint8 armor[2]` |
| 7 Chunk | host | `int32 cx,cy,cz`, then runs of `uint16 block, uint8 length-1`: x fastest, then z, then y |
| 8 Got | guest | `uint32` bytes of chunk messages taken in; the host stays within 64 KiB of it. `uint32` the last deed with an answer |
| 9 Places | host | `uint32 n`, n times `int32 x,z,wood,progress, uint8 tier,lights,fortified, uint8 count` and as many torches `int8 dx,dz`, then `uint32 m`, m found places `int32 x,z`, then the regions that have their colour, `uint8 x,z` each |
| 10 Chests | host | for each: `int32 x,y,z, uint8 touched`, 9 stacks; not touched means as the seed fills it |
| 11 Deed | guest | `uint32 number, int32 x,y,z` where they stood, `uint8 what, int32 x,y,z` where, and what goes with it, see below |
| 12 Answer | host | `uint32 number, uint8, uint16 block`: 2 and what the deed made of it, 1 and what is there instead, or `0, 0`; `uint8 n`, n stacks for the backpack; the rest is UTF-8 text for the screen |
| 13 Bye | both | said three times on channel 2 when a player leaves |
| 14 Left | host | `uint16 who` of the other guests has left |
| 15 Numbers | host | `uint32 n`, then every number of the host's world that is not normal, as in `numbers.dat`. All others are normal, and `view.` ones are the host's own business. After each Welcome, and at most once a second when one was changed |

A stack is `uint16 item, count, durability`.

**Deeds.** What a guest's player does has happened in their own game, and is a request to the
host's. They are numbered from 1 and sent in order, with at most 64 without an answer.

| what | | goes with it | the answer |
|---|---|---|---|
| 0 | changes a block | `uint16` what they saw there, `uint16` what it is now | the block that is there now |
| 1 | takes from a chest | `uint8 slot`, a stack | what they get |
| 2 | puts into a chest | a stack, out of their backpack already | what does not fit |
| 3 | breaks a chest, block and all | | everything in it, and air. Or the block that stays |
| 4 | gives to a villager | `uint8 trade`, a stack, out of their backpack already | what is not needed, and what the villager says |
| 5 | finds the village there | | |

The host counts the torches in a village and brings back colour there, also around a guest's
glow block or beacon. It tells everyone with Places, which holds all of it, so whoever comes
later sees the same. How it spreads is not sent: each game shows that when it hears of a new
torch.

The host does each number once. A block is only changed if what they saw is still there, or
only something that grew; within 160 blocks of where they stood; not a chest with things in
it; and guests together may change 500 chunks that nobody changed before, and 5 more per
second. Whoever paid for a block that is not there has it back. Of each guest one gift is
done per frame, and what comes after it waits. For others it opens at
most 10,000 chests. What the land and the villages do by themselves (trees grow back,
creatures leave prints and steal lights, villages grow) happens in the host's game alone.

Commands in the terminal (#368) are done in the game they are typed in. A guest can only use the
ones that look, so nothing about them is sent but Numbers, and the blocks a host changes go to the
others like any others. A guest fits every number into the range of its own table, and ignores
names it does not know.

Whoever is not heard for 10 seconds has left too. A guest who loses the host that way, or is
told with flag 4 that the host does not know them, asks every 2 seconds, on a new link unless the host answers on this one. The
host keeps every answer until the guest has told that it arrived, so after the next welcome
it sends those again, and the guest sends the deeds the host has not done. A host whose game
was started again remembers nothing (another `visit`): then all deeds without an answer are
sent again.

A link only counts once each side has seen the other use its end (`to`), so nobody can claim
to be somewhere else. A guest who is heard, and still has no welcome, says so every 0.2
seconds, in case that got lost. The host keeps at most 64 links, gives each 5 seconds to come in, and
lets in 8.

Nothing that arrives is trusted: a message that is cut short or out of range does nothing.

## 4. Render vertex layout  (FROZEN — Tracks D mesher ↔ E renderer)

Greedy-meshed quads. Mesher writes this exact layout into the
`storageModeShared` buffer from `bf_gpu_allocator.alloc`; the renderer's
vertex descriptor must match byte-for-byte.

```
struct BFVertex {            // 16 bytes, tightly packed
  uint32 pos_packed;   // x:6 y:6 z:6 (0..16 incl. seam), within-chunk
  uint32 normal_uv;    // normal:3, ao:2, u:8, v:8 (atlas tile coords)
  uint16 material_id;  // -> atlas slot
  uint8  sky_light;    // 0..15
  uint8  block_light;  // 0..15 (packed colour resolved in shader)
  uint32 _reserved;    // future (e.g. animated-block phase)
}
```
Indices: `uint32`, two triangles per quad. `material_id` indexes the texture
atlas table loaded from `/content`. The Dim post-effect uses
`bf_draw_item.dim_saturation` + per-region state — it is a screen-space pass,
not per-vertex, so grey regions cost no extra geometry (and use the simplified
LOD mesh, `simplified=true`).
