//! The table of commands (#368). `help` is made from it, and so is what Tab knows.

use super::blocks::{Paint, HIGHEST, LOWEST};
use super::words::{self, count, to_number};
use super::*;
use crate::numbers::{self, show, TABLE};

type Answer = Result<String, String>;

pub(super) struct Command {
    pub(super) name: &'static str,
    /// What comes after the name.
    args: &'static str,
    what: &'static str,
    pub(super) example: &'static str,
    /// Changes something, so a guest in a friend's world can't.
    pub(super) writes: bool,
    /// Could go badly, so the world is saved first.
    pub(super) careful: bool,
    /// Changes the whole picture, so not too often.
    pub(super) visible: bool,
    /// The words that can follow, for Tab: the first, the second, and any after that.
    next: &'static [Next],
    pub(super) run: for<'a, 'c> fn(&'a mut World<'c>, &[String]) -> Answer,
}

#[derive(Clone, Copy)]
enum Next {
    Words(&'static [&'static str]),
    Commands,
    NumberNames,
    Creatures,
    Items,
    Blocks,
    Lists,
}
use Next::*;

pub(super) const NOT_AS_A_GUEST: &str =
    "This is your friend's world, so only they can do that. You can look: list, get, seed, where.";

const READS: (bool, bool, bool) = (false, false, false);
const WRITES: (bool, bool, bool) = (true, false, false);
const SHOWS: (bool, bool, bool) = (true, false, true);
const CAREFUL: (bool, bool, bool) = (true, true, false);
const CAREFUL_SHOWS: (bool, bool, bool) = (true, true, true);

macro_rules! commands {
    ($($name:literal $args:literal $kind:ident $what:literal, $example:literal, $next:expr, $run:expr;)*) => {
        pub(super) static COMMANDS: &[Command] = &[$(Command {
            name: $name, args: $args, what: $what, example: $example,
            writes: $kind.0, careful: $kind.1, visible: $kind.2, next: $next, run: $run,
        },)*];
    };
}

commands! {
    "help" "[command]" READS "tells you about a command", "help fill", &[Commands], |w, a| w.help(a);
    "list" "[word]" READS "shows the numbers of the game", "list moving", &[Words(GROUPS), NumberNames], |w, a| w.list(a);
    "get" "number" READS "shows one number", "get gravity", &[NumberNames], |w, a| w.get(a);
    "set" "number value" CAREFUL_SHOWS "changes a number", "set jump 30", &[NumberNames, Words(VALUES)], |w, a| w.set(a);
    "reset" "number, or all" CAREFUL_SHOWS "makes a number normal again", "reset all", &[Words(&["all"]), NumberNames], |w, a| w.reset(a);
    "putback" "" CAREFUL_SHOWS "puts back the numbers that were on when the game stopped", "putback", &[], |w, _| w.put_back();
    "time" "day, night, noon, 18, stop, go" SHOWS "sets the clock", "time night", &[Words(TIMES)], |w, a| w.time(a);
    "weather" "clear, clouds, rain, storm, auto" SHOWS "makes the weather", "weather rain", &[Words(WEATHERS)], |w, a| w.set_weather(a);
    "tp" "home, village, sparks, ruin, there, up, or x y z" SHOWS "takes you there at once", "tp village", &[Words(PLACES)], |w, a| w.tp(a);
    "launch" "[how hard]" SHOWS "throws you into the air", "launch 50", &[], |w, a| w.launch(a);
    "fly" "[on, off]" SHOWS "lets you fly, right through walls", "fly", &[Words(ON_OFF)], |w, a| w.fly(a);
    "heal" "" WRITES "makes you well again", "heal", &[], |w, _| { w.heal(); Ok("Good as new.".into()) };
    "give" "[how many] thing" WRITES "puts things in your backpack", "give 10 torch", &[Items], |w, a| w.give_things(a);
    "spawn" "[how many] creature, or random" CAREFUL "calls creatures", "spawn 20 slime", &[Creatures, Creatures], |w, a| w.spawn(a);
    "kill" "all, monsters, animals, people, me, or a creature" WRITES "makes creatures go away", "kill all", &[Words(WHO), Creatures], |w, a| w.kill(a);
    "party" "" WRITES "everybody jumps", "party", &[], |w, _| w.party();
    "fill" "size block, or a b block" CAREFUL_SHOWS "makes a box out of blocks where you look", "fill 7 glass", &[Blocks, Blocks], |w, a| w.fill(a);
    "ball" "size block" CAREFUL_SHOWS "makes a ball out of blocks where you look", "ball 6 ice", &[Blocks, Blocks], |w, a| w.ball(a);
    "boom" "[size]" CAREFUL_SHOWS "blows a hole where you look", "boom 5", &[], |w, a| w.boom(a);
    "replace" "size block block, or a b block block" CAREFUL_SHOWS "turns one kind of block into another", "replace 20 grass sand", &[Blocks, Blocks], |w, a| w.replace(a);
    "tree" "[height]" CAREFUL_SHOWS "grows a tree where you look", "tree 15", &[], |w, a| w.tree(a);
    "mark" "a, or b" READS "remembers the block you look at, as a corner", "mark a", &[Words(&["a", "b"])], |w, a| w.mark(a);
    "copy" "size, or a b" READS "remembers the blocks between two corners", "copy a b", &[Words(&["a", "b"]), Words(&["a", "b"])], |w, a| w.copy(a);
    "paste" "" CAREFUL_SHOWS "puts them down where you look", "paste", &[], |w, a| w.paste(a);
    "undo" "" CAREFUL_SHOWS "takes back the last big change, even tomorrow", "undo", &[], |w, _| w.undo();
    "village" "[wake, sleep, 1, 2, 3, castle]" CAREFUL_SHOWS "makes the nearest village grow", "village castle", &[Words(VILLAGE)], |w, a| w.village(a);
    "color" "[on, off] [size]" CAREFUL_SHOWS "brings the color back around you, or takes it away", "color on 5", &[Words(ON_OFF)], |w, a| w.color(a);
    "where" "" READS "says where you are and what you look at", "where", &[], |w, _| Ok(w.where_am_i());
    "seed" "" READS "says the number this world grew from", "seed", &[], |w, _| Ok(format!("This world grew from the number {}. The same number makes the same land.", w.seed));
    "save" "" CAREFUL "saves the world now", "save", &[], |_, _| Ok("Saved. Everything is on the disk.".into());
    "say" "words" READS "says something, for lists of commands", "say here we go", &[], |_, a| Ok(a.join(" "));
    "names" "" READS "shows the commands you made yourself", "names", &[], |w, _| Ok(w.names());
    "forget" "name" WRITES "forgets a command you made yourself", "forget party", &[Lists], |w, a| w.forget(a);
    "stop" "" READS "stops everything that is still going on", "stop", &[], |w, _| { w.terminal_stop(); Ok(String::new()) };
    "clear" "" READS "wipes this screen", "clear", &[], |w, _| { w.terminal.clear(); Ok(String::new()) };
    "crash" "please" CAREFUL "crashes the game, on purpose", "crash please", &[Words(&["please"])], |_, a| crash(a);
}

/// These two take a whole command, so they are done in terminal.rs.
pub(super) const WITH_COMMANDS: [(&str, &str, &str, &str); 2] = [
    ("repeat", "times command", "does it again and again", "repeat 10 spawn frog"),
    ("after", "seconds command", "waits, and then does it", "after 5s boom 3"),
];

const GROUPS: &[&str] = &["time", "weather", "moving", "health", "digging", "fighting", "creatures", "villages", "growing", "grey", "changed"];
const VALUES: &[&str] = &["normal", "most", "least"];
const TIMES: &[&str] = &["morning", "day", "noon", "evening", "night", "midnight", "stop", "go"];
const WEATHERS: &[&str] = &["clear", "clouds", "rain", "storm", "auto"];
const PLACES: &[&str] = &["home", "village", "sparks", "ruin", "there", "up", "a", "b"];
const WHO: &[&str] = &["all", "monsters", "animals", "people", "me"];
const VILLAGE: &[&str] = &["wake", "sleep", "1", "2", "3", "castle"];
const ON_OFF: &[&str] = &["on", "off"];

/// A way back: to how it was, or to normal. These are done even when the world can't be saved.
pub(super) fn is_a_way_back(name: &str, args: &[String], rest: &str) -> bool {
    let words = args.iter().map(String::as_str).chain(rest.split_whitespace()).filter(|w| *w != "=");
    match name {
        "undo" | "reset" | "putback" => true,
        // `set gravity normal`, and nothing more or less.
        "set" => words.skip(1).map(str::to_lowercase).eq(["normal"]),
        _ => false,
    }
}

/// Every command a player can type.
pub(super) fn names() -> Vec<String> {
    let mut all: Vec<String> = COMMANDS.iter().map(|c| c.name.to_string()).collect();
    all.extend(WITH_COMMANDS.map(|c| c.0.to_string()));
    all.push("rand".into());
    all.sort();
    all
}

fn crash(a: &[String]) -> Answer {
    if a.first().is_some_and(|a| a == "please") {
        // The world was saved a moment ago. Nothing is written on the way out: this has to be
        // just like any other crash.
        std::process::abort();
    }
    Err("Are you sure? Your world is safe, but you have to ask nicely: crash please".into())
}

fn number(a: &[String], what: &str) -> Result<f64, String> {
    a.first().ok_or(format!("How {what}?")).and_then(|w| to_number(w))
}

/// `10 frog` or `frog 10`: how many, and which.
fn how_many(a: &[String]) -> Result<(Option<f64>, &[String]), String> {
    let is_number = |w: &String| w.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.');
    let (n, which) = match a {
        [first, rest @ ..] if is_number(first) => (first, rest),
        [rest @ .., last] if is_number(last) && !rest.is_empty() => (last, rest),
        _ => return Ok((None, a)),
    };
    let n = to_number(n)?;
    if n < 0.0 {
        return Err("Fewer than none? Now you owe me some.".into());
    }
    Ok((Some(n.floor()), which))
}

impl<'c> World<'c> {
    // ---- help and lists --------------------------------------------------------------

    fn help(&mut self, a: &[String]) -> Answer {
        let Some(name) = a.first() else {
            let mut out = String::from(
                "Six things to try first:\n\
                 \x20 set jump 30          jump over a house\n\
                 \x20 spawn 50 frog        so many frogs\n\
                 \x20 set time.speed 500   watch the sun race\n\
                 \x20 fill 7 glass         a glass cube, where you look\n\
                 \x20 boom 5               a hole, where you look\n\
                 \x20 undo                 and the blocks are back\n\
                 Tab finishes a word. The arrow keys bring back what you typed. `;` goes between commands.\n\
                 All commands:");
            for line in names().chunks(9) {
                out += &format!("\n  {}", line.join("  "));
            }
            out += "\n`help fill` tells you about one of them. `list` shows the numbers of the game.\n\
                    Your own command: frogs = repeat 10 spawn frog; say ribbit";
            return Ok(out);
        };
        if let Some(c) = COMMANDS.iter().find(|c| c.name == name) {
            return Ok(format!("{} {}\n  {}\n  Try: {}", c.name, c.args, c.what, c.example));
        }
        if let Some((name, args, what, example)) = WITH_COMMANDS.iter().find(|c| c.0 == name) {
            return Ok(format!("{name} {args}\n  {what}\n  Try: {example}"));
        }
        if name == "rand" {
            return Ok("rand low high\n  a dice, wherever a number goes\n  Try: spawn rand 1 20 slime".into());
        }
        if self.get_number(name).is_some() {
            return self.get(a);
        }
        if let Some(list) = self.terminal.lists.get(name) {
            return Ok(format!("You made this one: {name} = {list}"));
        }
        Err(match words::closest(name, &names()) {
            Some(close) => format!("There is no command `{name}`. Did you mean `{close}`?"),
            None => format!("There is no command `{name}`. `help` shows them all."),
        })
    }

    /// `gravity = 28 blocks a second, every second   how hard the ground pulls you`
    fn describe(&self, name: &str) -> String {
        let v = self.get_number(name).unwrap_or(0.0);
        let normal = self.normal_number(name).unwrap_or(0.0);
        let (what, unit) = match numbers::number(name) {
            Some(n) => (n.what, n.unit),
            None => self.own_number(name).map_or(("", ""), |f| (f.number.what, f.number.unit)),
        };
        let now = self.show_number(name, v);
        let changed = if v == normal { String::new() } else { format!(" (normally {})", self.show_number(name, normal)) };
        let unit = if unit == "item" { String::new() } else { format!(" {unit}") };
        format!("{name} = {now}{changed}{unit}: {what}")
    }

    fn show_number(&self, name: &str, v: f64) -> String {
        match numbers::number(name) {
            Some(_) => show(v),
            None => self.own_number(name).map_or_else(|| show(v), |f| self.show_own(f.number, v)),
        }
    }

    /// The names of all numbers that are not normal.
    pub(in crate::world) fn changed_numbers(&self) -> Vec<(String, f64)> {
        let table = TABLE.iter().filter(|n| !n.is_normal(&self.numbers)).map(|n| (n.name.to_string(), n.get(&self.numbers)));
        let own = self.numbers.all_own().filter_map(|(own, id, v)| Some((self.own_name(own, id)?, v)));
        table.chain(own).collect()
    }

    fn list(&mut self, a: &[String]) -> Answer {
        let word = a.join(" ");
        if word.is_empty() {
            let mut groups: Vec<(&str, usize)> = Vec::new();
            for n in TABLE {
                match groups.last_mut() {
                    Some(g) if g.0 == n.group => g.1 += 1,
                    _ => groups.push((n.group, 1)),
                }
            }
            let mut out = format!("{} numbers make this game what it is:\n", TABLE.len());
            for (group, n) in groups {
                out += &format!("  {group} ({n})");
            }
            out += "\nand every creature has its own: slime.speed .health .damage .size .often\n\
                    and every block: stone.hard .gives .drops\n\
                    Try: list moving, list slime, list changed";
            return Ok(out);
        }
        if word == "changed" {
            let changed = self.changed_numbers();
            if changed.is_empty() {
                return Ok("Nothing is changed. This is the game as it was born.".into());
            }
            return Ok(changed.iter().map(|(n, _)| self.describe(n)).collect::<Vec<_>>().join("\n"));
        }
        let group: Vec<String> = TABLE.iter().filter(|n| n.group.trim_start_matches("the ") == word.trim_start_matches("the "))
            .map(|n| n.name.to_string()).collect();
        let mut found = group;
        if found.is_empty() {
            let word = word.replace(' ', "_");
            found = self.all_number_names().into_iter().filter(|n| n.contains(&word)).collect();
        }
        if found.is_empty() {
            return Err(format!("No number has `{word}` in its name. `list` shows the groups."));
        }
        let more = found.len().saturating_sub(60);
        let mut out = found.iter().take(60).map(|n| self.describe(n)).collect::<Vec<_>>().join("\n");
        if more > 0 {
            out += &format!("\n... and {more} more. Say more of the name.");
        }
        Ok(out)
    }

    fn names(&self) -> String {
        if self.terminal.lists.is_empty() {
            return "You have not made any yet. Like this: frogs = repeat 10 spawn frog; say ribbit".into();
        }
        self.terminal.lists.iter().map(|(n, c)| format!("{n} = {c}")).collect::<Vec<_>>().join("\n")
    }

    fn forget(&mut self, a: &[String]) -> Answer {
        let name = a.first().ok_or("Forget what? `names` shows yours.")?.clone();
        self.forget_list(&name)
    }

    // ---- numbers -----------------------------------------------------------------------

    /// The full name of a number, if this is one or nearly one.
    fn number_name(&self, a: &[String]) -> Result<String, String> {
        let name = a.first().ok_or("Which number? `list` shows them all.")?;
        if self.get_number(name).is_some() {
            return Ok(name.clone());
        }
        Err(match words::closest(name, &self.all_number_names()) {
            Some(close) => format!("There is no number `{name}`. Did you mean `{close}`?"),
            None => format!("There is no number `{name}`. `list` shows them all."),
        })
    }

    fn get(&mut self, a: &[String]) -> Answer {
        let name = self.number_name(a)?;
        Ok(self.describe(&name))
    }

    fn set(&mut self, a: &[String]) -> Answer {
        let name = self.number_name(a)?;
        let (least, most, item) = match numbers::number(&name) {
            Some(n) => (n.least, n.most, false),
            None => self.own_number(&name).map_or((0.0, 0.0, false), |f| (f.number.least, f.number.most, f.number.own == Own::Gives)),
        };
        let normal = self.normal_number(&name).unwrap_or(0.0);
        let Some(value) = a.get(1) else {
            return Err(format!("What should `{name}` be? Like this: set {name} {}", self.show_number(&name, normal)));
        };
        let wanted = match value.as_str() {
            "normal" => normal,
            "most" | "max" => most,
            "least" | "min" => least,
            "nothing" | "air" if item => 0.0,
            _ if item => {
                let thing = words::find(&a[1..], &self.item_names(), "thing")?;
                f64::from(self.item_id_by_name(&thing))
            }
            _ => to_number(value)?,
        };
        // Written down before it counts: if the game dies of it, it starts without it.
        let before = self.get_number(&name);
        let now = self.set_number(&name, wanted).ok_or("That does not work.")?;
        if now == normal {
            self.write_down_if_possible(); // there is always a way back
        } else if let Err(why) = self.write_down_numbers() {
            self.set_number(&name, before.unwrap_or(normal));
            return Err(format!("I could not write that down, so I left it alone: {why}"));
        }
        let shown = self.show_number(&name, now);
        let mut out = if now == normal {
            format!("{name} is normal again: {shown}.")
        } else {
            format!("{name} is {shown} now, normally {}.", self.show_number(&name, normal))
        };
        if wanted < least {
            out += &format!(" Less than {} does not work here.", show(least));
        } else if wanted > most {
            out += &format!(" I can only count to {} here.", show(most));
        } else if let Some(joke) = remark(&name, now, normal) {
            out += &format!(" {joke}");
        }
        // In a new world the sun waits for the first village. Nobody would see it run.
        if name == "time.speed" && now != normal && self.sun_is_waiting() {
            self.set(&["sun.waits".into(), "0".into()])?;
            out += " The sun does not wait for your village any more.";
        }
        Ok(out)
    }


    pub(super) fn reset(&mut self, a: &[String]) -> Answer {
        if a.first().is_some_and(|a| a == "all") || a.is_empty() {
            let n = self.numbers_changed();
            for (name, _) in self.changed_numbers() {
                let normal = self.normal_number(&name).unwrap_or(0.0);
                self.set_number(&name, normal);
            }
            self.numbers = Numbers::default(); // also what has no name any more
            self.after_numbers_changed();
            self.write_down_if_possible();
            return Ok(match n {
                0 => "Everything is normal already.".into(),
                1 => "1 number is normal again.".into(),
                _ => format!("{n} numbers are normal again. Phew."),
            });
        }
        let name = self.number_name(a)?;
        self.set(&[name, "normal".into()])
    }

    /// The numbers that were on when the game stopped by accident.
    fn put_back(&mut self) -> Answer {
        let offered = std::mem::take(&mut self.terminal.offered);
        if offered.is_empty() {
            return Err("There is nothing to put back.".into());
        }
        let before = self.numbers.clone();
        let n = offered.iter().filter(|(name, v)| self.set_number(name, *v).is_some()).count();
        if self.offered_are_on_disk() {
            self.write_down_if_possible();
        } else if let Err(why) = self.write_down_numbers() {
            self.numbers = before;
            self.after_numbers_changed();
            self.terminal.offered = offered;
            return Err(format!("I could not write that down, so I left it alone: {why}"));
        }
        Ok(format!("{n} {} back. Brave!", if n == 1 { "number is" } else { "numbers are" }))
    }

    // ---- time and weather ------------------------------------------------------------------

    fn time(&mut self, a: &[String]) -> Answer {
        let hour = |w: &World, h: f64| w.world_clock_at((h / 24.0 - 0.25).rem_euclid(1.0));
        let Some(word) = a.first() else {
            let h = (f64::from(Self::day_time(self.world_clock)) + 0.25).fract() * 24.0;
            return Ok(format!("It is {}:{:02}.", h as i32, (h.fract() * 60.0) as i32));
        };
        let (clock, text) = match word.as_str() {
            "stop" | "go" => {
                let speed = if word == "stop" { "0" } else { "1" };
                self.set(&["time.speed".into(), speed.into()])?;
                return Ok(if word == "stop" { "The sun stands still." } else { "The sun goes on." }.into());
            }
            "morning" | "dawn" => (hour(self, 6.5), "Good morning!".to_string()),
            "day" | "noon" => (hour(self, 12.0), "It is noon. Lunch!".into()),
            "evening" | "sunset" => (hour(self, 17.5), "The sun goes down.".into()),
            "night" | "midnight" => (hour(self, 0.0), "It is night. Listen...".into()),
            _ => {
                let h = to_number(word).map_err(|_| "What time? day, night, or an hour like 18.".to_string())?;
                if !(0.0..=24.0).contains(&h) {
                    return Err("A day has 24 hours. Even here.".into());
                }
                (hour(self, h % 24.0), format!("It is {h} o'clock."))
            }
        };
        self.time_mode = 0; // whoever held the sun lets go
        self.world_clock = clock;
        // Before the first village is awake the sun waits in the afternoon. Not for this.
        if self.sun_is_waiting() {
            self.set(&["sun.waits".into(), "0".into()])?;
            return Ok(format!("{text} (The sun does not wait for your village any more.)"));
        }
        Ok(text)
    }

    /// Today, at this part of the day.
    fn world_clock_at(&self, phase: f64) -> f64 {
        let day = (self.world_clock / Self::DAY_CYCLE_SECS).floor() * Self::DAY_CYCLE_SECS;
        day + Self::clock_for_phase(phase as f32)
    }

    fn set_weather(&mut self, a: &[String]) -> Answer {
        let (n, text) = match a.first().map(String::as_str) {
            Some("clear" | "sun" | "sunny") => ("1", "Blue sky, coming up."),
            Some("clouds" | "cloudy") => ("2", "Some clouds. That one looks like a sheep."),
            Some("rain" | "snow") => ("3", "Rain. Where it is cold that is snow."),
            Some("storm") => ("4", "Dark clouds. Very dramatic."),
            Some("auto" | "normal") => ("0", "The weather does what it wants again."),
            _ => return Err("Which weather? clear, clouds, rain, storm or auto.".into()),
        };
        self.set(&["weather.now".into(), n.into()])?;
        Ok(text.into())
    }

    // ---- the player ------------------------------------------------------------------------

    /// `x y z`, `~ ~10 ~`, `a`, `b`, `here` or `there`, and what comes after it.
    fn place<'a>(&self, a: &'a [String]) -> Result<(IVec3, &'a [String]), String> {
        let me = self.player_voxel();
        let first = a.first().ok_or("Where? Like this: 100 20 300, or a corner you marked: a")?;
        let corner = |i: usize, name: &str| self.terminal.marks[i].ok_or(format!("There is no corner {name} yet. Look at a block and type: mark {name}"));
        match first.as_str() {
            "here" => return Ok((me, &a[1..])),
            "there" => return Ok((self.looked_at()?, &a[1..])),
            "a" => return Ok((corner(0, "a")?, &a[1..])),
            "b" => return Ok((corner(1, "b")?, &a[1..])),
            _ => {}
        }
        if a.len() < 3 {
            return Err("A place is three numbers: how far east, how high, how far south.".into());
        }
        let mut at = [me.x, me.y, me.z];
        for (v, word) in at.iter_mut().zip(a) {
            // ~5 is five more than where I am.
            let n = match word.strip_prefix('~') {
                Some("") => f64::from(*v),
                Some(more) => f64::from(*v) + to_number(more)?,
                None => to_number(word)?,
            };
            *v = n.clamp(-1e6, 1e6).floor() as i32;
        }
        Ok((IVec3 { x: at[0], y: at[1], z: at[2] }, &a[3..]))
    }

    fn looked_at(&self) -> Result<IVec3, String> {
        if self.has_target { Ok(self.target) } else { Err("Look at a block first.".into()) }
    }

    fn tp(&mut self, a: &[String]) -> Answer {
        let me = self.player_voxel();
        match a.first().map(String::as_str) {
            Some("home" | "spawn") => {
                self.teleport_to_column(Self::ifloor(self.spawn.x), Self::ifloor(self.spawn.z));
                return Ok("Home, sweet home.".into());
            }
            Some("village") => {
                let near = |r| worldgen::worldgen_settlement_near(me.x, me.z, r, self.seed);
                let (_, x, z) = [300, 1000, 3000].into_iter().find_map(near).ok_or("I can't find one. Weird.")?;
                self.teleport_to_column(x + 3, z + 3);
                return Ok("Knock knock.".into());
            }
            Some("ruin") => {
                let near = |r| worldgen::worldgen_dangerous_site_typed_near(me.x, me.z, r, self.seed);
                let (_, x, _, z) = [200, 600, 1500].into_iter().find_map(near).ok_or("There is no ruin around here.")?;
                self.teleport_to_column(x + 14, z + 14);
                return Ok("Careful, somebody lives here.".into());
            }
            Some("sparks") => {
                let at = self.sparks_at.map(|p| (p.x, p.z)).or(self.village_to_wake()).ok_or("There are no gold sparks now.")?;
                self.teleport_to_column(at.0 + 3, at.1 + 3);
                return Ok("Here they fly. Now a torch!".into());
            }
            Some("up") => {
                self.teleport_to_column(me.x, me.z);
                return Ok("Fresh air!".into());
            }
            _ => {}
        }
        let (mut at, rest) = match a {
            // Only two numbers: on the ground there.
            [x, z] if to_number(x).is_ok() && to_number(z).is_ok() => {
                let to = |v: &String| to_number(v).map(|v| v.clamp(-1e6, 1e6) as i32);
                self.teleport_to_column(to(x)?, to(z)?);
                return Ok("Whoosh.".into());
            }
            _ => self.place(a)?,
        };
        if !rest.is_empty() {
            return Err("That is one word too many. Like this: tp 100 30 300".into());
        }
        if a.first().is_some_and(|w| matches!(w.as_str(), "there" | "a" | "b")) {
            at.y += 3; // onto it, not into it
        }
        let high = at.y.clamp(LOWEST + 3, HIGHEST);
        self.pos = V3::new(Self::wrap_block(at.x) as f32 + 0.5, high as f32 + 0.6, Self::wrap_block(at.z) as f32 + 0.5);
        self.arrive();
        Ok(if high == at.y { "Whoosh.".into() } else { format!("Whoosh. I can only take you between {} and {HIGHEST}.", LOWEST + 3) })
    }

    fn launch(&mut self, a: &[String]) -> Answer {
        let hard = if a.is_empty() { 40.0 } else { number(a, "hard")? };
        if self.mode == bf_game_mode::BF_MODE_CREATIVE || self.numbers.flying != 0 {
            return Err("You are flying already. Come down first.".into());
        }
        self.vy = hard.clamp(-1e4, 1e4) as f32;
        self.on_ground = false;
        Ok("3, 2, 1...".into())
    }

    fn fly(&mut self, a: &[String]) -> Answer {
        let on = match a.first().map(String::as_str) {
            Some("on") => true,
            Some("off") => false,
            None => self.numbers.flying == 0,
            _ => return Err("fly on, fly off, or just fly.".into()),
        };
        self.set(&["fly".into(), if on { "1" } else { "0" }.into()])?;
        if !on {
            self.out_of_walls(); // not in the middle of a rock
        }
        Ok(if on { "You fly. Jump goes up, sneak goes down, and walls are only for others." } else { "Back to walking." }.into())
    }

    fn heal(&mut self) {
        self.health = self.numbers.health_most;
        self.oxygen = 1.0;
        self.regen_cd = 0.0;
    }

    fn item_names(&self) -> Vec<String> {
        let Some(c) = self.content else { return Vec::new() };
        (1..2000).filter_map(|id| c.item_by_id(id)).map(|d| d.name.clone()).collect()
    }

    fn give_things(&mut self, a: &[String]) -> Answer {
        let (n, which) = how_many(a)?;
        let name = words::find(which, &self.item_names(), "thing")?;
        let item = self.item_id_by_name(&name);
        let wanted = n.unwrap_or(1.0).min(1e9) as u32;
        let Some(inv) = self.inv.as_mut() else { return Err("You have no backpack.".into()) };
        let mut left = wanted;
        while left > 0 {
            let some = left.min(64) as u16;
            let not = Self::add_to(inv, ItemStack { item, count: some, durability: 0xFFFF });
            left -= u32::from(some - not);
            if not > 0 {
                break;
            }
        }
        let got = count((wanted - left).into());
        Ok(match (wanted, left) {
            (0, _) => "Here is nothing. Don't spend it all at once.".into(),
            (_, 0) => format!("{got} {name}, here you go."),
            (w, l) if w == l => return Err("Your backpack is full.".into()),
            _ => format!("{got} {name}. The rest does not fit in your backpack."),
        })
    }

    // ---- creatures ---------------------------------------------------------------------------

    fn creature_names(&self) -> Vec<String> {
        self.extra.map(|x| x.creatures().iter().map(|d| d.name.clone()).collect()).unwrap_or_default()
    }

    fn spawn(&mut self, a: &[String]) -> Answer {
        if a.first().is_some_and(|a| a == "more") {
            if self.terminal.outside.is_empty() {
                return Err("Nobody is waiting outside.".into());
            }
            let all = std::mem::take(&mut self.terminal.outside);
            self.terminal.pours.extend(all.into_iter().map(|p| Pour { no_mercy: true, ..p }));
            return Ok("You asked for it. Your world is saved.".into());
        }
        let (n, which) = how_many(a)?;
        let kind = match which {
            [] if n.is_none() => return Err("Who? Like this: spawn 20 slime. Or: spawn 100 random".into()),
            [] => None,
            [one] if one == "random" => None,
            _ => Some(words::find(which, &self.creature_names(), "creature")?),
        };
        let n = n.unwrap_or(1.0).min(1e12) as u64;
        if n == 0 {
            return Ok("Nobody came.".into());
        }
        if self.terminal.pours.len() + self.terminal.outside.len() >= 20 {
            return Err("There is a long line at the door already. `stop` closes it.".into());
        }
        let who = kind.clone().unwrap_or("creatures".into());
        if n <= 100 && self.terminal.last_frame < TOO_SLOW {
            for _ in 0..n {
                self.spawn_called(kind.as_deref());
            }
        } else {
            self.terminal.pours.push_back(Pour { left: n, came: 0, kind, no_mercy: false });
        }
        Ok(match n {
            1 => format!("Here comes one {who}."),
            2..=999 => format!("Here come {n} {who}."),
            1000..=99_999 => format!("{} {who}? They come in as fast as they fit through the door.", count(n)),
            _ => format!("{} {who}. I saved your world. This will be interesting.", count(n)),
        })
    }

    /// One creature, somewhere around the player.
    pub(super) fn spawn_called(&mut self, kind: Option<&str>) -> bool {
        let Some(all) = self.extra.map(|x| x.creatures()).filter(|c| !c.is_empty()) else { return false };
        let dice = &mut self.terminal.dice;
        let d = match kind {
            Some(name) => all.iter().find(|d| d.name == name),
            None => all.get(dice.below(all.len())),
        };
        let Some(d) = d else { return false };
        let (angle, far) = (dice.roll() as f32 * std::f32::consts::TAU, 3.0 + dice.roll() as f32 * 13.0);
        let (turn, role) = (dice.roll() as f32 * std::f32::consts::TAU, 1 + dice.below(6) as i32);
        let (x, z) = (Self::wrap_pos_f(self.pos.x + angle.cos() * far), Self::wrap_pos_f(self.pos.z + angle.sin() * far));
        let feet = self.floor_below(Self::ifloor(x), Self::ifloor(self.pos.y) + 6, Self::ifloor(z));
        let y = if feet == NO_FLOOR { self.pos.y } else { feet as f32 };
        let boss = d.disposition == "boss";
        let mut c = Creature {
            pos: V3::new(x, y, z),
            yaw: turn,
            name: d.name.clone(),
            model: d.model,
            shape: i32::from(d.id % 8),
            color: Self::color_for(&d.disposition, d.id),
            speed: d.move_speed,
            hp: i32::from(d.max_health).max(1),
            is_boss: boss,
            hostile: d.disposition == "hostile",
            skittish: d.disposition == "skittish",
            aquatic: d.disposition == "aquatic",
            scale: match d.name.as_str() {
                "smudgeling" => 0.68,
                _ if boss => 2.0,
                _ if d.disposition == "aquatic" => 0.55,
                _ if d.disposition == "hostile" => 1.0,
                _ => 0.8,
            },
            called: true,
            ..Creature::default()
        };
        c.ai.heading = turn;
        if d.model == 20 {
            (c.npc_id, c.home_x, c.home_z) = (role, Self::ifloor(x), Self::ifloor(z));
        }
        self.add_creature(c);
        true
    }

    fn kill(&mut self, a: &[String]) -> Answer {
        let who = a.join("_");
        if who == "me" {
            (self.health, self.regen_cd) = (0.0, 5.0);
            return Ok("Ow. Why?".into());
        }
        let before = self.creatures.len();
        let mut sites = Vec::new();
        let kind = match who.as_str() {
            "" => return Err("Who? all, monsters, animals, people, me, or a creature.".into()),
            "all" | "everybody" | "monsters" | "animals" | "people" | "villagers" => None,
            _ => Some(words::find(a, &self.creature_names(), "creature")?),
        };
        self.creatures.retain(|c| {
            let goes = match (&kind, who.as_str()) {
                (Some(kind), _) => c.name == *kind,
                (_, "monsters") => c.hostile || c.is_boss,
                (_, "animals") => !c.hostile && !c.is_boss && c.model != 20,
                (_, "people" | "villagers") => c.model == 20,
                _ => true,
            };
            if goes && c.from_ruin {
                sites.push((c.home_x, c.home_z));
            }
            !goes
        });
        self.reconcile_danger_sites_after_cull(sites);
        if kind.is_none() && matches!(who.as_str(), "all" | "everybody") {
            self.terminal.pours.clear();
            self.terminal.outside.clear();
        }
        Ok(match before - self.creatures.len() {
            0 => "There was nobody like that here.".into(),
            1 => "Poof. One is gone.".into(),
            n => format!("Poof. {} are gone. No mess.", count(n as u64)),
        })
    }

    fn party(&mut self) -> Answer {
        for c in &mut self.creatures {
            c.cheer = 16.0;
            if !c.aquatic && c.climb <= 0.0 {
                c.vy = 6.0;
            }
        }
        match self.creatures.len() {
            0 => Err("A party alone? Invite somebody first: spawn 10 frog".into()),
            _ => Ok("Everybody jump!".into()),
        }
    }

    // ---- blocks ------------------------------------------------------------------------------------

    /// A block by name. Totems have a name and a place on the map, so they are not for this.
    fn block(&self, a: &[String]) -> Result<BlockId, String> {
        if a.first().is_some_and(|a| a == "air" || a == "nothing") {
            return Ok(AIR);
        }
        let names: Vec<String> = self.block_names().into_iter().filter(|n| self.block_id_by_name(n) != WARP_TOTEM).collect();
        Ok(self.block_id_by_name(&words::find(a, &names, "block")?))
    }

    /// What a box is made of. `random` is a different one each time.
    fn paint(&self, a: &[String]) -> Result<Paint, String> {
        if a.first().is_some_and(|a| a == "random") {
            let whole = |b: &BlockId| Self::solid_block(*b) && ![CHEST, WARP_TOTEM, BED, 33, 50].contains(b);
            return Ok(Paint::AnyOf(self.block_names().iter().map(|n| self.block_id_by_name(n)).filter(whole).collect()));
        }
        self.block(a).map(Paint::All)
    }

    /// A box, and the words after it: `7`, `10 3 10`, `a b`, or six numbers.
    fn a_box<'a>(&self, a: &'a [String]) -> Result<(IVec3, IVec3, &'a [String]), String> {
        let numbers = a.iter().take_while(|w| w.starts_with('~') || to_number(w).is_ok()).count();
        let corners = matches!(a.first().map(String::as_str), Some("a" | "b" | "here" | "there")) || numbers >= 6;
        if corners {
            let (from, rest) = self.place(a)?;
            let (to, rest) = self.place(rest)?;
            return Ok((from, to, rest));
        }
        if numbers == 0 {
            return Err("How big? A number, or corners: mark a, mark b, and then a b.".into());
        }
        let mut size = [0; 3];
        for (i, s) in size.iter_mut().enumerate() {
            let v = to_number(&a[if numbers >= 3 { i } else { 0 }])?;
            if v < 1.0 {
                return Err("It has to be 1 block big at least.".into());
            }
            *s = v.min(1e6) as i32;
        }
        self.looked_at()?;
        let at = self.place; // on the side of the block that the player sees
        let low = IVec3 { x: at.x - (size[0] - 1) / 2, y: at.y, z: at.z - (size[2] - 1) / 2 };
        let high = IVec3 { x: low.x + size[0] - 1, y: low.y + size[1] - 1, z: low.z + size[2] - 1 };
        Ok((low, high, &a[if numbers >= 3 { 3 } else { 1 }..]))
    }

    fn fill(&mut self, a: &[String]) -> Answer {
        let (low, high, rest) = self.a_box(a)?;
        let paint = self.paint(rest)?;
        self.start_big_change("fill", low, high, paint)?;
        Ok(String::new()) // it says so when it is done
    }

    fn round(&self, a: &[String], big: f32) -> Result<(IVec3, IVec3, f32), String> {
        let r = if a.is_empty() { big } else { number(a, "big")?.clamp(1.0, 1e6) as f32 };
        let (at, n) = (self.looked_at()?, r.ceil() as i32);
        let off = |s: i32| IVec3 { x: at.x + s, y: at.y + s, z: at.z + s };
        Ok((off(-n), off(n), r))
    }

    fn ball(&mut self, a: &[String]) -> Answer {
        let (low, high, r) = self.round(a, 5.0)?;
        let block = self.block(a.get(1..).unwrap_or_default())?;
        // The middle has to be there: at the bottom of the world a ball is flat below.
        if low.y < LOWEST || high.y > HIGHEST {
            return Err("There is no room for that up and down. Try a smaller one.".into());
        }
        self.start_big_change("ball", low, high, Paint::Ball(block, r))?;
        Ok(String::new())
    }

    fn boom(&mut self, a: &[String]) -> Answer {
        let (mut low, mut high, r) = self.round(a, 4.0)?;
        let at = self.looked_at()?;
        // As far down as the world goes, and the same up, so that the middle stays the middle.
        let room = (at.y - LOWEST).min(HIGHEST - at.y).max(0);
        (low.y, high.y) = (low.y.max(at.y - room), high.y.min(at.y + room));
        self.start_big_change("boom", low, high, Paint::Ball(AIR, r))?;
        let broken = self.block_at(at);
        self.spawn_debris_burst(at, if broken == AIR { STONE } else { broken }, 0);
        self.fx(0, at, (i32::from(broken) << 4) | Self::sound_class_for(broken));
        let (x, z) = (at.x as f32, at.z as f32);
        for c in &mut self.creatures {
            let near = Self::wrap_signed_f(c.pos.x - x).hypot(Self::wrap_signed_f(c.pos.z - z)) < r * 2.0;
            if near && !c.aquatic {
                (c.vy, c.climb) = (12.0, 0.0);
            }
        }
        Ok("BOOM!".into())
    }

    fn replace(&mut self, a: &[String]) -> Answer {
        let (low, high, rest) = if a.first().is_some_and(|w| to_number(w).is_ok()) && a.get(1).is_none_or(|w| to_number(w).is_err()) {
            // One number is that far around the player.
            let r = to_number(&a[0])?.clamp(1.0, 1e6) as i32;
            let me = self.player_voxel();
            (IVec3 { x: me.x - r, y: me.y - r, z: me.z - r }, IVec3 { x: me.x + r, y: me.y + r, z: me.z + r }, &a[1..])
        } else {
            self.a_box(a)?
        };
        // Two names, each of one word or more: the first way to cut them that works.
        for cut in 1..rest.len() {
            if let (Ok(from), Ok(to)) = (self.block(&rest[..cut]), self.block(&rest[cut..])) {
                self.start_big_change("replace", low, high, Paint::Only { from, to })?;
                return Ok(String::new());
            }
        }
        if rest.len() < 2 {
            return Err("Which block, and what should it be? Like this: replace 20 grass sand".into());
        }
        self.block(&rest[..1])?;
        self.block(&rest[1..])?;
        Err("Which blocks? Like this: replace 20 grass sand".into())
    }

    fn tree(&mut self, a: &[String]) -> Answer {
        let at = self.looked_at()?;
        let height = if a.is_empty() { self.numbers.tree_height } else { number(a, "high")?.clamp(1.0, 60.0) as i32 };
        if at.y + height + 4 > HIGHEST {
            return Err("It would grow out of the sky.".into());
        }
        self.room_for_more(1)?;
        let normal = std::mem::replace(&mut self.numbers.tree_height, height);
        self.undoable("tree", |w| w.grow_small_tree(at.x, at.y, at.z));
        self.numbers.tree_height = normal;
        Ok("Look at it grow! That was quick.".into())
    }

    fn mark(&mut self, a: &[String]) -> Answer {
        let i = match a.first().map(String::as_str) {
            Some("a") => 0,
            Some("b") => 1,
            _ => return Err("mark a, or mark b.".into()),
        };
        let at = self.looked_at()?;
        self.terminal.marks[i] = Some(at);
        let both = self.terminal.marks.iter().all(Option::is_some);
        Ok(format!("Corner {} is {} {} {}.{}", a[0], at.x, at.y, at.z, if both { " Now: fill a b glass" } else { "" }))
    }

    fn copy(&mut self, a: &[String]) -> Answer {
        let (low, high, rest) = self.a_box(a)?;
        if !rest.is_empty() {
            return Err("Like this: copy a b".into());
        }
        let copied = self.copy_blocks(low, high)?;
        let n = copied.how_many();
        self.terminal.clipboard = Some(copied);
        Ok(format!("{} blocks remembered. Look somewhere else and type: paste", count(n)))
    }

    fn paste(&mut self, _: &[String]) -> Answer {
        let copied = self.terminal.clipboard.clone().ok_or("Copy something first: mark a, mark b, copy a b")?;
        self.looked_at()?;
        let (at, size) = (self.place, copied.size);
        let low = IVec3 { x: at.x - (size.x - 1) / 2, y: at.y, z: at.z - (size.z - 1) / 2 };
        let high = IVec3 { x: low.x + size.x - 1, y: low.y + size.y - 1, z: low.z + size.z - 1 };
        if low.y < LOWEST || high.y > HIGHEST {
            return Err("There is no room for that up and down.".into());
        }
        self.start_big_change("paste", low, high, Paint::Paste(copied))?;
        Ok(String::new())
    }

    // ---- villages and colour ------------------------------------------------------------------------

    fn village(&mut self, a: &[String]) -> Answer {
        let me = self.player_voxel();
        let (_, ax, az) = worldgen::worldgen_settlement_near(me.x, me.z, 160, self.seed)
            .ok_or("There is no village near here. Try: tp village")?;
        let at = (Self::wrap_block(ax), Self::wrap_block(az));
        let tier = self.effective_village_tier(ax, az);
        let size = ["a village", "a village with a wall", "a town", "a city"][usize::from(tier.min(3))];
        let level = match a.first().map(String::as_str) {
            None => {
                let awake = if self.is_awake(at) { "awake" } else { "asleep" };
                let castle = if self.city_is_fortified(ax, az) { " with a castle" } else { "" };
                return Ok(format!("At {} {} there is {size}{castle}, and it is {awake}.", at.0, at.1));
            }
            Some("wake") => {
                if self.is_awake(at) {
                    return Ok("They are awake already.".into());
                }
                self.undoable("village wake", |w| {
                    w.villages.entry(at).or_default().lights = Self::VILLAGE_WARD_LIGHTS;
                    w.wake_village(at, at);
                });
                return Ok("Good morning, everybody!".into());
            }
            Some("sleep") => {
                self.undoable("village sleep", |w| {
                    if let Some(v) = w.villages.get_mut(&at) {
                        v.lights = 0;
                        v.torches.clear();
                    }
                    w.set_colour(Self::to_chunk(IVec3 { x: at.0, y: 0, z: at.1 }), 1, false);
                    w.add_patches(false);
                });
                return Ok("Shhh. All grey and quiet again.".into());
            }
            Some("castle") => 4,
            Some(level) => {
                let level = to_number(level).map_err(|_| "village wake, sleep, 1, 2, 3 or castle.".to_string())?;
                if !(1.0..=3.0).contains(&level) {
                    return Err("Villages go from 1 to 3. After that comes: village castle".into());
                }
                level as u8
            }
        };
        if level <= tier && !(level == 4 && !self.city_is_fortified(ax, az)) {
            return Err(format!("It is {size} already, and villages don't shrink. (`undo` takes back what you just did.)"));
        }
        if level == 4 && self.city_is_fortified(ax, az) {
            return Err("It has a castle already.".into());
        }
        self.room_for_more(1)?;
        self.undoable("village", |w| {
            w.raise_village(ax, az, level);
            w.pave(f32::INFINITY); // its roads too, or `undo` would not know of them
        });
        Ok(["", "Look, a wall!", "It is a town now, with walls of stone.", "It is a city now, with a gate of iron.", "A castle! Four gates, and guards at night."][usize::from(level)].into())
    }

    /// Colour or none for the regions around one, so many in every direction.
    fn set_colour(&mut self, cc: ChunkCoord, around: i32, on: bool) {
        for (dx, dz) in (-around..=around).flat_map(|dx| (-around..=around).map(move |dz| (dx, dz))) {
            let key = Self::region_key(ChunkCoord { x: cc.x + dx * KREGION_CHUNKS, y: 0, z: cc.z + dz * KREGION_CHUNKS });
            if on {
                self.region_sat.insert(key, 1.0);
            } else {
                self.region_sat.remove(&key);
            }
        }
    }

    fn color(&mut self, a: &[String]) -> Answer {
        let on = match a.first().map(String::as_str) {
            Some("off" | "grey" | "gray") => false,
            Some("on") | None => true,
            Some(w) if to_number(w).is_ok() => true,
            _ => return Err("color on, color off, and how far if you like: color on 5".into()),
        };
        let size = a.iter().find_map(|w| to_number(w).ok()).unwrap_or(1.0).clamp(0.0, 20.0) as i32;
        let here = Self::to_chunk(self.player_voxel());
        self.undoable("color", |w| w.set_colour(here, size, on));
        Ok(if on { "Color! Much better." } else { "Grey. Very, very grey." }.into())
    }

    fn where_am_i(&self) -> String {
        let me = self.player_voxel();
        let look = if self.has_target {
            let t = self.target;
            format!("You look at {} at {} {} {}.", self.block_name(self.block_at(t)), t.x, t.y, t.z)
        } else {
            "You look at the sky.".into()
        };
        format!("You are at {} {} {}, {}. {look}", me.x, me.y, me.z, self.biome_label())
    }

    // ---- Tab ----------------------------------------------------------------------------------------

    /// Finish the last word. Returns the line with as much of it as is certain, and what it
    /// could be.
    pub fn terminal_complete(&self, line: &str) -> (String, Vec<String>) {
        let start = line.rfind([';', '=']).map_or(0, |i| i + 1);
        let part = &line[start..];
        let mut words: Vec<&str> = part.split_whitespace().collect();
        if part.is_empty() || part.ends_with(char::is_whitespace) {
            words.push("");
        }
        // `repeat 10 spawn` is about spawn.
        while words.len() > 2 && matches!(words[0].to_lowercase().as_str(), "repeat" | "after") {
            let dice = if words[1] == "rand" { 4 } else { 2 };
            words.drain(..dice.min(words.len() - 1));
        }
        let last = words.pop().unwrap_or("");
        let begun = last.to_lowercase();
        let mut could: Vec<String> = self.can_follow(&words).into_iter().filter(|n| n.starts_with(&begun)).collect();
        could.sort();
        could.dedup();
        let Some(first) = could.first() else { return (line.to_string(), could) };
        // As far as they are all the same.
        let same = could.iter().fold(first.len(), |n, c| {
            first.char_indices().zip(c.chars()).take_while(|((_, a), b)| a == b).map(|((i, a), _)| i + a.len_utf8()).last().unwrap_or(0).min(n)
        });
        let mut out = line[..line.len() - last.len()].to_string();
        out.push_str(&first[..same]);
        if could.len() == 1 {
            out.push(' ');
        }
        (out, could)
    }

    fn can_follow(&self, words: &[&str]) -> Vec<String> {
        let own = || self.terminal.lists.keys().cloned();
        let Some(first) = words.first().map(|w| w.to_lowercase()) else {
            let mut all = names();
            all.extend(own());
            return all.into_iter().filter(|n| n != "rand").collect();
        };
        let Some(c) = COMMANDS.iter().find(|c| c.name == first) else { return Vec::new() };
        // Numbers in between do not count: `spawn 10 fr`.
        let n = words[1..].iter().filter(|w| to_number(w).is_err() && !matches!(**w, "a" | "b" | "here" | "there")).count();
        let names_of = |next: Next| -> Vec<String> {
            match next {
                Words(all) => all.iter().map(|w| w.to_string()).collect(),
                Commands => names(),
                NumberNames => self.all_number_names(),
                Creatures => self.creature_names().into_iter().chain(["random".into()]).collect(),
                Items => self.item_names(),
                Blocks => self.block_names().into_iter().chain(["air".into(), "random".into()]).collect(),
                Lists => own().collect(),
            }
        };
        match (first.as_str(), n) {
            // One of the words, or a name.
            ("list" | "reset" | "kill", 0) => c.next.iter().flat_map(|n| names_of(*n)).collect(),
            _ => c.next.get(n).map_or_else(Vec::new, |n| names_of(*n)),
        }
    }
}

/// Something to say about a wild number.
fn remark(name: &str, v: f64, normal: f64) -> Option<&'static str> {
    Some(match name {
        "gravity" if v < 0.0 => "Hold on to something.",
        "gravity" if v == 0.0 => "Jump once and wave goodbye.",
        "gravity" if v > 1000.0 => "I hope your knees are good.",
        "jump" if v >= 100.0 => "Say hello to the moon.",
        "time.speed" if v.abs() >= 1000.0 => "So many days that the light just glows. (It never flashes. That one is not up to you.)",
        "time.speed" if v < 0.0 => "Yesterday, here we come.",
        "game.speed" if v == 0.0 => "Everything stands still. You too. `reset game.speed` gets you out.",
        "game.speed" if v >= 100.0 => "I go as fast as this computer can. Listen to it work.",
        "walk.speed" | "run.speed" if v >= 1000.0 => "The world is round. You will notice.",
        "creature.size" if v >= 10.0 => "They will need bigger doors.",
        "creature.size" if v <= 0.2 => "Mind your step.",
        "hurt" if v == 0.0 => "Nothing hurts any more.",
        "hurt" if v >= 10.0 => "Ouch. In advance.",
        "view.zoom" if v >= 20.0 => "Can you count the eyes on that slime?",
        "bounce" if v >= 1.0 => "They will never stop.",
        "monsters.always" if v == 1.0 => "They say thank you.",
        "trees.every" if v < 0.1 => "You wanted a forest?",
        _ if normal != 0.0 && (v / normal).abs() >= 1e6 => "Well. Let's see.",
        _ => return None,
    })
}
