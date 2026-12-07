use macroquad::conf::Conf;
use macroquad::prelude::*;
use macroquad::text::{load_ttf_font_from_bytes, Font};
use macroquad::texture::{FilterMode, Texture2D};
use morse_pi1::audio::{Audio, AudioInit, AudioStep};
use morse_pi1::config;
use morse_pi1::controller::{Effect, GameController};
use morse_pi1::crt::Crt;
use morse_pi1::egg::{EasterEgg, CODES as EASTER_EGG_CODES};
use morse_pi1::input::{BridgeEvent, BridgeInput};
use morse_pi1::metrics::{rss_bytes, FrameStats};
use morse_pi1::morse;
use morse_pi1::render::{sample_word, EggFrameKey, LicenseAnim, Renderer, SAMPLE_WPM};
use morse_pi1::rhythm::Rhythm;
use morse_pi1::scores::{HighScores, ScoreEntry};
use morse_pi1::signature;
use morse_pi1::state::{GameState, State, TransmissionEntry};
use morse_pi1::words::WordGenerator;
use std::time::{Duration, Instant};
use time::OffsetDateTime;

struct Args {
    no_bridge: bool,
    frames: Option<u64>,
    seconds: Option<f64>,
    screenshot: Option<String>,
    screenshot_crt: bool,
    width: u32,
    height: u32,
    screen: String,
    interactive: bool,
}

struct App {
    renderer: Renderer,
    state: GameState,
    scores: HighScores,
    bridge: Option<BridgeInput>,
    last_bridge_packet: Option<Instant>,
    rhythm: Rhythm,
    words: WordGenerator,
    controller: GameController,
    key_down_since: Option<Instant>,
    stats: FrameStats,
    rss: Option<u64>,
    frames: u64,
    started: Instant,
    frame_limit: Option<u64>,
    time_limit: Option<Duration>,
    screenshot: Option<String>,
    screenshot_crt: bool,
    screen: String,
    cache: RenderTarget,
    cache_key: String,
    crt: Option<Crt>,
    crt_target: RenderTarget,
    /// Post-jump egg frames are cached here and re-shaded by the tube
    /// while Renderer::egg_frame_key holds (the egg's textured fills into
    /// the CRT target are the Pi 1B's slow path; a cache hit draws none).
    /// Some iff the CRT exists — the cache is only read through the tube.
    egg_cache: Option<RenderTarget>,
    egg_cache_key: Option<EggFrameKey>,
    quitting: bool,
    first_scene_drawn: bool,
    audio_started: bool,
    audio_init: Option<AudioInit>,
    powered_on: bool,
    interactive: bool,
    audio: Option<Audio>,
    effect_queue: Vec<Effect>,
    abort_armed_until: f64,
    last_input: f64,
    menu_sequence: String,
    menu_last_element: f64,
    menu_decoded: String,
    menu_morse_prev: bool,
    egg: EasterEgg,
    card_lift: [f32; 3],
    stamp_start: f64,
    stamp_class: String,
    sample_for: i32,
    sample_start: f64,
    sign_start: f64,
    sign_path: Vec<[f32; 3]>,
    key_command_state: Option<State>,
    press_state: Option<State>,
    ether_on: bool,
    trace: bool,
    trace_state: Option<State>,
    trace_practice: Option<String>,
    warm_queue: Vec<(char, u16)>,
}

fn parse_args() -> Args {
    let mut args = Args {
        no_bridge: false,
        frames: None,
        seconds: None,
        screenshot: None,
        screenshot_crt: false,
        width: 1024,
        height: 768,
        screen: "main".to_string(),
        interactive: true,
    };
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--no-bridge" => args.no_bridge = true,
            "--frames" => args.frames = iter.next().and_then(|value| value.parse().ok()),
            "--seconds" => args.seconds = iter.next().and_then(|value| value.parse().ok()),
            "--screenshot" => {
                args.screenshot = iter.next();
                // Last screenshot flag wins: a plain --screenshot after
                // --screenshot-crt captures the flat picture again.
                args.screenshot_crt = false;
            }
            "--screenshot-crt" => {
                args.screenshot = iter.next();
                if args.screenshot.is_none() {
                    eprintln!("--screenshot-crt requires a file path");
                    std::process::exit(2);
                }
                args.screenshot_crt = true;
            }
            "--width" => {
                args.width = iter
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(1024)
            }
            "--height" => {
                args.height = iter
                    .next()
                    .and_then(|value| value.parse().ok())
                    .unwrap_or(768)
            }
            "--screen" => {
                args.screen = iter.next().unwrap_or_else(|| "main".to_string());
                args.interactive = false;
            }
            _ => {}
        }
    }
    args
}

fn window_conf() -> Conf {
    let args = parse_args();
    Conf {
        miniquad_conf: miniquad::conf::Conf {
            window_title: "Morse BBS".to_string(),
            window_width: args.width as i32,
            window_height: args.height as i32,
            high_dpi: false,
            platform: miniquad::conf::Platform {
                // The Pi 1B's fkms vblank is flaky: when it stalls, a vsynced
                // swap blocks ~1s per frame. No vsync; the loop paces itself.
                swap_interval: Some(0),
                ..Default::default()
            },
            ..Default::default()
        },
        default_filter_mode: FilterMode::Nearest,
        ..Default::default()
    }
}

impl App {
    async fn new(args: Args) -> Self {
        let font: Font = load_ttf_font_from_bytes(include_bytes!("../assets/fonts/terminal.ttf"))
            .expect("load terminal font");
        let paper = Texture2D::from_file_with_format(
            include_bytes!("../assets/images/paper_grain.png"),
            None,
        );
        let wordmark = Texture2D::from_file_with_format(
            include_bytes!("../assets/images/donasdoshlo-wordmark.png"),
            None,
        );
        let qr = Texture2D::from_file_with_format(
            include_bytes!("../assets/images/donasdoshlo-qr.png"),
            None,
        );
        for texture in [&paper, &wordmark, &qr] {
            texture.set_filter(FilterMode::Nearest);
        }
        let bridge = if args.no_bridge {
            None
        } else {
            BridgeInput::bind(5005).ok()
        };
        let mut state = GameState::new();
        let mut scores = if args.interactive {
            HighScores::new(
                data_path("high_scores.json"),
                data_path("telegram_archive.json"),
            )
        } else {
            HighScores::in_memory()
        };
        // Audio starts a few frames in (see the main loop): on the Pi 1B's
        // single core the startup render burst starves the fresh ALSA thread
        // and quad-snd panics on the underrun.
        let audio = None;
        let cache = render_target(args.width, args.height);
        cache.texture.set_filter(FilterMode::Nearest);
        let crt_target = render_target(args.width, args.height);
        crt_target.texture.set_filter(FilterMode::Nearest);
        // The CRT tube exists in interactive mode and in --screenshot-crt
        // captures; plain screenshot/golden captures keep the direct,
        // unshaded picture. The screenshot tube is forced fully open (no
        // power animation) so frame 2 is already the steady tube look.
        let crt = if args.interactive || args.screenshot_crt {
            let mut crt = Crt::new(args.width as f32, args.height as f32);
            if args.screenshot_crt {
                if let Some(tube) = crt.as_mut() {
                    tube.force_open();
                }
            }
            crt
        } else {
            None
        };
        // The egg frame cache is only ever read through the tube (a cache
        // hit requires crt_on), so it is allocated only with the CRT.
        let egg_cache = crt.is_some().then(|| {
            let target = render_target(args.width, args.height);
            target.texture.set_filter(FilterMode::Nearest);
            target
        });
        if args.screenshot_crt {
            if crt.is_none() {
                // A flat picture under a -crt name would pass as a tube
                // capture; refuse instead.
                eprintln!("CRT shader unavailable");
                std::process::exit(2);
            }
            if std::env::var_os("MORSE_NO_CRT").is_some() {
                eprintln!("warning: MORSE_NO_CRT ignored in --screenshot-crt mode");
            }
        }
        match args.screen.as_str() {
            "main" => {}
            "difficulty" => state.current_state = State::DifficultySelect,
            "shift_end" => {
                state.current_state = State::ShiftEnd;
                state.nickname = "MOONUG".to_string();
                state.mode = "words".to_string();
                state.difficulty = "easy".to_string();
                state.shift_end_time = OffsetDateTime::now_utc().unix_timestamp() as f64 - 3.0;
                state.current_word = "CI".to_string();
                state.letter_colors = vec!["white".to_string(), "white".to_string()];
                state.current_letter_index = 0;
                state.words_completed = 3;
                state.score = 3;
                state.total_errors = 0;
                state.streak_count = 3;
                state.time_remaining = 0.0;
                state.game_start_time = -1.0;
                state.word_start_time = -1.0;
                state.word_time_limit = 12.2;
                state.speed_wpm = 0.0;
                state.speed_samples.clear();
                state.bonus_time_received = -1.0;
                state.bonus_total = 0.0;
                state.transmission_log.push(TransmissionEntry {
                    word: "MAIL".to_string(),
                    sent: false,
                    seconds: 12.2,
                    errors: 0,
                    bonus: 0,
                    wpm: 0.0,
                });
            }
            "practice" => {
                state.current_state = State::Practice;
                state.practice_mode = "koch".to_string();
                state.practice_letter = "K".to_string();
                state.practice_letter_color = "white".to_string();
                state.practice_completed = 0;
                state.practice_errors = 0;
                state.practice_level = 2;
                state.practice_recent.clear();
                state.practice_revealed = true;
                state.practice_new_letter_time = -1.0;
                state.speed_change_time = -1.0;
            }
            "playing" => {
                state.current_state = State::Playing;
                state.nickname = "MOONUG".to_string();
                state.mode = "words".to_string();
                state.difficulty = "easy".to_string();
                state.current_word = "CI".to_string();
                state.letter_colors = vec!["white".to_string(), "white".to_string()];
                state.current_letter_index = 0;
                state.words_completed = 3;
                state.score = 3;
                state.total_errors = 0;
                state.streak_count = 3;
                state.time_remaining = 60.9;
                state.game_start_time = -1.0;
                state.word_start_time = -1.0;
                state.word_time_limit = 12.2;
                state.speed_wpm = 0.0;
                state.speed_samples.clear();
                state.bonus_time_received = -1.0;
                state.bonus_total = 0.0;
                state.transmission_log.push(TransmissionEntry {
                    word: "MAIL".to_string(),
                    sent: false,
                    seconds: 12.2,
                    errors: 0,
                    bonus: 0,
                    wpm: 0.0,
                });
            }
            "ready" => {
                state.current_state = State::Ready;
                state.nickname = "MOONUG".to_string();
                state.difficulty = "easy".to_string();
                state.connection_phase = 1;
                state.key_check_ok = true;
                state.key_check_text = "OK - THAT WAS A DOT (0.12s)".to_string();
            }
            "nickname" => {
                state.current_state = State::NicknameInput;
                state.mode = "words".to_string();
                state.difficulty = "easy".to_string();
                state.nickname_input = "MOONUG".to_string();
                state.cursor_visible = false;
            }
            "game_over" => {
                state.current_state = State::GameOver;
                state.nickname = "MOONUG".to_string();
                state.mode = "words".to_string();
                state.difficulty = "easy".to_string();
                state.qsl_shown_time = 0.0;
                state.words_completed = 5;
                state.total_errors = 1;
                state.previous_best = 10;
                state.returning = true;
                state.speed_samples = vec![8.4, 8.4];
                state.speed_wpm = 8.4;
                state.transmission_log.push(TransmissionEntry {
                    word: "MAIL".to_string(),
                    sent: true,
                    seconds: 10.0,
                    errors: 0,
                    bonus: 0,
                    wpm: 8.4,
                });
                state.transmission_log.push(TransmissionEntry {
                    word: "CQ".to_string(),
                    sent: true,
                    seconds: 8.0,
                    errors: 1,
                    bonus: 0,
                    wpm: 6.0,
                });
                state.transmission_log.push(TransmissionEntry {
                    word: "TEST".to_string(),
                    sent: false,
                    seconds: 12.0,
                    errors: 0,
                    bonus: 0,
                    wpm: 0.0,
                });
                scores.add_score(ScoreEntry {
                    nickname: "OTHER".to_string(),
                    score: 10,
                    words_completed: 10,
                    time_taken: 80.0,
                    errors: 0,
                    difficulty: "easy".to_string(),
                    wpm: 9.0,
                    telegrams: 0,
                    date: "2026-12-04T12:00:00".to_string(),
                });
                scores.add_score(ScoreEntry {
                    nickname: "MOONUG".to_string(),
                    score: 4,
                    words_completed: 4,
                    time_taken: 90.0,
                    errors: 2,
                    difficulty: "easy".to_string(),
                    wpm: 6.0,
                    telegrams: 0,
                    date: "2026-12-05T13:00:00".to_string(),
                });
            }
            "high_scores" => {
                state.current_state = State::HighScores;
                scores.add_score(ScoreEntry {
                    nickname: "MOONUG".to_string(),
                    score: 7,
                    words_completed: 7,
                    time_taken: 88.0,
                    errors: 1,
                    difficulty: "easy".to_string(),
                    wpm: 8.4,
                    telegrams: 0,
                    date: "2026-12-05T14:00:00".to_string(),
                });
                scores.add_score(ScoreEntry {
                    nickname: "DOC".to_string(),
                    score: 5,
                    words_completed: 5,
                    time_taken: 90.0,
                    errors: 3,
                    difficulty: "easy".to_string(),
                    wpm: 6.1,
                    telegrams: 0,
                    date: "2026-12-05T13:00:00".to_string(),
                });
            }
            _ => eprintln!(
                "screen '{}' is not implemented yet; rendering main",
                args.screen
            ),
        }
        Self {
            renderer: Renderer::new(
                font,
                paper,
                wordmark,
                qr,
                args.width as f32,
                args.height as f32,
            ),
            state,
            scores,
            bridge,
            last_bridge_packet: None,
            rhythm: Rhythm::new(),
            words: WordGenerator::new(),
            controller: GameController::new(7),
            key_down_since: None,
            audio,
            effect_queue: Vec::new(),
            abort_armed_until: 0.0,
            last_input: get_time() as f64,
            menu_sequence: String::new(),
            menu_decoded: String::new(),
            menu_morse_prev: false,
            egg: EasterEgg::new(),
            card_lift: [1.0, 0.0, 0.0],
            stamp_start: -1.0,
            stamp_class: String::new(),
            sample_for: -1,
            sample_start: 0.0,
            sign_start: -1.0,
            sign_path: Vec::new(),
            menu_last_element: -1.0,
            key_command_state: None,
            press_state: None,
            ether_on: true,
            trace: std::env::var_os("MORSE_TRACE").is_some(),
            trace_state: None,
            trace_practice: None,
            warm_queue: if args.interactive {
                Renderer::font_atlas_warmup_list()
            } else {
                Vec::new()
            },
            stats: FrameStats::default(),
            rss: None,
            frames: 0,
            started: Instant::now(),
            frame_limit: args.frames,
            time_limit: args.seconds.map(Duration::from_secs_f64),
            screenshot: args.screenshot,
            screenshot_crt: args.screenshot_crt,
            cache,
            cache_key: String::new(),
            crt,
            crt_target,
            egg_cache,
            egg_cache_key: None,
            quitting: false,
            first_scene_drawn: false,
            audio_started: false,
            audio_init: None,
            powered_on: false,
            interactive: args.interactive,
            screen: args.screen,
        }
    }

    fn handle_bridge(&mut self) {
        let Some(bridge) = &self.bridge else { return };
        let events = bridge.poll();
        if events.is_empty() {
            return;
        }
        let polled = Instant::now();
        let now = get_time() as f64;
        for (arrived, event) in events {
            // The packet's own arrival time, not the (possibly much later)
            // processing time: a slow redraw frame must not compress the
            // gaps between key events.
            let at = now - polled.duration_since(arrived).as_secs_f64();
            match event {
                BridgeEvent::Hello(_) | BridgeEvent::Ping => {
                    self.last_bridge_packet = Some(Instant::now());
                }
                BridgeEvent::Down => {
                    self.last_bridge_packet = Some(Instant::now());
                    if self.interactive {
                        self.key_down(at);
                    }
                }
                BridgeEvent::Up(duration) => {
                    self.last_bridge_packet = Some(Instant::now());
                    if self.interactive {
                        self.key_up(Some(duration), at);
                    }
                }
                BridgeEvent::Invalid(_) => {}
            }
        }
    }

    fn bridge_online(&self) -> bool {
        self.last_bridge_packet
            .map(|seen| seen.elapsed() < Duration::from_secs(3))
            .unwrap_or(false)
    }

    /// Port of Main._begin_morse_press/_morse_release: SPACE and the
    /// telegraph key both drive the Morse key. `at` is the event's arrival
    /// time (bridge) or the current time (keyboard).
    fn key_down(&mut self, at: f64) {
        if self.key_down_since.is_some() {
            return;
        }
        // A telegraph key press skips the egg once the jump has happened
        // (Main._begin_morse_press); the press is swallowed either way.
        if self.egg.is_playing() {
            if self.egg.skip(at) {
                if let Some(audio) = &self.audio {
                    audio.egg_stop();
                }
            }
            return;
        }
        if self.state.current_state == State::GameOver
            && at - self.state.qsl_shown_time < QSL_KEY_DELAY
        {
            return;
        }
        // Stamping/signing screens swallow the key (Main._begin_morse_press).
        if (self.state.current_state == State::DifficultySelect && self.stamp_start >= 0.0)
            || (self.state.current_state == State::NicknameInput && self.sign_start >= 0.0)
        {
            return;
        }
        self.key_down_since = Some(Instant::now());
        self.last_input = at;
        if let Some(audio) = &self.audio {
            audio.set_key(true);
        }
        let now = at;
        if is_key_command_screen(self.state.current_state) {
            self.menu_morse_press(now);
            // The press belongs to the screen it lands on after a possible
            // flush-driven transition; None drops the release.
            self.press_state = if is_key_command_screen(self.state.current_state) {
                Some(self.state.current_state)
            } else {
                None
            };
            return;
        }
        self.press_state = Some(self.state.current_state);
        let effects = match self.state.current_state {
            State::Ready | State::Playing => {
                self.controller
                    .on_key_press(&mut self.state, &mut self.rhythm, now)
            }
            State::Practice => {
                self.controller
                    .on_practice_key_press(&mut self.state, &mut self.rhythm, now)
            }
            State::ShiftEnd => self.skip_shift_end(now),
            _ => Vec::new(),
        };
        self.effect_queue.extend(effects);
    }

    /// `bridge_duration`: the GPIO bridge measures the press itself, so at
    /// low frame rates a DOWN+UP pair polled in one batch still gets the
    /// true duration (keyboard passes None and is timed locally). `at` is
    /// the event's arrival time.
    fn key_up(&mut self, bridge_duration: Option<f64>, at: f64) {
        let Some(started) = self.key_down_since.take() else {
            return;
        };
        let duration = bridge_duration.unwrap_or_else(|| started.elapsed().as_secs_f64());
        self.last_input = at;
        if let Some(audio) = &self.audio {
            audio.set_key(false);
        }
        let now = at;
        // Drop the release when the screen changed mid-press (a menu letter
        // flushed by this press, or keyboard nav while the key was down).
        if self.press_state.take() != Some(self.state.current_state) {
            return;
        }
        if is_key_command_screen(self.state.current_state) {
            self.menu_morse_release(duration, now);
            return;
        }
        let effects = match self.state.current_state {
            State::Playing => {
                self.controller
                    .on_key_release(&mut self.state, &mut self.rhythm, duration, now)
            }
            State::Practice => self.controller.on_practice_key_release(
                &mut self.state,
                &mut self.rhythm,
                duration,
                now,
            ),
            State::Ready => {
                if duration >= LONG_KEY_HOLD {
                    self.state
                        .change_state(State::MainMenu, &mut self.rhythm, now);
                    Vec::new()
                } else if self.state.connection_phase >= 2 {
                    self.controller.start_game_from_ready(
                        &mut self.state,
                        &mut self.words,
                        &self.scores,
                        &mut self.rhythm,
                        now,
                    )
                } else {
                    self.controller.on_ready_key_release(
                        &mut self.state,
                        &mut self.rhythm,
                        duration,
                    )
                }
            }
            State::GameOver => self.qsl_key_release(duration, now),
            _ => Vec::new(),
        };
        self.effect_queue.extend(effects);
    }

    /// Port of Main._skip_shift_end.
    fn skip_shift_end(&mut self, now: f64) -> Vec<Effect> {
        if self.state.current_state == State::ShiftEnd
            && now - self.state.shift_end_time >= config::SHIFT_END_SKIP_AFTER
        {
            let mut effects = Vec::new();
            self.controller
                .show_qsl(&mut self.state, &mut self.rhythm, now, &mut effects);
            effects
        } else {
            Vec::new()
        }
    }

    /// Port of Main._qsl_key_release: dot for another shift, dash for the
    /// menu, a long hold for the station log.
    fn qsl_key_release(&mut self, duration: f64, now: f64) -> Vec<Effect> {
        if duration >= LONG_KEY_HOLD {
            self.state
                .change_state(State::HighScores, &mut self.rhythm, now);
        } else if self.rhythm.is_dot(duration) {
            self.qsl_again(now);
        } else {
            self.state
                .change_state(State::MainMenu, &mut self.rhythm, now);
        }
        Vec::new()
    }

    /// Port of Main._qsl_again: another shift with the same callsign/class.
    fn qsl_again(&mut self, now: f64) {
        self.state.previous_best = self
            .scores
            .previous_best(&self.state.nickname, &self.state.difficulty);
        self.state.returning = self.scores.has_played(&self.state.nickname);
        self.controller
            .start_new_game(&mut self.state, &mut self.rhythm, now);
    }

    /// Port of Main._run_menu_action.
    fn run_menu_action(&mut self, action: &str, now: f64) {
        self.menu_sequence.clear();
        self.menu_decoded.clear();
        match action {
            "start" => {
                self.state.mode = "words".to_string();
                self.state
                    .change_state(State::DifficultySelect, &mut self.rhythm, now);
            }
            "practice" => {
                let effects =
                    self.controller
                        .start_practice_mode(&mut self.state, &mut self.rhythm, now);
                self.effect_queue.extend(effects);
            }
            "high_scores" => self
                .state
                .change_state(State::HighScores, &mut self.rhythm, now),
            _ => {}
        }
    }

    /// Port of Main._select_license without the stamp animation: the class
    /// is stamped on ENTER, then the callsign screen.
    /// Port of Main._select_license: ENTER stamps the chosen card
    /// APPROVED; the stamp animation then carries the license to the
    /// callsign screen (update_license_select).
    fn select_license(&mut self, now: f64) {
        if self.stamp_start >= 0.0 {
            return;
        }
        self.stamp_class = self.state.selected_menu_action().to_string();
        self.stamp_start = now;
        if let Some(audio) = &self.audio {
            audio.stop_cw();
            audio.stamp();
        }
    }

    fn license_anim(&self, now: f64) -> LicenseAnim {
        LicenseAnim {
            card_lift: self.card_lift,
            stamp_elapsed: if self.stamp_start >= 0.0 {
                now - self.stamp_start
            } else {
                -1.0
            },
            sample_letter: self.sample_letter(now),
        }
    }

    /// Port of Main._sample_letter: the letter of the chosen card's sample
    /// sounding now (-1: none yet or done), in Radio's CW timing.
    fn sample_letter(&self, now: f64) -> i32 {
        if self.sample_for < 0 {
            return -1;
        }
        let cls = self.state.difficulty_options[self.sample_for as usize].action;
        let word = sample_word(cls);
        let mut t = now - self.sample_start;
        if t < 0.0 {
            return -1;
        }
        let unit = 1.2 / SAMPLE_WPM;
        for (k, ch) in word.chars().enumerate() {
            let code = morse::encode_char(ch).unwrap_or("");
            let len = (code.matches('-').count() * 3
                + code.matches('.').count()
                + code.len().saturating_sub(1)) as f64
                * unit;
            let gap = if k + 1 < word.len() { 3.0 * unit } else { 0.0 };
            if t < len + gap {
                return k as i32; // held through the gap, so it doesn't blink
            }
            t -= len + gap;
        }
        -1
    }

    /// True while the difficulty screen animates (card lift, stamp, sample
    /// highlight): the cache is bypassed and the screen redraws each frame.
    fn license_animating(&self, now: f64) -> bool {
        if self.stamp_start >= 0.0 || self.sample_letter(now) >= 0 {
            return true;
        }
        (0..3).any(|i| {
            let target = if i == self.state.selected_difficulty_index {
                1.0
            } else {
                0.0
            };
            (self.card_lift[i] - target).abs() > 0.001
        })
    }

    /// Port of Main._update_license_select.
    fn update_license_select(&mut self, now: f64, delta: f64) {
        if self.state.current_state != State::DifficultySelect {
            self.card_lift = [1.0, 0.0, 0.0];
            self.stamp_start = -1.0;
            if self.sample_for >= 0 {
                if let Some(audio) = &self.audio {
                    audio.stop_cw();
                }
                self.sample_for = -1;
            }
            return;
        }
        for i in 0..3 {
            let target = if i == self.state.selected_difficulty_index {
                1.0
            } else {
                0.0
            };
            let delta = delta / 0.14; // CARD_LIFT_SECONDS
            self.card_lift[i] = if (target - self.card_lift[i]).abs() <= delta as f32 {
                target
            } else {
                self.card_lift[i] + (target - self.card_lift[i]).signum() * delta as f32
            };
        }
        if self.sample_for != self.state.selected_difficulty_index as i32 && self.stamp_start < 0.0
        {
            self.sample_for = self.state.selected_difficulty_index as i32;
            self.sample_start = now + 0.3; // SAMPLE_DELAY
            if let Some(audio) = &mut self.audio {
                audio.play_sample(self.state.selected_difficulty_index, 0.3, now);
            }
        }
        if self.stamp_start >= 0.0 && now - self.stamp_start >= 0.8 {
            // STAMP_SECONDS
            self.stamp_start = -1.0;
            if let Some(audio) = &self.audio {
                audio.paper_in();
            }
            let class = self.stamp_class.clone();
            self.state.mode = if class == "telegram" {
                "telegram"
            } else {
                "words"
            }
            .to_string();
            self.state.set_difficulty(&class);
            self.state
                .change_state(State::NicknameInput, &mut self.rhythm, now);
        }
    }

    /// Port of Main._start_signing: the examiner signs the license.
    fn start_signing(&mut self, now: f64) {
        if self.sign_path.is_empty() {
            self.sign_path = signature::examiner_signature();
        }
        self.sign_start = now;
        if let Some(audio) = &self.audio {
            audio.pen_sign();
        }
    }

    /// Keyboard navigation, port of Main._menu_keydown and friends.
    fn handle_input(&mut self) {
        let now = get_time() as f64;
        if self.quitting {
            return;
        }
        // While the egg plays any key skips it (once the jump has
        // happened); the keyboard is otherwise swallowed.
        if self.egg.is_playing() {
            if get_last_key_pressed().is_some() && self.egg.skip(now) {
                if let Some(audio) = &self.audio {
                    audio.egg_stop();
                }
            }
            return;
        }
        // Being stamped / signed: the screen swallows the keyboard
        // (Main._difficulty_keydown/_nickname_keydown early returns).
        if (self.state.current_state == State::DifficultySelect && self.stamp_start >= 0.0)
            || (self.state.current_state == State::NicknameInput && self.sign_start >= 0.0)
        {
            return;
        }
        // Typewriter sounds (Main._keypress_sound): ESC returns the
        // carriage, other keys click; SPACE is the Morse key.
        if let Some(key) = get_last_key_pressed() {
            if key != KeyCode::Space {
                if let Some(audio) = &self.audio {
                    if key == KeyCode::Escape {
                        audio.carriage_return();
                    } else {
                        audio.key_click();
                    }
                }
            }
        }
        // Ctrl+Alt+Q really closes (Main._handle_keydown): the tube
        // switches off first, the loop exits when the animation ends.
        if is_key_pressed(KeyCode::Q)
            && (is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl))
            && (is_key_down(KeyCode::LeftAlt) || is_key_down(KeyCode::RightAlt))
        {
            self.quitting = true;
            if let Some(crt) = self.crt.as_mut() {
                crt.power_off(now);
            }
            if let Some(audio) = &self.audio {
                audio.crt_off();
            }
            return;
        }
        if is_key_pressed(KeyCode::Space) {
            self.key_down(now);
        }
        if is_key_released(KeyCode::Space) {
            self.key_up(None, now);
        }
        let now = get_time() as f64;
        let state = self.state.current_state;
        if is_key_pressed(KeyCode::Up) || is_key_pressed(KeyCode::Down) {
            self.last_input = now;
            let direction = if is_key_pressed(KeyCode::Up) { -1 } else { 1 };
            match state {
                State::MainMenu | State::DifficultySelect => {
                    self.state.move_menu_selection(direction);
                }
                _ => {}
            }
        }
        if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::Right) {
            self.last_input = now;
            if state == State::DifficultySelect {
                let direction = if is_key_pressed(KeyCode::Left) { -1 } else { 1 };
                self.state.move_menu_selection(direction);
            }
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter) {
            self.last_input = now;
            match state {
                State::MainMenu => {
                    let action = self.state.selected_menu_action();
                    self.run_menu_action(action, now);
                }
                State::DifficultySelect => self.select_license(now),
                State::NicknameInput => {
                    if self.sign_start < 0.0 && self.state.confirm_nickname(&self.scores) {
                        self.start_signing(now);
                    }
                }
                State::ShiftEnd => {
                    let effects = self.skip_shift_end(now);
                    self.effect_queue.extend(effects);
                }
                State::GameOver => self.qsl_again(now),
                State::Practice => {
                    let mut effects = Vec::new();
                    self.controller
                        .replay_practice_sound(&self.state, 0.0, &mut effects);
                    self.effect_queue.extend(effects);
                }
                _ => {}
            }
        }
        if is_key_pressed(KeyCode::Escape) {
            self.last_input = now;
            match state {
                State::MainMenu => {}
                State::Playing => {
                    if now < self.abort_armed_until {
                        self.abort_armed_until = 0.0;
                        self.state
                            .change_state(State::MainMenu, &mut self.rhythm, now);
                    } else {
                        self.abort_armed_until = now + ABORT_CONFIRM_SECONDS;
                    }
                }
                State::Practice => {
                    let effects = self.controller.leave_practice();
                    self.effect_queue.extend(effects);
                    self.state
                        .change_state(State::MainMenu, &mut self.rhythm, now);
                }
                _ => self
                    .state
                    .change_state(State::MainMenu, &mut self.rhythm, now),
            }
        }
        if is_key_pressed(KeyCode::Tab) {
            self.last_input = now;
            match state {
                State::HighScores => self.state.switch_high_score_difficulty(),
                State::Practice => {
                    let effects = self.controller.toggle_practice_mode(&mut self.state);
                    self.effect_queue.extend(effects);
                }
                _ => {}
            }
        }
        if is_key_pressed(KeyCode::Backspace) && state == State::NicknameInput {
            self.last_input = now;
            self.state.remove_nickname_char();
        }
        if is_key_pressed(KeyCode::C) {
            self.last_input = now;
            match state {
                State::Playing => self.controller.clear_current_input(&mut self.state),
                State::Practice => self.controller.clear_practice_input(&mut self.state),
                _ => {}
            }
        }
        if is_key_pressed(KeyCode::L) && state == State::GameOver {
            self.last_input = now;
            self.state
                .change_state(State::HighScores, &mut self.rhythm, now);
        }
        if is_key_pressed(KeyCode::B) && state == State::DifficultySelect {
            self.last_input = now;
            self.state
                .change_state(State::MainMenu, &mut self.rhythm, now);
        }
        while let Some(ch) = get_char_pressed() {
            self.last_input = now;
            match state {
                State::MainMenu => {
                    if let Some(index) = self
                        .state
                        .menu_options
                        .iter()
                        .position(|option| option.key.eq_ignore_ascii_case(&ch.to_string()))
                    {
                        self.state.selected_menu_index = index;
                        let action = self.state.selected_menu_action();
                        self.run_menu_action(action, now);
                    }
                }
                State::DifficultySelect => {
                    if let Some(index) = self
                        .state
                        .difficulty_options
                        .iter()
                        .position(|option| option.key.eq_ignore_ascii_case(&ch.to_string()))
                    {
                        self.state.selected_difficulty_index = index;
                        self.select_license(now);
                    }
                }
                State::NicknameInput if ALLOWED_NICK_CHARS.contains(ch) => {
                    self.state.add_nickname_char(ch);
                }
                _ => {}
            }
        }
    }

    /// Port of Main._menu_morse_press: the key on a command screen feeds the
    /// shared Rhythm so menu decoding adapts like play decoding.
    fn menu_morse_press(&mut self, now: f64) {
        self.sync_key_command_screen();
        // A press past the letter deadline ends the pending letter first;
        // after a long frame the deadline may have passed while the event
        // sat in the queue.
        self.flush_menu_letter(now);
        if !is_key_command_screen(self.state.current_state) {
            return;
        }
        self.sync_key_command_screen();
        let in_letter = !self.menu_sequence.is_empty();
        self.rhythm.on_press(now, in_letter);
        self.menu_last_element = -1.0;
        if self.trace {
            eprintln!("trace: press at {now:.2} seq '{}'", self.menu_sequence);
        }
    }

    /// Decode the pending menu letter if the inter-letter pause has passed.
    fn flush_menu_letter(&mut self, now: f64) {
        if !self.menu_sequence.is_empty()
            && self.menu_last_element >= 0.0
            && now - self.menu_last_element >= self.rhythm.letter_gap()
        {
            let pattern = self.rhythm.settle(&self.menu_sequence.clone(), "");
            self.menu_sequence.clear();
            self.on_key_command(&pattern, now);
        }
    }

    /// Port of Main._menu_morse_release; a release only lands on the screen
    /// the press started on.
    fn menu_morse_release(&mut self, duration: f64, now: f64) {
        let dot = self.rhythm.on_release(now, duration);
        self.menu_sequence.push(if dot { '.' } else { '-' });
        self.menu_last_element = now;
        if self.trace {
            eprintln!(
                "trace: release {duration:.2} at {now:.2} seq '{}' gap {:.2}",
                self.menu_sequence,
                self.rhythm.letter_gap()
            );
        }
    }

    fn sync_key_command_screen(&mut self) {
        if self.key_command_state != Some(self.state.current_state) {
            self.key_command_state = Some(self.state.current_state);
            self.menu_sequence.clear();
            self.menu_last_element = -1.0;
        }
    }

    /// Port of Main._update_key_commands: decode the keyed letter after the
    /// inter-letter pause.
    fn update_key_commands(&mut self, now: f64) {
        self.sync_key_command_screen();
        if !is_key_command_screen(self.state.current_state) || self.menu_last_element < 0.0 {
            return;
        }
        let idle = now - self.menu_last_element;
        if !self.menu_sequence.is_empty() {
            self.flush_menu_letter(now);
        } else if idle >= MENU_MORSE_IDLE_CLEAR {
            self.menu_last_element = -1.0;
        }
    }

    /// Port of Main._toggle_ether (Radio.toggle_ether; the port has no
    /// receptions to cut).
    fn toggle_ether(&mut self) {
        self.ether_on = !self.ether_on;
        self.controller.sync_ether(self.ether_on);
        if self.trace {
            eprintln!(
                "trace: ether {} at {:.2}",
                if self.ether_on { "on" } else { "off" },
                get_time()
            );
        }
        if let Some(audio) = &self.audio {
            audio.set_ether(self.ether_on);
        }
    }

    /// Port of Main._on_keyed_game_command: game-side dispatch of the prosign
    /// commands the controller decoded into Effect::KeyCommand (audio ignores
    /// them). The practice arms live in the controller; ether and the
    /// Playing clear stay here.
    fn on_game_command(&mut self, command: &str, now: f64, effects: &mut Vec<Effect>) {
        if self.trace {
            eprintln!(
                "trace: game command '{command}' on {:?} at {now:.2}",
                self.state.current_state
            );
        }
        match self.state.current_state {
            State::Practice => {
                if let Some(dispatch) = self.controller.dispatch_practice_command(
                    &mut self.state,
                    &mut self.rhythm,
                    command,
                    now,
                ) {
                    effects.extend(dispatch);
                } else if command == "ether" {
                    self.toggle_ether();
                }
            }
            _ => match command {
                // Reference routes non-practice clear to clear_current_input.
                "clear" => self.controller.clear_current_input(&mut self.state),
                "ether" => self.toggle_ether(),
                // Only "back" stays dropped: the reference abort path needs
                // its abort_by_morse flag, which the port lacks.
                _ => {}
            },
        }
    }

    /// Port of Main._on_key_command and the per-screen handlers.
    fn on_key_command(&mut self, pattern: &str, now: f64) {
        if self.trace {
            eprintln!(
                "trace: key command '{pattern}' on {:?} at {now:.2}",
                self.state.current_state
            );
        }
        match self.state.current_state {
            State::MainMenu => {
                if pattern == morse::HH || pattern == morse::AS {
                    self.menu_decoded.clear();
                    self.menu_last_element = -1.0;
                    if pattern == morse::AS {
                        self.toggle_ether();
                    }
                    return;
                }
                let letter = morse::decode(pattern);
                let action = match letter.as_str() {
                    "S" => "start",
                    "R" => "practice",
                    "L" => "high_scores",
                    _ => "",
                };
                if !action.is_empty() {
                    self.run_menu_action(action, now);
                    return;
                }
                // Port of Main._menu_key_command: decoded letters accumulate
                // (last 12) and a trailing easter egg code starts the egg.
                self.menu_decoded
                    .push_str(if letter.is_empty() { "?" } else { &letter });
                while self.menu_decoded.len() > 12 {
                    self.menu_decoded.remove(0);
                }
                for code in EASTER_EGG_CODES {
                    if self.menu_decoded.ends_with(code) {
                        self.menu_decoded.clear();
                        self.menu_last_element = -1.0;
                        self.egg.play(code, now);
                        if let Some(audio) = &self.audio {
                            audio.egg_start();
                        }
                        return;
                    }
                }
            }
            State::DifficultySelect => match pattern {
                // Being stamped; the license goes in by itself.
                _ if self.stamp_start >= 0.0 => {}
                "-." => {
                    self.state.selected_difficulty_index = 0;
                    self.select_license(now);
                }
                "-..-" => {
                    self.state.selected_difficulty_index = 1;
                    self.select_license(now);
                }
                "-" => {
                    self.state.selected_difficulty_index = 2;
                    self.select_license(now);
                }
                p if p == "-..." || p == morse::SK => {
                    self.state
                        .change_state(State::MainMenu, &mut self.rhythm, now);
                }
                _ => {}
            },
            State::NicknameInput => match pattern {
                ".-.-." => {
                    if self.sign_start < 0.0 && self.state.confirm_nickname(&self.scores) {
                        self.start_signing(now);
                    }
                }
                p if p == morse::HH => self.state.remove_nickname_char(),
                p if p == morse::SK => {
                    self.state
                        .change_state(State::MainMenu, &mut self.rhythm, now);
                }
                _ => {
                    let letter = morse::decode(pattern);
                    if letter.len() == 1 {
                        let ch = letter.chars().next().unwrap();
                        if ALLOWED_NICK_CHARS.contains(ch) {
                            self.state.add_nickname_char(ch);
                        }
                    }
                }
            },
            State::HighScores => match pattern {
                "-" => self.state.switch_high_score_difficulty(),
                p if p == "-..." || p == morse::SK => {
                    self.state
                        .change_state(State::MainMenu, &mut self.rhythm, now);
                }
                _ => {}
            },
            _ => {}
        }
    }

    /// Per-frame game logic: cursors, timers, idle return to the menu.
    fn tick(&mut self) {
        let now = get_time() as f64;
        let delta = get_frame_time() as f64;
        if std::env::var_os("MORSE_TRACE").is_some()
            && self.trace_state != Some(self.state.current_state)
        {
            eprintln!("trace: state {:?} at {now:.2}", self.state.current_state);
            self.trace_state = Some(self.state.current_state);
        }
        // The E2E assertion surface (tools/e2e_practice_pi.py): mode,
        // letter (masked until revealed in ear, as on screen), reveal flag,
        // score, color. Reset off Practice so a re-entered session always
        // emits its first line.
        if self.trace && self.state.current_state == State::Practice {
            let s = &self.state;
            let letter = if s.practice_mode == "ear" && !s.practice_revealed {
                "?"
            } else {
                s.practice_letter.as_str()
            };
            let line = format!(
                "{}:{}:{}:{}:{}:{}",
                s.practice_mode,
                letter,
                s.practice_revealed,
                s.practice_completed,
                s.practice_errors,
                s.practice_letter_color
            );
            if self.trace_practice.as_deref() != Some(line.as_str()) {
                eprintln!("trace: practice {line} at {now:.2}");
                self.trace_practice = Some(line);
            }
        }
        if self.state.current_state != State::Practice {
            self.trace_practice = None;
        }
        self.state.update_cursor(now);
        self.update_key_commands(now);
        self.update_license_select(now, delta);
        // Main._update_signing: leaving the screen cancels; after the
        // signature and its hold the shift starts.
        if self.sign_start >= 0.0 {
            if self.state.current_state != State::NicknameInput {
                self.sign_start = -1.0;
            } else if now - self.sign_start >= signature::SIGN_SECONDS + signature::SIGN_HOLD {
                self.sign_start = -1.0;
                self.controller
                    .start_new_game(&mut self.state, &mut self.rhythm, now);
            }
        }
        // EasterEgg._process: the jump flash drives the CRT glitch once;
        // the egg stops by itself after DURATION.
        if self.egg.is_playing() {
            let t = self.egg.t(now);
            if t >= morse_pi1::egg::ACCEL && !self.egg.glitched {
                self.egg.glitched = true;
                self.state.error_time = now;
            }
            if t >= morse_pi1::egg::DURATION {
                self.egg.stop();
                if let Some(audio) = &self.audio {
                    audio.egg_stop();
                }
            }
        }
        let effects = self.controller.check_timeouts(
            delta,
            now,
            &mut self.state,
            &mut self.words,
            &mut self.scores,
            &mut self.rhythm,
        );
        self.effect_queue.extend(effects);
        if self.state.current_state != State::MainMenu
            && now - self.last_input > IDLE_RETURN_SECONDS
        {
            self.state
                .change_state(State::MainMenu, &mut self.rhythm, now);
        }
        if let Some(audio) = &mut self.audio {
            audio.tick(now);
        }
    }

    async fn apply_effects(&mut self) {
        if self.effect_queue.is_empty() {
            return;
        }
        let mut effects = std::mem::take(&mut self.effect_queue);
        let now = get_time() as f64;
        let commands: Vec<String> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::KeyCommand(command) => Some(command.clone()),
                _ => None,
            })
            .collect();
        for command in commands {
            self.on_game_command(&command, now, &mut effects);
        }
        if self.trace {
            for effect in &effects {
                if let Effect::SetEther(on) = effect {
                    eprintln!("trace: ether set {on}");
                }
            }
        }
        if let Some(audio) = &mut self.audio {
            audio.apply(&effects, now).await;
        }
    }

    /// Cacheable screens redraw into a texture only when an event field
    /// changes; shift_end redraws every frame (4.5s count-up animation).
    /// Returns None for the always-dynamic screens.
    fn cache_key(&self) -> Option<String> {
        let minute = (get_time() / 60.0) as i64;
        let state = self.state.current_state;
        let s = &self.state;
        let dynamic = match state {
            State::ShiftEnd => return None,
            State::Playing => format!(
                "{}:{}:{}:{}:{}:{}:{}:{}:{}",
                s.current_word,
                s.letter_colors.join(","),
                s.current_letter_index,
                s.words_completed,
                s.total_errors,
                s.streak_count,
                s.bonus_time_received,
                s.speed_wpm.round(),
                s.transmission_log.len()
            ),
            State::Practice => format!(
                "{}:{}:{}:{}:{}:{}:{}:{}:{}",
                s.practice_mode,
                s.practice_letter,
                s.practice_letter_color,
                s.practice_revealed,
                s.practice_completed,
                s.practice_errors,
                s.practice_level,
                s.practice_recent.iter().filter(|&&ok| ok).count(),
                s.practice_recent.len()
            ),
            State::MainMenu => format!("{}:{}", s.selected_menu_index, self.bridge_online()),
            State::DifficultySelect => {
                if self.license_animating(get_time() as f64) {
                    return None; // animating: redraw every frame
                }
                format!("{}", s.selected_difficulty_index)
            }
            State::NicknameInput => {
                format!("{}:{}", s.nickname_input, self.scores.all_sessions().len())
            }
            State::Ready => format!(
                "{}:{}:{}",
                s.connection_phase, s.key_check_text, s.key_check_ok
            ),
            State::HighScores => format!(
                "{}:{}:{}",
                s.high_score_difficulty,
                self.scores.all_sessions().len(),
                s.nickname
            ),
            State::GameOver => format!(
                "{}:{}:{}:{}:{}",
                s.nickname,
                s.words_completed,
                s.total_errors,
                s.previous_best,
                s.transmission_log.len()
            ),
        };
        Some(format!(
            "{:?}:{}x{}:{}:{}",
            state, self.renderer.width as i32, self.renderer.height as i32, minute, dynamic
        ))
    }

    fn redraw_cache(&mut self) {
        let started = Instant::now();
        let width = self.renderer.width;
        let height = self.renderer.height;
        set_camera(&Camera2D {
            render_target: Some(self.cache.clone()),
            zoom: vec2(2.0 / width, -2.0 / height),
            target: vec2(width / 2.0, height / 2.0),
            ..Default::default()
        });
        if self.interactive && self.state.current_state == State::Playing {
            self.renderer.draw_playing_static(&self.state);
        } else {
            self.draw_scene();
        }
        set_default_camera();
        if self.trace {
            eprintln!(
                "trace: redraw_cache {:?} took {:?}",
                self.state.current_state,
                started.elapsed()
            );
        }
    }

    fn draw_cached(&self) {
        draw_texture_ex(
            &self.cache.texture,
            0.0,
            0.0,
            WHITE,
            DrawTextureParams {
                dest_size: Some(vec2(self.renderer.width, self.renderer.height)),
                flip_y: true,
                ..Default::default()
            },
        );
    }

    /// Draw once into the cache target offscreen: rasterizes the font
    /// atlas for every size the UI uses (see Renderer::warm_font_atlas).
    /// One-off font atlas warmup in a single early frame: every glyph is
    /// drawn off-screen, so the atlas re-upload happens once. Spreading it
    /// over frames re-uploads the whole atlas every frame and is slower.
    fn warmup(&mut self) {
        if self.warm_queue.is_empty() {
            return;
        }
        let queue = std::mem::take(&mut self.warm_queue);
        for (ch, size) in queue {
            self.renderer.warm_glyph(ch, size);
        }
    }

    fn take_screenshot(&self) {
        if let Some(path) = &self.screenshot {
            let mut image = get_screen_data();
            for pixel in image.bytes.chunks_exact_mut(4) {
                pixel[3] = 255;
            }
            image.export_png(path);
        }
    }

    fn draw(&mut self) {
        // The CRT tube wraps interactive and --screenshot-crt drawing: the
        // scene goes into a texture drawn through the CRT material. Plain
        // screenshot mode skips it so golden comparisons see the unshaded
        // picture.
        // MORSE_NO_CRT must not flatten a --screenshot-crt capture (warned
        // about at startup).
        let no_crt_env = std::env::var_os("MORSE_NO_CRT").is_some() && !self.screenshot_crt;
        let crt_on = (self.interactive || self.screenshot_crt) && self.crt.is_some() && !no_crt_env;
        // The stamp face renders into its own target with a camera switch;
        // do it before the CRT camera is set (first stamp frame only).
        if self.state.current_state == State::DifficultySelect && self.stamp_start >= 0.0 {
            self.renderer.ensure_stamp_face();
        }
        // Glow halos render into their own targets with camera switches;
        // like the stamp face they must run before any camera is set.
        // Freshly rendered halos change what the egg draws, so any cached
        // egg frame is stale.
        if self.renderer.ensure_glow_halos(self.trace) {
            self.egg_cache_key = None;
        }
        // The egg is animated and opaque: draw it instead of the (cached)
        // menu while it plays (EasterEgg is a Control over the viewport).
        if self.egg.is_playing() {
            let started = Instant::now();
            let now = get_time() as f64;
            // Post-jump frames whose picture is fully described by the
            // frame key come from the egg cache: bake on key change (at
            // the pre-camera safe point, like redraw_cache), then let the
            // tube re-shade the cached texture — a cache-hit frame draws
            // no scene at all. MORSE_EGG_NO_CACHE forces the live path
            // (A/B debugging, same pattern as MORSE_NO_CACHE).
            // Computed once so the frame key and the drawn clock label
            // cannot drift across a minute rollover.
            let departed = morse_pi1::render::egg_departed_label();
            let frame_key = if crt_on && std::env::var_os("MORSE_EGG_NO_CACHE").is_none() {
                self.renderer.egg_frame_key(&self.egg, now, &departed)
            } else {
                None
            };
            match frame_key {
                Some(key) => {
                    // Some(key) requires crt_on, which requires the CRT —
                    // and the egg cache is allocated with it.
                    let egg_cache = self.egg_cache.as_ref().expect("egg cache with CRT");
                    if self.egg_cache_key.as_ref() != Some(&key) {
                        let width = self.renderer.width;
                        let height = self.renderer.height;
                        set_camera(&Camera2D {
                            render_target: Some(egg_cache.clone()),
                            zoom: vec2(2.0 / width, -2.0 / height),
                            target: vec2(width / 2.0, height / 2.0),
                            ..Default::default()
                        });
                        self.renderer.draw_easter_egg(&self.egg, now, &departed);
                        set_default_camera();
                        self.egg_cache_key = Some(key);
                        if self.trace {
                            eprintln!("trace: egg cache bake took {:?}", started.elapsed());
                        }
                    }
                    let texture = egg_cache.texture.clone();
                    self.finish_crt(&texture);
                }
                None => {
                    self.egg_cache_key = None;
                    if crt_on {
                        self.set_crt_camera();
                    }
                    self.renderer.draw_easter_egg(&self.egg, now, &departed);
                    if crt_on {
                        let texture = self.crt_target.texture.clone();
                        self.finish_crt(&texture);
                    }
                }
            }
            if self.trace {
                // t (seconds into the egg) buckets frames by phase for the
                // story-6b profile: accel < ACCEL, then circuits+trails.
                // Millisecond precision: cached-frame wall deltas are ~40ms.
                eprintln!(
                    "trace: egg frame took {:?} t={:.3}",
                    started.elapsed(),
                    self.egg.t(get_time() as f64)
                );
            }
            return;
        }
        // The cache is an interactive-mode (Pi) optimization. Screenshot
        // mode always draws directly: blending into an RGBA8 render target
        // happens in byte space while the screen framebuffer blends in sRGB,
        // so the cached path shifts alpha-blended pixels (~8% on paper) and
        // would pollute the golden comparisons.
        if self.interactive && std::env::var_os("MORSE_NO_CACHE").is_none() {
            if let Some(key) = self.cache_key() {
                let dirty = key != self.cache_key;
                if dirty {
                    self.cache_key = key;
                    self.redraw_cache();
                }
                // The menu morse line is drawn over the cache while keying;
                // the frame it disappears needs one re-composite to clear.
                let morse_active = is_key_command_screen(self.state.current_state)
                    && (!self.menu_sequence.is_empty() || !self.menu_decoded.is_empty());
                let dynamic = matches!(
                    self.state.current_state,
                    State::Playing | State::NicknameInput
                ) || morse_active
                    || self.menu_morse_prev;
                self.menu_morse_prev = morse_active;
                // With the CRT on, an unchanged static scene is not
                // re-rendered: the tube re-shades the texture it already
                // holds, saving a fullscreen pass per frame on the Pi.
                if crt_on && !dirty && !dynamic {
                    let texture = self.crt_target.texture.clone();
                    self.finish_crt(&texture);
                    return;
                }
                if crt_on {
                    self.set_crt_camera();
                }
                self.draw_cached();
                match self.state.current_state {
                    State::Playing => {
                        let started = Instant::now();
                        self.renderer
                            .draw_playing_dynamic(&self.state, get_time() as f64);
                        if self.trace {
                            eprintln!("trace: playing dynamic took {:?}", started.elapsed());
                        }
                    }
                    // Nickname: marks only, no decoded (letters go into the
                    // callsign) — Main._draw_dynamic NICKNAME_INPUT branch.
                    State::NicknameInput => {
                        self.renderer.draw_nickname_cursor(&self.state);
                        self.renderer.draw_command_marks(
                            17,
                            self.renderer.rows - 6,
                            &self.menu_sequence,
                        );
                        self.draw_signing_overlay();
                    }
                    State::MainMenu => {
                        self.renderer
                            .draw_menu_morse(24, &self.menu_decoded, &self.menu_sequence)
                    }
                    State::DifficultySelect | State::HighScores => self.renderer.draw_menu_morse(
                        self.renderer.rows - 5,
                        &self.menu_decoded,
                        &self.menu_sequence,
                    ),
                    _ => {}
                }
                if crt_on {
                    let texture = self.crt_target.texture.clone();
                    self.finish_crt(&texture);
                }
                return;
            }
        }
        if crt_on {
            self.set_crt_camera();
        }
        self.draw_scene();
        if crt_on {
            let texture = self.crt_target.texture.clone();
            self.finish_crt(&texture);
        }
    }

    /// The examiner's signature revealing over the cached license card.
    fn draw_signing_overlay(&self) {
        if self.sign_start < 0.0 {
            return;
        }
        let t = (get_time() as f64 - self.sign_start) / signature::SIGN_SECONDS;
        let revealed = ((t * self.sign_path.len() as f64) as usize).min(self.sign_path.len());
        self.renderer.draw_signature(&self.sign_path, revealed);
    }

    fn set_crt_camera(&self) {
        let width = self.renderer.width;
        let height = self.renderer.height;
        set_camera(&Camera2D {
            render_target: Some(self.crt_target.clone()),
            zoom: vec2(2.0 / width, -2.0 / height),
            target: vec2(width / 2.0, height / 2.0),
            ..Default::default()
        });
        clear_background(BLACK);
    }

    /// Shade the given scene texture through the tube onto the screen.
    /// Callers pass the CRT target normally, or the egg cache on cached
    /// egg frames (same size, same Nearest filter).
    fn finish_crt(&mut self, texture: &Texture2D) {
        set_default_camera();
        let now = get_time() as f64;
        let error_time = self.state.error_time;
        if let Some(crt) = self.crt.as_mut() {
            crt.draw(texture, now, error_time);
        }
    }

    fn draw_scene(&self) {
        if self.interactive {
            match self.state.current_state {
                State::MainMenu => {
                    self.renderer
                        .draw_main_menu(&self.state, &self.scores, self.bridge_online());
                    self.renderer
                        .draw_menu_morse(24, &self.menu_decoded, &self.menu_sequence);
                }
                State::DifficultySelect => self
                    .renderer
                    .draw_difficulty_select(&self.state, &self.license_anim(get_time() as f64)),
                State::NicknameInput => {
                    self.renderer.draw_nickname_input(&self.state, &self.scores);
                    self.draw_signing_overlay();
                }
                State::Ready => self.renderer.draw_ready(&self.state),
                State::Playing => self.renderer.draw_playing(&self.state),
                State::Practice => self.renderer.draw_practice(&self.state),
                State::HighScores => self.renderer.draw_high_scores(&self.state, &self.scores),
                State::GameOver => self.renderer.draw_game_over(&self.state, &self.scores),
                State::ShiftEnd => self.renderer.draw_shift_end(&self.state),
            }
            return;
        }
        match self.screen.as_str() {
            "difficulty" => self
                .renderer
                .draw_difficulty_select(&self.state, &LicenseAnim::default()),
            "high_scores" => self.renderer.draw_high_scores(&self.state, &self.scores),
            "game_over" => self.renderer.draw_game_over(&self.state, &self.scores),
            "nickname" => self.renderer.draw_nickname_input(&self.state, &self.scores),
            "ready" => self.renderer.draw_ready(&self.state),
            "playing" => self.renderer.draw_playing(&self.state),
            "practice" => self.renderer.draw_practice(&self.state),
            "shift_end" => self.renderer.draw_shift_end(&self.state),
            _ => self
                .renderer
                .draw_main_menu(&self.state, &self.scores, self.bridge_online()),
        }
    }
}

const LONG_KEY_HOLD: f64 = 2.0;
const MENU_MORSE_IDLE_CLEAR: f64 = 4.0;

fn is_key_command_screen(state: State) -> bool {
    matches!(
        state,
        State::MainMenu | State::DifficultySelect | State::NicknameInput | State::HighScores
    )
}
const QSL_KEY_DELAY: f64 = 1.0;
const ABORT_CONFIRM_SECONDS: f64 = 2.5;
const IDLE_RETURN_SECONDS: f64 = 90.0;
const ALLOWED_NICK_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn data_path(name: &str) -> std::path::PathBuf {
    let base = std::env::var("XDG_DATA_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|_| {
            std::env::var("HOME").map(|home| std::path::PathBuf::from(home).join(".local/share"))
        })
        .unwrap_or_else(|_| std::path::PathBuf::from("."));
    let dir = base.join("morse-pi1");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(name)
}

#[macroquad::main(window_conf)]
async fn main() {
    let args = parse_args();
    let mut app = App::new(args).await;
    loop {
        app.stats.record(get_frame_time() as f64);
        app.handle_bridge();
        if app.interactive {
            // After the first scene draw, not a frame count or a bare
            // timer: on the Pi 1B the first frames take seconds each
            // (warmup, first cache redraws), and sound loads racing them
            // stall the loop on the starved audio thread. Init is sliced:
            // one sound load per frame (AudioInit::step), so bridge input,
            // traces and draws keep running between loads. audio_started
            // flips only when every sound is loaded, keeping the
            // power-on gate below meaning "init fully completed".
            if !app.audio_started
                && app.first_scene_drawn
                && app.started.elapsed() >= Duration::from_millis(1500)
            {
                let init = app.audio_init.get_or_insert_with(AudioInit::new);
                let step_start = get_time();
                match init.step().await {
                    AudioStep::Loaded(index, name) => {
                        if app.trace {
                            eprintln!(
                                "trace: audio load {index} {name} took {:.2} at {:.2}",
                                get_time() - step_start,
                                get_time()
                            );
                        }
                    }
                    AudioStep::Done(audio) => {
                        // Total init time, not this step's: Done carries no
                        // load of its own (the last load logged Loaded).
                        let total = init.elapsed();
                        if app.trace {
                            eprintln!(
                                "trace: audio init done took {total:.2} at {:.2}",
                                get_time()
                            );
                        }
                        app.audio_started = true;
                        app.audio = audio;
                        app.audio_init = None;
                        if app.audio.is_none() {
                            eprintln!("audio init failed; continuing silent");
                        }
                    }
                }
            }
            if !app.powered_on
                && app.audio_started
                && app.started.elapsed() >= Duration::from_millis(2500)
            {
                // Tube switch-on once the startup burst is over (Overlay.gd
                // holds the first slow frames dark for the same reason).
                app.powered_on = true;
                if let Some(crt) = app.crt.as_mut() {
                    crt.power_on(get_time() as f64);
                }
                if let Some(audio) = &app.audio {
                    audio.crt_on();
                }
            }
            app.handle_input();
            app.tick();
            // After tick: packets arriving during the warmup frame are
            // drained (with their arrival times) before the next decode.
            if app.frames == 1 {
                app.warmup();
                // The stamp face renders text into its own target; doing it
                // here (default camera, tube still dark) avoids both the
                // atlas regrowth mid-game and a camera switch mid-scene.
                app.renderer.ensure_stamp_face();
            }
            app.apply_effects().await;
        }
        let frame_start = Instant::now();
        app.draw();
        app.first_scene_drawn = true;
        app.frames += 1;
        // Golden runs (--frames) shoot at frame 2; timed interactive runs
        // (--seconds) shoot at exit so the final state is captured.
        if app.frames == 2 && app.time_limit.is_none() {
            app.take_screenshot();
        }
        if app.frames % 60 == 0 {
            app.rss = rss_bytes();
        }
        if app.quitting
            && app
                .crt
                .as_ref()
                .is_none_or(|crt| crt.finished_off(get_time() as f64))
        {
            std::process::exit(0);
        }
        if app.frame_limit.is_some_and(|limit| app.frames >= limit)
            || app
                .time_limit
                .is_some_and(|limit| app.started.elapsed() >= limit)
        {
            let p50 = app.stats.percentile(0.50).unwrap_or(0.0) * 1000.0;
            let p95 = app.stats.percentile(0.95).unwrap_or(0.0) * 1000.0;
            let max = app.stats.max().unwrap_or(0.0) * 1000.0;
            eprintln!("frame ms p50 {p50:.1} p95 {p95:.1} max {max:.1}");
            if app.time_limit.is_some() {
                app.take_screenshot();
            }
            std::process::exit(0);
        }
        // Vsync is off (see window_conf): pace to ~60 fps so the loop does
        // not busy-spin and starve the audio thread on the single-core Pi.
        let elapsed = frame_start.elapsed();
        if elapsed < Duration::from_millis(16) {
            std::thread::sleep(Duration::from_millis(16) - elapsed);
        }
        next_frame().await;
    }
}
