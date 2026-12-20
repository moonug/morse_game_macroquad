use macroquad::conf::Conf;
use macroquad::prelude::*;
use macroquad::text::{load_ttf_font_from_bytes, Font};
use macroquad::texture::{FilterMode, Texture2D};
use morse_pi1::audio::{Audio, AudioInit, AudioStep};
use morse_pi1::config;
use morse_pi1::controller::{Effect, GameController};
use morse_pi1::crt::Crt;
use morse_pi1::egg::{EasterEgg, CODES as EASTER_EGG_CODES};
use morse_pi1::ether::Ether;
use morse_pi1::input::{BridgeEvent, BridgeInput};
use morse_pi1::metrics::{rss_bytes, FrameStats};
use morse_pi1::morse;
use morse_pi1::render::{sample_word, EggFrameKey, LicenseAnim, Renderer, SAMPLE_WPM};
use morse_pi1::rhythm::Rhythm;
use morse_pi1::scores::{HighScores, ScoreEntry};
use morse_pi1::settings::Settings;
use morse_pi1::signature;
use morse_pi1::state::{GameState, State, TransmissionEntry};
use morse_pi1::tape::PaperTape;
use morse_pi1::theme::{Theme, GARLAND_PHASE_SECONDS, NEW_YEAR_CODES};
use morse_pi1::words::WordGenerator;
use std::time::{Duration, Instant};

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
    /// Screenshot/golden only: seed the menu morse line as
    /// "<decoded>|<sequence>" before the first frame (the main-morse pair).
    seed_menu_morse: Option<String>,
    /// Screenshot only: pin the tape mechanism's clock (reel angles,
    /// speckle scroll) to the reference capture's tick (--tape-phase).
    tape_phase: Option<f64>,
    /// Interactive only: dump presented frames as PNGs into this dir
    /// (demo GIF/MP4 capture; see tools/record_demo.py).
    record_frames: Option<String>,
    /// Screenshot/dev flag: start with `classic` (default) or `newyear` theme.
    theme: Theme,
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
    /// The event time (`at`) of the current press: with the bridge-measured
    /// UP duration it yields the timing skew used by the key-precision
    /// study (trace: key skew).
    key_down_at: f64,
    stats: FrameStats,
    rss: Option<u64>,
    frames: u64,
    /// app.frames at the last heartbeat: the kiosk fps reads the delta so
    /// the counter itself is never reset.
    heartbeat_frames: u64,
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
    /// Physical screen size the surfaces were built for. A WM applies
    /// miniquad's EWMH fullscreen hint only after the window exists, so
    /// the window can be resized post-startup; the loop polls and
    /// rebuilds when the size changes (resize_if_needed).
    screen_w: f32,
    screen_h: f32,
    fullscreen: bool,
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
    /// Which input armed the Playing abort: true = the key (SK prosign),
    /// false = ESC. The confirming press must come from the same source
    /// (Main.abort_by_morse / KEY_ABORT_CONFIRM_SECONDS).
    abort_by_morse: bool,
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
    ether: Ether,
    /// Last frame's ether/lamp dynamic key (see draw): the composite
    /// redraws when it changes.
    ether_key: String,
    /// Last frame's menu selection: one composite on change, so the duty
    /// sheet's ORDERS lines (composite-only) restamp (same pattern as
    /// menu_morse_prev).
    menu_sel_prev: usize,
    /// Last minute seen by the composite: one extra composite on the flip
    /// so the status-bar clock (composite-only) stays current.
    clock_min_prev: i64,
    /// Last garland blink phase seen by the composite (New Year theme only).
    garland_phase_prev: u8,
    /// Wall-clock anchors for the trace heartbeat and stall detector: a
    /// main-loop stall (the 2026-12-08 freeze produced a 72-minute frame
    /// gap with zero log output) becomes visible in the journal.
    /// Screenshot-only tape clock override (see Args::tape_phase).
    tape_phase: Option<f64>,
    last_tick_at: Instant,
    last_heartbeat_at: Instant,
    /// One extra composite after the ether picture goes quiet, to clear
    /// the previous frame's panel (same pattern as menu_morse_prev).
    ether_prev: bool,
    trace: bool,
    /// MORSE_TRACE=2: per-frame pacing lines (tick, blit, layer tooks).
    deep_trace: bool,
    /// MORSE_NO_PACE=1: skip the 16 ms pacing sleep (measurement A/B).
    no_pace: bool,
    /// MORSE_CRT_FULL=1: force the full composite every frame (A/B and
    /// fallback for the incremental CRT path below).
    crt_full: bool,
    /// Operator settings (the P screen), persisted in the data dir.
    settings: Settings,
    settings_path: std::path::PathBuf,
    /// MORSE_NO_CACHE=1 (cached at startup).
    no_cache_env: bool,
    /// MORSE_EGG_NO_CACHE=1 (cached at startup).
    egg_no_cache_env: bool,
    /// MORSE_DUMP_CACHE=path (cached at startup).
    dump_cache: Option<String>,
    /// The CRT target holds a composed picture that only changes where
    /// the dynamic layer draws (see the incremental composite in draw()).
    /// True forces the next frame to re-lay the whole picture: state
    /// entry, a cache rebuild or a resize invalidated it.
    composite_dirty: bool,
    composite_state: Option<State>,
    /// Last-drawn content keys of the incremental composite's keyed
    /// regions, per screen (cleared whenever the full composite re-lays
    /// the picture - the next incremental frame re-keys everything).
    live_keys: std::collections::HashMap<&'static str, String>,
    /// MORSE_DUMP_CRT=path + MORSE_DUMP_CRT_AT=secs: dump the CRT target
    /// once, when Practice is on screen past the mark (composite diffing).
    dump_crt: Option<String>,
    dump_crt_at: f64,
    /// --record-frames dir (demo capture); None off. record_count names frames.
    record_frames: Option<String>,
    record_count: u64,
    /// Capture target at the exact presented size: the window framebuffer
    /// is not trustworthy for capture (the macOS backing store resizes a
    /// few frames in and crops the picture), so the tube pass is re-drawn
    /// into this target and read back.
    record_target: Option<RenderTarget>,
    /// Texture the last present_scene showed (egg cache or CRT target).
    presented: Option<Texture2D>,
    trace_state: Option<State>,
    trace_practice: Option<String>,
    trace_playing: Option<String>,
    /// The receiver's paper tape (port of PaperTape.gd): marks, labels and
    /// the TX lamp drawn over the cached static tape while keying.
    tape: PaperTape,
    /// The screen the tape last saw: a change clears it (Main._place_tape).
    tape_state: State,
    /// One extra composite after the tape goes quiet, to clear the previous
    /// frame's marks from the CRT target (same pattern as ether_prev).
    tape_prev: bool,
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
        seed_menu_morse: None,
        tape_phase: None,
        record_frames: None,
        theme: Theme::Classic,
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
            "--record-frames" => {
                args.record_frames = iter.next();
            }
            "--tape-phase" => {
                args.tape_phase = iter.next().and_then(|value| value.parse().ok());
            }
            "--seed-menu-morse" => {
                args.seed_menu_morse = iter.next();
                if args.seed_menu_morse.is_none() {
                    eprintln!("--seed-menu-morse requires a 'decoded|sequence' value");
                    std::process::exit(2);
                }
            }
            "--theme" => {
                let value = iter.next().unwrap_or_default();
                let Some(theme) = Theme::parse(&value) else {
                    eprintln!("--theme expects 'classic' or 'newyear', got '{value}'");
                    std::process::exit(2);
                };
                args.theme = theme;
            }
            _ => {}
        }
    }
    args
}

fn window_conf() -> Conf {
    let args = parse_args();
    let fullscreen = args.interactive && !config::env_flag("MORSE_WINDOWED");
    // Pi 1B FKMS rejects asynchronous flips, logging an error on every swap.
    let vsync = fullscreen && cfg!(all(target_os = "linux", target_arch = "arm"));
    Conf {
        miniquad_conf: miniquad::conf::Conf {
            window_title: "Morse BBS".to_string(),
            window_width: args.width as i32,
            window_height: args.height as i32,
            // Interactive runs go fullscreen kiosk-style (the Pi's
            // 1920x1080 X screen); MORSE_WINDOWED=1 keeps a windowed
            // args-sized window for dev runs. Screenshot/golden modes
            // pass --screen, so args.interactive is false there and the
            // window keeps the exact golden size.
            fullscreen,
            high_dpi: false,
            platform: miniquad::conf::Platform {
                swap_interval: Some(i32::from(vsync)),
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
        // Godot parity (Input.set_mouse_mode HIDDEN): no cursor on the
        // kiosk; the X root default is a black X cross at screen center.
        if args.interactive {
            show_mouse(false);
        }
        let font: Font = load_ttf_font_from_bytes(include_bytes!("../assets/fonts/terminal.ttf"))
            .expect("load terminal font");
        let paper = Texture2D::from_file_with_format(
            include_bytes!("../assets/images/paper_grain.png"),
            None,
        );
        let tape = morse_pi1::render::TapeSheets {
            reel: Texture2D::from_file_with_format(include_bytes!("../assets/tape/reel.png"), None),
            roller: Texture2D::from_file_with_format(
                include_bytes!("../assets/tape/roller.png"),
                None,
            ),
            stylus: Texture2D::from_file_with_format(
                include_bytes!("../assets/tape/stylus.png"),
                None,
            ),
            lamp: Texture2D::from_file_with_format(include_bytes!("../assets/tape/lamp.png"), None),
        };

        let wordmark = Texture2D::from_file_with_format(
            include_bytes!("../assets/images/donasdoshlo-wordmark.png"),
            None,
        );
        let qr = Texture2D::from_file_with_format(
            include_bytes!("../assets/images/donasdoshlo-qr.png"),
            None,
        );
        // Godot filters the podcast textures on fractional widescreen origins.
        wordmark.set_filter(FilterMode::Linear);
        qr.set_filter(FilterMode::Linear);
        for texture in [&paper, &tape.reel, &tape.roller, &tape.stylus, &tape.lamp] {
            texture.set_filter(FilterMode::Nearest);
        }
        let bridge = if args.no_bridge {
            None
        } else {
            BridgeInput::bind(5005).ok()
        };
        let mut state = GameState::new();
        let mut words = WordGenerator::new();
        if args.interactive {
            // Operator-supplied telegrams (Godot user://telegrams.json):
            // load when present; a broken file is reported but must not
            // brick the kiosk, so play continues without customs.
            let custom_path = data_path("telegrams.json");
            if custom_path.exists() {
                if let Err(problem) = words.load_custom_telegrams(&custom_path) {
                    eprintln!("words: {problem} Continuing without custom telegrams.");
                }
            }
        }
        let mut scores = if args.interactive {
            HighScores::new(
                data_path("high_scores.json"),
                data_path("telegram_archive.json"),
            )
        } else {
            HighScores::in_memory()
        };
        // Operator settings (the P screen): file wins; MORSE_NO_CRT
        // seeds the CRT row only when no file exists yet.
        let settings_path = data_path("settings.json");
        let mut settings = Settings::load(&settings_path);
        if !settings_path.exists() && config::env_flag("MORSE_NO_CRT") {
            settings.crt = false;
        }
        if let Some(dir) = &args.record_frames {
            if let Err(err) = std::fs::create_dir_all(dir) {
                eprintln!("record-frames {dir}: {err}");
            }
        }
        // Audio starts a few frames in (see the main loop): on the Pi 1B's
        // single core the startup render burst starves the fresh ALSA thread
        // and quad-snd panics on the underrun.
        let audio = None;
        // Expand the logical canvas to fill widescreen. The stock Godot
        // 4:3 window instead keeps its aspect ratio and adds side bars.
        // Windowed and seeded captures keep the requested size.
        let fullscreen = args.interactive && !config::env_flag("MORSE_WINDOWED");
        let (width, height) = if fullscreen {
            let (sw, sh) = (screen_width(), screen_height());
            let scale = (sw / 1024.0).min(sh / 768.0);
            ((sw / scale).round() as u32, (sh / scale).round() as u32)
        } else {
            (args.width, args.height)
        };
        // The tube's destination quad is in window pixels: the screen size
        // in fullscreen, the (identical) logical size windowed.
        let (screen_w, screen_h) = if fullscreen {
            (screen_width(), screen_height())
        } else {
            (width as f32, height as f32)
        };
        let cache = render_target(width, height);
        cache.texture.set_filter(FilterMode::Nearest);
        let crt_target = render_target(width, height);
        // The Godot SubViewportContainer uses linear filtering at presentation.
        crt_target.texture.set_filter(FilterMode::Linear);
        // The CRT tube exists in interactive mode and in --screenshot-crt
        // captures; plain screenshot/golden captures keep the direct,
        // unshaded picture. The screenshot tube is forced fully open (no
        // power animation) so frame 2 is already the steady tube look.
        let crt = if args.interactive || args.screenshot_crt {
            let mut crt = Crt::new(screen_w, screen_h);
            if args.screenshot_crt {
                if let Some(tube) = crt.as_mut() {
                    tube.force_open();
                }
            }
            crt
        } else {
            None
        };
        if config::env_flag("MORSE_TRACE") || std::env::var("MORSE_TRACE").map_or(false, |v| v == "2") {
            eprintln!(
                "trace: startup screen {}x{} logical {}x{} crt {:?}",
                screen_width(),
                screen_height(),
                width,
                height,
                crt.is_some()
            );
        }
        // The egg frame cache is only ever read through the tube (a cache
        // hit requires crt_on), so it is allocated only with the CRT.
        let egg_cache = crt.is_some().then(|| {
            let target = render_target(width, height);
            target.texture.set_filter(FilterMode::Linear);
            target
        });
        if args.screenshot_crt {
            if crt.is_none() {
                // A flat picture under a -crt name would pass as a tube
                // capture; refuse instead.
                eprintln!("CRT shader unavailable");
                std::process::exit(2);
            }
            if config::env_flag("MORSE_NO_CRT") {
                eprintln!("warning: MORSE_NO_CRT ignored in --screenshot-crt mode");
            }
        }
        match args.screen.as_str() {
            "main" => {}
            "settings" => state.current_state = State::Settings,
            "difficulty" => state.current_state = State::DifficultySelect,
            "shift_end" => {
                state.current_state = State::ShiftEnd;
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
            "playing" | "telegram" => {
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
                if args.screen == "telegram" {
                    let telegram = morse_pi1::words::historic_telegrams().remove(0);
                    words.telegram_words = telegram
                        .text
                        .split_whitespace()
                        .map(str::to_owned)
                        .collect();
                    words.telegram_index = 1;
                    state.current_word = words.telegram_words[1].clone();
                    state.letter_colors = vec!["white".to_string(); state.current_word.len()];
                    state.mode = "telegram".to_string();
                    state.difficulty = "telegram".to_string();
                    words.telegram = Some(telegram);
                }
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
        // Golden seed for the main-morse pair: the decoded letters and the
        // pending marks must be in place before the first screenshot frame.
        let mut menu_decoded = String::new();
        let mut menu_sequence = String::new();
        let mut seeded_morse = false;
        {
            if let Some(seed) = &args.seed_menu_morse {
                let mut parts = seed.splitn(2, '|');
                menu_decoded = parts.next().unwrap_or_default().to_string();
                menu_sequence = parts.next().unwrap_or_default().to_string();
                seeded_morse = true;
            }
        }
        let mut renderer =
            Renderer::new(font, paper, tape, wordmark, qr, width as f32, height as f32);
        renderer.theme = args.theme;
        if args.theme.is_new_year() {
            words.set_festive(true);
        }
        // The panel base caches into a render target only where the scene
        // already goes through one (the kiosk's cache+CRT composite and
        // --screenshot-crt); the flat golden path draws it directly so
        // alpha-blended pixels keep blending in sRGB, as the references.
        renderer.ether_panel_cached = args.interactive || args.screenshot_crt;
        let mut ether =
            Ether::new(Vec::new(), get_time() as f64, args.interactive && settings.ether);
        if args.theme.is_new_year() {
            ether.set_festive(true, get_time() as f64);
        }
        Self {
            renderer,
            state,
            scores,
            bridge,
            last_bridge_packet: None,
            rhythm: Rhythm::new(),
            words,
            controller: if args.interactive {
                GameController::new_entropy()
            } else {
                GameController::new(7)
            },
            key_down_since: None,
            key_down_at: 0.0,
            audio,
            effect_queue: Vec::new(),
            abort_armed_until: 0.0,
            abort_by_morse: false,
            last_input: get_time() as f64,
            menu_sequence,
            menu_decoded,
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
            // A seeded morse line must survive the first sync: the screen
            // counts as already synced when the seed is present.
            key_command_state: if seeded_morse {
                Some(State::MainMenu)
            } else {
                None
            },
            press_state: None,
            ether_on: settings.ether,
            // The golden/screenshot runs disable the ether like the
            // reference capture harness (radio.enable_ether = false,
            // rx_glow = 0), so the main goldens stay deterministic; the
            // phrase pool arrives with audio init in interactive runs.
            ether,
            ether_key: String::new(),
            ether_prev: false,
            menu_sel_prev: usize::MAX,
            clock_min_prev: -1,
            garland_phase_prev: u8::MAX,
            tape_phase: args.tape_phase,
            last_tick_at: Instant::now(),
            last_heartbeat_at: Instant::now(),
            trace: config::env_flag("MORSE_TRACE")
                || std::env::var("MORSE_TRACE").map_or(false, |v| v == "2"),
            // The kiosk runs with MORSE_TRACE=1: one heartbeat per 5s must
            // not flood the SD journal; the per-frame lines are opt-in.
            no_pace: config::env_flag("MORSE_NO_PACE"),
            crt_full: config::env_flag("MORSE_CRT_FULL"),
            settings,
            settings_path,
            no_cache_env: config::env_flag("MORSE_NO_CACHE"),
            egg_no_cache_env: config::env_flag("MORSE_EGG_NO_CACHE"),
            dump_cache: std::env::var_os("MORSE_DUMP_CACHE")
                .map(|p| p.to_string_lossy().into_owned()),
            composite_dirty: true,
            composite_state: None,
            live_keys: std::collections::HashMap::new(),
            record_frames: args.record_frames.clone(),
            record_count: 0,
            record_target: None,
            presented: None,
            dump_crt: std::env::var_os("MORSE_DUMP_CRT").map(|p| p.to_string_lossy().into_owned()),
            dump_crt_at: std::env::var("MORSE_DUMP_CRT_AT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(60.0),
            deep_trace: std::env::var_os("MORSE_TRACE")
                .map(|v| v == "2")
                .unwrap_or(false),
            trace_state: None,
            trace_practice: None,
            trace_playing: None,
            tape: PaperTape::new(),
            tape_state: State::MainMenu,
            tape_prev: false,
            warm_queue: if args.interactive {
                Renderer::font_atlas_warmup_list()
            } else {
                Vec::new()
            },
            stats: FrameStats::default(),
            rss: None,
            frames: 0,
            heartbeat_frames: 0,
            started: Instant::now(),
            frame_limit: args.frames,
            time_limit: args.seconds.map(Duration::from_secs_f64),
            screenshot: args.screenshot,
            screenshot_crt: args.screenshot_crt,
            cache,
            cache_key: String::new(),
            crt,
            crt_target,
            screen_w,
            screen_h,
            fullscreen,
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

    /// A WM (openbox on the kiosk) may resize the window after startup:
    /// miniquad's EWMH fullscreen is only a hint, applied after the window
    /// exists. All size-derived surfaces are built once in App::new against
    /// the then-current size, so poll the screen size each frame and
    /// rebuild them when it changes. Windowed dev runs and golden runs
    /// never resize: they skip the poll.
    fn resize_if_needed(&mut self) {
        if !self.interactive || !self.fullscreen {
            return;
        }
        let (sw, sh) = (screen_width(), screen_height());
        if sw == self.screen_w && sh == self.screen_h {
            return;
        }
        self.screen_w = sw;
        self.screen_h = sh;
        // Use the same expanded canvas as App::new.
        let scale = (sw / 1024.0).min(sh / 768.0);
        let (width, height) = ((sw / scale).round() as u32, (sh / scale).round() as u32);
        self.renderer.recompute(width as f32, height as f32);
        self.cache = render_target(width, height);
        self.cache.texture.set_filter(FilterMode::Nearest);
        self.crt_target = render_target(width, height);
        self.crt_target.texture.set_filter(FilterMode::Linear);
        self.egg_cache = self.crt.is_some().then(|| {
            let target = render_target(width, height);
            target.texture.set_filter(FilterMode::Linear);
            target
        });
        // The tube quad is sized in screen pixels; rebuild it, keeping the
        // power state so a resize doesn't send the kiosk back to a dark tube.
        let mut crt = Crt::new(sw, sh);
        if let Some(tube) = crt.as_mut() {
            if self.powered_on {
                tube.power_on(get_time() as f64);
            }
        }
        self.crt = crt;
        // Force a full re-render next frame: an empty stored key never
        // equals a real cache/ether key, and the *_prev flags add one
        // extra composite so the old picture is cleared from the target.
        self.cache_key = String::new();
        self.ether_key = String::new();
        self.menu_morse_prev = true;
        self.ether_prev = true;
        self.tape_prev = true;
        self.egg_cache_key = None;
        if self.trace {
            eprintln!("trace: resize screen {sw}x{sh} logical {width}x{height}");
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

    /// Port of Main._request_abort: the second abort request from the
    /// SAME source within the window ends the shift unsaved; a different
    /// source re-arms instead of confirming (ESC cannot confirm a keyed
    /// abort and vice versa).
    fn request_abort(&mut self, by_morse: bool, now: f64) {
        let (armed_until, confirmed) =
            abort_step(self.abort_armed_until, self.abort_by_morse, by_morse, now);
        self.abort_armed_until = armed_until;
        if confirmed {
            self.state
                .change_state(State::MainMenu, &mut self.rhythm, now);
        } else {
            self.abort_by_morse = by_morse;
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
        self.key_down_at = at;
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
        // Main._key_signal: the tape follows the key on the play screens.
        if matches!(
            self.state.current_state,
            State::Ready | State::Playing | State::Practice
        ) {
            self.tape.key(true, now);
        }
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
        // Queue key-off before a potentially blocking write to the journal.
        if let Some(audio) = &self.audio {
            audio.set_key(false);
        }
        // Key-precision study: the bridge measures the press itself, so the
        // gap between the DOWN/UP datagram arrivals minus that duration is
        // the timing skew the Python path adds (callback jitter under load).
        // Collect `trace: key skew` lines and judge p95 before touching the
        // input path.
        if self.trace {
            if let Some(bridge_duration) = bridge_duration {
                let skew_ms = (at - self.key_down_at - bridge_duration) * 1000.0;
                eprintln!("trace: key skew {skew_ms:.2}ms at {at:.2}");
            }
        }
        self.last_input = at;
        let now = at;
        // Main._key_signal(false) runs before the release routing.
        if matches!(
            self.state.current_state,
            State::Ready | State::Playing | State::Practice
        ) {
            self.tape.key(false, now);
        }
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
            "settings" => self
                .state
                .change_state(State::Settings, &mut self.rhythm, now),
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
                State::Settings => {
                    self.state.move_settings_selection(direction);
                }
                _ => {}
            }
        }
        if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::Right) {
            self.last_input = now;
            if state == State::DifficultySelect {
                let direction = if is_key_pressed(KeyCode::Left) { -1 } else { 1 };
                self.state.move_menu_selection(direction);
            } else if state == State::Settings {
                let row = self.state.settings_index;
                self.toggle_setting(row, now);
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
                State::Settings => {
                    let row = self.state.settings_index;
                    self.toggle_setting(row, now);
                }
                _ => {}
            }
        }
        if is_key_pressed(KeyCode::Escape) {
            self.last_input = now;
            match state {
                State::MainMenu => {}
                State::Playing => self.request_abort(false, now),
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
                    // Main._practice_keydown TAB: the next mode feeds fresh paper.
                    self.tape.clear();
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
            // Main._game_keydown / _practice_keydown: C drops the letter in progress.
            self.tape.cancel_letter();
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
        // Keyboard mirror of the paddle path (keying P in the menu):
        // P opens Settings from the menu and closes it back.
        if is_key_pressed(KeyCode::P) && state == State::MainMenu {
            self.last_input = now;
            self.state
                .change_state(State::Settings, &mut self.rhythm, now);
        }
        if is_key_pressed(KeyCode::P) && state == State::Settings {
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
        if self.menu_sequence.len() < 16 {
            self.menu_sequence.push(if dot { '.' } else { '-' });
        }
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
            self.menu_decoded.clear();
            self.menu_last_element = -1.0;
        }
    }

    /// Settings screen toggle (rows match settings::ROW_LABELS):
    /// applies immediately, persists, traces. ETHER goes through
    /// toggle_ether so the AS prosign and this row share one truth;
    /// the row renders the live ether_on, not the saved copy.
    fn toggle_setting(&mut self, row: usize, now: f64) {
        if row == 2 {
            self.toggle_ether();
            self.settings.ether = self.ether_on;
        } else {
            let on = self.settings.toggle(row);
            match row {
                0 => {
                    if let Some(audio) = &self.audio {
                        if on {
                            audio.crt_on();
                        } else {
                            audio.crt_off();
                        }
                    }
                }
                1 => {
                    if let Some(audio) = &self.audio {
                        audio.set_sidetone_on(on);
                        audio.set_key(self.key_down_since.is_some());
                    }
                }
                3 => {
                    if let Some(audio) = &self.audio {
                        audio.set_music_on(on);
                        if !on {
                            if self.egg.is_playing() {
                                audio.egg_stop();
                            }
                            audio.new_year_jingle_stop();
                        }
                    }
                }
                _ => {
                    if let Some(audio) = &self.audio {
                        audio.set_sound_on(on);
                        if !on {
                            audio.set_key(false);
                            audio.stop_cw();
                            audio.new_year_jingle_stop();
                        }
                    }
                }
            }
        }
        if let Err(error) = self.settings.save(&self.settings_path) {
            eprintln!(
                "settings save {}: {error}",
                self.settings_path.display()
            );
        }
        if self.trace {
            eprintln!(
                "trace: setting {}={} at {:.2}",
                morse_pi1::settings::ROW_LABELS[row],
                if self.settings.value(row) { "on" } else { "off" },
                now
            );
        }
    }

    fn toggle_theme(&mut self, now: f64) {
        self.renderer.theme = self.renderer.theme.toggle();
        let on = self.renderer.theme.is_new_year();
        self.words.set_festive(on);
        self.ether.set_festive(on, now);
        self.composite_dirty = true;
        self.live_keys.clear();
        self.garland_phase_prev = u8::MAX;
        if let Some(audio) = &self.audio {
            if on {
                audio.new_year_jingle_start();
            } else {
                audio.new_year_jingle_stop();
                audio.bell();
            }
        }
        if self.trace {
            eprintln!("trace: theme {} at {now:.2}", self.renderer.theme.as_str());
        }
    }

    /// Port of Main._toggle_ether (Radio.toggle_ether): the ether's
    /// enable flag flips, copying stops where it is (Main._cut_receptions)
    /// and a sounding transmission is cut.
    fn toggle_ether(&mut self) {
        self.ether_on = !self.ether_on;
        self.ether.set_enabled(self.ether_on, get_time() as f64);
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
        // Main._on_keyed_game_command: every game command first drops the
        // letter in progress; "next" feeds fresh paper.
        self.tape.cancel_letter();
        match self.state.current_state {
            State::Practice => {
                if let Some(dispatch) = self.controller.dispatch_practice_command(
                    &mut self.state,
                    &mut self.rhythm,
                    command,
                    now,
                ) {
                    effects.extend(dispatch);
                }
                if command == "next" {
                    self.tape.clear();
                } else if command == "ether" {
                    self.toggle_ether();
                }
            }
            _ => match command {
                // Reference routes non-practice clear to clear_current_input.
                "clear" => self.controller.clear_current_input(&mut self.state),
                "ether" => self.toggle_ether(),
                // Main._on_keyed_game_command: SK ("back") in Playing arms
                // the key abort; a second SK within the window confirms.
                "back" => self.request_abort(true, now),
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
                    "P" => "settings",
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
                            audio.new_year_jingle_stop();
                            audio.egg_start();
                        }
                        return;
                    }
                }
                for code in NEW_YEAR_CODES {
                    if self.menu_decoded.ends_with(code) {
                        self.menu_decoded.clear();
                        self.menu_last_element = -1.0;
                        self.toggle_theme(now);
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
            State::Settings => match pattern {
                // Paddle nav (primary control): dot/dash move, AR applies,
                // SK (or B) leaves — same semantics as the other screens.
                "." => self.state.move_settings_selection(1),
                "-" => self.state.move_settings_selection(-1),
                p if p == ".-.-." => {
                    let row = self.state.settings_index;
                    self.toggle_setting(row, now);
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
        if self.trace {
            let wall = Instant::now();
            let gap = wall.duration_since(self.last_tick_at);
            // Frame pacing: every frame logs the wall gap since the
            // previous tick (swap + present + idle live inside this gap).
            if self.deep_trace {
                eprintln!(
                    "trace: tick t={:.3} gap={:.4} state={:?}",
                    self.started.elapsed().as_secs_f64(),
                    gap.as_secs_f64(),
                    self.state.current_state
                );
            }
            if gap.as_secs_f64() > 2.0 {
                // A main-loop stall: whatever blocked the loop, the gap
                // and the screen it happened on land in the journal.
                eprintln!(
                    "trace: stall {:.1}s before frame on {:?}",
                    gap.as_secs_f64(),
                    self.state.current_state
                );
            }
            self.last_tick_at = wall;
            if wall.duration_since(self.last_heartbeat_at).as_secs_f64() >= 5.0 {
                // Frame pacing from the loop's one monotonic frame counter
                // (app.frames): read as a delta, never reset here —
                // --frames, the screenshot frame and the warmup key off it,
                // and the kiosk heartbeat must not shift them.
                let window = wall.duration_since(self.last_heartbeat_at).as_secs_f64();
                let fps = (self.frames - self.heartbeat_frames) as f64 / window;
                self.heartbeat_frames = self.frames;
                self.last_heartbeat_at = wall;
                eprintln!(
                    "trace: heartbeat state={:?} fps={fps:.1} uptime={:.1}s",
                    self.state.current_state,
                    self.started.elapsed().as_secs_f64()
                );
            }
        }
        if self.trace && self.trace_state != Some(self.state.current_state) {
            eprintln!("trace: state {:?} at {now:.2}", self.state.current_state);
            self.trace_state = Some(self.state.current_state);
        }
        // Main._place_tape: fresh paper on each screen change (also drops a
        // mark left held by a mid-press transition, like _on_input_state_changed).
        if self.tape_state != self.state.current_state {
            self.tape_state = self.state.current_state;
            self.tape.clear();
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
        // The Playing counterpart of the practice line above: current word
        // and letter index, so key-driven drivers (demo capture, E2E) can
        // key the shown word back instead of guessing entropy-seeded words.
        // fields: mode:word:letter_index:words_completed:message_sent:
        // telegrams_delivered:telegram_index:telegram_words
        if self.trace && self.state.current_state == State::Playing {
            let s = &self.state;
            let line = format!(
                "{}:{}:{}:{}:{}:{}:{}:{}",
                s.mode,
                s.current_word,
                s.current_letter_index,
                s.words_completed,
                s.message_sent,
                s.telegrams_delivered(),
                self.words.telegram_index,
                self.words.telegram_words.len()
            );
            if self.trace_playing.as_deref() != Some(line.as_str()) {
                eprintln!("trace: playing {line} at {now:.2}");
                self.trace_playing = Some(line);
            }
        }
        if self.state.current_state != State::Playing {
            self.trace_playing = None;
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
        // The ether: station scheduling always; the S-meter and the dial
        // only on the menu (Main._update_s_meter), sampled inside update.
        let menu = self.state.current_state == State::MainMenu;
        let playing = matches!(self.state.current_state, State::Playing | State::Practice);
        let egg_active = self.egg.is_playing();
        self.ether
            .update(now, delta, menu, playing, egg_active, self.trace);
        if let Some(audio) = &mut self.audio {
            audio.tick(now);
            audio.set_hiss_volume(self.ether.hiss_volume_db(now, playing, egg_active));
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
        // Main._on_letter_decoded: the decoded letter prints under its marks.
        for effect in &effects {
            if let Effect::LetterDecoded { letter, correct } = effect {
                self.tape.label(
                    letter,
                    if *correct {
                        self.renderer.palette().correct
                    } else {
                        self.renderer.palette().wrong
                    },
                    now,
                );
            }
        }
        for effect in &effects {
            match effect {
                // Ear practice mutes the ether engine (and hiss via
                // audio.apply below); mirror toggle_ether so the state
                // and the controller's restore-on-leave stay consistent.
                Effect::SetEther(on) => {
                    // No controller.sync_ether here: that sync is for the
                    // user toggle (toggle_ether). Syncing on the ear
                    // mute/restore effects themselves would overwrite
                    // ether_before_ear with the muted value and leaving
                    // ear would restore "off" instead of the user state.
                    self.ether_on = *on;
                    self.ether.set_enabled(*on, now);
                    if self.trace {
                        eprintln!("trace: ether set {on}");
                    }
                }
                Effect::SpeedChanged { faster } => {
                    self.state.speed_change_time = now;
                    self.state.speed_change_faster = *faster;
                }
                _ => {}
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
        let state = self.state.current_state;
        // ShiftEnd freezes the Playing screen (Godot: "over the frozen
        // game screen"): it reuses the Playing static layer, key included,
        // so the transition does not rebake.
        let key_state = if state == State::ShiftEnd {
            State::Playing
        } else {
            state
        };
        let fields = cache_fields(
            key_state,
            &self.state,
            self.bridge_online(),
            &self.renderer.local_date_text(),
            &self.renderer.status_clock_text(),
        )?;
        Some(format!(
            "{}:{:?}:{}x{}:{}",
            self.renderer.theme.as_str(),
            key_state,
            self.renderer.width as i32,
            self.renderer.height as i32,
            fields
        ))
    }

    fn redraw_cache(&mut self) {
        let started = Instant::now();
        // The cache texture was rebuilt: the CRT target's untouched regions
        // no longer match it, so the next composite must re-lay everything.
        self.composite_dirty = true;
        self.live_keys.clear();
        let dump = self.dump_cache.clone();
        let width = self.renderer.width;
        let height = self.renderer.height;
        set_camera(&Camera2D {
            render_target: Some(self.cache.clone()),
            zoom: vec2(2.0 / width, -2.0 / height),
            target: vec2(width / 2.0, height / 2.0),
            ..Default::default()
        });
        match self.state.current_state {
            State::Playing => {
                self.renderer.draw_playing_static(&self.state);
            }
            State::Practice => {
                self.renderer.draw_practice_static(&self.state);
            }
            State::MainMenu => self
                .renderer
                .draw_main_menu_static(&self.scores, self.bridge_online()),
            State::DifficultySelect => {
                self.renderer.draw_difficulty_static();
            }
            State::NicknameInput => {
                self.renderer.draw_nickname_static(&self.state);
            }
            State::Ready => {
                self.renderer.draw_ready_static(&self.state);
            }
            State::HighScores => {
                self.renderer.draw_high_scores_static();
            }
            State::Settings => {
                self.renderer.draw_settings_static();
            }
            // GameOver has no dynamic overlay: the QSL card is fixed per
            // entry, so the full draw is its own static layer.
            State::GameOver => self.renderer.draw_game_over(&self.state, &self.scores),
            // Frozen Playing screen; the count-up card is composited per
            // frame in draw() (see the ShiftEnd arm there).
            State::ShiftEnd => self.renderer.draw_playing_static(&self.state),
        }
        set_default_camera();
        if self.trace {
            eprintln!(
                "trace: redraw_cache {:?} took {:?}",
                self.state.current_state,
                started.elapsed()
            );
        }
        if let Some(path) = dump {
            let mut image = self.cache.texture.get_texture_data();
            for pixel in image.bytes.chunks_exact_mut(4) {
                pixel[3] = 255;
            }
            image.export_png(&path);
        }
    }

    fn draw_cached(&self) {
        let blit_started = Instant::now();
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
        if self.deep_trace {
            eprintln!(
                "trace: blit t={:.3} took {:?}",
                blit_started.elapsed().as_secs_f64(),
                blit_started.elapsed()
            );
        }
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
        let crt_off = !self.settings.crt && !self.screenshot_crt;
        let crt_on = (self.interactive || self.screenshot_crt) && self.crt.is_some() && !crt_off;
        // Fullscreen still needs to scale the logical canvas with the tube off.
        let compose = crt_on || self.fullscreen;
        // One ether snapshot for the whole frame: the frame key, the
        // paper bake and the monitor draw all read it (previously each
        // recomputed stations/lines — 3x per menu frame).
        let ether_now = get_time() as f64;
        let ether_frame = self.ether.frame(ether_now);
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
        // The ether monitor's static base bakes at this same pre-camera
        // safe point. Not before the first scene draw: text into a render
        // target that early corrupts the font atlas (observed pitfall).
        // Only the main menu shows the monitor: baking on other screens is
        // wasted work, and the mid-pass font-atlas upload the bake triggers
        // can corrupt every later text draw in a CRT capture (observed on
        // macOS: a whole --screenshot-crt screen with all glyphs missing).
        // A fresh bake forces one composite below, so the panel never
        // stays blank after the bake.
        let ether_base_baked = self.first_scene_drawn
            && self.state.current_state == State::MainMenu
            && self.renderer.ensure_ether_panel_base(self.ether.glow);
        let now = get_time() as f64;
        let ether_paper_baked = self.first_scene_drawn
            && self.state.current_state == State::MainMenu
            && self.renderer
                .ensure_ether_paper(&self.ether, &ether_frame, now);
        if (ether_base_baked || ether_paper_baked) && self.deep_trace {
            eprintln!("trace: ether base baked {ether_base_baked} paper baked {ether_paper_baked}");
        }
        // The egg is animated and opaque: draw it instead of the (cached)
        // menu while it plays (EasterEgg is a Control over the viewport).
        if self.egg.is_playing() {
            // The egg paints the whole viewport into the CRT target, so
            // when it ends the incremental composite must not trust the
            // regions it did not restore: force one full composite on the
            // first post-egg frame (covers auto-stop and both skips).
            self.composite_dirty = true;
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
            let frame_key = if crt_on && !self.egg_no_cache_env {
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
                        if self.deep_trace {
                            eprintln!("trace: egg cache bake took {:?}", started.elapsed());
                        }
                    }
                    let texture = egg_cache.texture.clone();
                    self.present_scene(&texture, crt_on);
                }
                None => {
                    self.egg_cache_key = None;
                    if compose {
                        self.set_crt_camera();
                    }
                    self.renderer.draw_easter_egg(&self.egg, now, &departed);
                    if compose {
                        let texture = self.crt_target.texture.clone();
                        self.present_scene(&texture, crt_on);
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
        if self.interactive && !self.no_cache_env {
            if let Some(key) = self.cache_key() {
                let dirty = key != self.cache_key;
                if dirty {
                    self.cache_key = key;
                    self.redraw_cache();
                }
                // A different screen starts a fresh composed picture.
                if self.composite_state != Some(self.state.current_state) {
                    self.composite_state = Some(self.state.current_state);
                    self.composite_dirty = true;
                    self.live_keys.clear();
                }
                // The menu morse line is drawn over the cache while keying;
                // the frame it disappears needs one re-composite to clear.
                let morse_active = is_key_command_screen(self.state.current_state)
                    && (!self.menu_sequence.is_empty() || !self.menu_decoded.is_empty());
                // The ether monitor and the modem lamps are dynamic: the
                // composite redraws when their picture changes (the menu
                // frame key: needle, dial, marks, paper, lamps), plus one
                // frame to clear the previous picture.
                let now = get_time() as f64;
                let tx = self.key_down_since.is_some();
                let rx = ether_frame.rx_active();
                let mut ether_key = format!("{tx}:{rx}:");
                match self.state.current_state {
                    State::MainMenu => {
                        ether_key.push_str(&self.ether.menu_frame_key(&ether_frame, now))
                    }
                    // The records table rides the composite trigger: one
                    // redraw per TAB.
                    State::HighScores => {
                        ether_key.push_str(&self.state.high_score_difficulty);
                    }
                    State::DifficultySelect => {
                        ether_key.push_str(&self.state.selected_difficulty_index.to_string());
                    }
                    _ => {}
                }
                let ether_active =
                    ether_key != self.ether_key || ether_base_baked || ether_paper_baked;
                self.ether_key = ether_key;
                // The paper tape animates while the key is down or ink is on
                // the paper; one extra frame after, to clear the CRT target.
                let tape_width = (self.renderer.cols - 4) as f64 * self.renderer.char_w as f64;
                let tape_active = self.tape.needs_frame(now, tape_width);
                // The tape lives on the shift screens only; on menus it
                // must not force a full composite every frame.
                let tape_visible = matches!(
                    self.state.current_state,
                    State::Playing | State::Practice | State::Ready
                );
                // One composite on a menu-selection change: the duty
                // sheet's ORDERS lines are composite-only and must restamp
                // when the selection moves.
                let menu_sel = self.state.selected_menu_index;
                let menu_sel_changed = menu_sel != self.menu_sel_prev;
                self.menu_sel_prev = menu_sel;
                // One composite on the minute flip: the status-bar clock is
                // composite-only and must restamp within a frame.
                let clock_min = (get_time() / 60.0) as i64;
                let clock_tick = clock_min != self.clock_min_prev;
                self.clock_min_prev = clock_min;
                let g_phase = garland_phase(now);
                let garland_tick =
                    self.renderer.theme.is_new_year() && g_phase != self.garland_phase_prev;
                self.garland_phase_prev = g_phase;
                let dynamic = matches!(
                    self.state.current_state,
                    State::Playing
                        | State::NicknameInput
                        | State::Practice
                        | State::Ready
                        | State::ShiftEnd
                ) || morse_active
                    || (self.state.current_state == State::DifficultySelect
                        && self.license_animating(now))
                    || self.menu_morse_prev
                    || ether_active
                    || self.ether_prev
                    || menu_sel_changed
                    || clock_tick
                    || garland_tick
                    || (tape_visible && (tape_active || self.tape_prev));
                self.menu_morse_prev = morse_active;
                self.ether_prev = ether_active;
                self.tape_prev = tape_active;
                // Present the existing canvas if the scene did not change.
                if compose && !self.composite_dirty && !dynamic {
                    let texture = self.crt_target.texture.clone();
                    self.present_scene(&texture, crt_on);
                    return;
                }
                // Incremental CRT composite: the target keeps the composed
                // picture; a frame restores only the rects whose dynamic
                // content changed and redraws them (Godot's dynamic
                // Control + last_dynamic_key). Time-driven regions (tape,
                // ether needle, fuse bar, cursor, license cards,
                // signing) redraw every frame; keyed regions only flip on
                // their content key. MORSE_CRT_FULL=1, a cache rebuild,
                // a resize or a screen change takes the full path below.
                if compose && !self.crt_full && !self.composite_dirty {
                    let now = get_time() as f64;
                    let tx = self.key_down_since.is_some();
                    let rx = ether_frame.rx_active();
                    self.set_crt_camera_keep();
                    if self.deep_trace {
                        eprintln!("trace: inc composite enter");
                    }
                    let mut handled = true;
                    match self.state.current_state {
                        State::Practice => {
                            // Tape first: ink, specks, reels - live every frame.
                            self.blit_cache_rect(self.renderer.tape_region_rect(12));
                            self.renderer.draw_paper_tape_live(
                                self.renderer.tape_rect(12),
                                &self.tape,
                                now,
                            );
                            let counters = self.renderer.practice_counters_text(&self.state);
                            if self.region_changed("pr.counters", &counters) {
                                self.blit_cache_rect(self.renderer.practice_counters_rect());
                                self.renderer
                                    .draw_row(3, &counters, self.renderer.palette().text);
                            }
                            let letter = format!(
                                "{}|{}|{}|{}",
                                self.state.practice_letter,
                                self.state.practice_revealed,
                                self.state.practice_letter_color,
                                self.renderer.glow_generation()
                            );
                            if self.region_changed("pr.letter", &letter) {
                                self.blit_cache_rect(self.renderer.practice_letter_rect());
                                self.renderer.draw_practice_letter(6, &self.state);
                            }
                            let banner =
                                self.renderer
                                    .practice_banner(&self.state, &self.rhythm, now);
                            if self.region_changed("pr.banner", &format!("{banner:?}")) {
                                self.blit_cache_rect(self.renderer.banner_rect());
                                if let Some((text, color)) = &banner {
                                    self.renderer.draw_banner(text, *color);
                                }
                            }
                        }
                        State::Playing => {
                            // The fuse and tape move continuously. The panel,
                            // header, word, log and banner redraw on change.
                            self.blit_cache_rect(self.renderer.tape_region_rect(13));
                            self.renderer.draw_paper_tape_live(
                                self.renderer.tape_rect(13),
                                &self.tape,
                                now,
                            );
                            let panel = self.renderer.playing_panel_key(&self.state);
                            if self.region_changed("pl.panel", &panel) {
                                self.blit_cache_rect(self.renderer.playing_panel_rect());
                                self.renderer.draw_playing_panel(&self.state);
                            }
                            self.blit_cache_rect(self.renderer.playing_fuse_rect());
                            self.renderer.draw_playing_fuse(&self.state, now);
                            let header = self.renderer.playing_header_key(&self.state, &self.words);
                            let header_changed = self.region_changed("pl.header", &header);
                            let word = self.renderer.playing_word_key(&self.state);
                            let word_changed = self.region_changed("pl.word", &word);
                            // The restore bands overlap; restore both before drawing either.
                            if header_changed || word_changed {
                                self.blit_cache_rect(self.renderer.playing_header_rect());
                                self.blit_cache_rect(self.renderer.playing_word_rect());
                                self.renderer.draw_playing_header(&self.state, &self.words);
                                self.renderer.draw_playing_word(&self.state);
                            }
                            let log = self.renderer.playing_log_key(&self.state);
                            if self.region_changed("pl.log", &log) {
                                self.blit_cache_rect(self.renderer.playing_log_rect());
                                self.renderer.draw_playing_log(&self.state, &self.words);
                            }
                            let abort = morse_pi1::render::AbortState {
                                by_morse: self.abort_by_morse,
                                armed_until: self.abort_armed_until,
                            };
                            let banner = self.renderer.playing_banner(
                                &self.state,
                                &self.rhythm,
                                now,
                                &abort,
                                &self.scores,
                                &self.words,
                            );
                            if self.region_changed("pl.banner", &format!("{banner:?}")) {
                                self.blit_cache_rect(self.renderer.banner_rect());
                                if let Some((text, color)) = &banner {
                                    self.renderer.draw_banner(text, *color);
                                }
                            }
                        }
                        State::Ready => {
                            self.blit_cache_rect(self.renderer.tape_region_rect(12));
                            self.renderer.draw_paper_tape_live(
                                self.renderer.tape_rect(12),
                                &self.tape,
                                now,
                            );
                            let check = format!(
                                "{}|{}",
                                self.state.key_check_text, self.state.key_check_ok
                            );
                            if self.region_changed("rd.check", &check) {
                                self.blit_cache_rect(self.renderer.ready_keycheck_rect());
                                self.renderer.draw_ready_dynamic(&self.state);
                            }
                        }
                        State::MainMenu => {
                            self.blit_cache_rect(self.renderer.ether_region_rect());
                            self.renderer
                                .draw_ether_monitor(&self.ether, &ether_frame, now);
                            if self.region_changed(
                                "mm.morse",
                                &format!("{}|{}", self.menu_decoded, self.menu_sequence),
                            ) {
                                self.blit_cache_rect(self.renderer.morse_row_rect(24));
                                self.renderer.draw_menu_morse(
                                    24,
                                    &self.menu_decoded,
                                    &self.menu_sequence,
                                );
                            }
                            if self.region_changed(
                                "mm.sel",
                                &self.state.selected_menu_index.to_string(),
                            ) {
                                self.blit_cache_rect(self.renderer.menu_selection_rect());
                                self.renderer.draw_menu_selection(&self.state);
                            }
                        }
                        State::HighScores => {
                            let morse = format!("{}|{}", self.menu_decoded, self.menu_sequence);
                            if self.region_changed("hs.morse", &morse) {
                                self.blit_cache_rect(
                                    self.renderer.morse_row_rect(self.renderer.rows - 5),
                                );
                                self.renderer.draw_menu_morse(
                                    self.renderer.rows - 5,
                                    &self.menu_decoded,
                                    &self.menu_sequence,
                                );
                            }
                            let sessions = self.scores.all_sessions();
                            let table = format!(
                                "{}|{}|{}",
                                self.state.high_score_difficulty,
                                sessions.len(),
                                sessions
                                    .last()
                                    .map(|entry| entry.date.as_str())
                                    .unwrap_or("")
                            );
                            if self.region_changed("hs.table", &table) {
                                self.blit_cache_rect(self.renderer.high_scores_table_rect());
                                self.renderer
                                    .draw_high_scores_dynamic(&self.state, &self.scores);
                            }
                        }
                        State::Settings => {
                            let morse = format!("{}|{}", self.menu_decoded, self.menu_sequence);
                            if self.region_changed("st.morse", &morse) {
                                self.blit_cache_rect(
                                    self.renderer.morse_row_rect(self.renderer.rows - 5),
                                );
                                self.renderer.draw_menu_morse(
                                    self.renderer.rows - 5,
                                    &self.menu_decoded,
                                    &self.menu_sequence,
                                );
                            }
                            let rows = format!(
                                "{}:{}:{}:{}:{}:{}",
                                self.settings.crt,
                                self.settings.sidetone,
                                self.ether_on,
                                self.settings.music,
                                self.settings.sound,
                                self.state.settings_index
                            );
                            if self.region_changed("st.rows", &rows) {
                                self.blit_cache_rect(self.renderer.settings_rect());
                                self.renderer.draw_settings_dynamic(
                                    &self.state,
                                    &self.settings,
                                    self.ether_on,
                                );
                            }
                        }
                        State::NicknameInput => {
                            // The whole license card lives: cursor blink,
                            // typed callsign, renewal lines, signature.
                            self.blit_cache_rect(self.renderer.nickname_card_rect());
                            self.renderer
                                .draw_nickname_dynamic(&self.state, &self.scores);
                            self.renderer.draw_nickname_cursor(&self.state);
                            let marks = self.menu_sequence.clone();
                            if self.region_changed("nk.marks", &marks) {
                                self.blit_cache_rect(self.renderer.nickname_marks_rect());
                                self.renderer.draw_command_marks(
                                    17,
                                    self.renderer.rows - 6,
                                    &self.menu_sequence,
                                );
                            }
                            if self.sign_start >= 0.0 {
                                self.draw_signing_overlay();
                            }
                        }
                        State::DifficultySelect => {
                            // The cards live while the license animation
                            // runs (lift, sample letter, stamp); a selection
                            // flip redraws them once.
                            let animating = self.license_animating(now);
                            let anim = self.license_anim(now);
                            let cards =
                                format!("{}|{}", self.state.selected_difficulty_index, animating);
                            if self.region_changed("df.cards", &cards) || animating {
                                self.blit_cache_rect(self.renderer.difficulty_cards_rect());
                                self.renderer.draw_difficulty_dynamic(&self.state, &anim);
                            }
                            let morse = format!("{}|{}", self.menu_decoded, self.menu_sequence);
                            if self.region_changed("df.morse", &morse) {
                                self.blit_cache_rect(
                                    self.renderer.morse_row_rect(self.renderer.rows - 5),
                                );
                                self.renderer.draw_menu_morse(
                                    self.renderer.rows - 5,
                                    &self.menu_decoded,
                                    &self.menu_sequence,
                                );
                            }
                        }
                        _ => handled = false,
                    }
                    if handled {
                        let leds = match (tx, rx) {
                            (false, false) => "00",
                            (false, true) => "01",
                            (true, false) => "10",
                            (true, true) => "11",
                        };
                        if self.region_changed("leds", leds) {
                            if let Some(rect) = self.renderer.status_leds_rect() {
                                self.blit_cache_rect(rect);
                            }
                            self.renderer.draw_status_leds(tx, rx);
                        }
                        let clock = self.renderer.status_clock_text();
                        if self.region_changed("clock", &clock) {
                            self.blit_cache_rect(self.renderer.status_clock_rect());
                            self.renderer.draw_status_clock();
                        }
                        if self.renderer.theme.is_new_year() {
                            let phase = garland_phase(now);
                            if self.region_changed("ny.garland", &phase.to_string()) {
                                self.blit_cache_rect(self.renderer.garland_rect());
                                self.renderer.draw_garland(phase);
                            }
                        }
                        let texture = self.crt_target.texture.clone();
                        self.present_scene(&texture, crt_on);
                        return;
                    }
                }
                if compose {
                    self.set_crt_camera();
                }
                self.draw_cached();
                match self.state.current_state {
                    State::Playing => {
                        let started = Instant::now();
                        let now = get_time() as f64;
                        self.renderer
                            .draw_playing_dynamic(&self.state, &self.words, now);
                        // The transient banner queue (Main._banner): drawn
                        // on the composite, which Playing redraws every frame.
                        let abort = morse_pi1::render::AbortState {
                            by_morse: self.abort_by_morse,
                            armed_until: self.abort_armed_until,
                        };
                        if let Some((text, color)) = self.renderer.playing_banner(
                            &self.state,
                            &self.rhythm,
                            now,
                            &abort,
                            &self.scores,
                            &self.words,
                        ) {
                            self.renderer.draw_banner(&text, color);
                        }
                        if self.deep_trace {
                            eprintln!("trace: playing dynamic took {:?}", started.elapsed());
                        }
                    }
                    // School: counters, the letter and the banner change on
                    // key presses; the composite redraws them over the
                    // cached static layer.
                    State::Practice => {
                        let started = Instant::now();
                        self.renderer
                            .draw_practice_dynamic(&self.state, &self.rhythm, now);
                        if self.deep_trace {
                            eprintln!("trace: practice dynamic took {:?}", started.elapsed());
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
                    // The living receiver: panel, lamps, menu morse line.
                    State::MainMenu => {
                        let started = Instant::now();
                        self.renderer.draw_menu_dynamic(
                            &self.ether,
                            &ether_frame,
                            tx,
                            &self.menu_decoded,
                            &self.menu_sequence,
                        );
                        self.renderer.draw_menu_selection(&self.state);
                        if self.deep_trace {
                            eprintln!("trace: menu dynamic took {:?}", started.elapsed());
                        }
                    }
                    State::Ready => self.renderer.draw_ready_dynamic(&self.state),
                    State::HighScores => {
                        self.renderer.draw_menu_morse(
                            self.renderer.rows - 5,
                            &self.menu_decoded,
                            &self.menu_sequence,
                        );
                        self.renderer
                            .draw_high_scores_dynamic(&self.state, &self.scores);
                    }
                    State::Settings => {
                        self.renderer.draw_menu_morse(
                            self.renderer.rows - 5,
                            &self.menu_decoded,
                            &self.menu_sequence,
                        );
                        self.renderer.draw_settings_dynamic(
                            &self.state,
                            &self.settings,
                            self.ether_on,
                        );
                    }
                    State::DifficultySelect => {
                        self.renderer.draw_menu_morse(
                            self.renderer.rows - 5,
                            &self.menu_decoded,
                            &self.menu_sequence,
                        );
                        let anim = self.license_anim(now);
                        self.renderer.draw_difficulty_dynamic(&self.state, &anim);
                    }
                    // Frozen Playing static (cached) + the count-up card;
                    // the full composite above replays this every frame
                    // because `dynamic` includes ShiftEnd.
                    State::ShiftEnd => {
                        let elapsed = (get_time() - self.state.shift_end_time).max(0.0);
                        self.renderer.draw_shift_end_overlay(&self.state, elapsed);
                    }
                    _ => {}
                }
                // A full composite needs the mechanism and dark TX lamp even with no marks.
                if tape_visible {
                    let row = if self.state.current_state == State::Playing {
                        13
                    } else {
                        12
                    };
                    self.renderer.draw_paper_tape_live(
                        self.renderer.tape_rect(row),
                        &self.tape,
                        now,
                    );
                }
                // The modem lamps are dynamic on every screen (the menu arm
                // drew them already); so is the status-bar clock.
                if self.state.current_state != State::MainMenu {
                    self.renderer.draw_status_leds(tx, rx);
                }
                self.renderer.draw_status_clock();
                if self.renderer.theme.is_new_year() {
                    self.renderer.draw_garland(garland_phase(now));
                }
                // The full composite laid down every region: the next
                // frame goes incremental and re-keys every region (one
                // idempotent re-redraw, then steady state).
                self.live_keys.clear();
                self.composite_dirty = false;
                if self.deep_trace {
                    eprintln!("trace: full composite laid down");
                }
                if compose {
                    let texture = self.crt_target.texture.clone();
                    self.present_scene(&texture, crt_on);
                }
                return;
            }
        }
        if compose {
            self.set_crt_camera();
        }
        self.draw_scene();
        if compose {
            let texture = self.crt_target.texture.clone();
            self.present_scene(&texture, crt_on);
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
        self.set_crt_camera_impl(true);
    }

    /// Point the camera at the CRT target WITHOUT clearing: the
    /// incremental composite relies on untouched regions persisting.
    fn set_crt_camera_keep(&self) {
        self.set_crt_camera_impl(false);
    }

    fn set_crt_camera_impl(&self, clear: bool) {
        let width = self.renderer.width;
        let height = self.renderer.height;
        set_camera(&Camera2D {
            render_target: Some(self.crt_target.clone()),
            zoom: vec2(2.0 / width, -2.0 / height),
            target: vec2(width / 2.0, height / 2.0),
            ..Default::default()
        });
        if clear {
            clear_background(BLACK);
        }
    }

    fn present_scene(&mut self, texture: &Texture2D, crt_on: bool) {
        self.presented = Some(texture.clone());
        let started = Instant::now();
        if self.deep_trace {
            // Split probe at the scene pass's natural end (the camera
            // switch below flushes it anyway): submit = CPU submission
            // of the pass, exec = GPU drain (incl. FBO resolve).
            let t_submit = Instant::now();
            self.deep_flush();
            let submit = t_submit.elapsed();
            eprintln!("trace: seg crtpass submit took {:?}", submit);
            unsafe {
                miniquad::native::gl::glFinish();
            }
            eprintln!("trace: seg crtpass exec took {:?}", started.elapsed() - submit);
            eprintln!("trace: seg crtpass took {:?}", started.elapsed());
        }
        let present_started = Instant::now();
        set_default_camera();
        if !crt_on {
            draw_texture_ex(
                texture,
                0.0,
                0.0,
                WHITE,
                DrawTextureParams {
                    dest_size: Some(vec2(self.screen_w, self.screen_h)),
                    flip_y: true,
                    ..Default::default()
                },
            );
            if self.deep_trace {
                self.deep_sync();
                eprintln!("trace: seg present took {:?}", present_started.elapsed());
            }
            return;
        }
        let now = get_time() as f64;
        let error_time = self.state.error_time;
        if let Some(crt) = self.crt.as_mut() {
            crt.draw(texture, now, error_time);
        }
        if self.deep_trace {
            // Not a GPU time: the camera switch above submits the scene
            // render pass, then the tube quad is queued for end_frame.
            eprintln!("trace: finish_crt took {:?}", started.elapsed());
            self.deep_sync();
            eprintln!("trace: seg present took {:?}", present_started.elapsed());
        }
    }

    /// Deep-trace segment probe: submit queued passes and drain the GPU
    /// so per-segment timers measure execution, not just submission.
    /// Only called under deep_trace (MORSE_TRACE=2 profiling runs).
    fn deep_sync(&self) {
        self.deep_flush();
        unsafe {
            miniquad::native::gl::glFinish();
        }
    }

    /// Submit queued passes without draining (split-probe half).
    fn deep_flush(&self) {
        unsafe {
            get_internal_gl().flush();
            // GL_RENDERER (0x1F01): vc4 hardware vs llvmpipe matters for
            // every perf claim on the Pi; print once, after first swap.
            static PRINTED: std::sync::Once = std::sync::Once::new();
            PRINTED.call_once(|| {
                let renderer = miniquad::native::gl::glGetString(0x1F01);
                if !renderer.is_null() {
                    let renderer = std::ffi::CStr::from_ptr(renderer.cast());
                    eprintln!("trace: gl renderer {}", renderer.to_string_lossy());
                }
            });
        }
    }

    /// Restore one rect of the static cache into the CRT target.
    fn blit_cache_rect(&self, rect: Rect) {
        // The cache can contain translucent pixels. The full path blends
        // them over black, not over the previous frame's paper or ink.
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, BLACK);
        // flip_y + source: macroquad maps source y from the GL texture's
        // bottom-left origin (render targets store the picture bottom-up),
        // so the source band must be flipped in V as well - sy=0 with no
        // source (the fullscreen draw_cached) hides this.
        let source_y = self.renderer.height - rect.y - rect.h;
        draw_texture_ex(
            &self.cache.texture,
            rect.x,
            rect.y,
            WHITE,
            DrawTextureParams {
                source: Some(Rect::new(rect.x, source_y, rect.w, rect.h)),
                dest_size: Some(vec2(rect.w, rect.h)),
                flip_y: true,
                ..Default::default()
            },
        );
    }

    /// A keyed region needs its restore+redraw exactly when its content
    /// key changed (Godot's last_dynamic_key predicate, one map per
    /// screen). Records the new key.
    fn region_changed(&mut self, id: &'static str, key: &str) -> bool {
        let changed = self.live_keys.get(id).map(String::as_str) != Some(key);
        if changed {
            self.live_keys.insert(id, key.to_owned());
        }
        changed
    }

    fn draw_scene(&self) {
        if self.interactive {
            match self.state.current_state {
                // The cache holds only the static layer; the panel and the
                // lamps are composited over it each time the ether's frame
                // key changes (see draw).
                State::MainMenu => self
                    .renderer
                    .draw_main_menu_static(&self.scores, self.bridge_online()),
                State::DifficultySelect => self
                    .renderer
                    .draw_difficulty_select(&self.state, &self.license_anim(get_time() as f64)),
                State::NicknameInput => {
                    self.renderer.draw_nickname_input(&self.state, &self.scores);
                    self.draw_signing_overlay();
                }
                State::Ready => self.renderer.draw_ready(&self.state),
                State::Playing => self.renderer.draw_playing(&self.state, &self.words),
                State::Practice => {
                    self.renderer
                        .draw_practice(&self.state, &self.rhythm, get_time() as f64)
                }
                State::HighScores => self.renderer.draw_high_scores(&self.state, &self.scores),
                State::Settings => self
                    .renderer
                    .draw_settings(&self.state, &self.settings, self.ether_on),
                State::GameOver => self.renderer.draw_game_over(&self.state, &self.scores),
                State::ShiftEnd => {
                    self.draw_shift_end();
                    // ShiftEnd bypasses the cache (every-frame redraw),
                    // so the dynamic lamps come from here, not the composite.
                    let now = get_time() as f64;
                    self.renderer
                        .draw_status_leds(self.key_down_since.is_some(), self.ether.rx_active(now));
                    self.renderer.draw_status_clock();
                    if self.renderer.theme.is_new_year() {
                        self.renderer.draw_garland(garland_phase(now));
                    }
                }
            }
            self.draw_tape_live(get_time() as f64);
            return;
        }
        match self.screen.as_str() {
            "difficulty" => self
                .renderer
                .draw_difficulty_select(&self.state, &LicenseAnim::default()),
            "high_scores" => self.renderer.draw_high_scores(&self.state, &self.scores),
            "settings" => self
                .renderer
                .draw_settings(&self.state, &self.settings, self.ether_on),
            "game_over" => self.renderer.draw_game_over(&self.state, &self.scores),
            "nickname" => self.renderer.draw_nickname_input(&self.state, &self.scores),
            "ready" => self.renderer.draw_ready(&self.state),
            "playing" | "telegram" => self.renderer.draw_playing(&self.state, &self.words),
            "practice" => self
                .renderer
                .draw_practice(&self.state, &self.rhythm, get_time() as f64),
            "shift_end" => self.draw_shift_end(),
            // The direct path draws the complete picture (static +
            // dynamic) in one pass: no cache, no composite step. The
            // ether sits at its disabled rest state here, matching the
            // reference capture harness.
            _ => self.renderer.draw_main_menu(
                &self.state,
                &self.scores,
                self.bridge_online(),
                &self.ether,
                &self.menu_decoded,
                &self.menu_sequence,
            ),
        }
        // The status-bar lamps (the bar's text is part of the static
        // screen; draw_main_menu above already drew them).
        if self.screen != "main" {
            self.renderer.draw_status_leds(false, false);
        }
        self.draw_tape_live(get_time() as f64);
        self.renderer.draw_status_clock();
        if self.renderer.theme.is_new_year() && self.screen != "main" {
            self.renderer.draw_garland(0);
        }
    }

    fn draw_shift_end(&self) {
        // Live state uses the game clock; seed captures at the reference's phase.
        let elapsed = if self.interactive {
            (get_time() - self.state.shift_end_time).max(0.0)
        } else {
            3.0
        };
        self.renderer
            .draw_shift_end(&self.state, &self.words, elapsed);
    }

    /// The moving tape mechanism on the no-cache paths (screenshots):
    /// the composite path draws it through draw()'s tape_active trigger.
    fn draw_tape_live(&self, now: f64) {
        let row = match self.state.current_state {
            State::Practice | State::Ready => 12,
            State::Playing => 13,
            _ => return,
        };
        let now = self.tape_phase.unwrap_or(now);
        self.renderer
            .draw_paper_tape_live(self.renderer.tape_rect(row), &self.tape, now);
    }
}

const LONG_KEY_HOLD: f64 = 2.0;
const MENU_MORSE_IDLE_CLEAR: f64 = 4.0;

/// The per-state variable part of the cache key: exactly the fields the
/// screen's static layer reads. Pure, so tests can hold the invariant
/// "a per-press field never changes the cache key" — per-press state
/// belongs to the composite overlay.
fn cache_fields(
    state: State,
    s: &GameState,
    key_online: bool,
    date: &str,
    minute: &str,
) -> Option<String> {
    match state {
        // ShiftEnd is keyed as Playing by cache_key (frozen screen).
        State::ShiftEnd => None,
        State::Playing => {
            // Static-only fields: the panel values, the word and the log
            // lines are composite overlays now.
            Some(format!(
                "{}:{}",
                s.nickname,
                config::class_name(&s.difficulty)
            ))
        }
        State::Practice => {
            // Static-only fields: the counters, the letter and the banner
            // windows are composite overlays now.
            Some(format!("{}:{}", s.practice_mode, s.practice_level))
        }
        State::MainMenu => {
            // Static-only: the ORDERS lines and the selected note are
            // composite overlays now. The duty sheet bakes today's date,
            // so the date belongs in the key (one rebuild per day).
            Some(format!("{key_online}:{date}"))
        }
        State::DifficultySelect => {
            // Static-only: the cards are composite overlays (their
            // animation rides the dynamic predicate in draw).
            Some(String::new())
        }
        State::NicknameInput => {
            // Static-only: the typed callsign and the renewal line are
            // composite overlays now. The license card bakes the date.
            Some(format!("{}:{date}", config::class_name(&s.difficulty)))
        }
        State::Ready => {
            // Static-only: the key-check verdict line is a composite
            // overlay now.
            Some(format!("{}", s.connection_phase))
        }
        State::HighScores => {
            // Static-only: the records table is a composite overlay (its
            // changes ride the ether key in draw).
            Some(String::new())
        }
        State::Settings => {
            // Static-only: rows, values and selection are composite overlays.
            Some(String::new())
        }
        State::GameOver => {
            // The QSL card is fixed per entry; returning flips the verdict
            // text and must rebuild. The card bakes date+minute, so both
            // belong in the key (one rebuild per minute at most).
            Some(format!("{}:{}:{date} {minute}", s.returning, s.nickname))
        }
    }
}

fn garland_phase(now: f64) -> u8 {
    ((now / GARLAND_PHASE_SECONDS).floor() as u64 % 2) as u8
}

fn is_key_command_screen(state: State) -> bool {
    matches!(
        state,
        State::MainMenu | State::DifficultySelect | State::NicknameInput | State::HighScores
            | State::Settings
    )
}
/// Port of Main._request_abort as a pure decision: returns the new armed
/// window and whether this request CONFIRMED the abort (caller leaves the
/// shift). A request from the other source inside the window re-arms with
/// its own window instead of confirming.
fn abort_step(
    armed_until: f64,
    armed_by_morse: bool,
    request_by_morse: bool,
    now: f64,
) -> (f64, bool) {
    if now < armed_until && armed_by_morse == request_by_morse {
        return (0.0, true);
    }
    (
        now + if request_by_morse {
            KEY_ABORT_CONFIRM_SECONDS
        } else {
            ABORT_CONFIRM_SECONDS
        },
        false,
    )
}

const QSL_KEY_DELAY: f64 = 1.0;
const ABORT_CONFIRM_SECONDS: f64 = 2.5;
/// The key abort (SK twice in Playing) holds the confirmation window much
/// longer than ESC: keying the prosign again takes deliberate time
/// (Main.KEY_ABORT_CONFIRM_SECONDS).
const KEY_ABORT_CONFIRM_SECONDS: f64 = 10.0;
const IDLE_RETURN_SECONDS: f64 = 90.0;
const ALLOWED_NICK_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn data_path(name: &str) -> std::path::PathBuf {
    // XDG allows relative paths in theory, but an empty/relative value
    // would silently scatter saves under the launch CWD; require absolute.
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|value| {
            !value.is_empty() && std::path::Path::new(value).is_absolute()
        })
        .map(std::path::PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .map(|home| std::path::PathBuf::from(home).join(".local/share"))
        })
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let dir = base.join("morse-pi1");
    if let Err(err) = std::fs::create_dir_all(&dir) {
        eprintln!("data dir {}: {err}", dir.display());
    }
    dir.join(name)
}

#[macroquad::main(window_conf)]
async fn main() {
    let args = parse_args();
    let mut app = App::new(args).await;
    loop {
        // Pet at iteration entry too: cold-start frames (warmup, first
        // cache redraws) can take most of the watchdog window alone.
        watchdog_pet();
        let frame_start = Instant::now();
        app.resize_if_needed();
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
                    AudioStep::Done(audio, phrases) => {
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
                        if let Some(audio) = &app.audio {
                            audio.set_sidetone_on(app.settings.sidetone);
                            audio.set_music_on(app.settings.music);
                            audio.set_sound_on(app.settings.sound);
                            audio.set_ether(app.ether_on);
                        }
                        // The station pool: from here the ether schedules
                        // transmissions (1-5s out, like Radio._ready).
                        app.ether.arm_phrases(phrases, get_time() as f64);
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
            let logic_started = Instant::now();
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
            if app.deep_trace {
                eprintln!("trace: logic took {:?}", logic_started.elapsed());
            }
        }
        let draw_start = Instant::now();
        app.draw();
        if app.deep_trace {
            eprintln!("trace: draw took {:?}", draw_start.elapsed());
        }
        app.first_scene_drawn = true;
        app.frames += 1;
        // CRT composite dump (see the fields' docs): one PNG once the
        // mark is past, for incremental-vs-full diffing on any screen.
        if let Some(path) = app.dump_crt.as_ref() {
            if app.started.elapsed().as_secs_f64() >= app.dump_crt_at {
                let mut image = app.crt_target.texture.get_texture_data();
                for pixel in image.bytes.chunks_exact_mut(4) {
                    pixel[3] = 255;
                }
                image.export_png(path);
                app.dump_crt = None;
            }
        }
        // Demo recording (--record-frames): dump the presented frame
        // (tube included) every second frame for an offline GIF/MP4.
        // Re-drawn into a target at the exact presented size instead of
        // get_screen_data: the macOS window backing store resizes a few
        // frames in (1365x768 -> 1269x662 when last measured), which
        // cropped the right/bottom of every framebuffer capture. This
        // runs after draw() completed, at the same safe point the dump
        // above readbacks use; the next frame sets its cameras afresh.
        if app.frames % 2 == 0 {
            if let Some(dir) = app.record_frames.clone() {
                if let Some(texture) = app.presented.clone() {
                    let (w, h) = (app.screen_w, app.screen_h);
                    if app.record_target.is_none() {
                        let target = render_target(w as u32, h as u32);
                        target.texture.set_filter(FilterMode::Linear);
                        app.record_target = Some(target);
                    }
                    let target = app.record_target.clone().unwrap();
                    set_camera(&Camera2D {
                        render_target: Some(target.clone()),
                        zoom: vec2(2.0 / w, -2.0 / h),
                        target: vec2(w / 2.0, h / 2.0),
                        ..Default::default()
                    });
                    clear_background(BLACK);
                    if app.settings.crt && app.crt.is_some() {
                        let now = get_time() as f64;
                        let error_time = app.state.error_time;
                        app.crt.as_mut().unwrap().draw(&texture, now, error_time);
                    } else {
                        draw_texture_ex(
                            &texture,
                            0.0,
                            0.0,
                            WHITE,
                            DrawTextureParams {
                                dest_size: Some(vec2(w, h)),
                                flip_y: true,
                                ..Default::default()
                            },
                        );
                    }
                    set_default_camera();
                    let mut image = target.texture.get_texture_data();
                    for pixel in image.bytes.chunks_exact_mut(4) {
                        pixel[3] = 255;
                    }
                    let path = format!("{dir}/f{:05}.png", app.record_count);
                    app.record_count += 1;
                    image.export_png(&path);
                }
            }
        }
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
        watchdog_pet();
        if app.deep_trace {
            // Includes submission, buffer swap and event handling, not just GPU time.
            let nf = Instant::now();
            next_frame().await;
            eprintln!("trace: next_frame took {:?}", nf.elapsed());
        } else {
            next_frame().await;
        }
        // Count presentation time too: sleeping before swap can miss a refresh.
        if !app.no_pace {
            if let Some(remaining) = Duration::from_millis(16).checked_sub(frame_start.elapsed()) {
                std::thread::sleep(remaining);
            }
        }
    }
}

/// systemd watchdog heartbeat (pi/morse-game.service WatchdogSec=30):
/// pet every 5s of frame-loop progress so a hung (not crashed) game
/// gets SIGABRT + Restart=on-failure instead of a lit-but-dead screen.
/// No-op outside systemd (NOTIFY_SOCKET unset) and off Linux.
#[cfg(target_os = "linux")]
fn watchdog_pet() {
    use std::os::fd::AsRawFd;
    use std::os::unix::net::UnixDatagram;
    use std::sync::{Mutex, OnceLock};
    static STATE: OnceLock<Mutex<(Option<UnixDatagram>, Instant)>> = OnceLock::new();
    let state = STATE.get_or_init(|| {
        Mutex::new((None, Instant::now() - Duration::from_secs(5)))
    });
    let Ok(mut guard) = state.lock() else {
        return;
    };
    if guard.1.elapsed() < Duration::from_secs(5) {
        return;
    }
    guard.1 = Instant::now();
    let Some(addr) = std::env::var_os("NOTIFY_SOCKET") else {
        return;
    };
    if guard.0.is_none() {
        guard.0 = UnixDatagram::unbound().ok();
    }
    let Some(sock) = guard.0.as_ref() else {
        return;
    };
    // NOTIFY_SOCKET is a pathname or an abstract socket ('@' prefix);
    // std's send_to takes filesystem paths only, so address both forms
    // with a raw sendto.
    let addr = addr.to_string_lossy();
    let mut sockaddr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    sockaddr.sun_family = libc::AF_UNIX as _;
    let path_offset = unsafe { &raw const sockaddr.sun_path as usize - &raw const sockaddr as usize };
    let name: &[u8] = match addr.strip_prefix('@') {
        Some(abstract_name) => {
            sockaddr.sun_path[0] = 0;
            abstract_name.as_bytes()
        }
        None => addr.as_bytes(),
    };
    let reserved = if addr.starts_with('@') { 1 } else { 0 };
    if reserved + name.len() >= sockaddr.sun_path.len() {
        return;
    }
    // c_char is u8 on ARM Linux, i8 on x86_64 — cast per byte instead
    // of copy_from_slice so the watchdog compiles on every arch.
    for (i, b) in name.iter().enumerate() {
        sockaddr.sun_path[reserved + i] = *b as libc::c_char;
    }
    let len = (path_offset + reserved + name.len()) as libc::socklen_t;
    let msg = b"WATCHDOG=1\n";
    unsafe {
        libc::sendto(
            sock.as_raw_fd(),
            msg.as_ptr().cast(),
            msg.len(),
            0,
            &raw const sockaddr as *const libc::sockaddr,
            len,
        );
    }
}

#[cfg(not(target_os = "linux"))]
fn watchdog_pet() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abort_arms_then_confirms_from_the_same_source() {
        // ESC arms with its short window; a second ESC inside confirms.
        let (until, confirmed) = abort_step(0.0, false, false, 100.0);
        assert!(!confirmed);
        assert_eq!(until, 100.0 + ABORT_CONFIRM_SECONDS);
        let (until, confirmed) = abort_step(until, false, false, 101.0);
        assert!(confirmed);
        assert_eq!(until, 0.0);
    }

    #[test]
    fn key_abort_holds_a_longer_window() {
        let (until, confirmed) = abort_step(0.0, false, true, 100.0);
        assert!(!confirmed);
        assert_eq!(until, 100.0 + KEY_ABORT_CONFIRM_SECONDS);
        assert!(until > 100.0 + ABORT_CONFIRM_SECONDS);
    }

    #[test]
    fn abort_from_the_other_source_rearms_instead_of_confirming() {
        // ESC arms; SK inside the window does NOT confirm — it re-arms as a
        // key abort (Main._request_abort's abort_by_morse mismatch).
        let (until, confirmed) = abort_step(0.0, false, false, 100.0);
        assert!(!confirmed);
        let (until, confirmed) = abort_step(until, false, true, 101.0);
        assert!(!confirmed);
        assert_eq!(until, 101.0 + KEY_ABORT_CONFIRM_SECONDS);
    }

    #[test]
    fn abort_window_expiry_arms_again() {
        // Past the window a request arms anew rather than confirming.
        let (until, confirmed) = abort_step(105.0, false, false, 110.0);
        assert!(!confirmed);
        assert_eq!(until, 110.0 + ABORT_CONFIRM_SECONDS);
    }

    // The cache invariant: a field that changes per key press must never
    // change the cache key (those fields are composite overlays); a field
    // the static layer bakes must.
    #[test]
    fn cache_keys_ignore_per_press_fields() {
        let key = |state: State, s: &GameState| {
            cache_fields(state, s, true, "01.01.2000", "00:00").unwrap()
        };
        let mut s = GameState::new();

        let base = key(State::Practice, &s);
        s.practice_letter = "X".into();
        s.practice_letter_color = "red".into();
        s.practice_revealed = false;
        s.practice_completed += 1;
        s.practice_errors += 1;
        s.practice_recent.push(true);
        s.speed_change_time = 5.0;
        s.practice_new_letter_time = 5.0;
        assert_eq!(key(State::Practice, &s), base, "practice per-press fields");
        s.practice_level += 1;
        assert_ne!(key(State::Practice, &s), base, "practice lesson level");

        let mut s = GameState::new();
        let base = key(State::Playing, &s);
        s.current_word = "WORD".into();
        s.letter_colors = vec!["red".into()];
        s.current_letter_index = 1;
        s.streak_count += 1;
        s.bonus_time_received = 5.0;
        s.speed_wpm = 15.0;
        s.words_completed += 1;
        s.total_errors += 1;
        assert_eq!(key(State::Playing, &s), base, "playing per-press fields");

        let mut s = GameState::new();
        let base = key(State::MainMenu, &s);
        s.selected_menu_index += 1;
        assert_eq!(key(State::MainMenu, &s), base, "menu selection");

        let mut s = GameState::new();
        let base = key(State::Ready, &s);
        s.key_check_text = "PARIS".into();
        s.key_check_ok = !s.key_check_ok;
        assert_eq!(key(State::Ready, &s), base, "ready key-check text");
        s.connection_phase += 1;
        assert_ne!(key(State::Ready, &s), base, "ready phase");

        let mut s = GameState::new();
        let base = key(State::NicknameInput, &s);
        s.nickname_input = "N0CALL".into();
        assert_eq!(key(State::NicknameInput, &s), base, "nickname input");

        let mut s = GameState::new();
        let base = key(State::DifficultySelect, &s);
        s.selected_difficulty_index += 1;
        assert_eq!(
            key(State::DifficultySelect, &s),
            base,
            "difficulty selection"
        );

        let mut s = GameState::new();
        let base = key(State::HighScores, &s);
        s.high_score_difficulty = "hard".into();
        assert_eq!(key(State::HighScores, &s), base, "high-score table");

        let mut s = GameState::new();
        let base = key(State::GameOver, &s);
        s.returning = !s.returning;
        assert_ne!(key(State::GameOver, &s), base, "game over returning");

        // Baked date/minute fields: a new day (or minute, for the QSL
        // timestamp) must rebuild the static layer.
        let s = GameState::new();
        let day1 = cache_fields(State::MainMenu, &s, true, "01.01.2000", "00:00").unwrap();
        let day2 = cache_fields(State::MainMenu, &s, true, "02.01.2000", "00:00").unwrap();
        assert_ne!(day2, day1, "menu duty-sheet date");
        let min1 = cache_fields(State::GameOver, &s, true, "01.01.2000", "00:00").unwrap();
        let min2 = cache_fields(State::GameOver, &s, true, "01.01.2000", "00:01").unwrap();
        assert_ne!(min2, min1, "QSL timestamp minute");
    }
}
