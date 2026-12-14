pub const DIT: f64 = 0.16;

/// Boolean environment toggle: exactly `"1"` enables. Presence alone
/// (e.g. a leaked `MORSE_NO_CRT=0`) must not silently flip behavior.
pub fn env_flag(name: &str) -> bool {
    std::env::var(name).map_or(false, |value| value == "1")
}
pub const DOT_DURATION: f64 = DIT;
pub const DASH_DURATION: f64 = 3.0 * DIT;
pub const LETTER_GAP: f64 = 2.0 * DASH_DURATION;
pub const WORD_GAP: f64 = 7.0 * DIT;
pub const DEBOUNCE_TIME: f64 = 0.0;
pub const DOT_DASH_THRESHOLD: f64 = (DOT_DURATION + DASH_DURATION) / 2.0;
pub const NEEDLE_DEFLECTION: f64 = 0.6;
pub const WORD_TIME_LIMIT: f64 = 10.0;
pub const SHIFT_END_SECONDS: f64 = 4.5;
pub const SHIFT_END_SKIP_AFTER: f64 = 1.5;
/// Transient banner windows (Main.gd: LEVEL/SPEED/TELEGRAM/NEW_LETTER
/// _BANNER_SECONDS). Used by the renderers and by the Practice cache key
/// (a window expiring must force a cache rebuild).
pub const LEVEL_BANNER_SECONDS: f64 = 3.0;
pub const SPEED_BANNER_SECONDS: f64 = 2.5;
pub const TELEGRAM_BANNER_SECONDS: f64 = 3.5;
pub const NEW_LETTER_BANNER_SECONDS: f64 = 3.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DifficultySettings {
    pub word_time_limit: f64,
    pub time_per_letter: f64,
    pub game_duration: f64,
    pub streak_bonus_every_words: u32,
    pub streak_bonus_amount: f64,
    pub max_bonus_total: f64,
}

pub const EASY: DifficultySettings = DifficultySettings {
    word_time_limit: 10.0,
    time_per_letter: 1.5,
    game_duration: 90.0,
    streak_bonus_every_words: 3,
    streak_bonus_amount: 10.0,
    max_bonus_total: 60.0,
};

pub const HARD: DifficultySettings = DifficultySettings {
    word_time_limit: 8.0,
    time_per_letter: 1.5,
    game_duration: 90.0,
    streak_bonus_every_words: 3,
    streak_bonus_amount: 15.0,
    max_bonus_total: 60.0,
};

pub const TELEGRAM: DifficultySettings = DifficultySettings {
    word_time_limit: 10.0,
    time_per_letter: 1.5,
    game_duration: 120.0,
    streak_bonus_every_words: 3,
    streak_bonus_amount: 10.0,
    max_bonus_total: 60.0,
};

pub fn difficulty_settings(difficulty: &str) -> DifficultySettings {
    match difficulty {
        "hard" => HARD,
        "telegram" => TELEGRAM,
        _ => EASY,
    }
}

pub fn class_name(difficulty: &str) -> &'static str {
    match difficulty {
        "easy" => "NOVICE",
        "hard" => "EXTRA",
        "telegram" => "TELEGRAPHER",
        _ => "NOVICE",
    }
}

pub type Rgba = [u8; 4];

pub mod colors {
    use super::Rgba;

    pub const BACKGROUND: Rgba = [10, 10, 20, 255];
    pub const TEXT: Rgba = [255, 235, 180, 255];
    pub const TITLE: Rgba = [235, 240, 205, 255];
    pub const MENU_HEADER: Rgba = [190, 210, 160, 255];
    pub const MORSE: Rgba = [255, 220, 120, 255];
    pub const DECODED: Rgba = [150, 255, 150, 255];
    pub const HINT: Rgba = [165, 185, 155, 255];
    pub const WRONG: Rgba = [255, 100, 100, 255];
    pub const CORRECT: Rgba = [100, 255, 100, 255];
    pub const BORDER: Rgba = [60, 154, 90, 255];
    pub const STATUS_BG: Rgba = [180, 50, 50, 200];
    pub const STATUS_TEXT: Rgba = [255, 220, 150, 255];
    pub const ACCENT: Rgba = [110, 220, 130, 255];
    pub const AMBER: Rgba = [255, 210, 90, 255];
    pub const HIGHLIGHT: Rgba = [255, 255, 100, 255];
    pub const WARNING: Rgba = [255, 200, 100, 255];
    pub const CRITICAL: Rgba = [255, 50, 50, 255];
}
