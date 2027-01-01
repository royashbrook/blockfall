//! The terminal (#368): the player types commands, and they happen in the world.
//!
//! This file is how a line gets done: one job after the other, a few milliseconds a frame, so
//! that the game goes on. words.rs takes lines apart, commands.rs has the table of commands,
//! blocks.rs makes and takes back big changes to blocks, numbers_file.rs keeps the numbers.
//!
//! What always holds:
//! - Before the first command of a line that could go badly the world is saved in full. If that
//!   fails the command does not run. A line that comes later by itself (`after 5s ...`) is fine
//!   with a save that is not older than SAVED_LATELY. Only the ways back (undo, reset, putback)
//!   are done without a save when it fails: on a full disk there is none, and that is when they
//!   are needed.
//! - What changes the whole picture happens at most every CALM_SECONDS, however it is asked for
//!   (docs/VISUAL_STYLE_GUIDE.md, "Nothing flashes").
//! - Commands reach this world and nothing else: there is no way from here to files, other
//!   programs or the network.

use super::*;
use std::collections::{BTreeMap, VecDeque};

mod blocks;
mod commands;
mod numbers_file;
mod undo_file;
mod words;

pub(super) use numbers_file::{NumbersFile, NUMBERS_FILE};
pub(super) use undo_file::UNDO_FILE;
use blocks::{BigChange, Undo};
use words::Dice;

/// Lines on the screen that are kept, and lines one job may write.
const MOST_LINES: usize = 1000;
const LINES_PER_JOB: u32 = 200;
/// Lists that call lists that call lists.
const DEEPEST: u8 = 8;
/// Commands one line can turn into.
const COMMANDS_PER_JOB: u32 = 10_000;
const MOST_JOBS: usize = 20;
const MOST_TIMERS: usize = 100;
pub(super) const MOST_LISTS: usize = 50;
pub(super) const LONGEST_LINE: usize = 1000;
/// Time a frame may spend on jobs.
const PATIENCE: std::time::Duration = std::time::Duration::from_millis(5);
const SAVED_LATELY: f64 = 10.0;
/// See "Nothing flashes".
const CALM_SECONDS: f64 = 0.4;
/// After the last command the sky, and the brake on the picture, stay careful for so long.
const CAREFUL_SECONDS: f64 = 15.0;
/// When frames take longer than this no more creatures come, unless the player insists.
const TOO_SLOW: std::time::Duration = std::time::Duration::from_secs(1);
/// So many come through the door in a frame. Twice as many creatures are four times the work,
/// so with more at once the game would stand still before anybody has noticed anything.
const THROUGH_THE_DOOR: u64 = 200;
const NO_MERCY: u64 = 5000;

/// What a line on the screen is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineKind {
    /// What a command says.
    Said = 0,
    /// What the player typed.
    Typed = 1,
    /// Something did not work.
    Wrong = 2,
    /// The terminal itself has something to say.
    Note = 3,
    /// Everything before this is wiped away.
    Cleared = 4,
}

pub struct Line {
    pub number: u64,
    pub kind: LineKind,
    pub text: String,
}

/// A line that is being done.
struct Job {
    /// The next command is the last one here.
    todo: Vec<Step>,
    /// The world was saved for this one.
    saved: bool,
    typed: bool,
    lines_left: u32,
    commands_left: u32,
}

enum Step {
    Do { what: String, depth: u8 },
    Again { times: u64, what: String, depth: u8 },
}

/// Creatures on their way into the world.
struct Pour {
    left: u64,
    came: u64,
    kind: Option<String>, // None: any
    /// The player was told how slow it is, and wants them all.
    no_mercy: bool,
}

pub(super) struct Terminal {
    lines: VecDeque<Line>,
    next_line: u64,
    /// The player's own commands: name, and what it does.
    pub(super) lists: BTreeMap<String, String>,
    jobs: VecDeque<Job>,
    timers: Vec<(f64, String)>,
    now: f64,
    ticks: u64,
    dice: Dice,
    saving_for_job: Option<u64>,
    saved_at: f64,
    /// When the picture was changed last, and in which tick.
    changed_at: (f64, u64),
    careful_until: f64,
    pours: VecDeque<Pour>,
    /// Creatures that would make the game too slow, until the player insists.
    outside: VecDeque<Pour>,
    last_tick: Option<std::time::Instant>,
    last_frame: std::time::Duration,
    big: Option<BigChange>,
    pub(super) undos: Vec<Undo>,
    /// The folder does not have them as they are now. And: it has a file for them.
    pub(super) undos_unsaved: bool,
    pub(super) undos_in_save: bool,
    /// While a command that must be undoable runs: chunks as they were before it.
    pub(super) before: Option<HashMap<ChunkCoord, PaletteChunk>>,
    marks: [Option<IVec3>; 2],
    clipboard: Option<blocks::Copied>,
    /// Numbers that were changed when the game stopped by accident. They are off.
    pub(super) offered: Vec<(String, f64)>,
    pub(super) file: NumbersFile,
}

impl Terminal {
    pub(super) fn new() -> Terminal {
        Terminal {
            lines: VecDeque::new(),
            next_line: 1,
            lists: BTreeMap::new(),
            jobs: VecDeque::new(),
            timers: Vec::new(),
            now: 0.0,
            ticks: 0,
            dice: Dice::new(1),
            saving_for_job: None,
            saved_at: f64::MIN,
            changed_at: (f64::MIN, 0),
            careful_until: f64::MIN,
            pours: VecDeque::new(),
            outside: VecDeque::new(),
            last_tick: None,
            last_frame: std::time::Duration::ZERO,
            big: None,
            undos: Vec::new(),
            undos_unsaved: false,
            undos_in_save: false,
            before: None,
            marks: [None; 2],
            clipboard: None,
            offered: Vec::new(),
            file: NumbersFile::default(),
        }
    }

    /// Into another world: what is on the screen stays there, everything else begins anew.
    pub(super) fn for_another_world(self) -> Terminal {
        Terminal { lines: self.lines, next_line: self.next_line, ..Terminal::new() }
    }

    fn clear(&mut self) {
        self.lines.clear();
        self.lines.push_back(Line { number: self.next_line, kind: LineKind::Cleared, text: String::new() });
        self.next_line += 1;
    }

    fn say(&mut self, kind: LineKind, text: &str) {
        for text in text.lines() {
            // Letters, figures and signs. Nothing that could paint the screen black and white.
            let text = text.chars().filter(|c| !c.is_control() && !words::is_paint(*c)).take(400).collect();
            self.lines.push_back(Line { number: self.next_line, kind, text });
            self.next_line += 1;
        }
        while self.lines.len() > MOST_LINES {
            self.lines.pop_front();
        }
    }
}

impl<'c> World<'c> {
    // ---- for the screen ----------------------------------------------------------

    /// The player typed this.
    pub fn terminal_type(&mut self, line: &str) {
        let line: String = line.chars().filter(|c| !c.is_control()).take(LONGEST_LINE).collect();
        let line = line.trim();
        self.terminal.say(LineKind::Typed, line);
        match line.split_whitespace().next().unwrap_or("").to_lowercase().as_str() {
            "" => return,
            "stop" => return self.terminal_stop(), // now, not when everything else is done
            _ => {}
        }
        if self.terminal.jobs.len() >= MOST_JOBS {
            return self.terminal.say(LineKind::Wrong, "One thing after the other! `stop` makes me drop everything.");
        }
        self.terminal.careful_until = self.terminal.now + CAREFUL_SECONDS;
        self.add_job(line, true);
        self.do_jobs(false);
    }

    /// The lines after this one.
    pub fn terminal_lines(&self, after: u64) -> impl Iterator<Item = &Line> {
        self.terminal.lines.iter().filter(move |l| l.number > after)
    }

    /// Something of the terminal is still going on.
    pub fn terminal_is_busy(&self) -> bool {
        let t = &self.terminal;
        !t.jobs.is_empty() || !t.timers.is_empty() || !t.pours.is_empty() || t.big.is_some()
    }

    /// Numbers that are not normal, and numbers that wait to be put back.
    pub fn numbers_changed(&self) -> usize {
        self.numbers.how_many_changed()
    }
    pub fn numbers_offered(&self) -> usize {
        self.terminal.offered.len()
    }

    /// Whoever paints the picture has to look out that it does not flash: nothing about this
    /// world can be taken for granted. True as long as any number is changed, while commands
    /// run and a while after them. No command can change this.
    pub fn must_be_calm(&self) -> bool {
        self.anything_goes() || self.sky.is_catching_up()
    }

    /// Changed numbers, or a command that is running or ran a moment ago.
    pub(super) fn anything_goes(&self) -> bool {
        self.terminal_is_busy() || self.terminal.now < self.terminal.careful_until || !self.numbers.all_normal()
    }

    // ---- jobs ----------------------------------------------------------------------

    fn add_job(&mut self, line: &str, typed: bool) {
        self.terminal.jobs.push_back(Job {
            todo: vec![Step::Do { what: line.to_string(), depth: 0 }],
            saved: false,
            typed,
            lines_left: LINES_PER_JOB,
            commands_left: COMMANDS_PER_JOB,
        });
    }

    fn terminal_stop(&mut self) {
        let t = &mut self.terminal;
        let busy = !t.jobs.is_empty() || !t.timers.is_empty() || !t.pours.is_empty() || t.big.is_some();
        t.jobs.clear();
        t.timers.clear();
        t.pours.clear();
        t.outside.clear();
        self.stop_big_change();
        self.terminal.say(LineKind::Said, if busy { "Stopped." } else { "Nothing is running. All quiet." });
    }

    /// Once a frame, before anything else happens in the world. `dt` is 0 in a paused game:
    /// then nothing goes on by itself, but what a button of the pause menu asks for is done.
    pub(super) fn terminal_tick(&mut self, dt: f64) {
        let since = self.terminal.last_tick.replace(std::time::Instant::now()).map(|t| t.elapsed());
        self.terminal.last_frame = since.unwrap_or_default();
        self.terminal.now += dt;
        self.terminal.ticks += 1;
        if dt > 0.0 {
            let now = self.terminal.now;
            let (due, later) = std::mem::take(&mut self.terminal.timers).into_iter().partition(|t| t.0 <= now);
            self.terminal.timers = later;
            let due: Vec<(f64, String)> = due;
            for (_, what) in due {
                self.add_job(&what, false);
            }
            self.let_creatures_in();
        }
        self.do_jobs(dt == 0.0);
    }

    fn do_jobs(&mut self, paused: bool) {
        let start = std::time::Instant::now();
        while start.elapsed() < PATIENCE {
            if self.terminal.big.is_some() {
                if !self.go_on_with_big_change(PATIENCE) {
                    return;
                }
                continue;
            }
            let Some(job) = self.terminal.jobs.front_mut() else { return };
            let Some(step) = job.todo.pop() else {
                self.terminal.jobs.pop_front();
                continue;
            };
            let (what, depth) = match step {
                Step::Do { what, depth } => (what, depth),
                Step::Again { times: 0, .. } => continue,
                Step::Again { times, what, depth } => {
                    job.todo.push(Step::Again { times: times - 1, what: what.clone(), depth });
                    (what, depth)
                }
            };
            if job.commands_left == 0 {
                let most = words::count(COMMANDS_PER_JOB.into());
                self.fail_job(&format!("That was {most} commands from one line. My fingers hurt, so I stopped."));
                continue;
            }
            job.commands_left -= 1;
            match self.do_line(&what, depth, paused) {
                Done::Yes => {}
                Done::Wait => {
                    // The same again next frame.
                    if let Some(job) = self.terminal.jobs.front_mut() {
                        job.commands_left += 1;
                        job.todo.push(Step::Do { what, depth });
                    }
                    return;
                }
                Done::No(why) => self.fail_job(&why),
            }
        }
    }

    fn fail_job(&mut self, why: &str) {
        self.terminal.jobs.pop_front();
        self.terminal.say(LineKind::Wrong, why);
    }

    /// What a command has to say.
    fn answer(&mut self, text: &str) {
        let many = text.lines().count() as u32;
        let Some(job) = self.terminal.jobs.front_mut() else { return };
        if job.lines_left == 0 {
            return;
        }
        // A long list that somebody asked for is fine. The same thing two hundred times is not.
        job.lines_left = job.lines_left.saturating_sub(if job.typed && many > 1 { 1 } else { many });
        let enough = job.lines_left == 0;
        self.terminal.say(LineKind::Said, text);
        if enough {
            self.terminal.say(LineKind::Note, "... and so on. I stopped writing it all down.");
        }
    }

    /// One command, or several with `;` between them.
    fn do_line(&mut self, what: &str, depth: u8, paused: bool) -> Done {
        let what = what.trim();
        if depth > DEEPEST {
            return Done::No(format!("Lists in lists in lists... I get dizzy after {DEEPEST} of them."));
        }
        if let Some((name, commands)) = self.new_list(what) {
            if self.guest {
                return Done::No(commands::NOT_AS_A_GUEST.into());
            }
            return match self.save_list(&name, &commands) {
                Ok(text) => {
                    self.answer(&text);
                    Done::Yes
                }
                Err(why) => Done::No(why),
            };
        }
        if what.contains(';') {
            let Some(job) = self.terminal.jobs.front_mut() else { return Done::Yes };
            for part in what.split(';').rev().filter(|p| !p.trim().is_empty()) {
                job.todo.push(Step::Do { what: part.trim().to_string(), depth });
            }
            return Done::Yes;
        }
        let (first, rest) = words::first_word(what);
        match first.as_str() {
            "" => return Done::Yes,
            "repeat" => return self.repeat(rest, depth).map_or_else(Done::No, |()| Done::Yes),
            "after" => return self.after(rest).map_or_else(Done::No, |()| Done::Yes),
            _ => {}
        }
        if let Some(list) = self.terminal.lists.get(&first).cloned() {
            if let Some(job) = self.terminal.jobs.front_mut() {
                job.todo.push(Step::Do { what: list, depth: depth + 1 });
            }
            return Done::Yes;
        }
        let Some((command, args)) = self.which_command(&first, rest) else {
            return Done::No(self.unknown(&first));
        };
        if self.guest && command.writes {
            return Done::No(commands::NOT_AS_A_GUEST.into());
        }
        if command.visible && !paused && !self.picture_may_change() {
            return Done::Wait;
        }
        let mut unsaved = None;
        if command.careful {
            // These two are about what is there now, and not when the line began.
            match self.saved_for_job(matches!(command.name, "save" | "crash")) {
                Ok(true) => {}
                Ok(false) => return Done::Wait,
                Err(why) if commands::is_a_way_back(command.name, &args, rest) => unsaved = Some(why),
                Err(why) => return Done::No(format!("I save the world before something like this, and that did not work: {why} So I did nothing.")),
            }
        }
        let mut words = args;
        if command.name == "help" {
            words.extend(rest.split_whitespace().map(str::to_lowercase)); // `help rand` is a question, and no dice
        } else {
            match words::split(rest, &mut self.terminal.dice) {
                Ok(more) => words.extend(more),
                Err(why) => return Done::No(why),
            }
        }
        if command.writes {
            self.terminal.careful_until = self.terminal.now + CAREFUL_SECONDS;
        }
        if command.visible {
            self.terminal.changed_at = (self.terminal.now, self.terminal.ticks);
        }
        if let Some(why) = unsaved {
            self.terminal.say(LineKind::Note, &format!("I could not save the world first: {why}"));
        }
        match (command.run)(self, &words) {
            Ok(text) => {
                self.answer(&text);
                Done::Yes
            }
            Err(why) => Done::No(why),
        }
    }

    /// The command, and what it gets before the rest: `gravity` is `get gravity`, and
    /// `gravity 5` is `set gravity 5`.
    fn which_command(&self, first: &str, rest: &str) -> Option<(&'static commands::Command, Vec<String>)> {
        let find = |name: &str| commands::COMMANDS.iter().find(|c| c.name == name);
        if let Some(c) = find(first) {
            return Some((c, Vec::new()));
        }
        self.get_number(first)?;
        Some((find(if rest.is_empty() { "get" } else { "set" })?, vec![first.to_string()]))
    }

    fn unknown(&self, first: &str) -> String {
        let mut all: Vec<String> = commands::names();
        all.extend(self.terminal.lists.keys().cloned());
        all.extend(self.all_number_names());
        match words::closest(first, &all) {
            Some(close) => format!("I don't know `{first}`. Did you mean `{close}`?"),
            None => format!("I don't know `{first}`. `help` shows what I can do."),
        }
    }

    /// Has the picture been left alone for long enough? Everything in one frame is one change.
    fn picture_may_change(&self) -> bool {
        let (at, tick) = self.terminal.changed_at;
        tick == self.terminal.ticks || self.terminal.now - at >= CALM_SECONDS
    }

    /// Ok(true): the world is saved for the job that is running. Ok(false): not yet. Err: why not.
    fn saved_for_job(&mut self, anew: bool) -> Result<bool, String> {
        let Some(job) = self.terminal.jobs.front() else { return Ok(true) };
        if !anew && (job.saved || (!job.typed && self.terminal.now - self.terminal.saved_at < SAVED_LATELY)) {
            return Ok(true);
        }
        let Some(id) = self.terminal.saving_for_job else {
            // One that is being written already may hold less than what is here now.
            if self.is_saving() {
                let _ = self.look_after_saving();
                return Ok(false);
            }
            let id = self.start_saving()?;
            self.terminal.saving_for_job = Some(id);
            return Ok(false);
        };
        let _ = self.look_after_saving();
        let Some(result) = self.how_was_save(id) else { return Ok(false) };
        self.terminal.saving_for_job = None;
        result?;
        self.terminal.saved_at = self.terminal.now;
        if let Some(job) = self.terminal.jobs.front_mut() {
            job.saved = true;
        }
        Ok(true)
    }

    // ---- lists, repeat, after ----------------------------------------------------------

    /// `party = spawn 10 frog; time night`
    fn new_list(&self, line: &str) -> Option<(String, String)> {
        let (name, commands) = line.split_once('=')?;
        let name = name.trim().to_lowercase();
        let one_word = !name.is_empty() && !name.contains(|c: char| c.is_whitespace() || c == ';');
        // `gravity = 5` is a number that gets a value.
        (one_word && self.get_number(&name).is_none()).then(|| (name, commands.trim().to_string()))
    }

    fn save_list(&mut self, name: &str, commands: &str) -> Result<String, String> {
        if commands::names().iter().any(|c| c == name) {
            return Err(format!("`{name}` is a command already. Take another name."));
        }
        if name.len() > 30 || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            return Err("A name is one word out of letters and figures, 30 at most.".into());
        }
        if name.parse::<f64>().is_ok() {
            return Err("That is a number, not a name.".into());
        }
        if commands.is_empty() {
            return self.forget_list(name);
        }
        if self.terminal.lists.len() >= MOST_LISTS && !self.terminal.lists.contains_key(name) {
            return Err(format!("You have {MOST_LISTS} names already. `forget` one first."));
        }
        self.terminal.lists.insert(name.to_string(), commands.to_string());
        Ok(format!("Good. From now on `{name}` does that."))
    }

    pub(super) fn forget_list(&mut self, name: &str) -> Result<String, String> {
        match self.terminal.lists.remove(name) {
            Some(_) => Ok(format!("`{name}`? Never heard of it. (Forgotten.)")),
            None => Err(format!("There is no `{name}` to forget. `names` shows yours.")),
        }
    }

    fn repeat(&mut self, rest: &str, depth: u8) -> Result<(), String> {
        let (times, what) = words::number_and_rest(rest, &mut self.terminal.dice)
            .map_err(|why| format!("{why} Like this: repeat 10 spawn frog"))?;
        if what.is_empty() {
            return Err("Repeat what? Like this: repeat 10 spawn frog".into());
        }
        if times < 0.0 {
            return Err("Fewer than zero times? I would have to un-do it, and that is `undo`.".into());
        }
        let times = times.round().min(1e9) as u64;
        let what = what.to_string();
        if let Some(job) = self.terminal.jobs.front_mut() {
            job.todo.push(Step::Again { times, what, depth });
        }
        Ok(())
    }

    fn after(&mut self, rest: &str) -> Result<(), String> {
        let (seconds, what) = words::seconds_and_rest(rest, &mut self.terminal.dice)
            .map_err(|why| format!("{why} Like this: after 5s boom 3"))?;
        if what.is_empty() {
            return Err("After that, what? Like this: after 5s boom 3".into());
        }
        if seconds < 0.0 {
            return Err("I can't do things in the past. Yet.".into());
        }
        if self.terminal.timers.len() >= MOST_TIMERS {
            return Err(format!("{MOST_TIMERS} things are waiting already. `stop` drops them all."));
        }
        // A list may start itself again this way: that is a clock, and not a list in a list.
        self.terminal.timers.push((self.terminal.now + seconds.clamp(0.1, 3600.0), what.to_string()));
        Ok(())
    }

    // ---- creatures by the thousand -------------------------------------------------------

    fn let_creatures_in(&mut self) {
        let Some(mut pour) = self.terminal.pours.pop_front() else { return };
        if self.terminal.last_frame > TOO_SLOW && !pour.no_mercy {
            self.terminal.outside.push_back(pour);
            self.terminal.outside.append(&mut self.terminal.pours);
            let here = words::count(self.creatures.len() as u64);
            let left = words::count(self.terminal.outside.iter().map(|p| p.left).fold(0, u64::saturating_add));
            self.terminal.say(LineKind::Note, &format!(
                "{here} are here, and the game can hardly move. The other {left} wait outside.\n`spawn more` lets them in anyway. `kill all` lets you breathe."));
            return;
        }
        let some = pour.left.min(if pour.no_mercy { NO_MERCY } else { THROUGH_THE_DOOR });
        for _ in 0..some {
            pour.came += u64::from(self.spawn_called(pour.kind.as_deref()));
        }
        pour.left -= some;
        if pour.left > 0 {
            self.terminal.pours.push_front(pour);
        } else if pour.came > 1000 {
            let came = words::count(pour.came);
            self.terminal.say(LineKind::Note, &format!("All {came} are here."));
        }
    }
}

#[cfg(test)]
mod tests;

enum Done {
    Yes,
    /// Not in this frame.
    Wait,
    No(String),
}
