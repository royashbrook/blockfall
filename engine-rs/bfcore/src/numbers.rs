//! Every number of how the game works, in one table (#368).
//!
//! The game reads its numbers from `Numbers`, and the terminal lists, shows and changes the
//! same ones. Both come from the one list at the bottom of this file, so a number cannot be in
//! the one and missing in the other. What each kind of creature and block has for itself
//! (speed, health, what it drops) comes from the content files; `own` holds only what was
//! changed about that.
//!
//! A new number: add a line to the list, use the field, and say in world/numbers_tests.rs how to see
//! that it does something. That test fails until it is there.

use std::collections::BTreeMap;

/// One line of the table.
pub struct Number {
    pub name: &'static str,
    pub group: &'static str,
    pub what: &'static str,
    pub unit: &'static str,
    pub normal: f64,
    /// Nothing below or above this makes sense, or it could only hurt.
    pub least: f64,
    pub most: f64,
    pub whole: bool,
    get: fn(&Numbers) -> f64,
    set: fn(&mut Numbers, f64),
}

/// What the fields of `Numbers` can be. The table speaks f64, which holds all of them exactly.
trait Field: Copy {
    const WHOLE: bool;
    fn from_f64(v: f64) -> Self;
    fn to_f64(self) -> f64;
}
impl Field for f64 {
    const WHOLE: bool = false;
    fn from_f64(v: f64) -> f64 {
        v
    }
    fn to_f64(self) -> f64 {
        self
    }
}
impl Field for f32 {
    const WHOLE: bool = false;
    fn from_f64(v: f64) -> f32 {
        v as f32
    }
    fn to_f64(self) -> f64 {
        f64::from(self)
    }
}
impl Field for i32 {
    const WHOLE: bool = true;
    fn from_f64(v: f64) -> i32 {
        v.round() as i32
    }
    fn to_f64(self) -> f64 {
        f64::from(self)
    }
}

/// What a kind of creature or block has for itself.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Own {
    Speed,
    Health,
    Damage,
    Size,
    Often,
    Hard,
    Drops,
    Gives,
}

/// The same for every kind: the end of the name, what it does, the unit, least and most.
pub struct OwnNumber {
    pub own: Own,
    pub ending: &'static str,
    pub what: &'static str,
    pub unit: &'static str,
    pub least: f64,
    pub most: f64,
    pub whole: bool,
}

const fn own(own: Own, ending: &'static str, what: &'static str, unit: &'static str, range: (f64, f64), whole: bool) -> OwnNumber {
    OwnNumber { own, ending, what, unit, least: range.0, most: range.1, whole }
}

pub static OF_CREATURES: &[OwnNumber] = &[
    own(Own::Speed, "speed", "how fast it is", "blocks a second", (0.0, 1e6), false),
    own(Own::Health, "health", "how much it can take (new ones)", "health", (1.0, 1e9), true),
    own(Own::Damage, "damage", "how much it hurts when it hits you", "health", (0.0, 1e9), false),
    own(Own::Size, "size", "how big it is (new ones)", "times", (0.05, 100.0), false),
    own(Own::Often, "often", "how often it is the one that comes", "times", (0.0, 1000.0), false),
];

pub static OF_BLOCKS: &[OwnNumber] = &[
    own(Own::Hard, "hard", "how hard it is to break", "", (0.0, 1e9), false),
    own(Own::Gives, "gives", "what you get for breaking it", "item", (0.0, 65535.0), true),
    own(Own::Drops, "drops", "how many of that", "items", (0.0, 1000.0), true),
];

impl Number {
    pub fn get(&self, n: &Numbers) -> f64 {
        (self.get)(n)
    }
    pub fn is_normal(&self, n: &Numbers) -> bool {
        self.get(n) == self.normal
    }
    /// The number that will really be there when somebody asks for `v`.
    pub fn fit(&self, v: f64) -> f64 {
        fit(v, self.least, self.most, self.whole)
    }
}

/// Into the range, and a whole number if it has to be one. What is not a number at all must
/// not get this far.
pub fn fit(v: f64, least: f64, most: f64, whole: bool) -> f64 {
    let v = v.clamp(least, most);
    if whole {
        v.round()
    } else {
        v
    }
}

/// As a player would write it: 28, 0.15, 1000000000.
pub fn show(v: f64) -> String {
    // The numbers of the game are f32, and 0.15 is not 0.15000000596046448 to anyone.
    if f64::from(v as f32) == v {
        format!("{}", v as f32)
    } else {
        format!("{v}")
    }
}

pub fn number(name: &str) -> Option<&'static Number> {
    TABLE.iter().find(|n| n.name == name)
}

impl Numbers {
    pub fn set(&mut self, number: &Number, v: f64) {
        (number.set)(self, number.fit(v));
    }

    /// Everything as it always was?
    pub fn all_normal(&self) -> bool {
        self.own.is_empty() && TABLE.iter().all(|n| n.is_normal(self))
    }

    pub fn how_many_changed(&self) -> usize {
        self.own.len() + TABLE.iter().filter(|n| !n.is_normal(self)).count()
    }

    /// What this kind of thing has for itself, or None if nobody changed that.
    pub fn own(&self, own: Own, id: u16) -> Option<f64> {
        if self.own.is_empty() {
            return None; // nearly always
        }
        self.own.get(&(own, id)).copied()
    }

    pub fn no_own(&self) -> bool {
        self.own.is_empty()
    }

    pub fn set_own(&mut self, own: Own, id: u16, v: Option<f64>) {
        match v {
            Some(v) => drop(self.own.insert((own, id), v)),
            None => drop(self.own.remove(&(own, id))),
        }
    }

    pub fn all_own(&self) -> impl Iterator<Item = (Own, u16, f64)> + '_ {
        self.own.iter().map(|(&(own, id), &v)| (own, id, v))
    }
}

macro_rules! numbers {
    ($($group:literal { $($field:ident: $t:ty = $normal:expr, $name:literal, $what:literal, $unit:literal, $least:expr, $most:expr;)* })*) => {
        /// The numbers of one world. See the top of this file.
        #[derive(Clone, Debug, PartialEq)]
        pub struct Numbers {
            $($(#[doc = $what] pub $field: $t,)*)*
            own: BTreeMap<(Own, u16), f64>,
        }

        impl Default for Numbers {
            fn default() -> Numbers {
                Numbers { $($($field: $normal,)*)* own: BTreeMap::new() }
            }
        }

        pub static TABLE: &[Number] = &[$($(Number {
            name: $name,
            group: $group,
            what: $what,
            unit: $unit,
            normal: { const NORMAL: $t = $normal; NORMAL as f64 },
            least: $least,
            most: $most,
            whole: <$t as Field>::WHOLE,
            get: |n| n.$field.to_f64(),
            set: |n, v| n.$field = <$t as Field>::from_f64(v),
        },)*)*];
    };
}

// field: type = normal, "name", "what it does", "unit", least, most;
numbers! {
    "time" {
        sun_speed: f64 = 1.0, "time.speed", "how fast the sun goes, below 0 is backwards", "times", -1e12, 1e12;
        game_speed: f64 = 1.0, "game.speed", "how fast everything happens, you too", "times", 0.0, 1e12;
        sun_waits: i32 = 1, "sun.waits", "1: no night until your first village is awake", "0 or 1", 0.0, 1.0;
    }
    "weather" {
        weather_now: i32 = 0, "weather.now", "0 by itself, 1 clear, 2 clouds, 3 rain, 4 storm clouds", "0 to 4", 0.0, 4.0;
        weather_speed: f64 = 1.0, "weather.speed", "how fast the weather changes", "times", 0.0, 1e12;
        clouds: f64 = 0.5, "weather.clouds", "how cloudy it is most of the time", "0 to 1", -1.0, 2.0;
        rain_gate: f64 = 0.15, "weather.dry", "how rarely it rains, -1 often and 1 never", "-1 to 1", -1.0, 1.0;
    }
    "moving" {
        walk_speed: f32 = 5.0, "walk.speed", "how fast you walk", "blocks a second", 0.0, 1e9;
        run_speed: f32 = 8.5, "run.speed", "how fast you run", "blocks a second", 0.0, 1e9;
        fly_speed: f32 = 8.0, "fly.speed", "how fast you fly in Creative", "blocks a second", 0.0, 1e9;
        fly_fast: f32 = 42.5, "fly.fast", "how fast you fly while you hold run", "blocks a second", 0.0, 1e9;
        fly_hyper: f32 = 100.0, "fly.hyper", "how much faster hyperspeed is", "times", 0.0, 1e6;
        flying: i32 = 0, "fly", "1: you fly, right through walls", "0 or 1", 0.0, 1.0;
        gravity: f32 = 28.0, "gravity", "how hard the ground pulls you, below 0 you fall up", "blocks a second, every second", -1e9, 1e9;
        jump: f32 = 8.4, "jump", "how hard you jump", "blocks a second", 0.0, 1e9;
        fall_most: f32 = 64.0, "fall.most", "the fastest you can fall", "blocks a second", 0.0, 1e9;
        swim_up: f32 = 5.2, "swim.up", "how fast you swim up", "blocks a second", 0.0, 1e9;
        swim_down: f32 = 4.6, "swim.down", "how fast you dive", "blocks a second", 0.0, 1e9;
        sink: f32 = 6.0, "swim.sink", "how hard water pulls you down", "blocks a second, every second", -1e9, 1e9;
        sink_most: f32 = 2.0, "swim.sink.most", "the fastest you sink", "blocks a second", 0.0, 1e9;
        reach: i32 = 128, "reach", "how far away you can dig and build", "blocks", 0.0, 1000.0;
        zoom: f32 = 1.0, "view.zoom", "like a telescope, 5 is five times closer", "times", 0.45, 1000.0;
        bob: f32 = 1.0, "view.bob", "how much the view bobs when you walk", "times", 0.0, 50.0;
        view_far: i32 = 0, "view.far", "how much land you see, 0 is what your settings say", "0, or 4 to 40", 0.0, 40.0;
    }
    "health" {
        health_most: f32 = 20.0, "health.most", "how much health you can have", "health", 1.0, 1e9;
        health_back: f32 = 1.2, "health.back", "how fast you get well", "health a second", 0.0, 1e9;
        health_wait: f32 = 5.0, "health.wait", "how long after a hit that starts", "seconds", 0.0, 1e9;
        hurt: f32 = 1.0, "hurt", "how much everything hurts, 0 is nothing", "times", 0.0, 1e9;
        hurt_pause: f32 = 0.6, "hurt.pause", "after a hit nothing hurts for so long", "seconds", 0.0, 1e9;
        breath: f32 = 16.0, "breath", "how long you can hold your breath", "seconds", 0.01, 1e9;
        breath_back: f32 = 0.7, "breath.back", "how fast you catch it again", "breaths a second", 0.0, 1e9;
        drown: f32 = 2.0, "drown", "how much it hurts when it runs out", "health a second", 0.0, 1e9;
        armor: f32 = 0.08, "armor", "how much of a hit each armor point keeps off", "0 to 1", 0.0, 1.0;
    }
    "digging" {
        dig_time: f32 = 0.15, "dig.time", "the least time it takes to break a block", "seconds", 0.0, 1e9;
        dig_hard: f32 = 0.05, "dig.hard", "how much longer hard blocks take", "seconds", 0.0, 1e9;
        dig_tool: f32 = 0.35, "dig.tool", "how much of that is left with a good tool", "times", 0.0, 1e9;
        dig_wrong: f32 = 4.0, "dig.wrong", "how much longer it takes with a bad one", "times", 0.0, 1e9;
        tool_wear: i32 = 1, "tool.wear", "how much a tool wears down each time, 0 is never", "uses", 0.0, 65535.0;
        drops: i32 = 1, "drops", "how many things every block gives", "times", 0.0, 1000.0;
        magnet: f32 = 2.5, "magnet", "from how far dropped things fly to you", "blocks", 0.0, 1e6;
        magnet_pull: f32 = 34.0, "magnet.pull", "how fast they do", "blocks a second, every second", 0.0, 1e6;
        pieces: i32 = 6, "pieces", "how many pieces a block breaks into, and a few more", "pieces", 1.0, 10000.0;
        pieces_most: i32 = 256, "pieces.most", "how many pieces can lie around", "pieces", 1.0, 10000.0;
        bounce: f32 = 0.35, "bounce", "how much the pieces bounce, 1 is for ever", "0 to 1", 0.0, 2.0;
        gravity_blocks: f32 = 26.0, "gravity.blocks", "how hard falling blocks and pieces fall", "blocks a second, every second", -1e6, 1e6;
        falling_most: i32 = 200, "falling.most", "how many blocks can fall at once", "blocks", 0.0, 100000.0;
        tree_logs: i32 = 32, "tree.logs", "how much of a tree falls when you chop it", "logs", 1.0, 10000.0;
        tree_leaves: i32 = 160, "tree.leaves", "how many of its leaves go with it", "leaves", 0.0, 100000.0;
        water_falls: i32 = 64, "water.falls", "how deep water falls into a hole", "blocks", 0.0, 1000.0;
    }
    "fighting" {
        hit_hand: i32 = 2, "hit.hand", "how hard you hit with your hand", "health", 0.0, 1e9;
        hit_axe: i32 = 3, "hit.axe", "how hard you hit with an axe", "health", 0.0, 1e9;
        hit_sword: i32 = 4, "hit.sword", "how hard you hit with a sword", "health", 0.0, 1e9;
        hit_metal: i32 = 2, "hit.metal", "and more for a better sword", "health", 0.0, 1e8;
        hit_push: f32 = 1.3, "hit.push", "how far a hit pushes them", "blocks", 0.0, 1e4;
        hit_hop: f32 = 3.0, "hit.hop", "and how high", "blocks a second", 0.0, 1e4;
        hit_reach: f32 = 6.0, "hit.reach", "from how far you can hit them", "blocks", 0.0, 1000.0;
        monster_every: f32 = 1.1, "monster.every", "how long a monster waits between two hits", "seconds", 0.0, 1e9;
        monster_reach: f32 = 1.3, "monster.reach", "from how far a monster can hit you", "blocks", 0.0, 1000.0;
    }
    "creatures" {
        creature_speed: f32 = 1.0, "creature.speed", "how fast all creatures are", "times", 0.0, 1e6;
        creature_size: f32 = 1.0, "creature.size", "how big all creatures are (new ones)", "times", 0.05, 100.0;
        creature_damage: f32 = 1.0, "creature.damage", "how hard all monsters hit", "times", 0.0, 1e9;
        creature_turn: f32 = 6.0, "creature.turn", "how fast creatures turn around", "turns, sort of", 0.0, 1e6;
        creature_climb: i32 = 2, "creature.climb", "how high a step creatures can climb", "blocks", 0.0, 64.0;
        climb_speed: f32 = 3.0, "creature.climb.speed", "how fast they climb it", "blocks a second", 0.01, 1e6;
        gravity_creatures: f32 = 24.0, "gravity.creatures", "how hard the ground pulls creatures", "blocks a second, every second", -1e6, 1e6;
        animals_most: i32 = 9, "animals.most", "how many animals live around you", "animals", 0.0, 1e6;
        animals_near: f32 = 8.0, "animals.near", "how close to you animals appear", "blocks", 0.0, 80.0;
        animals_far: f32 = 26.0, "animals.far", "how far from you animals appear", "blocks", 0.0, 80.0;
        animals_flee: f32 = 6.0, "animals.flee", "how close you get before animals run", "blocks", 0.0, 1000.0;
        bosses_most: i32 = 2, "bosses.most", "how many bosses walk around", "bosses", 0.0, 1e6;
        fish_most: i32 = 4, "fish.most", "how many fish swim around you", "fish", 0.0, 1e6;
        monsters_most: i32 = 4, "monsters.most", "how many monsters come at night, on Hard twice that", "monsters", 0.0, 1e6;
        monsters_near: f32 = 10.0, "monsters.near", "how close to you monsters appear", "blocks", 0.0, 80.0;
        monsters_far: f32 = 22.0, "monsters.far", "how far from you monsters appear", "blocks", 0.0, 80.0;
        monsters_every: f32 = 2.5, "monsters.every", "how long until the next monster comes", "seconds", 0.0, 1e9;
        monsters_light: i32 = 7, "monsters.light", "how much light keeps monsters away, 16 is no light does", "light", 0.0, 16.0;
        monsters_always: i32 = 0, "monsters.always", "1: monsters come by day too", "0 or 1", 0.0, 1.0;
        monsters_see: f32 = 16.0, "monsters.see", "from how far monsters see you", "blocks", 0.0, 1000.0;
        pet_follow: f32 = 2.2, "pet.follow", "how close to you a friend stays", "blocks", 0.0, 1000.0;
        creatures_leave: f32 = 90.0, "creatures.leave", "creatures farther away than this are gone", "blocks", 1.0, 1e4;
        ruin_guards: i32 = 3, "ruin.guards", "how many monsters guard a ruin", "monsters", 0.0, 1e6;
        ruin_back: f32 = 300.0, "ruin.back", "how long until they are back", "seconds", 0.0, 1e9;
    }
    "villages" {
        village_people: i32 = 3, "village.people", "how many people live in a village", "people", 0.0, 1e5;
        town_people: i32 = 5, "town.people", "how many people live in a town", "people", 0.0, 1e5;
        city_people: i32 = 6, "city.people", "how many people live in a city", "people", 0.0, 1e5;
        people_most: i32 = 10, "people.most", "how many people there can be around you", "people", 0.0, 1e5;
        castle_guards: i32 = 4, "castle.guards", "how many guards a castle has", "guards", 0.0, 1e5;
        guard_reach: f32 = 11.0, "guard.reach", "from how far guards hit a monster", "blocks", 0.0, 1000.0;
        rest_time: f32 = 3.0, "people.rest", "how long people rest between work", "seconds", 0.01, 1e9;
        work_time: f32 = 5.0, "people.work", "how long they work", "seconds", 0.01, 1e9;
        cheer_time: f32 = 16.0, "people.cheer", "how long they cheer when their village wakes", "seconds", 0.0, 1e9;
        village_stone: i32 = 16, "village.stone", "how much stone the wall of a town needs", "stone", 1.0, 1e9;
        village_iron: i32 = 8, "village.iron", "how much iron the gate of a city needs", "iron", 1.0, 1e9;
        castle_iron: i32 = 32, "castle.iron", "how much iron a castle needs", "iron", 1.0, 1e9;
        attack_size: i32 = 2, "attack.size", "how many monsters attack a village, and a few more", "monsters", 0.0, 1e5;
        attack_every: f32 = 90.0, "attack.every", "how long until the next attack in a night", "seconds", 0.0, 1e9;
        gate_step: f32 = 0.08, "gate.step", "how long a castle gate takes for each block", "seconds", 0.0001, 1e9;
        cart_speed: f64 = 1.5, "cart.speed", "how fast the merchant's cart goes", "blocks a second", 0.0, 1e6;
    }
    "growing" {
        trees_every: f32 = 5.0, "trees.every", "how long until new trees grow", "seconds", 0.0, 1e9;
        trees_many: i32 = 2, "trees.many", "how many grow at once", "trees", 0.0, 1000.0;
        trees_tries: i32 = 12, "trees.tries", "how hard the land looks for a place for them", "tries", 0.0, 5000.0;
        trees_area: f32 = 96.0, "trees.area", "how much land around you they grow on", "blocks", 1.0, 1000.0;
        tree_height: i32 = 4, "tree.height", "how tall they are, or one more", "blocks", 1.0, 60.0;
    }
    "the grey" {
        grey_colour: f32 = 0.04, "grey.color", "how much color there is in the Grey", "0 to 1", 0.0, 1.0;
        grey_colour_old: f32 = 0.18, "grey.color.old", "the same in worlds that began beside a city", "0 to 1", 0.0, 1.0;
        torch_colour: f32 = 11.0, "torch.color", "how far a torch brings the color back", "blocks", 0.0, 400.0;
        torch_speed: f32 = 8.0, "torch.speed", "how fast it does", "blocks a second", 0.0, 1e6;
        wave_speed: f32 = 0.55, "wave.speed", "how fast the color runs when a village wakes", "times a second", 0.0, 1e3;
        safe_near: i32 = 56, "safe.near", "how far around home and awake villages it is safe", "blocks", 0.0, 10000.0;
        safe_things: i32 = 16, "safe.things", "the same around what you woke on the way, like a well", "blocks", 0.0, 10000.0;
        sparks_reach: f32 = 48.0, "sparks.reach", "from how far a torch flies to the gold sparks", "blocks", 0.0, 1000.0;
        boss_far: i32 = 160, "boss.far", "how far from there bosses stay", "blocks", 0.0, 10000.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_makes_sense() {
        let normal = Numbers::default();
        let mut names = std::collections::HashSet::new();
        for n in TABLE {
            assert!(names.insert(n.name), "{} is there twice", n.name);
            assert!(n.name.chars().all(|c| c.is_ascii_lowercase() || c == '.'), "{}", n.name);
            assert!(n.least < n.most && n.fit(n.normal) == n.normal, "{}: the range", n.name);
            assert_eq!(n.get(&normal), n.normal, "{}", n.name);
            assert!(n.what.len() <= 62, "{}: say it shorter", n.name);
            // Each one is its own: changing it changes nothing else.
            let mut one = normal.clone();
            let other = if n.normal == n.most { n.least } else { n.most };
            one.set(n, other);
            assert_eq!(n.get(&one), n.fit(other), "{}", n.name);
            assert_eq!(one.how_many_changed(), 1, "{}", n.name);
            one.set(n, n.normal);
            assert!(one == normal && one.all_normal(), "{}: back to normal", n.name);
        }
    }

    #[test]
    fn numbers_look_as_a_player_writes_them() {
        assert_eq!(show(f64::from(0.15f32)), "0.15");
        assert_eq!(show(0.15), "0.15");
        assert_eq!(show(28.0), "28");
        assert_eq!(show(1e9), "1000000000");
        assert_eq!(show(-1.0), "-1");
    }

    /// The game itself reads every number: its field is used outside this file.
    #[test]
    fn the_game_uses_every_number() {
        fn sources(dir: &std::path::Path, all: &mut String) {
            for f in std::fs::read_dir(dir).unwrap().flatten() {
                let path = f.path();
                if path.is_dir() {
                    sources(&path, all);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("numbers.rs") {
                    *all += &std::fs::read_to_string(&path).unwrap();
                }
            }
        }
        let mut code = String::new();
        sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut code);
        let this = include_str!("numbers.rs");
        for n in TABLE {
            let line = this.lines().find(|l| l.contains(&format!("\"{}\",", n.name))).unwrap();
            let field = line.trim().split(':').next().unwrap();
            assert!(code.contains(&format!("numbers.{field}")), "nothing in the game reads {} ({field})", n.name);
        }
    }
}
