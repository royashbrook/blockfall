//! A player who knows nothing (#364): goes where the gold marker is and puts down what is in
//! hand there. Everything it knows is in the frame and in the marker, like for a child in
//! front of the screen. It looks around, aims badly, and stops to see what happened.
#![allow(dead_code)]
use super::party::*;
use bfcore::abi::*;
use bfcore::ffi::*;

pub const TICK: f64 = 0.05;

pub struct Kid {
    pub game: Game,
    pub dice: Dice,
    pub seconds: f64,
    pub hud: bf_hud_state,
    pub local_sat: f32,
    wait: f64,
    stuck: f64,
    dodge: f64,
    side: f32,
    last: (f32, f32),
    /// Forgets what it was doing, looks at other things, runs off, and clicks before it aims.
    pub dawdles: bool,
    stroll: f64,
    heading: f32,
    /// The least distance to the marker so far, which marker, and for how long it got no less.
    least: (f32, i32, f64),
}

pub fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]).into_owned()
}

impl Kid {
    pub fn new_world(name: &str, seed: u64) -> Kid {
        let game = Game::open(&scratch(name), bf_game_mode::BF_MODE_SURVIVAL, 4);
        assert_eq!(unsafe { bf_world_new(game.e, seed) }, bf_result::BF_OK);
        Kid::sits_down(game, seed)
    }

    /// Another day, in the world of a folder.
    pub fn comes_back(dir: &str, seed: u64) -> Kid {
        let game = Game::open(dir, bf_game_mode::BF_MODE_SURVIVAL, 4);
        assert_eq!(unsafe { bf_world_load(game.e) }, bf_result::BF_OK);
        Kid::sits_down(game, seed)
    }

    fn sits_down(game: Game, seed: u64) -> Kid {
        game.w().debug_set_sync_streaming(true);
        let mut kid = Kid {
            game, dice: Dice(seed | 1), seconds: 0.0, hud: unsafe { std::mem::zeroed() }, local_sat: 0.0,
            wait: 4.0, // reading, and looking at the village
            stuck: 0.0, dodge: 0.0, side: 1.0, last: (0.0, 0.0),
            dawdles: false, stroll: 0.0, heading: 0.0, least: (f32::MAX, 0, 0.0),
        };
        kid.look();
        kid
    }

    fn random(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.dice.below(10_000) as f32 / 10_000.0
    }

    pub fn marker(&self) -> Option<bf_quest_target> {
        unsafe {
            let mut t: bf_quest_target = std::mem::zeroed();
            (bf_quest_target_get(self.game.e, &mut t) == 1).then_some(t)
        }
    }

    /// Take a frame, as the screen would.
    pub fn look(&mut self) {
        unsafe {
            let mut f: bf_render_frame = std::mem::zeroed();
            bf_frame_acquire_render(self.game.e, &mut f);
            self.hud = f.hud;
            self.local_sat = f.camera.local_sat;
            bf_frame_end(self.game.e);
        }
    }

    pub fn step(&mut self, input: &bf_frame_input) {
        unsafe { bf_frame_begin(self.game.e, input, TICK) };
        self.seconds += TICK;
        self.look();
    }

    pub fn act(&self, kind: bf_action_kind, arg: i32) {
        unsafe { bf_input_action(self.game.e, &bf_action { kind, arg_i: arg, arg_j: 0, arg_k: 0 }) };
    }

    pub fn torches(&self) -> i32 {
        let held = self.hud.hotbar[self.hud.selected_slot as usize];
        if held.item == self.game.w().debug_item_id("torch") { i32::from(held.count) } else { 0 }
    }

    /// One moment of play: towards the marker, and there a click.
    pub fn play(&mut self) {
        let mut input: bf_frame_input = unsafe { std::mem::zeroed() };
        if self.wait > 0.0 {
            self.wait -= TICK;
            if self.dawdles {
                input.look_yaw_delta = self.heading * 0.05; // looking around meanwhile
            }
            return self.step(&input);
        }
        if self.stroll > 0.0 {
            // Off to somewhere else, jumping for fun, and a click now and then.
            self.stroll -= TICK;
            input.look_yaw_delta = self.heading * 0.02;
            input.move_forward = 1.0;
            input.jump = u8::from(self.dice.one_in(15));
            if self.dice.one_in(60) {
                self.act(bf_action_kind::BF_ACT_INTERACT, 0);
            }
            return self.step(&input);
        }
        // Not in a hole: there is only getting out.
        if self.dawdles && self.least.2 < 8.0 && self.dice.one_in(100) {
            // After every five seconds or so of doing it something else is more interesting.
            self.heading = self.random(-1.0, 1.0);
            if self.dice.one_in(3) {
                self.stroll = f64::from(self.random(3.0, 12.0));
            } else {
                self.wait = f64::from(self.random(3.0, 15.0));
            }
        }
        let Some(marker) = self.marker() else { return self.step(&input) };
        let (x, y, z, yaw) = self.game.w().get_player();
        let (dx, dz) = (marker.position.x - x, marker.position.z - z);
        let away = dx.hypot(dz);
        let off = (dx.atan2(dz) - yaw + 9.424_778).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        // Turning the head, not faster than a hand with a mouse, and never quite straight.
        let turn = (off + self.random(-0.06, 0.06)).clamp(-0.12, 0.12);
        input.look_yaw_delta = turn;
        if self.dawdles && away < 30.0 && off.abs() < 0.5 && self.dice.one_in(200) {
            // Too early, from too far, or at the sparks up in the air.
            let up = (marker.position.y + self.random(-1.0, 6.0) - y).atan2(away) + self.random(-0.2, 0.2);
            let (px, py, pz, _) = self.game.w().get_player();
            self.game.w().debug_set_camera(px, py, pz, yaw + off + self.random(-0.3, 0.3), up);
            self.step(&unsafe { std::mem::zeroed() });
            self.act(bf_action_kind::BF_ACT_INTERACT, 0);
            self.look();
            self.wait = f64::from(self.random(2.0, 8.0));
            self.heading = self.random(-0.5, 0.5);
            return;
        }
        if text(&marker.label) == "Torch" && away < 5.0 && self.dodge <= 0.0 {
            if off.abs() > 0.15 {
                return self.step(&input);
            }
            // At the feet of the sparks. Then a look at what it did.
            let mut down = (marker.position.y - y).atan2(away) + self.random(-0.05, 0.05);
            if self.dawdles && self.dice.one_in(3) {
                down += self.random(-0.5, 0.5); // beside it
            }
            let before = self.torches();
            let (px, py, pz, _) = self.game.w().get_player();
            self.game.w().debug_set_camera(px, py, pz, yaw + off, down);
            self.step(&unsafe { std::mem::zeroed() });
            self.act(bf_action_kind::BF_ACT_INTERACT, 0);
            self.look();
            self.wait = if self.torches() < before { f64::from(self.random(1.5, 4.0)) } else { 0.5 };
            if self.dawdles {
                self.wait *= 3.0; // look what it did!
                self.heading = self.random(-0.3, 0.3);
            }
            if self.torches() == before && !self.dawdles {
                // Something is in the way. A step back or aside helps.
                self.dodge = 0.6;
                self.wait = 0.0;
            }
            let (px, py, pz, yaw) = self.game.w().get_player();
            self.game.w().debug_set_camera(px, py, pz, yaw, -0.2);
            return;
        }
        if self.dodge > 0.0 {
            self.dodge -= TICK;
            input.move_strafe = self.side;
            input.move_forward = -0.3;
        } else if off.abs() < 0.6 {
            input.move_forward = 1.0;
        }
        // In a hole or before a wall: after a while anybody digs. Two blocks, about three seconds.
        let which = marker.position.x as i32;
        if away < self.least.0 - 1.0 || which != self.least.1 {
            self.least = (away, which, 0.0);
        }
        self.least.2 += TICK;
        if self.least.2 > 12.0 {
            let (ax, az) = (x + dx / away.max(0.1), z + dz / away.max(0.1));
            for up in [0, 1, 2] {
                let at = ((ax.floor() as i32) & 32767, (y - 0.6).floor() as i32 + up, (az.floor() as i32) & 32767);
                self.game.w().debug_break(at.0, at.1, at.2);
            }
            self.game.w().debug_break(x.floor() as i32 & 32767, y as i32 + 1, z.floor() as i32 & 32767);
            self.least = (away, which, 9.0);
            self.wait = 3.0;
        }
        if self.hud.oxygen < 1.0 {
            input.jump = 1; // up for air
        }
        let moved = (x - self.last.0).hypot(z - self.last.1);
        self.last = (x, z);
        if input.move_forward > 0.0 && moved < 0.1 {
            self.stuck += TICK;
            input.jump = 1;
            if self.stuck > 1.0 {
                self.stuck = 0.0;
                self.dodge = f64::from(self.random(0.6, 1.8));
                self.side = if self.dice.one_in(2) { 1.0 } else { -1.0 };
            }
        } else if input.move_forward > 0.0 {
            self.stuck = 0.0;
        }
        self.step(&input);
    }

    pub fn message(&self) -> String { text(&self.hud.achievement_toast) }
    pub fn quest(&self) -> (u32, String) { (self.hud.active_quest_id, text(&self.hud.quest_objective)) }

    pub fn close(self) {
        let dir = self.game.dir.clone();
        self.game.close();
        let _ = std::fs::remove_dir_all(dir);
    }
}
