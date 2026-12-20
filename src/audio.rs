//! Game audio: port of autoload/Radio.gd. CW, sidetone and ether hiss are
//! synthesized (no sound files); machine sounds are the recorded WAVs from
//! assets/sounds. Volumes mirror Radio.gd's dB values, converted to linear.

use macroquad::audio::{
    load_sound_from_bytes, play_sound, set_sound_volume, stop_sound, PlaySoundParams, Sound,
};

use crate::controller::{Effect, GameController};
use crate::ether;
use crate::morse;
use crate::rng::Rng;

const RATE: u32 = 22050;
const SIDETONE_HZ: f64 = 700.0;
const INCOMING_HZ: f64 = 600.0;
/// Pre-rendered station transmissions in the ether pool (Radio stations
/// share a handful of HISTORIC_TRAFFIC messages; the port bakes them at
/// init because rendering a CW sound on the transmit frame stalls the Pi).
const STATION_PHRASE_COUNT: usize = 6;

fn db(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}

fn wav(pcm: Vec<u8>) -> Vec<u8> {
    let data_len = pcm.len() as u32;
    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&pcm);
    out
}

fn burst(samples: usize, freq: f64) -> Vec<u8> {
    let edge = (RATE as f64 * 0.005) as usize;
    let mut data = Vec::with_capacity(samples * 2);
    for i in 0..samples {
        let mut env = 1.0;
        if i < edge {
            env = 0.5 - 0.5 * (std::f64::consts::PI * i as f64 / edge as f64).cos();
        } else if i > samples - edge {
            env = 0.5 - 0.5 * (std::f64::consts::PI * (samples - i) as f64 / edge as f64).cos();
        }
        let sample = (std::f64::consts::TAU * freq * i as f64 / RATE as f64).sin() * env * 24000.0;
        data.extend_from_slice(&(sample as i16).to_le_bytes());
    }
    data
}

/// Morse audio for `text` at `wpm` (PARIS timing), same concatenation as
/// Radio._render_cw: dit/dah bursts, 1-unit intra-letter gaps, 3 after each
/// letter, 7 more after each word.
pub fn render_cw_wav(text: &str, wpm: f64, freq: f64) -> Vec<u8> {
    // Guard the allocation below: wpm<=0 or non-finite would mean an
    // unbounded burst buffer. Production callers pass 12-22.
    let wpm = if wpm.is_finite() && wpm > 0.0 {
        wpm.clamp(5.0, 60.0)
    } else {
        15.0
    };
    let unit = (RATE as f64 * 1.2 / wpm) as usize;
    let dit = burst(unit, freq);
    let dah = burst(unit * 3, freq);
    let gap1 = vec![0u8; unit * 2];
    let gap3 = vec![0u8; unit * 6];
    let gap7 = vec![0u8; unit * 14];
    let mut data = Vec::new();
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        for ch in word.chars() {
            let Some(code) = morse::encode_char(ch) else {
                continue;
            };
            let len = code.len();
            for (ei, element) in code.chars().enumerate() {
                data.extend_from_slice(if element == '.' { &dit } else { &dah });
                if ei < len - 1 {
                    data.extend_from_slice(&gap1);
                }
            }
            data.extend_from_slice(&gap3);
        }
        data.extend_from_slice(&gap7);
    }
    wav(data)
}

/// When the tone is on, as (start, end) seconds from the start, in
/// render_cw_wav's timing (Radio._cw_keying): the receiver's dial blinks
/// and the S-meter swings in step with the audio.
pub fn cw_keying(text: &str, wpm: f64) -> Vec<(f64, f64)> {
    let unit = (RATE as f64 * 1.2 / wpm) as usize as f64 / RATE as f64;
    let mut t = 0.0;
    let mut on = Vec::new();
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        for ch in word.chars() {
            let Some(code) = morse::encode_char(ch) else {
                continue;
            };
            let len = code.len();
            for (ei, element) in code.chars().enumerate() {
                let d = unit * if element == '.' { 1.0 } else { 3.0 };
                on.push((t, t + d));
                t += d;
                if ei < len - 1 {
                    t += unit;
                }
            }
            t += unit * 3.0;
        }
        t += unit * 7.0;
    }
    on
}

/// When each letter of `text` has been fully sent: (seconds from the
/// start, text so far) (Radio._cw_marks), so the teleprinter prints in
/// step with the audio.
pub fn cw_marks(text: &str, wpm: f64) -> Vec<(f64, String)> {
    let unit = (RATE as f64 * 1.2 / wpm) as usize as f64 / RATE as f64;
    let mut t = 0.0;
    let mut got = String::new();
    let mut marks = Vec::new();
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        if !got.is_empty() {
            got.push(' ');
        }
        for ch in word.chars() {
            let Some(code) = morse::encode_char(ch) else {
                continue;
            };
            let len = code.len();
            for (ei, element) in code.chars().enumerate() {
                t += unit * if element == '.' { 1.0 } else { 3.0 };
                if ei < len - 1 {
                    t += unit;
                }
            }
            got.push(ch);
            marks.push((t, got.clone()));
            t += unit * 3.0;
        }
        t += unit * 7.0;
    }
    marks
}

/// One pre-rendered station transmission: the sound plus the metadata
/// Radio._transmit derives from its picks. The ether pool holds a few of
/// these; Ether picks one per transmission and reads freq/keying/marks for
/// the dial, the S-meter and the teleprinter.
pub struct StationPhrase {
    pub sound: Sound,
    pub year: &'static str,
    pub source: &'static str,
    pub freq: f64,
    pub wpm: f64,
    pub seconds: f64,
    pub keying: Vec<(f64, f64)>,
    pub marks: Vec<(f64, String)>,
    pub festive: bool,
}

/// One second of sine, a whole number of cycles for an integer frequency, so
/// the loop point is seamless.
fn sine_loop_wav(freq: f64) -> Vec<u8> {
    let mut data = Vec::with_capacity(RATE as usize * 2);
    for i in 0..RATE {
        let sample = (std::f64::consts::TAU * freq * i as f64 / RATE as f64).sin() * 26000.0;
        data.extend_from_slice(&(sample as i16).to_le_bytes());
    }
    wav(data)
}

/// Tube switching on (Radio._render_crt_on): a thump, a click, the mains
/// hum decaying, and a rising whistle as the picture opens.
fn crt_on_wav() -> Vec<u8> {
    let n = (RATE as f64 * 0.95) as usize;
    let mut data = Vec::with_capacity(n * 2);
    let mut seed = 0x2545F4914F6CDD1Du64;
    let mut phase = 0.0f64;
    for i in 0..n {
        let t = i as f64 / RATE as f64;
        let mut v = (std::f64::consts::TAU * 55.0 * t).sin() * (-t / 0.08).exp() * 0.9;
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let rand = || {
            let mut s = seed;
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s as u32 as f64 / u32::MAX as f64) * 2.0 - 1.0
        };
        if t < 0.005 {
            v += rand() * 0.5;
        }
        if t > 0.02 {
            let hum = (std::f64::consts::TAU * 50.0 * t).sin()
                + 0.5 * (std::f64::consts::TAU * 150.0 * t).sin()
                + 0.3 * (std::f64::consts::TAU * 250.0 * t).sin();
            v += hum * 0.3 * (-(t - 0.02) / 0.35).exp();
        }
        if t > 0.1 && t < 0.7 && (seed as u32 as f64 / u32::MAX as f64) < 0.002 {
            v += rand() * 0.4;
        }
        let u = (t - 0.15) / 0.3;
        if u > 0.0 && u < 1.0 {
            phase += std::f64::consts::TAU * 300.0 * 8f64.powf(u) / RATE as f64;
            v += phase.sin() * (std::f64::consts::PI * u).sin() * 0.25;
        }
        data.extend_from_slice(&((v.clamp(-1.0, 1.0) * 28000.0) as i16).to_le_bytes());
    }
    wav(data)
}

/// Tube switching off (Radio._render_crt_off): a click, then a tone falling
/// from 2.2 kHz to 120 Hz as the picture collapses to a dot.
fn crt_off_wav() -> Vec<u8> {
    let n = (RATE as f64 * 0.45) as usize;
    let mut data = Vec::with_capacity(n * 2);
    let mut seed = 0x9E3779B97F4A7C15u64;
    let mut phase = 0.0f64;
    for i in 0..n {
        let t = i as f64 / RATE as f64;
        let mut v = 0.0f64;
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        if t < 0.004 {
            v += ((seed as u32 as f64 / u32::MAX as f64) * 2.0 - 1.0) * 0.6;
        }
        let u = t / 0.4;
        if u < 1.0 {
            phase += std::f64::consts::TAU * 2200.0 * (120.0f64 / 2200.0).powf(u) / RATE as f64;
            let env = (t / 0.003).min(1.0) * (1.0 - u).powi(2);
            v += phase.sin() * env * 0.6;
        }
        data.extend_from_slice(&((v.clamp(-1.0, 1.0) * 28000.0) as i16).to_le_bytes());
    }
    wav(data)
}

/// Rubber stamp (Radio._render_stamp): silent while it comes down, then a
/// dull thump (falling low sine) and the slap of rubber on paper.
fn stamp_wav() -> Vec<u8> {
    let drop = (RATE as f64 * 0.09) as usize;
    let n = drop + (RATE as f64 * 0.3) as usize;
    let mut data = Vec::with_capacity(n * 2);
    let mut seed = 0x9E3779B97F4A7C15u64;
    let mut phase = 0.0f64;
    let mut lp = 0.0f64;
    for i in 0..n {
        let mut v = 0.0f64;
        if i >= drop {
            let t = (i - drop) as f64 / RATE as f64;
            phase += std::f64::consts::TAU * (150.0 + (55.0 - 150.0) * (t / 0.08).min(1.0))
                / RATE as f64;
            let thump = phase.sin() * (-t * 28.0).exp() * 0.9;
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            let white = (seed as u32 as f64 / u32::MAX as f64) * 2.0 - 1.0;
            lp = lp * 0.6 + white * 0.4;
            v = thump + lp * (-t * 90.0).exp() * 0.8;
        }
        data.extend_from_slice(&((v.clamp(-1.0, 1.0) * 28000.0) as i16).to_le_bytes());
    }
    wav(data)
}

/// Pen scratch while the examiner signs (Radio._render_pen): shaped noise
/// following the pen speed at each signature sample, a tap when the pen
/// touches down, slow grain for roughness.
fn pen_sign_wav(speeds: &[f32], seconds: f64) -> Vec<u8> {
    let n = (RATE as f64 * seconds) as usize;
    if speeds.is_empty() {
        return wav(vec![0u8; n * 2]);
    }
    let mut data = Vec::with_capacity(n * 2);
    let peak = speeds.iter().fold(0.001f32, |a, &b| a.max(b)) as f64;
    let mut seed = 0x2545F4914F6CDD1Du64;
    let mut rand = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed as u32 as f64 / u32::MAX as f64) * 2.0 - 1.0
    };
    let mut prev_x = 0.0f64;
    let mut hp = 0.0f64;
    let mut lp = 0.0f64;
    let mut grain = 0.0f64;
    let mut tap = 0.0f64;
    let mut was_down = false;
    let mut out = vec![0f64; n];
    for (i, slot) in out.iter_mut().enumerate() {
        let f = i as f64 / n as f64 * (speeds.len() - 1) as f64;
        let k = f as usize;
        let speed = (speeds[k] as f64
            + (speeds[(k + 1).min(speeds.len() - 1)] as f64 - speeds[k] as f64) * (f - k as f64))
            / peak;
        let down = speed > 0.0;
        if down && !was_down {
            tap = 1.0;
        }
        was_down = down;
        let white = rand();
        hp = 0.55 * (hp + white - prev_x);
        prev_x = white;
        lp = lp * 0.4 + hp * 0.6;
        grain = grain * 0.995 + rand() * 0.005;
        let rough = (0.55 + grain * 12.0).clamp(0.15, 1.0);
        let tick = if rand() < 0.004 * speed { rand() } else { 0.0 };
        let mut s = (lp * rough * 0.55 + tick * 0.5) * speed.powf(0.7);
        s += (std::f64::consts::TAU * 180.0 * i as f64 / RATE as f64).sin() * tap * 0.25;
        tap *= 0.996;
        *slot = s;
    }
    // 5 ms fade at the ends so it doesn't click
    let fade = (RATE as f64 * 0.005) as usize;
    for i in 0..fade {
        out[i] *= i as f64 / fade as f64;
        out[n - 1 - i] *= i as f64 / fade as f64;
    }
    for v in out {
        data.extend_from_slice(&((v.clamp(-1.0, 1.0) * 28000.0) as i16).to_le_bytes());
    }
    wav(data)
}

/// Receiver hiss: white noise leaned toward the low end (one-pole low-pass).
fn noise_loop_wav(seconds: f64) -> Vec<u8> {
    let n = (RATE as f64 * seconds) as usize;
    let mut data = Vec::with_capacity(n * 2);
    let mut seed = 0x9E3779B97F4A7C15u64;
    let mut lp = 0.0f64;
    for _ in 0..n {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let white = (seed as u32 as f64 / u32::MAX as f64) * 2.0 - 1.0;
        lp = lp * 0.85 + white * 0.15;
        let sample = (lp * 2.2 + white * 0.15).clamp(-1.0, 1.0) * 20000.0;
        data.extend_from_slice(&(sample as i16).to_le_bytes());
    }
    wav(data)
}

/// Short music-box Jingle Bells motif played when the New Year theme turns on.
/// Pre-rendered during `AudioInit::step` so toggling never stalls the Pi 1B.
fn jingle_bells_wav() -> Vec<u8> {
    // (frequency Hz, duration in beats): E5 E5 E5 | E5 E5 E5 | E5 G5 C5 D5 E5
    const BPM: f64 = 150.0;
    const BEAT: f64 = 60.0 / BPM;
    const NOTES: [(f64, f64); 11] = [
        (659.25, 0.5),
        (659.25, 0.5),
        (659.25, 1.0),
        (659.25, 0.5),
        (659.25, 0.5),
        (659.25, 1.0),
        (659.25, 0.5),
        (783.99, 0.5),
        (523.25, 0.75),
        (587.33, 0.25),
        (659.25, 2.0),
    ];
    let attack = RATE as f64 * 0.004;
    let total_samples: usize = NOTES
        .iter()
        .map(|(_, beats)| (beats * BEAT * RATE as f64) as usize)
        .sum();
    let mut data = Vec::with_capacity(total_samples * 2);
    for (freq, beats) in NOTES {
        let len = (beats * BEAT * RATE as f64) as usize;
        let gap = ((RATE as f64 * 0.025) as usize).min(len / 5);
        let note_len = len.saturating_sub(gap);
        for i in 0..note_len {
            let t = i as f64 / RATE as f64;
            let env_in = if (i as f64) < attack {
                i as f64 / attack
            } else {
                1.0
            };
            let env = env_in * (-t * (4.5 / (beats * BEAT).max(0.25))).exp();
            let fundamental = (std::f64::consts::TAU * freq * t).sin();
            let harmonic2 = 0.28 * (std::f64::consts::TAU * freq * 2.0 * t).sin();
            let harmonic3 = 0.12 * (std::f64::consts::TAU * freq * 3.0 * t).sin();
            let sample =
                ((fundamental + harmonic2 + harmonic3) / 1.4 * env).clamp(-1.0, 1.0) * 20000.0;
            data.extend_from_slice(&(sample as i16).to_le_bytes());
        }
        data.resize(data.len() + gap * 2, 0);
    }
    wav(data)
}

pub struct Audio {
    sidetone: Sound,
    hiss: Sound,
    cw: Option<Sound>,
    pending_cw: Vec<(f64, Sound)>,
    tape_in: Sound,
    tape_tear: Sound,
    qsl: Sound,
    bell: Sound,
    crt_on: Sound,
    crt_off: Sound,
    egg_music: Sound,
    new_year_jingle: Sound,
    stamp: Sound,
    pen: Sound,
    paper_in: Sound,
    key_click: Sound,
    carriage: Sound,
    /// Single-character CW at PRACTICE_WPM (all 36 Koch/Ear characters),
    /// keyed by ASCII byte so Radio School and Ear never hit runtime
    /// load_sound_from_bytes on the Pi.
    practice_cw: std::collections::HashMap<u8, Sound>,
    /// Shift-end "QRT SK" sign-off at 22 WPM, pre-rendered at init.
    qrt_sk: Sound,
    /// The license-class sample words (easy/hard/telegram), pre-rendered:
    /// loading a CW sound on the transition frame stalls the Pi for
    /// seconds (the audio thread is starved by the startup redraws).
    samples: Vec<Sound>,
    /// Settings gates (the P screen): key sidetone, egg music, master
    /// sound. Cells because most Audio methods take &self.
    sidetone_on: std::cell::Cell<bool>,
    music_on: std::cell::Cell<bool>,
    sound_on: std::cell::Cell<bool>,
}

/// Every fixed sound AudioInit loads before station phrases.
/// Each variant owns both its trace label and its destination slot in
/// AudioBuilder, so adding or reordering a sound cannot mis-map fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CoreSlot {
    Sidetone,
    Hiss,
    TapeIn,
    TapeTear,
    Qsl,
    Bell,
    CrtOn,
    CrtOff,
    EggMusic,
    NewYearJingle,
    Stamp,
    Pen,
    PaperIn,
    KeyClick,
    Carriage,
    QrtSk,
    Sample(&'static str),
    Practice(u8),
}

impl CoreSlot {
    fn label(self) -> &'static str {
        match self {
            Self::Sidetone => "sidetone",
            Self::Hiss => "hiss",
            Self::TapeIn => "tape_in",
            Self::TapeTear => "tape_tear",
            Self::Qsl => "qsl",
            Self::Bell => "bell",
            Self::CrtOn => "crt_on",
            Self::CrtOff => "crt_off",
            Self::EggMusic => "egg_music",
            Self::NewYearJingle => "new_year_jingle",
            Self::Stamp => "stamp",
            Self::Pen => "pen",
            Self::PaperIn => "paper_in",
            Self::KeyClick => "key_click",
            Self::Carriage => "carriage",
            Self::QrtSk => "cw_qrt_sk",
            Self::Sample("MAIL") => "cw_mail",
            Self::Sample("SERVER") => "cw_server",
            Self::Sample("CQD") => "cw_cqd",
            Self::Sample(_) => "cw_sample",
            Self::Practice(_) => "cw_practice",
        }
    }
}

const CORE_SLOTS: [CoreSlot; 19] = [
    CoreSlot::Sidetone,
    CoreSlot::Hiss,
    CoreSlot::TapeIn,
    CoreSlot::TapeTear,
    CoreSlot::Qsl,
    CoreSlot::Bell,
    CoreSlot::CrtOn,
    CoreSlot::CrtOff,
    CoreSlot::EggMusic,
    CoreSlot::NewYearJingle,
    CoreSlot::Stamp,
    CoreSlot::Pen,
    CoreSlot::PaperIn,
    CoreSlot::KeyClick,
    CoreSlot::Carriage,
    CoreSlot::QrtSk,
    CoreSlot::Sample("MAIL"),
    CoreSlot::Sample("SERVER"),
    CoreSlot::Sample("CQD"),
];

const STATION_NAMES: [&str; STATION_PHRASE_COUNT + 2] =
    ["stn0", "stn1", "stn2", "stn3", "stn4", "stn5", "ny0", "ny1"];

#[derive(Default)]
struct AudioBuilder {
    sidetone: Option<Sound>,
    hiss: Option<Sound>,
    tape_in: Option<Sound>,
    tape_tear: Option<Sound>,
    qsl: Option<Sound>,
    bell: Option<Sound>,
    crt_on: Option<Sound>,
    crt_off: Option<Sound>,
    egg_music: Option<Sound>,
    new_year_jingle: Option<Sound>,
    stamp: Option<Sound>,
    pen: Option<Sound>,
    paper_in: Option<Sound>,
    key_click: Option<Sound>,
    carriage: Option<Sound>,
    qrt_sk: Option<Sound>,
    practice_cw: std::collections::HashMap<u8, Sound>,
    samples: Vec<Sound>,
}

impl AudioBuilder {
    fn store(&mut self, slot: CoreSlot, sound: Sound) {
        match slot {
            CoreSlot::Sidetone => self.sidetone = Some(sound),
            CoreSlot::Hiss => self.hiss = Some(sound),
            CoreSlot::TapeIn => self.tape_in = Some(sound),
            CoreSlot::TapeTear => self.tape_tear = Some(sound),
            CoreSlot::Qsl => self.qsl = Some(sound),
            CoreSlot::Bell => self.bell = Some(sound),
            CoreSlot::CrtOn => self.crt_on = Some(sound),
            CoreSlot::CrtOff => self.crt_off = Some(sound),
            CoreSlot::EggMusic => self.egg_music = Some(sound),
            CoreSlot::NewYearJingle => self.new_year_jingle = Some(sound),
            CoreSlot::Stamp => self.stamp = Some(sound),
            CoreSlot::Pen => self.pen = Some(sound),
            CoreSlot::PaperIn => self.paper_in = Some(sound),
            CoreSlot::KeyClick => self.key_click = Some(sound),
            CoreSlot::Carriage => self.carriage = Some(sound),
            CoreSlot::QrtSk => self.qrt_sk = Some(sound),
            CoreSlot::Sample(_) => self.samples.push(sound),
            CoreSlot::Practice(ch) => {
                self.practice_cw.insert(ch, sound);
            }
        }
    }

    fn build(self) -> Option<Audio> {
        let audio = Audio {
            sidetone: self.sidetone?,
            hiss: self.hiss?,
            cw: None,
            pending_cw: Vec::new(),
            tape_in: self.tape_in?,
            tape_tear: self.tape_tear?,
            qsl: self.qsl?,
            bell: self.bell?,
            crt_on: self.crt_on?,
            crt_off: self.crt_off?,
            egg_music: self.egg_music?,
            new_year_jingle: self.new_year_jingle?,
            stamp: self.stamp?,
            pen: self.pen?,
            paper_in: self.paper_in?,
            key_click: self.key_click?,
            carriage: self.carriage?,
            practice_cw: self.practice_cw,
            qrt_sk: self.qrt_sk?,
            samples: self.samples,
            sidetone_on: std::cell::Cell::new(true),
            music_on: std::cell::Cell::new(true),
            sound_on: std::cell::Cell::new(true),
        };
        Some(audio)
    }
}

fn core_load_plan() -> Vec<CoreSlot> {
    let mut plan = Vec::with_capacity(CORE_SLOTS.len() + GameController::KOCH_ORDER.len());
    plan.extend_from_slice(&CORE_SLOTS);
    for &ch in GameController::KOCH_ORDER.as_bytes() {
        plan.push(CoreSlot::Practice(ch));
    }
    plan
}

/// Incremental audio initializer: exactly one sound load per step() call,
/// so the boot loop keeps cycling (bridge input, traces, draws) between
/// loads instead of freezing in one multi-second frame on the Pi 1B.
/// Every sound is still loaded before Audio is handed out — nothing goes
/// lazy after init.
pub struct AudioInit {
    plan: Vec<CoreSlot>,
    builder: AudioBuilder,
    /// Steps taken so far (indexes plan, then station_picks).
    steps: usize,
    /// The station pool's picks: (festive, table index, wpm, freq),
    /// chosen once at construction like Radio._transmit's random picks.
    station_picks: Vec<(bool, usize, f64, f64)>,
    station_phrases: Vec<StationPhrase>,
    started: f64,
}

/// Result of one AudioInit::step.
#[allow(clippy::large_enum_variant)]
pub enum AudioStep {
    /// Sound at index with this name finished loading; call step() again
    /// (the call after the last load returns Done).
    Loaded(usize, &'static str),
    /// Init finished: Some(Audio), or None if a load failed (the game
    /// continues silent, as before). The pre-rendered station phrase pool
    /// rides along for the ether (the stations still schedule and the
    /// monitor still lives when the core audio failed).
    Done(Option<Audio>, Vec<StationPhrase>),
}

impl Default for AudioInit {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioInit {
    pub fn new() -> Self {
        // The station pool's messages, wpm and freq: Radio._transmit picks
        // these per transmission; the port bakes a handful at init (one
        // render per step, after the AudioInit lesson) and the ether
        // picks from the pool.
        let mut rng = Rng::from_entropy();
        let mut indices: Vec<usize> = (0..ether::HISTORIC_TRAFFIC.len()).collect();
        for i in 0..STATION_PHRASE_COUNT {
            let k = i + rng.index(indices.len() - i);
            indices.swap(i, k);
        }
        let mut station_picks: Vec<(bool, usize, f64, f64)> = indices[..STATION_PHRASE_COUNT]
            .iter()
            .map(|&index| {
                (
                    false,
                    index,
                    14.0 + rng.f64() * 8.0,
                    ether::station_freq(&mut rng),
                )
            })
            .collect();
        for index in 0..ether::NEW_YEAR_TRAFFIC.len() {
            station_picks.push((
                true,
                index,
                14.0 + rng.f64() * 5.0,
                ether::station_freq(&mut rng),
            ));
        }
        Self {
            plan: core_load_plan(),
            builder: AudioBuilder::default(),
            steps: 0,
            station_picks,
            station_phrases: Vec::new(),
            started: macroquad::time::get_time(),
        }
    }

    /// Wall time since the initializer was created (for the trace).
    pub fn elapsed(&self) -> f64 {
        macroquad::time::get_time() - self.started
    }

    /// Load exactly one sound; call once per frame until Done.
    pub async fn step(&mut self) -> AudioStep {
        let i = self.steps;
        let core_count = self.plan.len();
        let total_count = core_count + self.station_picks.len();
        if i >= total_count {
            let phrases = std::mem::take(&mut self.station_phrases);
            return AudioStep::Done(self.finish(), phrases);
        }
        self.steps += 1;
        if i >= core_count {
            // The ether's station pool: one pre-rendered HISTORIC_TRAFFIC
            // phrase per step (Radio renders on transmit; the port cannot,
            // see the AudioInit lesson). Keying/marks come from the same
            // timing as the WAV so the dial and the paper track the audio.
            let stn_i = i - core_count;
            let (festive, index, wpm, freq) = self.station_picks[stn_i];
            let (year, source, text) = if festive {
                ether::NEW_YEAR_TRAFFIC[index]
            } else {
                ether::HISTORIC_TRAFFIC[index]
            };
            let keying = cw_keying(text, wpm);
            let marks = cw_marks(text, wpm);
            let bytes = render_cw_wav(text, wpm, freq);
            let seconds = (bytes.len() - 44) as f64 / (RATE * 2) as f64;
            let Ok(sound) = load_sound_from_bytes(&bytes).await else {
                return AudioStep::Done(None, Vec::new());
            };
            self.station_phrases.push(StationPhrase {
                sound,
                year,
                source,
                freq,
                wpm,
                seconds,
                keying,
                marks,
                festive,
            });
            return AudioStep::Loaded(i, STATION_NAMES[stn_i]);
        }
        let slot = self.plan[i];
        let result = match slot {
            CoreSlot::Sidetone => load_sound_from_bytes(&sine_loop_wav(SIDETONE_HZ)).await,
            CoreSlot::Hiss => load_sound_from_bytes(&noise_loop_wav(3.0)).await,
            CoreSlot::TapeIn => {
                load_sound_from_bytes(include_bytes!("../assets/sounds/tape_in.wav")).await
            }
            CoreSlot::TapeTear => {
                load_sound_from_bytes(include_bytes!("../assets/sounds/tape_tear.wav")).await
            }
            CoreSlot::Qsl => {
                load_sound_from_bytes(include_bytes!("../assets/sounds/qsl_out.wav")).await
            }
            CoreSlot::Bell => {
                load_sound_from_bytes(include_bytes!("../assets/sounds/bell.wav")).await
            }
            CoreSlot::CrtOn => load_sound_from_bytes(&crt_on_wav()).await,
            CoreSlot::CrtOff => load_sound_from_bytes(&crt_off_wav()).await,
            CoreSlot::EggMusic => {
                load_sound_from_bytes(include_bytes!("../assets/sounds/egg_fanfare.wav")).await
            }
            CoreSlot::NewYearJingle => load_sound_from_bytes(&jingle_bells_wav()).await,
            CoreSlot::Stamp => load_sound_from_bytes(&stamp_wav()).await,
            // The signature is the same every time, so the scratch is
            // rendered once at startup (Radio renders it on first use).
            CoreSlot::Pen => {
                load_sound_from_bytes(&pen_sign_wav(
                    &crate::signature::sign_speeds(&crate::signature::examiner_signature()),
                    crate::signature::SIGN_SECONDS,
                ))
                .await
            }
            CoreSlot::PaperIn => {
                load_sound_from_bytes(include_bytes!("../assets/sounds/paper_in.wav")).await
            }
            CoreSlot::KeyClick => {
                load_sound_from_bytes(include_bytes!("../assets/sounds/key.wav")).await
            }
            CoreSlot::Carriage => {
                load_sound_from_bytes(include_bytes!("../assets/sounds/carriage_return.wav")).await
            }
            CoreSlot::QrtSk => {
                load_sound_from_bytes(&render_cw_wav("QRT SK", 22.0, INCOMING_HZ)).await
            }
            CoreSlot::Sample(word) => {
                load_sound_from_bytes(&render_cw_wav(word, 12.0, INCOMING_HZ)).await
            }
            CoreSlot::Practice(ch) => {
                let buf = [ch];
                let letter = std::str::from_utf8(&buf).unwrap_or("");
                let bytes = render_cw_wav(letter, GameController::PRACTICE_WPM, INCOMING_HZ);
                load_sound_from_bytes(&bytes).await
            }
        };
        let Ok(sound) = result else {
            return AudioStep::Done(None, Vec::new());
        };
        self.builder.store(slot, sound);
        // Even the last load reports Loaded so every load is traceable;
        // the next step() call hits the catch-all arm and returns Done.
        AudioStep::Loaded(i, slot.label())
    }

    fn finish(&mut self) -> Option<Audio> {
        let audio = std::mem::take(&mut self.builder).build()?;
        play_sound(
            &audio.sidetone,
            PlaySoundParams {
                looped: true,
                volume: 0.0,
            },
        );
        play_sound(
            &audio.hiss,
            PlaySoundParams {
                looped: true,
                volume: db(-20.0),
            },
        );
        Some(audio)
    }
}

impl Audio {
    pub fn crt_on(&self) {
        if !self.audible() { return; }
        play_sound(
            &self.crt_on,
            PlaySoundParams {
                looped: false,
                volume: db(-10.0),
            },
        );
    }

    pub fn crt_off(&self) {
        if !self.audible() { return; }
        play_sound(
            &self.crt_off,
            PlaySoundParams {
                looped: false,
                volume: db(-10.0),
            },
        );
    }

    /// STAMP_DB in Radio.gd.
    pub fn stamp(&self) {
        if !self.audible() { return; }
        play_sound(
            &self.stamp,
            PlaySoundParams {
                looped: false,
                volume: db(-2.0),
            },
        );
    }

    /// The examiner signing the license (Radio.pen_sign, PEN_DB).
    pub fn pen_sign(&self) {
        if !self.audible() { return; }
        play_sound(
            &self.pen,
            PlaySoundParams {
                looped: false,
                volume: db(-4.0),
            },
        );
    }

    pub fn paper_in(&self) {
        if !self.audible() { return; }
        play_sound(
            &self.paper_in,
            PlaySoundParams {
                looped: false,
                volume: db(-6.0),
            },
        );
    }

    /// Typewriter keyboard (Radio.key_click / carriage_return).
    pub fn key_click(&self) {
        if !self.audible() { return; }
        play_sound(
            &self.key_click,
            PlaySoundParams {
                looped: false,
                volume: 1.0,
            },
        );
    }

    pub fn carriage_return(&self) {
        if !self.audible() { return; }
        play_sound(
            &self.carriage,
            PlaySoundParams {
                looped: false,
                volume: 1.0,
            },
        );
    }

    /// Play a license-class sample word after `delay` (Radio.play_cw).
    pub fn play_sample(&mut self, index: usize, delay: f64, now: f64) {
        if !self.audible() { return; }
        if let Some(sound) = self.samples.get(index) {
            self.pending_cw.push((now + delay, sound.clone()));
        }
    }

    pub fn stop_cw(&self) {
        if let Some(cw) = &self.cw {
            stop_sound(cw);
        }
    }

    fn play_cw(&mut self, sound: Sound) {
        if !self.audible() { return; }
        // Cached sounds outlive playback: dropping the preceding handle
        // alone no longer stops it, including a replay of the same letter.
        self.stop_cw();
        play_sound(
            &sound,
            PlaySoundParams {
                looped: false,
                volume: db(-10.0),
            },
        );
        self.cw = Some(sound);
    }

    /// EGG_DB in Radio.gd.
    pub fn egg_start(&self) {
        if !self.audible() || !self.music_on.get() { return; }
        play_sound(
            &self.egg_music,
            PlaySoundParams {
                looped: false,
                volume: db(-2.0),
            },
        );
    }

    pub fn egg_stop(&self) {
        stop_sound(&self.egg_music);
    }

    pub fn new_year_jingle_start(&self) {
        if !self.audible() || !self.music_on.get() {
            return;
        }
        play_sound(
            &self.new_year_jingle,
            PlaySoundParams {
                looped: false,
                volume: db(-6.0),
            },
        );
    }

    pub fn new_year_jingle_stop(&self) {
        stop_sound(&self.new_year_jingle);
    }

    pub fn bell(&self) {
        if !self.audible() {
            return;
        }
        play_sound(
            &self.bell,
            PlaySoundParams {
                looped: false,
                volume: db(-8.0),
            },
        );
    }

    /// Settings gates (the P screen). `sound_on` is the master gate
    /// checked by every play path below.
    pub fn set_sidetone_on(&self, on: bool) {
        self.sidetone_on.set(on);
    }

    pub fn set_music_on(&self, on: bool) {
        self.music_on.set(on);
    }

    pub fn set_sound_on(&self, on: bool) {
        self.sound_on.set(on);
    }

    fn audible(&self) -> bool {
        self.sound_on.get()
    }

    pub fn set_key(&self, down: bool) {
        let audible = down && self.sidetone_on.get() && self.audible();
        set_sound_volume(&self.sidetone, if audible { db(-8.0) } else { 0.0 });
    }

    pub fn set_ether(&self, on: bool) {
        let on = on && self.audible();
        set_sound_volume(&self.hiss, if on { db(-20.0) } else { 0.0 });
    }

    /// Per-frame hiss level (Radio._process: HISS_DB + 2*sin(now*0.7)
    /// through the Ether bus, ducked while playing). Ether computes the
    /// dB value analytically; App::tick calls this every frame, making
    /// the tick authoritative over the one-shot set_ether above.
    pub fn set_hiss_volume(&self, volume_db: f64) {
        let volume = if self.audible() { db(volume_db) } else { 0.0 };
        set_sound_volume(&self.hiss, volume);
    }

    pub async fn apply(&mut self, effects: &[Effect], now: f64) {
        if !self.audible() { return; }
        for effect in effects {
            match effect {
                Effect::TapeIn => play_sound(
                    &self.tape_in,
                    PlaySoundParams {
                        looped: false,
                        volume: db(-6.0),
                    },
                ),
                Effect::TapeTear => play_sound(
                    &self.tape_tear,
                    PlaySoundParams {
                        looped: false,
                        volume: 1.0,
                    },
                ),
                Effect::Bell => play_sound(
                    &self.bell,
                    PlaySoundParams {
                        looped: false,
                        volume: db(-8.0),
                    },
                ),
                Effect::QslOut => play_sound(
                    &self.qsl,
                    PlaySoundParams {
                        looped: false,
                        volume: 1.0,
                    },
                ),
                Effect::PlayCw { text, wpm, delay } => {
                    let sound = if *wpm == GameController::PRACTICE_WPM && text.len() == 1 {
                        self.practice_cw.get(&text.as_bytes()[0]).cloned()
                    } else if *wpm == 22.0 && text == "QRT SK" {
                        Some(self.qrt_sk.clone())
                    } else {
                        None
                    };
                    let sound = match sound {
                        Some(s) => Some(s),
                        None => {
                            let bytes = render_cw_wav(text, *wpm, INCOMING_HZ);
                            load_sound_from_bytes(&bytes).await.ok()
                        }
                    };
                    if let Some(sound) = sound {
                        if *delay > 0.0 {
                            self.pending_cw.push((now + delay, sound));
                        } else {
                            self.play_cw(sound);
                        }
                    }
                }
                Effect::SetEther(on) => {
                    set_sound_volume(&self.hiss, if *on { db(-20.0) } else { 0.0 });
                }
                Effect::Needle(_)
                | Effect::LetterDecoded { .. }
                | Effect::KeyCommand(_)
                | Effect::SpeedChanged { .. } => {}
            }
        }
    }

    pub fn tick(&mut self, now: f64) {
        let mut i = 0;
        while i < self.pending_cw.len() {
            if self.pending_cw[i].0 <= now {
                let (_, sound) = self.pending_cw.remove(i);
                self.play_cw(sound);
            } else {
                i += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cw_keying_and_marks_match_paris_timing() {
        // At 12 WPM the unit is exactly 0.1 s (2205 samples): "E" is one
        // dit, then a 3-unit letter gap and a 7-unit word gap.
        let keying = cw_keying("E", 12.0);
        assert_eq!(keying, vec![(0.0, 0.1)]);
        let marks = cw_marks("E", 12.0);
        assert_eq!(marks, vec![(0.1, "E".to_string())]);
        // "SE" at 12 WPM: S = 3 dits + 2 intra-gaps = 0.5 s, then the
        // 3-unit letter gap, then E's dit ends at 0.9 s.
        let expected = [(0.0, 0.1), (0.2, 0.3), (0.4, 0.5), (0.8, 0.9)];
        for (got, want) in cw_keying("SE", 12.0).iter().zip(expected) {
            assert!((got.0 - want.0).abs() < 1e-9 && (got.1 - want.1).abs() < 1e-9);
        }
        let marks = cw_marks("SE", 12.0);
        assert!((marks[0].0 - 0.5).abs() < 1e-9 && marks[0].1 == "S");
        assert!((marks[1].0 - 0.9).abs() < 1e-9 && marks[1].1 == "SE");
    }

    #[test]
    fn cw_wav_matches_paris_timing() {
        // "E" at 12 WPM: unit = 22050 * 1.2 / 12 = 2205 samples; one dit
        // plus the 3-unit letter gap and 7-unit word gap = 11 units.
        let bytes = render_cw_wav("E", 12.0, INCOMING_HZ);
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        let data_len = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
        assert_eq!(data_len, 11 * 2205 * 2);
        assert_eq!(bytes.len(), 44 + data_len);
        // The dit burst is not silence.
        assert!(bytes[44..44 + 2205 * 2].iter().any(|b| *b != 0));
    }

    #[test]
    fn core_load_plan_covers_all_slots_and_practice_letters() {
        let plan = core_load_plan();
        assert_eq!(plan.len(), CORE_SLOTS.len() + GameController::KOCH_ORDER.len());
        let mut practice_count = 0;
        let mut qrt_count = 0;
        for slot in &plan {
            match slot {
                CoreSlot::Practice(_) => practice_count += 1,
                CoreSlot::QrtSk => qrt_count += 1,
                _ => {}
            }
        }
        assert_eq!(practice_count, GameController::KOCH_ORDER.len());
        assert_eq!(qrt_count, 1);
    }

    #[test]
    fn jingle_bells_wav_is_valid_and_audible() {
        let bytes = jingle_bells_wav();
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        let data_len = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
        let seconds = data_len as f64 / (RATE as f64 * 2.0);
        assert!((2.0..=6.0).contains(&seconds), "unexpected duration: {seconds}");
        let peak = bytes[44..]
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(peak > 5000 && peak <= 30000, "unexpected peak: {peak}");
    }
}
