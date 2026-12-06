//! Back to the Future easter egg: port of scripts/EasterEgg.gd.
//! LinkmeetupBBS #9 is BTTF-themed: keying "88" or "OUTATIME" on the main
//! menu plays the time jump over the menu; any key or a telegraph key press
//! skips it once the jump has happened.

pub const ACCEL: f64 = 3.2;
pub const FLASH: f64 = 0.45;
pub const TRAILS: f64 = 1.6;
pub const MIN_SHOW: f64 = ACCEL + 1.0;
pub const DURATION: f64 = 13.0;
pub const CODES: [&str; 2] = ["88", "OUTATIME"];

pub struct EasterEgg {
    pub trigger: String,
    start_time: f64,
    /// The white-flash moment already drove the CRT glitch.
    pub glitched: bool,
    playing: bool,
}

impl Default for EasterEgg {
    fn default() -> Self {
        Self::new()
    }
}

impl EasterEgg {
    pub fn new() -> Self {
        Self {
            trigger: String::new(),
            start_time: 0.0,
            glitched: false,
            playing: false,
        }
    }

    pub fn is_playing(&self) -> bool {
        self.playing
    }

    pub fn play(&mut self, code: &str, now: f64) {
        self.trigger = code.to_string();
        self.playing = true;
        self.start_time = now;
        self.glitched = false;
    }

    /// Skip once the jump has happened; returns true when it stopped.
    pub fn skip(&mut self, now: f64) -> bool {
        if self.t(now) >= MIN_SHOW {
            self.playing = false;
            return true;
        }
        false
    }

    pub fn stop(&mut self) {
        self.playing = false;
    }

    pub fn t(&self, now: f64) -> f64 {
        now - self.start_time
    }
}
