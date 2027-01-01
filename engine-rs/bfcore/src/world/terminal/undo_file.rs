//! `undo` also works after leaving the world (#368): the last steps are a part of the save.
//!
//! `undo.dat` is written with the save that holds what they did, so the two always fit
//! together. Should it ever be older than the world, `undo` still only touches what is as the
//! command left it. An older game does not look at it. A damaged one costs the undo, and
//! nothing else.

use super::blocks::{Coloured, Undo};
use super::*;
use crate::world::persistence::ByteReader;
use crate::world::regions::RegionKey;

pub(in crate::world) const UNDO_FILE: &str = "undo.dat";
/// Chunks in all steps that are kept. The last step is, unless it alone is this big.
const MOST_KEPT: usize = 1000;

fn put_pos(out: &mut Vec<u8>, at: &[i32]) {
    at.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
}

fn put_part(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

fn put_village(out: &mut Vec<u8>, v: &VillageState) {
    out.extend_from_slice(&[v.tier, v.lights, u8::from(v.fortified)]);
    put_pos(out, &[v.wood_cells, v.progress, v.torches.len() as i32]);
    v.torches.iter().for_each(|t| put_pos(out, &[t.0, t.1]));
}

fn write(u: &Undo) -> Vec<u8> {
    let mut out = Vec::new();
    put_part(&mut out, u.what.as_bytes());
    put_pos(&mut out, &[u.chunks.len() as i32]);
    for (cc, before, after) in &u.chunks {
        out.push(u8::from(u.natural.contains(cc)));
        put_part(&mut out, &before.pack());
        put_part(&mut out, &after.pack());
    }
    put_pos(&mut out, &[u.villages.len() as i32]);
    for (at, before, after) in &u.villages {
        put_pos(&mut out, &[at.0, at.1]);
        put_village(&mut out, before);
        put_village(&mut out, after);
    }
    put_pos(&mut out, &[u.colours.len() as i32]);
    for c in &u.colours {
        put_pos(&mut out, &[c.at.x, c.at.z]);
        out.push(u8::from(c.ward));
        [c.before, c.after].iter().for_each(|v| out.extend_from_slice(&v.unwrap_or(-1.0).to_le_bytes()));
    }
    put_pos(&mut out, &[u.totems.len() as i32]);
    u.totems.iter().for_each(|t| put_pos(&mut out, &[t.pos.x, t.pos.y, t.pos.z, t.num as i32]));
    out
}

fn part<'b>(r: &mut ByteReader<'b>) -> Option<&'b [u8]> {
    let n = r.u32()? as usize;
    r.take(n)
}

fn village(r: &mut ByteReader) -> Option<VillageState> {
    let (tier, lights, fortified) = (r.u8()?, r.u8()?, r.u8()? != 0);
    let (wood_cells, progress) = (r.i32()?, r.i32()?);
    let torches = (0..r.i32()?).map(|_| Some((r.i32()?, r.i32()?))).collect::<Option<_>>()?;
    Some(VillageState { tier, lights, wood_cells, progress, fortified, torches })
}

fn read(r: &mut ByteReader) -> Option<Undo> {
    let mut u = Undo { what: String::from_utf8(part(r)?.to_vec()).ok()?, ..Undo::default() };
    for _ in 0..r.i32()? {
        let natural = r.u8()? != 0;
        let (before, after) = (PaletteChunk::unpack(part(r)?)?, PaletteChunk::unpack(part(r)?)?);
        let cc = before.coord();
        if after.coord() != cc || World::canon_chunk(cc) != cc || !(CY_MIN..=CY_MAX).contains(&cc.y) {
            return None;
        }
        if natural {
            u.natural.insert(cc);
        }
        u.chunks.push((cc, before, after));
    }
    for _ in 0..r.i32()? {
        u.villages.push(((r.i32()?, r.i32()?), village(r)?, village(r)?));
    }
    for _ in 0..r.i32()? {
        let (at, ward) = (RegionKey { x: r.i32()?, z: r.i32()? }, r.u8()? != 0);
        let mut colour = || r.f32().map(|v| (0.0..=1.0).contains(&v).then_some(v));
        u.colours.push(Coloured { at, ward, before: colour()?, after: colour()? });
    }
    for _ in 0..r.i32()? {
        u.totems.push(TotemMark { pos: IVec3 { x: r.i32()?, y: r.i32()?, z: r.i32()? }, num: r.u32()? });
    }
    Some(u)
}

impl<'c> World<'c> {
    /// undo.dat. None: what the folder has is still right.
    pub(in crate::world) fn undo_dat(&self) -> Option<Vec<u8>> {
        let t = &self.terminal;
        if !t.undos_unsaved || (t.undos.is_empty() && !t.undos_in_save) {
            return None;
        }
        let mut room = MOST_KEPT;
        let kept = t.undos.iter().rev().take_while(|u| {
            let fits = u.chunks.len() <= room;
            room = room.saturating_sub(u.chunks.len());
            fits
        });
        let steps: Vec<Vec<u8>> = kept.map(write).collect();
        let mut out = b"BFUN".to_vec();
        put_pos(&mut out, &[steps.len() as i32]);
        steps.iter().rev().for_each(|s| out.extend_from_slice(s));
        Some(out)
    }

    pub(in crate::world) fn open_undo(&mut self, bytes: &[u8]) {
        let mut r = ByteReader::new(bytes);
        let steps = r.magic(b"BFUN").then(|| (0..r.i32()?).map(|_| read(&mut r)).collect::<Option<Vec<_>>>()).flatten();
        self.terminal.undos_in_save = true;
        self.terminal.undos = steps.unwrap_or_default();
    }
}
