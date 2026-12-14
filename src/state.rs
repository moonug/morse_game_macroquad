use crate::config;
use crate::morse;
use crate::rhythm::Rhythm;
use crate::scores::{HighScores, ScoreEntry};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    MainMenu,
    DifficultySelect,
    NicknameInput,
    Ready,
    Playing,
    Practice,
    GameOver,
    HighScores,
    ShiftEnd,
    Settings,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuOption {
    pub text: &'static str,
    pub key: &'static str,
    pub action: &'static str,
    pub note: &'static str,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TransmissionEntry {
    pub word: String,
    pub sent: bool,
    pub seconds: f64,
    pub errors: i64,
    pub bonus: i64,
    pub wpm: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct TelegramResult {
    pub year: String,
    pub source: String,
    pub text: String,
    pub sent: usize,
    pub total: usize,
    pub errors: i64,
    pub delivered: bool,
    pub new: bool,
}

pub struct GameState {
    pub current_state: State,
    pub nickname: String,
    pub difficulty: String,
    pub mode: String,
    pub previous_best: i64,
    pub returning: bool,
    pub shift_end_time: f64,
    pub qsl_shown_time: f64,
    pub telegrams: Vec<TelegramResult>,
    pub telegram_banner_time: f64,
    pub message_sent: usize,
    pub message_errors: i64,
    pub speed_samples: Vec<f64>,
    pub speed_wpm: f64,
    pub speed_change_time: f64,
    pub speed_change_faster: bool,
    pub level_change_time: f64,
    pub level_up: bool,
    pub current_word: String,
    pub words_completed: i64,
    pub score: i64,
    pub time_remaining: f64,
    pub game_start_time: f64,
    pub letter_colors: Vec<String>,
    pub current_letter_index: usize,
    pub letter_errors: Vec<(usize, i64)>,
    pub total_errors: i64,
    pub word_start_time: f64,
    pub word_time_limit: f64,
    pub streak_count: u32,
    pub transmission_log: Vec<TransmissionEntry>,
    pub current_word_has_error: bool,
    pub practice_letter: String,
    pub practice_letter_color: String,
    pub practice_completed: i64,
    pub practice_errors: i64,
    pub practice_next_letter_time: f64,
    pub practice_level: usize,
    pub practice_recent: Vec<bool>,
    pub practice_new_letter_time: f64,
    pub practice_mode: String,
    pub practice_queue: Vec<String>,
    pub practice_revealed: bool,
    pub practice_misses: i64,
    pub error_time: f64,
    pub bonus_time_received: f64,
    pub bonus_amount: i64,
    pub bonus_total: f64,
    pub connection_phase: usize,
    pub key_check_text: String,
    pub key_check_ok: bool,
    pub menu_options: Vec<MenuOption>,
    pub difficulty_options: Vec<MenuOption>,
    pub selected_menu_index: usize,
    pub selected_difficulty_index: usize,
    pub settings_index: usize,
    pub nickname_input: String,
    pub cursor_visible: bool,
    pub cursor_timer: f64,
    pub high_score_difficulty: String,
}

impl GameState {
    pub fn new() -> Self {
        let mut state = Self {
            current_state: State::MainMenu,
            nickname: String::new(),
            difficulty: "easy".to_string(),
            mode: "words".to_string(),
            previous_best: -1,
            returning: false,
            shift_end_time: -1.0,
            qsl_shown_time: -1.0,
            telegrams: Vec::new(),
            telegram_banner_time: -1.0,
            message_sent: 0,
            message_errors: 0,
            speed_samples: Vec::new(),
            speed_wpm: 0.0,
            speed_change_time: -1.0,
            speed_change_faster: true,
            level_change_time: -1.0,
            level_up: true,
            current_word: String::new(),
            words_completed: 0,
            score: 0,
            time_remaining: 90.0,
            game_start_time: -1.0,
            letter_colors: Vec::new(),
            current_letter_index: 0,
            letter_errors: Vec::new(),
            total_errors: 0,
            word_start_time: -1.0,
            word_time_limit: config::WORD_TIME_LIMIT,
            streak_count: 0,
            transmission_log: Vec::new(),
            current_word_has_error: false,
            practice_letter: String::new(),
            practice_letter_color: "white".to_string(),
            practice_completed: 0,
            practice_errors: 0,
            practice_next_letter_time: -1.0,
            practice_level: 2,
            practice_recent: Vec::new(),
            practice_new_letter_time: -1.0,
            practice_mode: "koch".to_string(),
            practice_queue: Vec::new(),
            practice_revealed: true,
            practice_misses: 0,
            error_time: -1.0,
            bonus_time_received: -1.0,
            bonus_amount: 0,
            bonus_total: 0.0,
            connection_phase: 0,
            key_check_text: String::new(),
            key_check_ok: true,
            menu_options: Vec::new(),
            difficulty_options: Vec::new(),
            selected_menu_index: 0,
            selected_difficulty_index: 0,
            settings_index: 0,
            nickname_input: String::new(),
            cursor_visible: true,
            cursor_timer: 0.0,
            high_score_difficulty: "easy".to_string(),
        };
        state.init_main_menu();
        state.init_difficulty_menu();
        state
    }

    pub fn init_main_menu(&mut self) {
        self.menu_options = vec![
            MenuOption {
                text: "START SHIFT",
                key: "S",
                action: "start",
                note: "WORDS OR HISTORIC TELEGRAMS",
            },
            MenuOption {
                text: "RADIO SCHOOL",
                key: "R",
                action: "practice",
                note: "LEARN THE CODE, LETTER BY LETTER",
            },
            MenuOption {
                text: "STATION LOG",
                key: "L",
                action: "high_scores",
                note: "WHO WORKED THE LINE",
            },
            MenuOption {
                text: "SETTINGS",
                key: "P",
                action: "settings",
                note: "CRT / SOUND / ETHER PREFS",
            },
        ];
        self.selected_menu_index = 0;
    }

    pub fn init_difficulty_menu(&mut self) {
        self.difficulty_options = vec![
            MenuOption {
                text: "NOVICE CLASS (EASY)",
                key: "N",
                action: "easy",
                note: "",
            },
            MenuOption {
                text: "EXTRA CLASS (HARD)",
                key: "X",
                action: "hard",
                note: "",
            },
            MenuOption {
                text: "TELEGRAPHER CLASS",
                key: "T",
                action: "telegram",
                note: "",
            },
        ];
        self.selected_difficulty_index = 0;
    }

    pub fn change_state(&mut self, new_state: State, rhythm: &mut Rhythm, now: f64) {
        let previous = self.current_state;
        self.current_state = new_state;
        match new_state {
            State::MainMenu => {
                rhythm.reset(2.5 * config::DIT);
                self.init_main_menu();
            }
            State::DifficultySelect => self.init_difficulty_menu(),
            State::NicknameInput => self.nickname_input.clear(),
            State::Ready => {
                rhythm.reset(config::LETTER_GAP);
                self.connection_phase = 0;
                self.key_check_text.clear();
                self.key_check_ok = true;
            }
            State::ShiftEnd => self.shift_end_time = now,
            State::GameOver => self.qsl_shown_time = now,
            State::Playing => self.game_start_time = now,
            State::Practice => {
                rhythm.reset(config::LETTER_GAP);
                self.practice_completed = 0;
                self.practice_errors = 0;
            }
            _ => {}
        }
        let _ = previous;
    }

    pub fn move_menu_selection(&mut self, direction: isize) {
        if self.current_state == State::MainMenu {
            self.selected_menu_index =
                wrap_index(self.selected_menu_index, direction, self.menu_options.len());
        } else if self.current_state == State::DifficultySelect {
            self.selected_difficulty_index = wrap_index(
                self.selected_difficulty_index,
                direction,
                self.difficulty_options.len(),
            );
        }
    }

    /// Settings rows (see settings::ROW_LABELS): dot/dash paddle nav and
    /// arrow keys both land here.
    pub fn move_settings_selection(&mut self, direction: isize) {
        self.settings_index =
            wrap_index(self.settings_index, direction, crate::settings::ROW_COUNT);
    }

    pub fn selected_menu_action(&self) -> &'static str {
        if self.current_state == State::MainMenu {
            self.menu_options
                .get(self.selected_menu_index)
                .map_or("", |option| option.action)
        } else if self.current_state == State::DifficultySelect {
            self.difficulty_options
                .get(self.selected_difficulty_index)
                .map_or("", |option| option.action)
        } else {
            ""
        }
    }

    pub fn switch_high_score_difficulty(&mut self) {
        let order = ["easy", "hard", "telegram"];
        let index = order
            .iter()
            .position(|item| *item == self.high_score_difficulty)
            .unwrap_or(0);
        self.high_score_difficulty = order[(index + 1) % order.len()].to_string();
    }

    pub fn class_name(&self, difficulty: &str) -> &'static str {
        config::class_name(difficulty)
    }

    pub fn update_cursor(&mut self, now: f64) {
        if now - self.cursor_timer > 0.5 {
            self.cursor_visible = !self.cursor_visible;
            self.cursor_timer = now;
        }
    }

    pub fn add_nickname_char(&mut self, ch: char) {
        if self.nickname_input.len() < 15 {
            self.nickname_input.push(ch.to_ascii_uppercase());
        }
    }

    pub fn remove_nickname_char(&mut self) {
        self.nickname_input.pop();
    }

    pub fn confirm_nickname(&mut self, scores: &HighScores) -> bool {
        let trimmed = self.nickname_input.trim().to_uppercase();
        if trimmed.is_empty() {
            return false;
        }
        self.nickname = trimmed;
        self.previous_best = scores.previous_best(&self.nickname, &self.difficulty);
        self.returning = scores.has_played(&self.nickname);
        true
    }

    pub fn start_word_timer(&mut self, now: f64) {
        self.word_start_time = now;
        if !self.current_word.is_empty() {
            let settings = config::difficulty_settings(&self.difficulty);
            let letters: i64 = self
                .current_word
                .chars()
                .map(|ch| {
                    if morse::encode_char(ch).is_some_and(|code| code.len() >= 5) {
                        2
                    } else {
                        1
                    }
                })
                .sum();
            self.word_time_limit =
                settings.word_time_limit + letters as f64 * settings.time_per_letter;
        } else {
            self.word_time_limit = config::WORD_TIME_LIMIT;
        }
    }

    pub fn is_word_time_expired(&self, now: f64) -> bool {
        self.word_start_time >= 0.0 && now - self.word_start_time > self.word_time_limit
    }

    pub fn word_time_remaining(&self, now: f64) -> f64 {
        if self.word_start_time < 0.0 {
            self.word_time_limit
        } else {
            (self.word_time_limit - (now - self.word_start_time)).max(0.0)
        }
    }

    pub fn add_error(&mut self) {
        self.total_errors += 1;
        self.current_word_has_error = true;
    }

    pub fn reset_streak(&mut self) {
        self.streak_count = 0;
    }

    pub fn increment_streak(&mut self) {
        if !self.current_word_has_error {
            self.streak_count += 1;
        } else {
            self.streak_count = 0;
        }
        self.current_word_has_error = false;
    }

    pub fn log_word(&mut self, sent: bool, bonus: i64, wpm: f64, now: f64) {
        let errors = self.letter_errors.iter().map(|(_, count)| *count).sum();
        self.transmission_log.push(TransmissionEntry {
            word: self.current_word.clone(),
            sent,
            seconds: self.word_time_limit - self.word_time_remaining(now),
            errors,
            bonus,
            wpm,
        });
    }

    pub fn best_word(&self) -> Option<&TransmissionEntry> {
        self.transmission_log
            .iter()
            .filter(|entry| entry.sent && entry.errors == 0)
            .max_by(|a, b| a.wpm.total_cmp(&b.wpm))
    }

    pub fn start_new_word(&mut self) {
        self.current_word_has_error = false;
        self.letter_errors.clear();
    }

    pub fn set_difficulty(&mut self, difficulty: &str) {
        self.difficulty = difficulty.to_string();
        self.time_remaining = config::difficulty_settings(difficulty).game_duration;
    }

    pub fn settings(&self) -> config::DifficultySettings {
        config::difficulty_settings(&self.difficulty)
    }

    pub fn add_speed_sample(&mut self, wpm: f64) {
        self.speed_samples.push(wpm);
        self.speed_wpm = if self.speed_wpm <= 0.0 {
            wpm
        } else {
            self.speed_wpm + (wpm - self.speed_wpm) * 0.5
        };
    }

    pub fn average_speed(&self) -> f64 {
        if self.speed_samples.is_empty() {
            0.0
        } else {
            self.speed_samples.iter().sum::<f64>() / self.speed_samples.len() as f64
        }
    }

    pub fn best_speed(&self) -> f64 {
        self.speed_samples
            .iter()
            .copied()
            .reduce(f64::max)
            .unwrap_or(0.0)
    }

    pub fn telegrams_delivered(&self) -> i64 {
        self.telegrams
            .iter()
            .filter(|telegram| telegram.delivered)
            .count() as i64
    }

    pub fn session(&self) -> ScoreEntry {
        ScoreEntry {
            difficulty: self.difficulty.clone(),
            words_completed: self.words_completed,
            telegrams: self.telegrams_delivered(),
            errors: self.total_errors,
            ..Default::default()
        }
    }

    pub fn accuracy(&self) -> f64 {
        let attempts = self.words_completed + self.total_errors;
        if attempts == 0 {
            0.0
        } else {
            ((self.words_completed as f64 / attempts as f64) * 1000.0).round() / 10.0
        }
    }

    pub fn reset_session(&mut self) {
        self.current_word.clear();
        self.words_completed = 0;
        self.score = 0;
        self.game_start_time = -1.0;
        self.letter_colors.clear();
        self.current_letter_index = 0;
        self.letter_errors.clear();
        self.total_errors = 0;
        self.word_start_time = -1.0;
        self.streak_count = 0;
        self.current_word_has_error = false;
        self.error_time = -1.0;
        self.bonus_time_received = -1.0;
        self.bonus_amount = 0;
        self.bonus_total = 0.0;
        self.transmission_log.clear();
        self.telegrams.clear();
        self.telegram_banner_time = -1.0;
        self.message_sent = 0;
        self.message_errors = 0;
        self.speed_samples.clear();
        self.speed_wpm = 0.0;
        self.speed_change_time = -1.0;
        self.level_change_time = -1.0;
    }
}

impl Default for GameState {
    fn default() -> Self {
        Self::new()
    }
}

fn wrap_index(index: usize, direction: isize, len: usize) -> usize {
    if len == 0 {
        return 0;
    }
    (index as isize + direction).rem_euclid(len as isize) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nickname_trims_uppercases_and_checks_history() {
        let mut state = GameState::new();
        let scores = HighScores::in_memory();
        state.nickname_input = " moonug ".to_string();
        assert!(state.confirm_nickname(&scores));
        assert_eq!(state.nickname, "MOONUG");
        assert_eq!(state.previous_best, -1);
        assert!(!state.returning);
    }

    #[test]
    fn digits_count_double_for_word_timer() {
        let mut state = GameState::new();
        state.current_word = "A0".to_string();
        state.start_word_timer(10.0);
        assert_eq!(state.word_time_limit, 10.0 + 3.0 * 1.5);
    }

    #[test]
    fn menu_selection_wraps() {
        let mut state = GameState::new();
        // Four entries (START/SCHOOL/LOG/SETTINGS): wrap lands on the last.
        state.move_menu_selection(-1);
        assert_eq!(state.selected_menu_index, 3);
        assert_eq!(state.selected_menu_action(), "settings");
        state.move_menu_selection(1);
        assert_eq!(state.selected_menu_index, 0);
    }
}
