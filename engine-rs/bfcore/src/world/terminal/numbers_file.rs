//! Changed numbers belong to their world (#368), and a number that kills the game must not do
//! it again at the next start.
//!
//! `numbers.dat` is a part of the save: the numbers that are on, the ones that are only
//! offered, and the player's own commands. An older game does not look at it.
//!
//! `numbers.on` is there exactly while a world with changed numbers is open, and holds them.
//! It is written before a number counts, and removed when the world is closed the right way.
//! So whoever finds it when a world opens knows that the game died with these numbers on. Then
//! they are off, and the player may put them back.

use super::*;
use crate::world::persistence::ByteReader;
use crate::world::save_files::{sync_folder, write_whole};

pub(in crate::world) const NUMBERS_FILE: &str = "numbers.dat";
const MARKER: &str = "numbers.on";
const MOST_NUMBERS: u32 = 5000;

/// What is on the disk about this world's numbers.
#[derive(Default)]
pub(in crate::world) struct NumbersFile {
    /// The save has a numbers.dat, or had one, so every save has to say what is true now.
    pub(in crate::world) in_save: bool,
    /// The folder with our numbers.on.
    marker: Option<String>,
    /// It holds something that no save has yet: numbers that are offered to the player, or that
    /// all are normal again.
    only_there: bool,
    /// The last save that was begun before the numbers were changed. That one does not count.
    old_save: u64,
    /// The last change could not be written down. It made things safer, so it counts anyway.
    behind: bool,
    /// The folder says that the offered numbers are off. So if the game dies after they are put
    /// back, they are off again, even when nothing can be written now.
    offered_on_disk: bool,
}

type Numbered = Vec<(String, f64)>;

#[derive(Default)]
struct Contents {
    on: Numbered,
    offered: Numbered,
    lists: Vec<(String, String)>,
}

fn put(out: &mut Vec<u8>, numbers: &[(String, f64)]) {
    out.extend_from_slice(&(numbers.len() as u32).to_le_bytes());
    for (name, v) in numbers {
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&v.to_le_bytes());
    }
}

fn text(r: &mut ByteReader, len: usize) -> Option<String> {
    String::from_utf8(r.take(len)?.to_vec()).ok()
}

fn read_numbers(r: &mut ByteReader) -> Option<Numbered> {
    let n = r.u32().filter(|n| *n <= MOST_NUMBERS)?;
    let mut out = Vec::new();
    for _ in 0..n {
        let len = r.u8()?;
        let (name, v) = (text(r, len.into())?, r.f64()?);
        if v.is_finite() {
            out.push((name, v));
        }
    }
    Some(out)
}

/// How far and how close the host sees is up to the host's eyes and the host's computer.
fn is_for_eyes(name: &str) -> bool {
    name.starts_with("view.")
}

/// None: this is not such a file, or a piece of one.
fn read(bytes: &[u8]) -> Option<Contents> {
    let mut r = ByteReader::new(bytes);
    if !r.magic(b"BFNU") {
        return None;
    }
    let (on, offered) = (read_numbers(&mut r)?, read_numbers(&mut r)?);
    let mut lists = Vec::new();
    for _ in 0..r.u32().filter(|n| *n as usize <= MOST_LISTS)? {
        let len = r.u8()?;
        let name = text(&mut r, len.into())?;
        let len = r.u16().filter(|n| usize::from(*n) <= LONGEST_LINE * 4)?;
        lists.push((name, text(&mut r, len.into())?));
    }
    Some(Contents { on, offered, lists })
}

impl<'c> World<'c> {
    /// numbers.dat. None: there is nothing to say, and there never was.
    pub(in crate::world) fn numbers_dat(&self) -> Option<Vec<u8>> {
        let t = &self.terminal;
        if !t.file.in_save && self.numbers.all_normal() && t.offered.is_empty() && t.lists.is_empty() {
            return None;
        }
        Some(self.numbers_bytes())
    }

    fn numbers_bytes(&self) -> Vec<u8> {
        let mut out = b"BFNU".to_vec();
        put(&mut out, &self.changed_numbers());
        put(&mut out, &self.terminal.offered);
        out.extend_from_slice(&(self.terminal.lists.len() as u32).to_le_bytes());
        for (name, commands) in &self.terminal.lists {
            out.push(name.len() as u8);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&(commands.len() as u16).to_le_bytes());
            out.extend_from_slice(commands.as_bytes());
        }
        out
    }

    /// Numbers that came out of a file or over the network. Whoever wrote them, only what is in
    /// the table counts, and only as far as the table allows.
    fn take_all(&mut self, numbers: &[(String, f64)]) {
        self.numbers = Numbers::default();
        for (name, v) in numbers {
            self.set_number(name, *v);
        }
        self.after_numbers_changed();
    }

    /// A world was read from `dir`, and this was in its save. False: numbers.dat is damaged.
    pub(in crate::world) fn open_numbers(&mut self, dir: &str, saved: Option<&Vec<u8>>) -> bool {
        let marker = format!("{dir}/{MARKER}");
        let died = std::fs::read(&marker);
        let contents = saved.map(|b| read(b));
        let whole = !matches!(contents, Some(None));
        let Contents { mut on, mut offered, lists } = contents.flatten().unwrap_or_default();
        self.terminal.file.in_save = saved.is_some();
        self.terminal.lists = lists.into_iter().collect();
        if died.as_ref().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            self.terminal.offered = offered;
            self.terminal.file.offered_on_disk = true;
            self.tell_what_is_off("Since the game stopped by accident");
            self.take_all(&on);
            if self.numbers.all_normal() || self.write_down_numbers().is_ok() {
                return whole;
            }
            // Then nobody would know next time. Better without them.
            on = self.changed_numbers();
            self.take_all(&[]);
            self.terminal.offered = on;
            self.terminal.file.offered_on_disk = false;
            return whole;
        }
        // The game died, and these were on. (If even that file is broken, the ones in the save.)
        if let Some(c) = died.ok().and_then(|b| read(&b)) {
            (on, offered) = (c.on, c.offered);
        }
        self.take_all(&[]);
        for (name, v) in on {
            offered.retain(|o| o.0 != name);
            offered.push((name, v));
        }
        offered.retain(|(name, v)| self.get_number(name).is_some_and(|now| now != *v));
        self.terminal.offered = offered;
        self.terminal.file.marker = Some(dir.to_string());
        self.terminal.file.only_there = true;
        self.terminal.file.old_save = self.saves;
        self.terminal.file.offered_on_disk = true;
        let n = self.terminal.offered.len();
        if n > 0 {
            let some = if n == 1 { "1 changed number is".to_string() } else { format!("{n} changed numbers are") };
            self.toast(&format!("The game stopped by accident. {some} off now."));
            self.tell_what_is_off("Last time the game stopped by accident. To be safe,");
        }
        whole
    }

    fn tell_what_is_off(&mut self, why: &str) {
        let offered = &self.terminal.offered;
        if offered.is_empty() {
            return;
        }
        let mut names: Vec<String> = offered.iter().take(8).map(|(name, v)| format!("{name} {}", crate::numbers::show(*v))).collect();
        if offered.len() > 8 {
            names.push(format!("and {} more", offered.len() - 8));
        }
        let text = format!("{why} these are off: {}\n`putback` puts them back, if you dare.", names.join(", "));
        self.terminal.say(LineKind::Note, &text);
    }

    /// Before changed numbers count: write them where the next start will find them.
    pub(super) fn write_down_numbers(&mut self) -> Result<(), String> {
        if self.guest {
            return Ok(()); // the host's numbers are the host's
        }
        self.terminal.file.old_save = self.saves;
        self.terminal.file.behind = false;
        let normal = self.numbers.all_normal();
        if normal && !self.terminal.file.in_save {
            if !self.terminal.file.only_there {
                self.take_marker_away();
            }
            return Ok(());
        }
        let dir = self.save_dir.clone().or_else(|| self.saved_in.clone()).ok_or("this world has no folder.")?;
        let done = write_whole(&format!("{dir}/{MARKER}"), &self.numbers_bytes()).and_then(|()| sync_folder(&dir));
        done.map_err(|e| match e.kind() {
            std::io::ErrorKind::StorageFull => "the disk is full.".to_string(),
            _ => format!("{e}."),
        })?;
        self.terminal.file.marker = Some(dir);
        if normal {
            // The save still has them on. Until the next one this says that they are not.
            self.terminal.file.only_there = true;
            self.save_soon();
        }
        Ok(())
    }

    /// The same for a change that is on the safe side: back to normal, or numbers that the
    /// folder says are off. That has to work on a full disk too. Then the next start goes by
    /// what was written last, and has more numbers off than it had to.
    pub(super) fn write_down_if_possible(&mut self) {
        if self.write_down_numbers().is_err() {
            let file = &mut self.terminal.file;
            (file.behind, file.only_there) = (true, file.marker.is_some());
        }
    }

    pub(super) fn offered_are_on_disk(&self) -> bool {
        self.terminal.file.offered_on_disk
    }

    /// Before a save: what could not be written down before.
    pub(in crate::world) fn catch_up_with_numbers(&mut self) {
        if self.terminal.file.behind {
            self.write_down_if_possible();
        }
    }

    fn take_marker_away(&mut self) {
        if let Some(dir) = self.terminal.file.marker.take() {
            let _ = std::fs::remove_file(format!("{dir}/{MARKER}"));
        }
        self.terminal.file.only_there = false;
    }

    /// A save is on the disk. It has everything, also what is only offered.
    pub(in crate::world) fn numbers_are_saved(&mut self) {
        self.terminal.file.in_save |= self.numbers_dat().is_some();
        if self.terminal.file.marker.is_some() && self.last_save.0 <= self.terminal.file.old_save {
            return; // it was begun before that
        }
        self.terminal.file.only_there = false;
        if self.numbers.all_normal() {
            self.take_marker_away();
        }
    }

    /// This world is closed the way it should be: its numbers did no harm.
    pub fn close_numbers(&mut self) {
        if !self.terminal.file.only_there {
            self.take_marker_away();
        }
    }

    /// The world goes on after close_numbers.
    pub fn open_numbers_again(&mut self) {
        if !self.numbers.all_normal() && self.write_down_numbers().is_err() {
            self.terminal.file.offered_on_disk = false;
            self.terminal.offered = self.changed_numbers();
            self.take_all(&[]);
        }
    }

    // ---- playing together ---------------------------------------------------------------

    /// What a guest's game has to know. Empty when everything is normal.
    pub(crate) fn pack_numbers(&self) -> Vec<u8> {
        let mut out = Vec::new();
        let all: Numbered = self.changed_numbers().into_iter().filter(|(name, _)| !is_for_eyes(name)).collect();
        put(&mut out, &all);
        out
    }

    /// As a guest: these are the host's numbers, all of them.
    pub(crate) fn take_numbers(&mut self, bytes: &[u8]) {
        if !self.guest {
            return;
        }
        let mut r = ByteReader::new(bytes);
        if let Some(mut numbers) = read_numbers(&mut r) {
            numbers.retain(|(name, _)| !is_for_eyes(name));
            self.take_all(&numbers);
        }
    }
}
