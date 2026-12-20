//! The ether: port of Radio.gd's station scheduling plus the receiver
//! state Main.gd's ether monitor reads. Two distant stations take turns
//! sending HISTORIC_TRAFFIC in Morse; the port pre-renders a small pool
//! of station phrases during AudioInit (rendering a CW sound on a
//! transition frame stalls the Pi, see AudioInit) and picks from the pool
//! at transmit time, as Radio._transmit picks freq/wpm/message.
//!
//! S-meter level: the port has no AudioServer, so ether_level_db() is
//! computed analytically from the playing stations' envelopes (documented
//! on level_db below).

use std::collections::VecDeque;

use macroquad::audio::{play_sound, stop_sound, PlaySoundParams};

use crate::audio::StationPhrase;
use crate::rng::Rng;

pub const ETHER_DB: f64 = -14.0;
pub const ETHER_DUCK_DB: f64 = -6.0;
pub const HISS_DB: f64 = -6.0;
const HISS_PEAK_DB: f64 = -25.0; // measured post-band-pass, Radio.gd comment
const SIDETONE_HZ: f64 = 700.0;
const S_METER_HZ: f64 = 15.0;
const RETUNE_EVERY: (f64, f64) = (45.0, 90.0);
pub const PASSBAND: f64 = 0.34; // of the dial scale: what the receiver hears
const RX_WARM_SECONDS: f64 = 0.8;
const RX_COOL_SECONDS: f64 = 1.5;
const ETHER_LOG_SIZE: usize = 8;
pub const TAPE_LINES: usize = 3;

/// What the distant stations send (Radio.HISTORIC_TRAFFIC):
/// [year, who/where, text]. Text only uses characters Morse can encode.
pub const HISTORIC_TRAFFIC: [(&str, &str, &str); 18] = [
    ("1844", "S. MORSE, FIRST TELEGRAM", "WHAT HATH GOD WROUGHT"),
    ("1901", "MARCONI, TRANSATLANTIC", "S S S"),
    (
        "1905",
        "SHINANO MARU, TSUSHIMA",
        "ENEMY FLEET SIGHTED IN SQUARE 203",
    ),
    (
        "1909",
        "PEARY, NORTH POLE",
        "STARS AND STRIPES NAILED TO THE POLE",
    ),
    (
        "1912",
        "TITANIC",
        "CQD CQD SOS SOS DE MGY POSITION 41.46N 50.14W",
    ),
    (
        "1912",
        "AMUNDSEN, SOUTH POLE",
        "POLE ATTAINED 14-17 DECEMBER 1911 ALL WELL",
    ),
    ("1928", "AIRSHIP ITALIA, ARCTIC", "SOS ITALIA NOBILE"),
    ("1937", "AMELIA EARHART", "WE ARE ON THE LINE 157 337"),
    ("1941", "JAPANESE NAVY", "CLIMB MOUNT NIITAKA 1208"),
    ("1941", "PEARL HARBOR ATTACK", "TORA TORA TORA"),
    (
        "1941",
        "CINCPAC",
        "AIR RAID PEARL HARBOR X THIS IS NOT DRILL",
    ),
    (
        "1944",
        "BBC TO THE RESISTANCE",
        "LES SANGLOTS LONGS DES VIOLONS DE L AUTOMNE",
    ),
    (
        "1944",
        "NIMITZ TO HALSEY",
        "WHERE IS RPT WHERE IS TASK FORCE THIRTY FOUR RR THE WORLD WONDERS",
    ),
    (
        "1953",
        "EVEREST, CODED: SUMMIT",
        "SNOW CONDITIONS BAD ADVANCED BASE ABANDONED YESTERDAY AWAITING IMPROVEMENT",
    ),
    (
        "1969",
        "APOLLO 11",
        "HOUSTON TRANQUILITY BASE HERE THE EAGLE HAS LANDED",
    ),
    (
        "1997",
        "FRENCH NAVY, LAST CW",
        "CALLING ALL. THIS IS OUR LAST CRY BEFORE OUR ETERNAL SILENCE",
    ),
    ("1955", "HILL VALLEY CLOCK TOWER", "1.21 GIGAWATTS"),
    ("1985", "DOC BROWN", "GREAT SCOTT 88 MPH OUTATIME"),
];

/// Festive distant-station traffic enabled while `Theme::NewYear` is active.
pub const NEW_YEAR_TRAFFIC: [(&str, &str, &str); 2] = [
    ("2027", "NORTH POLE RELAY", "CQ CQ HAPPY NEW YEAR 2027"),
    ("2027", "ARCTIC WEATHER STN", "SNOW FALLING 73 TO ALL"),
];

fn db(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}

/// One station's schedule state (Radio's stations array items).
pub struct Station {
    /// End of the current transmission (0 = idle); Radio tracks
    /// player.playing, the port compares against the phrase length.
    until: f64,
    next: f64,
    base_db: f64,
    qsb: f64,
    /// Pool index of the phrase currently on the air.
    phrase: usize,
}

/// A reception the teleprinter is copying (Main.receptions items). The
/// station keeps its spot on the scale when the dial moves.
pub struct Reception {
    pub year: &'static str,
    pub source: &'static str,
    pub freq: f64,
    pub base_db: f64,
    pub start: f64,
    pub cut: Option<f64>,
    pub keying: Vec<(f64, f64)>,
    pub marks: Vec<(f64, String)>,
    pub scale_pos: f64,
}

/// Per-frame snapshot of the dial/paper inputs, computed once in
/// App::draw and shared by the frame key, the paper bake and the
/// monitor draw (previously each recomputed stations and lines —
/// three allocations sets per menu frame on the Pi).
pub struct EtherFrame {
    pub stations: Vec<(f32, bool)>,
    pub lines: Vec<EtherLine<'static>>,
}

impl EtherFrame {
    pub fn rx_active(&self) -> bool {
        self.stations.iter().any(|&(_, down)| down)
    }
}

/// One line of copied traffic for the paper (Main._ether_lines items).
pub struct EtherLine<'a> {
    pub year: &'a str,
    pub text: String,
    pub receiving: bool,
    pub source: &'a str,
}

/// The receiver/ether state: station scheduling, reception log, S-meter,
/// dial. Owned by App; updated once per frame in App::tick.
pub struct Ether {
    pub enabled: bool,
    festive: bool,
    phrases: Vec<StationPhrase>,
    stations: [Station; 2],
    receptions: VecDeque<Reception>,
    pub s_meter: f64,
    pub dial_pos: f64,
    /// 0 = cold, 1 = fully lit (Main.rx_glow).
    pub glow: f64,
    dial_target: f64,
    dial_next_retune: f64,
    s_meter_next: f64,
    last_phrase: i32,
    rng: Rng,
}

impl Ether {
    /// `enabled` matches Radio.enable_ether at boot (true in interactive
    /// runs, false for screenshot/golden runs where the reference capture
    /// harness disables the ether for a deterministic picture).
    pub fn new(phrases: Vec<StationPhrase>, now: f64, enabled: bool) -> Self {
        let mut ether = Self {
            enabled,
            festive: false,
            phrases,
            stations: [
                Station {
                    until: 0.0,
                    next: 0.0,
                    base_db: -6.0,
                    qsb: 0.0,
                    phrase: 0,
                },
                Station {
                    until: 0.0,
                    next: 0.0,
                    base_db: -6.0,
                    qsb: 0.0,
                    phrase: 0,
                },
            ],
            receptions: VecDeque::new(),
            s_meter: 0.0,
            dial_pos: 0.55,
            glow: if enabled { 1.0 } else { 0.0 },
            dial_target: 0.55,
            dial_next_retune: 0.0,
            s_meter_next: 0.0,
            last_phrase: -1,
            rng: Rng::from_entropy(),
        };
        ether.arm(now);
        ether
    }

    /// Install the pre-rendered phrase pool once audio init finishes and
    /// (re)schedule the stations (Radio._ready): first transmission 1-5s
    /// out, a fresh QSB phase each.
    pub fn arm_phrases(&mut self, phrases: Vec<StationPhrase>, now: f64) {
        self.phrases = phrases;
        self.arm(now);
    }

    /// (Re)schedule the stations (Radio._ready): first transmission 1-5s
    /// out, a fresh QSB phase each.
    pub fn arm(&mut self, now: f64) {
        for station in &mut self.stations {
            station.until = 0.0;
            station.next = now + 1.0 + self.rng.f64() * 4.0;
            station.qsb = self.rng.f64() * std::f64::consts::TAU;
        }
    }

    /// Port of Radio.toggle_ether + Main._cut_receptions: switching off
    /// stops copying where each reception is; a transmission still in
    /// audio is silenced (Godot mutes the Ether bus; the port has no bus,
    /// so the playing phrase is stopped).
    pub fn set_enabled(&mut self, on: bool, now: f64) {
        self.enabled = on;
        if on {
            return;
        }
        for rx in &mut self.receptions {
            let elapsed = now - rx.start;
            if rx.cut.is_none_or(|cut| elapsed < cut) {
                rx.cut = Some(elapsed.max(0.0));
            }
        }
        for station in &mut self.stations {
            if now < station.until {
                stop_sound(&self.phrases[station.phrase].sound);
                station.until = now;
            }
        }
    }

    /// Enable or disable festive distant-station traffic. When turned on
    /// while idle, nudges station 0 to transmit shortly so the player hears
    /// and sees the holiday station on the teleprinter paper. When turned off,
    /// stops any currently sounding festive phrase.
    pub fn set_festive(&mut self, on: bool, now: f64) {
        if self.festive == on {
            return;
        }
        self.festive = on;
        if on {
            if !self.phrases.is_empty() && self.stations.iter().all(|s| now >= s.until) {
                self.stations[0].next = self.stations[0].next.min(now + 1.0);
            }
            return;
        }
        for station in &mut self.stations {
            if now < station.until
                && self
                    .phrases
                    .get(station.phrase)
                    .is_some_and(|p| p.festive)
            {
                stop_sound(&self.phrases[station.phrase].sound);
                station.until = now;
            }
        }
    }

    /// Port of Radio._process: QSB glow, station scheduling, then (menu
    /// only, sampled at S_METER_HZ like Main._update_s_meter) the S-meter
    /// and the dial retune. `ducked` is PLAYING/PRACTICE (ETHER_DUCK_DB);
    /// `egg_active` mutes the ether like Radio's bus mute.
    pub fn update(
        &mut self,
        now: f64,
        delta: f64,
        menu: bool,
        ducked: bool,
        egg_active: bool,
        trace: bool,
    ) {
        let target = if self.enabled { 1.0 } else { 0.0 };
        let step = delta
            / if target > self.glow {
                RX_WARM_SECONDS
            } else {
                RX_COOL_SECONDS
            };
        self.glow = move_toward(self.glow, target, step);
        if self.phrases.is_empty() {
            // No pool yet (audio init still running): nothing schedules.
            return;
        }
        for i in 0..self.stations.len() {
            let station = &self.stations[i];
            if now < station.until || now < station.next {
                continue;
            }
            self.transmit(i, now, ducked, egg_active, trace);
        }
        if !menu || now < self.s_meter_next {
            return;
        }
        self.s_meter_next = now + 1.0 / S_METER_HZ;
        // Measured on the Pi (Godot comment): hiss alone peaks around
        // -25 dB (S1-S2), the loudest stations around -14 dB (S9).
        let level = ((self.level_db(now) + 27.0) / 13.0 * 9.0).clamp(0.0, 9.0);
        self.s_meter = if level > self.s_meter {
            level
        } else {
            self.s_meter + (level - self.s_meter) * 0.25
        };
        // The operator touches the tuning knob now and then. The tuning
        // whistle sound (Radio.tuning) is out of scope for this port stage.
        if now >= self.dial_next_retune {
            if self.dial_next_retune > 0.0 {
                let step = 0.04 + self.rng.f64() * 0.04;
                let sign = if self.rng.chance(0.5) { 1.0 } else { -1.0 };
                self.dial_target = (self.dial_target + step * sign).clamp(0.35, 0.65);
            }
            self.dial_next_retune =
                now + RETUNE_EVERY.0 + self.rng.f64() * (RETUNE_EVERY.1 - RETUNE_EVERY.0);
        }
        self.dial_pos += (self.dial_target - self.dial_pos) * 0.06;
    }

    /// Port of Radio._transmit: pick a phrase from the pre-rendered pool
    /// (never the same twice), random level, play it, log the reception.
    fn transmit(&mut self, i: usize, now: f64, ducked: bool, egg_active: bool, trace: bool) {
        let flags: Vec<bool> = self.phrases.iter().map(|p| p.festive).collect();
        let Some(pick) =
            pick_festive_phrase_index(&flags, self.festive, self.last_phrase, &mut self.rng)
        else {
            return;
        };
        self.last_phrase = pick as i32;
        let phrase = &self.phrases[pick];
        let base_db = -12.0 + self.rng.f64() * 10.0;
        // QSB: the signal slowly swells and fades. Godot re-evaluates this
        // per frame on the playing stream; the port freezes it at the
        // transmit moment (volume per playing instance is not reachable).
        let qsb = 6.0 * (0.5 + 0.5 * (now * 0.9 + self.stations[i].qsb).sin());
        if self.enabled && !egg_active {
            play_sound(
                &phrase.sound,
                PlaySoundParams {
                    looped: false,
                    volume: db(ETHER_DB + if ducked { ETHER_DUCK_DB } else { 0.0 } + base_db - qsb),
                },
            );
        }
        let scale_pos = self.dial_pos + PASSBAND * (inverse_lerp(450.0, 1340.0, phrase.freq) - 0.5);
        self.receptions.push_back(Reception {
            year: phrase.year,
            source: phrase.source,
            freq: phrase.freq,
            base_db,
            start: now,
            cut: None,
            keying: phrase.keying.clone(),
            marks: phrase.marks.clone(),
            scale_pos,
        });
        if self.receptions.len() > ETHER_LOG_SIZE {
            self.receptions.pop_front();
        }
        let station = &mut self.stations[i];
        station.until = now + phrase.seconds;
        station.next = station.until + 2.0 + self.rng.f64() * 7.0;
        station.base_db = base_db;
        station.phrase = pick;
        if trace {
            eprintln!(
                "trace: station {i} tx {} {} {:.0}Hz {:.1}wpm {:.1}s db {base_db:.1} at {now:.2}",
                phrase.year, phrase.source, phrase.freq, phrase.wpm, phrase.seconds
            );
        }
    }

    /// Ether bus level right now, in dB — what an S-meter reads
    /// (Radio.ether_level_db). Approximation: no AudioServer in the port,
    /// so the level is analytic — hiss at its measured -25 dB peak, each
    /// playing station at its QSB-faded level plus the Ether bus gain and
    /// a fixed quadratic tilt around the band-pass filter's 900 Hz cutoff
    /// (freqs the dial tunes away from drop off the meter, like audio).
    pub fn level_db(&self, now: f64) -> f64 {
        if !self.enabled {
            return -80.0;
        }
        let mut power = 10f64.powf(HISS_PEAK_DB / 10.0);
        for station in &self.stations {
            if now >= station.until {
                continue;
            }
            let env = station.base_db - 6.0 * (0.5 + 0.5 * (now * 0.9 + station.qsb).sin());
            let freq = self.phrases[station.phrase].freq;
            let tilt = -3.0 * ((freq - 900.0) / 300.0).powi(2);
            power += 10f64.powf((env + tilt + ETHER_DB) / 10.0);
        }
        10.0 * power.log10()
    }

    /// Hiss volume for this frame (Radio._process: HISS_DB + 2*sin(now*0.7)
    /// through the Ether bus, ducked while playing, muted with the ether).
    pub fn hiss_volume_db(&self, now: f64, ducked: bool, egg_active: bool) -> f64 {
        if !self.enabled || egg_active {
            return -80.0;
        }
        HISS_DB + 2.0 * (now * 0.7).sin() + ETHER_DB + if ducked { ETHER_DUCK_DB } else { 0.0 }
    }

    /// Stations sending right now (Main._stations_on_dial): [place in the
    /// passband 0..1 (stepped so the dynamic layer redraws when it
    /// changes), key down]. Each station stays at its spot on the scale,
    /// so a retuned dial slides the marks across the passband.
    pub fn stations_on_dial(&self, now: f64) -> Vec<(f32, bool)> {
        let mut out = Vec::new();
        if !self.enabled {
            return out;
        }
        for rx in &self.receptions {
            if rx.cut.is_some() {
                continue;
            }
            let t = now - rx.start;
            let Some(last_end) = rx.keying.last().map(|iv| iv.1) else {
                continue;
            };
            if t > last_end {
                continue;
            }
            let down = rx.keying.iter().any(|&(a, b)| t >= a && t <= b);
            let place = (rx.scale_pos - self.dial_pos) / PASSBAND + 0.5;
            if !(0.0..=1.0).contains(&place) {
                continue; // tuned off it: out of the passband
            }
            out.push((((place * 100.0).round() / 100.0) as f32, down));
        }
        out
    }

    /// True while something is coming in (Main._rx_active): a station
    /// keying inside the passband. (The reference also counts the incoming
    /// CW practice/QRT player; the port cannot query a stream's playing
    /// state, so only stations light it.)
    pub fn rx_active(&self, now: f64) -> bool {
        self.stations_on_dial(now).iter().any(|&(_, down)| down)
    }

    /// The dial stations and paper lines for one frame (see EtherFrame).
    pub fn frame(&self, now: f64) -> EtherFrame {
        EtherFrame {
            stations: self.stations_on_dial(now),
            lines: self.ether_lines(now),
        }
    }

    /// Lines on the paper, oldest first (Main._ether_lines): the text
    /// copied so far per reception, only as many as there are rows for.
    pub fn ether_lines(&self, now: f64) -> Vec<EtherLine<'static>> {
        let mut out = Vec::new();
        for rx in &self.receptions {
            let elapsed = match rx.cut {
                Some(cut) => (now - rx.start).min(cut),
                None => now - rx.start,
            };
            let mut got = "";
            for (t, text) in &rx.marks {
                if *t > elapsed {
                    break;
                }
                got = text;
            }
            if got.is_empty() {
                continue;
            }
            let last_mark = rx.marks.last().map(|(t, _)| *t).unwrap_or(0.0);
            out.push(EtherLine {
                year: rx.year,
                text: got.to_string(),
                receiving: rx.cut.is_none() && elapsed < last_mark + 0.3,
                source: rx.source,
            });
        }
        let keep = out.len().max(TAPE_LINES) - TAPE_LINES;
        out.drain(..keep);
        out
    }

    /// Identity of the menu's dynamic picture this frame (Main._dynamic_key
    /// MAIN_MENU branch): the composite only redraws when it changes.
    /// Reads the per-frame snapshot (see EtherFrame) instead of
    /// recomputing stations and lines.
    pub fn menu_frame_key(&self, frame: &EtherFrame, now: f64) -> String {
        let lines = &frame.lines;
        let receiving = lines.iter().any(|l| l.receiving);
        let blink = receiving && (now * 1000.0) as i64 % 1000 < 500;
        let dial = format!("{:.0}", self.dial_pos * 200.0);
        let meter = format!("{:.0}", self.s_meter * 4.0);
        let glow = format!("{:.0}", self.glow * 30.0);
        let marks = frame
            .stations
            .iter()
            .map(|&(place, down)| format!("{place}:{down}"))
            .collect::<Vec<_>>()
            .join(",");
        let texts = lines
            .iter()
            .map(|l| format!("{}:{}:{}", l.year, l.text, l.receiving))
            .collect::<Vec<_>>()
            .join("|");
        format!(
            "{}:{dial}:{meter}:{glow}:{blink}:{marks}:{texts}",
            self.enabled
        )
    }
}

fn move_toward(value: f64, target: f64, step: f64) -> f64 {
    if (target - value).abs() <= step {
        target
    } else {
        value + (target - value).signum() * step
    }
}

fn inverse_lerp(a: f64, b: f64, v: f64) -> f64 {
    (v - a) / (b - a)
}

/// Port of Radio._transmit's frequency pick: random 450-1100 Hz, moved
/// clear of the sidetone (±120 Hz of SIDETONE_HZ) the same way.
pub fn station_freq(rng: &mut Rng) -> f64 {
    let mut freq = 450.0 + rng.f64() * 650.0;
    if (freq - SIDETONE_HZ).abs() < 120.0 {
        freq += 240.0;
    }
    freq
}

fn pick_phrase_index(len: usize, last: i32, rng: &mut Rng) -> Option<usize> {
    match len {
        0 => None,
        1 => Some(0),
        _ => loop {
            let k = rng.index(len);
            if k as i32 != last {
                return Some(k);
            }
        },
    }
}

fn pick_festive_phrase_index(
    flags: &[bool],
    festive: bool,
    last: i32,
    rng: &mut Rng,
) -> Option<usize> {
    if flags.is_empty() {
        return None;
    }
    let pick_from = |pool: &[usize], rng: &mut Rng| -> Option<usize> {
        if pool.is_empty() {
            return None;
        }
        if pool.len() == 1 {
            return Some(pool[0]);
        }
        loop {
            let candidate = pool[rng.index(pool.len())];
            if candidate as i32 != last {
                return Some(candidate);
            }
        }
    };
    if !festive {
        let classic: Vec<usize> = flags
            .iter()
            .enumerate()
            .filter_map(|(i, &f)| (!f).then_some(i))
            .collect();
        return pick_from(&classic, rng);
    }
    let holiday: Vec<usize> = flags
        .iter()
        .enumerate()
        .filter_map(|(i, &f)| f.then_some(i))
        .collect();
    if !holiday.is_empty() && rng.chance(0.6) {
        return pick_from(&holiday, rng);
    }
    pick_phrase_index(flags.len(), last, rng)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::words::valid_telegram_text;

    #[test]
    fn pick_phrase_index_handles_empty_singleton_and_repeat_avoidance() {
        let mut rng = Rng::new(7);
        assert_eq!(pick_phrase_index(0, -1, &mut rng), None);
        assert_eq!(pick_phrase_index(1, 0, &mut rng), Some(0));
        for _ in 0..32 {
            assert_eq!(pick_phrase_index(2, 0, &mut rng), Some(1));
        }
    }

    #[test]
    fn festive_traffic_is_encodable_and_filtered_when_classic() {
        for (_, _, text) in NEW_YEAR_TRAFFIC {
            assert!(valid_telegram_text(text), "{text}");
        }
        let flags = [false, false, true, true];
        let mut rng = Rng::new(42);
        for _ in 0..64 {
            let idx = pick_festive_phrase_index(&flags, false, -1, &mut rng).unwrap();
            assert!(!flags[idx], "classic mode picked festive phrase {idx}");
        }
        let mut saw_festive = false;
        for _ in 0..64 {
            let idx = pick_festive_phrase_index(&flags, true, -1, &mut rng).unwrap();
            if flags[idx] {
                saw_festive = true;
            }
        }
        assert!(saw_festive, "festive mode never picked a festive phrase");
    }
}
