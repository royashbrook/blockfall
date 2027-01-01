//! Nothing flashes, whatever the numbers say (#368, docs/VISUAL_STYLE_GUIDE.md).
//!
//! Flashing light can cause seizures. With a day that takes a millisecond, or a loop that
//! switches the colour off and on, the picture would flash. So as soon as the terminal has had
//! its hands on a world, what the renderer gets to know about the sky, the weather, the colour
//! and the water comes from here: it follows the world, but slowly, and very fast days become
//! one steady glow. The renderer has a brake for the whole picture behind this. Nothing the
//! player can type reaches either of them.

use super::*;

/// Turns of the sun in a second that can be seen: one day in five seconds.
const FASTEST_SUN: f64 = 0.2;
/// Faster days than this are a glow, until they are slower than that again.
const GLOW_FROM: f64 = 0.15;
const GLOW_UNTIL: f64 = 0.10;
/// The time of day of the glow: warm light, a while after sunrise.
const GLOW: f64 = 0.055;
/// How much of these can change in a second.
const CLOUDS: f64 = 0.25;
const COLOUR: f64 = 0.6;
/// Seconds until one of these three may turn around again. Slow swings back and forth add up,
/// and near the horizon a small one is a big change.
const TURN_WAITS: f64 = 1.0;
/// Seconds until rain may begin or stop again, and until the eyes may leave the water again.
const RAIN_WAITS: f64 = 2.0;
const WATER_WAITS: f64 = 0.5;

/// Something that is one thing or another. It changes at most every so many seconds, like
/// `Calm` in Renderer.swift.
#[derive(Clone, Copy, Default)]
struct Calm {
    shown: bool,
    since: f64,
}

impl Calm {
    fn follow(&mut self, wanted: bool, now: f64, wait: f64) {
        if wanted != self.shown && now - self.since >= wait {
            (self.shown, self.since) = (wanted, now);
        }
    }
}

/// Something that goes up and down. It is never fast, and turns around once in a while at most.
#[derive(Clone, Copy, Default)]
struct Slow {
    way: f64,
    turned: f64,
}

impl Slow {
    const READY: Slow = Slow { way: 0.0, turned: f64::MIN };

    /// How far it goes now, when it has `way` to go.
    fn step(&mut self, way: f64, most: f64, now: f64) -> f64 {
        let step = way.clamp(-most, most);
        if step.abs() > 1e-6 && step.signum() != self.way {
            if now - self.turned < TURN_WAITS {
                return 0.0;
            }
            (self.way, self.turned) = (step.signum(), now);
        }
        step
    }
}

/// What the renderer has to know about the world around the camera.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) struct Air {
    /// 0 to 1, see World::day_time.
    pub(super) phase: f32,
    pub(super) cover: f32,
    pub(super) rain: bool,
    pub(super) colour: f32,
    pub(super) water: bool,
}

#[derive(Default)]
pub(super) struct Sky {
    on: bool,
    /// It has seen the world, so there is a picture that could jump.
    began: bool,
    now: f64,
    phase: f64,
    sun: Slow,
    glows: bool,
    cover: f32,
    clouds: Slow,
    colour: f32,
    paint: Slow,
    rain: Calm,
    water: Calm,
}


impl Sky {
    /// Is the picture still on its way to how the world really is?
    pub(super) fn is_catching_up(&self) -> bool {
        self.on
    }

    /// One frame of `dt` seconds, in which the sun has made so many turns.
    fn follow(&mut self, real: Air, turns: f64, dt: f64, careful: bool) {
        if (!careful && !self.on) || !self.began {
            // The game as it always was. Remember where it is, in case that changes.
            (self.began, self.on) = (true, careful);
            self.phase = real.phase.into();
            (self.sun, self.clouds, self.paint) = (Slow::READY, Slow::READY, Slow::READY);
            (self.cover, self.colour) = (real.cover, real.colour);
            self.rain = Calm { shown: real.rain, since: f64::MIN };
            self.water = Calm { shown: real.water, since: f64::MIN };
            return;
        }
        self.on = true;
        self.now += dt;
        let speed = turns.abs() / dt.max(1e-6);
        self.glows = speed > if self.glows { GLOW_UNTIL } else { GLOW_FROM };
        let wanted = if self.glows { GLOW } else { real.phase.into() };
        // The short way around.
        let way = (wanted - self.phase + 0.5).rem_euclid(1.0) - 0.5;
        self.phase = (self.phase + self.sun.step(way, FASTEST_SUN * dt, self.now)).rem_euclid(1.0);
        let (clouds, paint) = (f64::from(real.cover - self.cover), f64::from(real.colour - self.colour));
        self.cover += self.clouds.step(clouds, CLOUDS * dt, self.now) as f32;
        self.colour += self.paint.step(paint, COLOUR * dt, self.now) as f32;
        self.rain.follow(real.rain, self.now, RAIN_WAITS);
        self.water.follow(real.water, self.now, WATER_WAITS);
        let there = way.abs() < 1e-4 && clouds.abs() < 1e-3 && paint.abs() < 1e-3;
        if !careful && !self.glows && there && self.rain.shown == real.rain && self.water.shown == real.water {
            self.on = false;
        }
    }

    pub(super) fn shown(&self, real: Air) -> Air {
        if !self.on {
            return real;
        }
        Air { phase: self.phase as f32, cover: self.cover, rain: self.rain.shown, colour: self.colour, water: self.water.shown }
    }
}

impl<'c> World<'c> {
    /// The air as it really is. `eye` is where the camera is.
    pub(super) fn air(&self, eye: V3) -> Air {
        let (cover, rain) = self.weather_now();
        let at = IVec3 { x: Self::ifloor(eye.x), y: Self::ifloor(eye.y), z: Self::ifloor(eye.z) };
        Air { phase: Self::day_time(self.world_clock), cover, rain, colour: self.colour_here, water: self.block_at(at) == WATER }
    }

    /// Once a frame, with the seconds on the wall and what the clock of the world did in them.
    pub(super) fn keep_the_sky_calm(&mut self, dt: f64, clock: f64) {
        let careful = self.anything_goes();
        if !careful && !self.sky.on {
            self.sounds_left = MOST_SOUNDS;
        } else {
            self.sounds_left = (self.sounds_left + MOST_SOUNDS * dt as f32).min(MOST_SOUNDS);
        }
        let real = self.air(self.pos);
        self.sky.follow(real, (self.world_clock - clock) / Self::DAY_CYCLE_SECS, dt.min(0.1), careful);
    }

    /// The game never gets louder than it is: with wild numbers only so many sounds a second.
    pub(super) fn may_sound(&mut self) -> bool {
        if !self.must_be_calm() {
            return true;
        }
        let some = self.sounds_left >= 1.0;
        if some {
            self.sounds_left -= 1.0;
        }
        some
    }
}

/// Sounds in a second, as many as in a wild minute of the normal game.
pub(super) const MOST_SOUNDS: f32 = 12.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// How often it gets a lot brighter or darker in the busiest second. The light of the sun
    /// goes with its height.
    fn jumps(frames: impl Iterator<Item = (Air, f64)>) -> usize {
        let mut sky = Sky::default();
        sky.follow(Air { colour: 1.0, ..Air::default() }, 0.0, 0.0, false);
        let (mut turn, mut up, mut times, mut now, mut most) = (0.25f64, 0, Vec::new(), 0.0, 0);
        for (real, turns) in frames {
            now += 1.0 / 60.0;
            sky.follow(real, turns, 1.0 / 60.0, true);
            let air = sky.shown(real);
            let sun = ((f64::from(air.phase) * std::f64::consts::TAU).sin() + 0.25).clamp(0.0, 1.0);
            let light = sun * f64::from(1.0 - air.cover * 0.5) * f64::from(0.6 + air.colour * 0.4);
            if (light - turn).abs() >= 0.1 && (light > turn) != (up == 1) {
                up = if light > turn { 1 } else { -1 };
                times.push(now);
                turn = light;
            } else if (light > turn) == (up == 1) {
                turn = light;
            }
            times.retain(|t| now - t < 1.0);
            most = most.max(times.len());
        }
        most
    }

    #[test]
    fn whatever_the_clock_does_the_light_never_flashes() {
        // From slow to a billion times faster, forwards and backwards.
        for speed in [1.0, 100.0, 200.0, 300.0, 1000.0, 5000.0, 86_400.0, 1e6, 1e9, 1e12, -300.0, -1e9] {
            let turns = speed / 1440.0 / 60.0;
            let film = (0..1200).map(|i| (Air { phase: (f64::from(i) * turns).rem_euclid(1.0) as f32, colour: 1.0, ..Air::default() }, turns));
            let n = jumps(film);
            assert!(n <= 2, "time.speed {speed}: {n} jumps in one second");
        }
        // Everything back and forth in every frame.
        let film = (0..1200).map(|i| {
            let on = i % 2 == 0;
            let b = f32::from(u8::from(on));
            (Air { phase: 0.25 + 0.5 * b, cover: b, rain: on, colour: b, water: on }, 0.5)
        });
        assert!(jumps(film) <= 2);
        // From noon to midnight and back every so many frames, and the clock stands still between.
        for every in [1, 2, 3, 6, 10, 20, 24] {
            let film = (0..1200).map(|i| {
                let b = f32::from(u8::from(i / every % 2 == 0));
                (Air { phase: 0.75 - 0.5 * b, cover: 1.0 - b, colour: b, ..Air::default() }, if i % every == 0 { 0.5 } else { 0.0 })
            });
            let n = jumps(film);
            assert!(n <= 3, "noon and midnight every {every} frames: {n} jumps in one second");
        }
    }

    #[test]
    fn very_fast_days_are_one_steady_glow() {
        let mut sky = Sky::default();
        let mut seen = Vec::new();
        for i in 0..1200u32 {
            let phase = f64::from(i * 7919 % 1000) / 1000.0;
            sky.follow(Air { phase: phase as f32, ..Air::default() }, 1e6, 1.0 / 60.0, true);
            seen.push(sky.shown(Air::default()).phase);
        }
        assert!(seen[600..].iter().all(|p| *p == GLOW as f32), "after a while nothing moves any more");
    }

    #[test]
    fn a_normal_game_gets_the_sky_as_it_is() {
        let mut sky = Sky::default();
        for i in 0..100 {
            let real = Air { phase: (i % 7) as f32 / 7.0, cover: (i % 3) as f32 / 3.0, rain: i % 2 == 0, colour: 0.3, water: i % 5 == 0 };
            sky.follow(real, 0.5, 1.0 / 60.0, false);
            assert_eq!(sky.shown(real), real);
        }
        // And after wild times it is that again.
        sky.follow(Air { phase: 0.9, ..Air::default() }, 0.0, 0.1, true);
        let real = Air { phase: 0.5, ..Air::default() };
        (0..100).for_each(|_| sky.follow(real, 0.0, 0.1, false));
        assert!(!sky.is_catching_up());
    }
}
