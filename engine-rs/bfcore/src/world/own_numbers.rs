//! What single kinds of creatures and blocks have for themselves (#368): `slime.speed`,
//! `stone.gives`. The content files say what is normal, and numbers.rs holds what was changed.

use super::*;
use crate::numbers::{self, OwnNumber, OF_BLOCKS, OF_CREATURES};

/// A number that belongs to one kind of thing.
pub(super) struct Found {
    pub(super) number: &'static OwnNumber,
    pub(super) id: u16,
    pub(super) normal: f64,
}

impl<'c> World<'c> {
    /// Every kind of creature by name, and what a monster of that kind does to a player.
    fn creature_kinds(&self) -> &'c [CreatureDefX] {
        self.extra.map(|x| x.creatures()).unwrap_or_default()
    }

    fn normal_own(&self, own: Own, d: &CreatureDefX) -> f64 {
        match own {
            Own::Speed => f64::from(d.move_speed),
            Own::Health => f64::from(d.max_health),
            Own::Damage => Self::normal_damage(&d.name),
            _ => 1.0,
        }
    }

    fn normal_damage(name: &str) -> f64 {
        match name {
            "dim_ramlord" => 8.0,
            "crooked_herald" => 5.0,
            "hollow" => 1.0,
            _ => 2.5,
        }
    }

    /// `slime.speed` or `stone.gives`, if there is such a thing.
    pub(super) fn own_number(&self, name: &str) -> Option<Found> {
        let (kind, ending) = name.rsplit_once('.')?;
        if let Some(number) = OF_CREATURES.iter().find(|n| n.ending == ending) {
            if let Some(d) = self.creature_kinds().iter().find(|d| d.name == kind) {
                return Some(Found { number, id: d.id, normal: self.normal_own(number.own, d) });
            }
        }
        let number = OF_BLOCKS.iter().find(|n| n.ending == ending)?;
        let block = self.content?.block_by_name(kind)?;
        Some(Found { number, id: block.id, normal: self.normal_of_block(number.own, block.id) })
    }

    fn normal_of_block(&self, own: Own, id: BlockId) -> f64 {
        match own {
            Own::Hard => self.content.and_then(|c| c.block_by_id(id)).map_or(6.0, |d| f64::from(d.hardness)),
            Own::Gives => f64::from(self.normally_gives(id)),
            _ => 1.0,
        }
    }

    /// The names of all of them, creatures first.
    pub(super) fn own_names(&self) -> Vec<String> {
        let of = |kind: &str, numbers: &'static [OwnNumber]| -> Vec<String> {
            numbers.iter().map(|n| format!("{kind}.{}", n.ending)).collect()
        };
        let creatures = self.creature_kinds().iter().flat_map(|d| of(&d.name, OF_CREATURES));
        let blocks = self.block_names().into_iter().flat_map(|b| of(&b, OF_BLOCKS));
        creatures.chain(blocks).collect()
    }

    /// Everything but air, in the order of the ids.
    pub(super) fn block_names(&self) -> Vec<String> {
        let Some(c) = self.content else { return Vec::new() };
        (1..1000).filter_map(|id| c.block_by_id(id)).map(|d| d.name.clone()).collect()
    }

    /// The name of a changed number that is not in the table.
    pub(super) fn own_name(&self, own: Own, id: u16) -> Option<String> {
        if let Some(n) = OF_CREATURES.iter().find(|n| n.own == own) {
            let d = self.creature_kinds().iter().find(|d| d.id == id)?;
            return Some(format!("{}.{}", d.name, n.ending));
        }
        let n = OF_BLOCKS.iter().find(|n| n.own == own)?;
        Some(format!("{}.{}", self.content?.block_by_id(id)?.name, n.ending))
    }

    // ---- changing them ---------------------------------------------------------

    /// Change any number by its name. None: there is no such number. Otherwise what it is now,
    /// which is as close to `v` as it can be. `v` has to be a number.
    pub fn set_number(&mut self, name: &str, v: f64) -> Option<f64> {
        if !v.is_finite() {
            return None;
        }
        if let Some(number) = numbers::number(name) {
            self.numbers.set(number, v);
            if name == "view.far" {
                self.after_numbers_changed();
            }
            return Some(number.get(&self.numbers));
        }
        let found = self.own_number(name)?;
        let n = found.number;
        // The game counts in f32, and 1.4 is only what it was if it is the same 1.4.
        let v = f64::from(numbers::fit(v, n.least, n.most, n.whole) as f32);
        let there = |item: f64| item == 0.0 || self.content.is_some_and(|c| c.item_by_id(item as ItemId).is_some());
        if n.own == Own::Gives && !there(v) {
            return None;
        }
        let before = self.numbers.own(n.own, found.id).unwrap_or(found.normal);
        self.numbers.set_own(n.own, found.id, (v != found.normal).then_some(v));
        if n.own == Own::Speed && v != before {
            self.new_speed_for_all(found.id, before as f32, v as f32);
        }
        Some(v)
    }

    /// What the game keeps ready because of its numbers is made again.
    pub(super) fn after_numbers_changed(&mut self) {
        let before = self.stream_r;
        self.set_render_distance(self.view_setting);
        if self.stream_r != before {
            self.recompute_stream_set();
        }
    }

    pub fn get_number(&self, name: &str) -> Option<f64> {
        if let Some(number) = numbers::number(name) {
            return Some(number.get(&self.numbers));
        }
        let found = self.own_number(name)?;
        Some(self.numbers.own(found.number.own, found.id).unwrap_or(found.normal))
    }

    pub fn normal_number(&self, name: &str) -> Option<f64> {
        numbers::number(name).map(|n| n.normal).or_else(|| self.own_number(name).map(|f| f.normal))
    }

    pub fn all_number_names(&self) -> Vec<String> {
        let mut all: Vec<String> = numbers::TABLE.iter().map(|n| n.name.to_string()).collect();
        all.extend(self.own_names());
        all
    }

    // ---- creatures -------------------------------------------------------------

    pub(super) fn add_creature(&mut self, c: Creature) {
        self.creatures.push(c);
        self.adapt(self.creatures.len() - 1);
    }

    /// A new creature gets the numbers of its kind.
    pub(super) fn adapt(&mut self, index: usize) {
        if self.numbers.creature_size == 1.0 && self.numbers.no_own() {
            return;
        }
        let c = &self.creatures[index];
        let Some(d) = self.creature_kinds().iter().find(|d| d.name == c.name) else {
            self.creatures[index].scale *= self.numbers.creature_size;
            return;
        };
        let own = |own| self.numbers.own(own, d.id);
        let size = own(Own::Size).unwrap_or(1.0) as f32 * self.numbers.creature_size;
        let health = own(Own::Health).map(|v| v as i32);
        // Some are slower than their kind, bosses for example. They stay that much slower.
        let speed = own(Own::Speed).map(|v| Self::in_place_of(c.speed, d.move_speed, v as f32));
        let c = &mut self.creatures[index];
        c.scale *= size;
        c.hp = health.unwrap_or(c.hp);
        c.speed = speed.unwrap_or(c.speed);
    }

    fn in_place_of(now: f32, old: f32, new: f32) -> f32 {
        if old > 0.0 {
            now / old * new
        } else {
            new
        }
    }

    /// The speed of a kind was changed: those that are here already are part of that kind.
    pub(super) fn new_speed_for_all(&mut self, id: u16, old: f32, new: f32) {
        let Some(d) = self.creature_kinds().iter().find(|d| d.id == id) else { return };
        for c in self.creatures.iter_mut().filter(|c| c.name == d.name) {
            c.speed = Self::in_place_of(c.speed, old, new);
        }
    }

    pub(super) fn own_damage(&self, name: &str, normal: f32) -> f32 {
        if self.numbers.no_own() {
            return normal;
        }
        let kind = self.creature_kinds().iter().find(|d| d.name == name);
        kind.and_then(|d| self.numbers.own(Own::Damage, d.id)).map_or(normal, |v| v as f32)
    }

    /// Which of these comes? None: nobody wants to.
    pub(super) fn pick_kind(&mut self, pool: &[CreatureDefX]) -> Option<usize> {
        let dice = self.rand01();
        if self.numbers.no_own() {
            return Some((dice * pool.len() as f32) as usize % pool.len());
        }
        let often: Vec<f64> = pool.iter().map(|d| self.numbers.own(Own::Often, d.id).unwrap_or(1.0)).collect();
        let mut at = f64::from(dice) * often.iter().sum::<f64>();
        let last = often.iter().rposition(|&o| o > 0.0)?;
        for (i, o) in often.iter().enumerate() {
            if at < *o {
                return Some(i);
            }
            at -= o;
        }
        Some(last)
    }

    // ---- blocks ----------------------------------------------------------------

    /// What breaking this block gives, by the content files.
    pub(super) fn normally_gives(&self, b: BlockId) -> ItemId {
        match b {
            50 => return self.item_id_by_name("oak_door"),
            51 => return self.item_id_by_name("oak_log"),
            _ => {}
        }
        let drop = self.content.and_then(|c| c.block_by_id(b)).map_or(0, |d| d.drop_item);
        if drop == 0 {
            self.item_that_places(b)
        } else {
            drop
        }
    }

    /// And in this world.
    pub(super) fn gives(&self, b: BlockId, normally: ItemId) -> ItemId {
        self.numbers.own(Own::Gives, b).map_or(normally, |item| item as ItemId)
    }

    /// How many of that.
    pub(super) fn drops(&self, b: BlockId) -> u16 {
        let own = self.numbers.own(Own::Drops, b).unwrap_or(1.0);
        (own * f64::from(self.numbers.drops)).min(1000.0) as u16
    }

    pub(super) fn show_own(&self, number: &OwnNumber, v: f64) -> String {
        if number.own != Own::Gives {
            return numbers::show(v);
        }
        let name = self.item_name(v as ItemId);
        if name.is_empty() { "nothing".into() } else { name }
    }
}
