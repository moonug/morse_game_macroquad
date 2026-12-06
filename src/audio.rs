//! Game audio: port of autoload/Radio.gd. CW, sidetone and ether hiss are
//! synthesized (no sound files); machine sounds are the recorded WAVs from
//! assets/sounds. Volumes mirror Radio.gd's dB values, converted to linear.

use macroquad::audio::{
    load_sound_from_bytes, play_sound, set_sound_volume, stop_sound, PlaySoundParams, Sound,
};

use crate::controller::Effect;
use crate::morse;

const RATE: u32 = 22050;
const SIDETONE_HZ: f64 = 700.0;
const INCOMING_HZ: f64 = 600.0;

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
    stamp: Sound,
    pen: Sound,
    paper_in: Sound,
    key_click: Sound,
    carriage: Sound,
    /// The license-class sample words (easy/hard/telegram), pre-rendered:
    /// loading a CW sound on the transition frame stalls the Pi for
    /// seconds (the audio thread is starved by the startup redraws).
    samples: Vec<Sound>,
}

/// Number of sounds AudioInit loads, one per step() call.
const LOAD_COUNT: usize = 17;
const _: () = assert!(LOAD_NAMES.len() == LOAD_COUNT);
const LOAD_NAMES: [&str; LOAD_COUNT] = [
    "sidetone",
    "hiss",
    "tape_in",
    "tape_tear",
    "qsl",
    "bell",
    "crt_on",
    "crt_off",
    "egg_music",
    "stamp",
    "pen",
    "paper_in",
    "key_click",
    "carriage",
    "cw_mail",
    "cw_server",
    "cw_cqd",
];

/// Incremental audio initializer: exactly one sound load per step() call,
/// so the boot loop keeps cycling (bridge input, traces, draws) between
/// loads instead of freezing in one multi-second frame on the Pi 1B.
/// Every sound is still loaded before Audio is handed out — nothing goes
/// lazy after init. Load order matches the old one-shot Audio::new.
pub struct AudioInit {
    loaded: Vec<Sound>,
    started: f64,
}

/// Result of one AudioInit::step.
pub enum AudioStep {
    /// Sound at index with this name finished loading; call step() again
    /// (the call after the last load returns Done).
    Loaded(usize, &'static str),
    /// Init finished: Some(Audio), or None if a load failed (the game
    /// continues silent, as before).
    Done(Option<Audio>),
}

impl Default for AudioInit {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioInit {
    pub fn new() -> Self {
        Self {
            loaded: Vec::new(),
            started: macroquad::time::get_time(),
        }
    }

    /// Wall time since the initializer was created (for the trace).
    pub fn elapsed(&self) -> f64 {
        macroquad::time::get_time() - self.started
    }

    /// Load exactly one sound; call once per frame until Done.
    pub async fn step(&mut self) -> AudioStep {
        let i = self.loaded.len();
        let result = match i {
            0 => load_sound_from_bytes(&sine_loop_wav(SIDETONE_HZ)).await,
            1 => load_sound_from_bytes(&noise_loop_wav(3.0)).await,
            2 => load_sound_from_bytes(include_bytes!("../assets/sounds/tape_in.wav")).await,
            3 => load_sound_from_bytes(include_bytes!("../assets/sounds/tape_tear.wav")).await,
            4 => load_sound_from_bytes(include_bytes!("../assets/sounds/qsl_out.wav")).await,
            5 => load_sound_from_bytes(include_bytes!("../assets/sounds/bell.wav")).await,
            6 => load_sound_from_bytes(&crt_on_wav()).await,
            7 => load_sound_from_bytes(&crt_off_wav()).await,
            8 => load_sound_from_bytes(include_bytes!("../assets/sounds/egg_fanfare.wav")).await,
            9 => load_sound_from_bytes(&stamp_wav()).await,
            // The signature is the same every time, so the scratch is
            // rendered once at startup (Radio renders it on first use).
            10 => {
                load_sound_from_bytes(&pen_sign_wav(
                    &crate::signature::sign_speeds(&crate::signature::examiner_signature()),
                    crate::signature::SIGN_SECONDS,
                ))
                .await
            }
            11 => load_sound_from_bytes(include_bytes!("../assets/sounds/paper_in.wav")).await,
            12 => load_sound_from_bytes(include_bytes!("../assets/sounds/key.wav")).await,
            13 => {
                load_sound_from_bytes(include_bytes!("../assets/sounds/carriage_return.wav")).await
            }
            // The license-class sample words, pre-rendered: loading a CW
            // sound on the transition frame stalls the Pi for seconds (the
            // audio thread is starved by the startup redraws).
            14..=16 => {
                let word = ["MAIL", "SERVER", "CQD"][i - 14];
                load_sound_from_bytes(&render_cw_wav(word, 12.0, INCOMING_HZ)).await
            }
            _ => return AudioStep::Done(Some(self.finish())),
        };
        let Ok(sound) = result else {
            return AudioStep::Done(None);
        };
        self.loaded.push(sound);
        // Even the last load reports Loaded so every load is traceable;
        // the next step() call hits the catch-all arm and returns Done.
        AudioStep::Loaded(i, LOAD_NAMES[i])
    }

    // shortcut: sounds map to Audio fields by load position — keep this
    // order in sync with the step() match arms above.
    fn finish(&mut self) -> Audio {
        debug_assert_eq!(self.loaded.len(), LOAD_COUNT);
        let mut it = std::mem::take(&mut self.loaded).into_iter();
        let audio = Audio {
            sidetone: it.next().unwrap(),
            hiss: it.next().unwrap(),
            cw: None,
            pending_cw: Vec::new(),
            tape_in: it.next().unwrap(),
            tape_tear: it.next().unwrap(),
            qsl: it.next().unwrap(),
            bell: it.next().unwrap(),
            crt_on: it.next().unwrap(),
            crt_off: it.next().unwrap(),
            egg_music: it.next().unwrap(),
            stamp: it.next().unwrap(),
            pen: it.next().unwrap(),
            paper_in: it.next().unwrap(),
            key_click: it.next().unwrap(),
            carriage: it.next().unwrap(),
            samples: it.collect(),
        };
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
        audio
    }
}

impl Audio {
    pub fn crt_on(&self) {
        play_sound(
            &self.crt_on,
            PlaySoundParams {
                looped: false,
                volume: db(-10.0),
            },
        );
    }

    pub fn crt_off(&self) {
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
        play_sound(
            &self.pen,
            PlaySoundParams {
                looped: false,
                volume: db(-4.0),
            },
        );
    }

    pub fn paper_in(&self) {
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
        play_sound(
            &self.key_click,
            PlaySoundParams {
                looped: false,
                volume: 1.0,
            },
        );
    }

    pub fn carriage_return(&self) {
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
        if let Some(sound) = self.samples.get(index) {
            self.pending_cw.push((now + delay, sound.clone()));
        }
    }

    pub fn stop_cw(&self) {
        if let Some(cw) = &self.cw {
            stop_sound(cw);
        }
    }

    /// EGG_DB in Radio.gd.
    pub fn egg_start(&self) {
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

    pub fn set_key(&self, down: bool) {
        set_sound_volume(&self.sidetone, if down { db(-8.0) } else { 0.0 });
    }

    pub fn set_ether(&self, on: bool) {
        set_sound_volume(&self.hiss, if on { db(-20.0) } else { 0.0 });
    }

    pub async fn apply(&mut self, effects: &[Effect], now: f64) {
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
                    let bytes = render_cw_wav(text, *wpm, INCOMING_HZ);
                    if let Ok(sound) = load_sound_from_bytes(&bytes).await {
                        if *delay > 0.0 {
                            self.pending_cw.push((now + delay, sound));
                        } else {
                            play_sound(
                                &sound,
                                PlaySoundParams {
                                    looped: false,
                                    volume: db(-10.0),
                                },
                            );
                            self.cw = Some(sound);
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
                play_sound(
                    &sound,
                    PlaySoundParams {
                        looped: false,
                        volume: db(-10.0),
                    },
                );
                self.cw = Some(sound);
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
}
