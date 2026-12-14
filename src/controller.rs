use crate::config;
use crate::morse;
use crate::rhythm::Rhythm;
use crate::rng::Rng;
use crate::scores::{HighScores, ScoreEntry};
use crate::state::{GameState, State, TelegramResult};
use crate::words::WordGenerator;

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Needle(f64),
    LetterDecoded { letter: String, correct: bool },
    KeyCommand(String),
    TapeIn,
    TapeTear,
    Bell,
    QslOut,
    PlayCw { text: String, wpm: f64, delay: f64 },
    SetEther(bool),
    SpeedChanged { faster: bool },
}

pub struct GameController {
    pub current_sequence: String,
    pub key_check_dot: f64,
    pub last_element_time: f64,
    pub word_first_press: f64,
    pub word_last_release: f64,
    pub novice_clean_run: u32,
    rng: Rng,
    ether_before_ear: bool,
    ear_muted: bool,
}

impl GameController {
    pub const NOVICE_UP_AFTER: u32 = 4;
    pub const NOVICE_DOWN_ERRORS: i64 = 2;
    pub const NOVICE_MAX_LEVEL: usize = 2;
    pub const TELEGRAM_MAX_ERRORS: i64 = 2;
    pub const KOCH_ORDER: &str = "KMRSUAPTLOWINJEF0YVG5Q9ZH38B427C1D6X";
    pub const KOCH_START: usize = 2;
    pub const KOCH_WINDOW: usize = 8;
    pub const KOCH_PASS: f64 = 0.9;
    pub const FREE_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    pub const FREE_QUEUE: usize = 4;
    pub const PRACTICE_MODES: [&'static str; 3] = ["koch", "free", "ear"];
    pub const EAR_MISSES_TO_SHOW: i64 = 2;
    pub const PRACTICE_WPM: f64 = 15.0;

    pub fn new(seed: u64) -> Self {
        Self {
            current_sequence: String::new(),
            key_check_dot: 0.0,
            last_element_time: -1.0,
            word_first_press: -1.0,
            word_last_release: -1.0,
            novice_clean_run: 0,
            rng: Rng::new(seed),
            ether_before_ear: true,
            ear_muted: false,
        }
    }

    /// Entropy-seeded controller for interactive runs; fixed-seed
    /// construction stays for screenshot/golden determinism.
    pub fn new_entropy() -> Self {
        let mut controller = Self::new(0);
        controller.rng = Rng::from_entropy();
        controller
    }

    pub fn start_new_game(&mut self, state: &mut GameState, rhythm: &mut Rhythm, now: f64) {
        self.key_check_dot = 0.0;
        state.change_state(State::Ready, rhythm, now);
    }

    pub fn on_ready_key_release(
        &mut self,
        state: &mut GameState,
        rhythm: &mut Rhythm,
        duration: f64,
    ) -> Vec<Effect> {
        let mut effects = vec![Effect::Needle(0.0)];
        if state.current_state != State::Ready || state.connection_phase >= 2 {
            return effects;
        }
        let want_dot = state.connection_phase == 0;
        let dot = rhythm.is_dot(duration)
            && !(!want_dot && self.key_check_dot > 0.0 && duration >= 1.8 * self.key_check_dot);
        effects.push(Effect::LetterDecoded {
            letter: if dot { "DOT" } else { "DASH" }.to_string(),
            correct: dot == want_dot,
        });
        if dot == want_dot {
            if dot {
                self.key_check_dot = duration;
            }
            rhythm.seed(duration, dot);
            state.connection_phase += 1;
            state.key_check_ok = true;
            state.key_check_text = format!(
                "OK - THAT WAS A {} ({duration:.2}s)",
                if dot { "DOT" } else { "DASH" }
            );
        } else {
            state.key_check_ok = false;
            state.key_check_text = if want_dot {
                format!("THAT WAS A DASH ({duration:.2}s) - TAP SHORTER")
            } else {
                format!("THAT WAS A DOT ({duration:.2}s) - HOLD LONGER")
            };
        }
        effects
    }

    pub fn start_game_from_ready(
        &mut self,
        state: &mut GameState,
        words: &mut WordGenerator,
        scores: &HighScores,
        rhythm: &mut Rhythm,
        now: f64,
    ) -> Vec<Effect> {
        words.set_difficulty(&state.difficulty);
        words.reset();
        if state.mode == "telegram" {
            words.start_telegrams(scores, &state.nickname, &mut self.rng);
        }
        state.reset_session();
        self.novice_clean_run = 0;
        state.current_word = self.next_word(state, words, scores);
        state.letter_colors = vec!["white".to_string(); state.current_word.len()];
        state.time_remaining = state.settings().game_duration;
        self.current_sequence.clear();
        self.word_first_press = -1.0;
        self.last_element_time = -1.0;
        state.start_word_timer(now);
        state.change_state(State::Playing, rhythm, now);
        vec![Effect::TapeIn]
    }

    pub fn on_key_press(
        &mut self,
        state: &mut GameState,
        rhythm: &mut Rhythm,
        now: f64,
    ) -> Vec<Effect> {
        match state.current_state {
            State::Playing => {
                rhythm.on_press(now, !self.current_sequence.is_empty());
                self.last_element_time = -1.0;
                if self.word_first_press < 0.0 {
                    self.word_first_press = now;
                }
                state.cursor_visible = true;
                state.cursor_timer = now;
                vec![Effect::Needle(config::NEEDLE_DEFLECTION)]
            }
            State::Ready => vec![Effect::Needle(config::NEEDLE_DEFLECTION)],
            _ => Vec::new(),
        }
    }

    pub fn on_key_release(
        &mut self,
        state: &mut GameState,
        rhythm: &mut Rhythm,
        duration: f64,
        now: f64,
    ) -> Vec<Effect> {
        let mut effects = vec![Effect::Needle(0.0)];
        if state.current_state != State::Playing || duration < config::DEBOUNCE_TIME {
            return effects;
        }
        let dot = rhythm.on_release(now, duration);
        if self.current_sequence.len() < 16 {
            self.current_sequence.push(if dot { '.' } else { '-' });
        }
        self.last_element_time = now;
        self.word_last_release = now;
        state.cursor_visible = true;
        state.cursor_timer = now;
        self.push_speed_effect(rhythm, &mut effects);
        effects
    }

    pub fn check_morse_input(
        &mut self,
        state: &mut GameState,
        words: &mut WordGenerator,
        scores: &mut HighScores,
        rhythm: &mut Rhythm,
        now: f64,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        if self.current_sequence.is_empty() || state.current_state != State::Playing {
            return effects;
        }
        if self.consume_key_command(state, false, &mut effects) {
            return effects;
        }
        let index = state.current_letter_index;
        if index >= state.current_word.len() {
            return effects;
        }
        self.current_sequence = rhythm.settle(&self.current_sequence, "");
        let decoded = morse::decode(&self.current_sequence);
        let target = state.current_word[index..index + 1].to_string();
        if decoded.is_empty() {
            rhythm.on_misread(
                now,
                &self.current_sequence,
                morse::encode_char(target.chars().next().unwrap()).unwrap_or(""),
            );
            effects.push(Effect::LetterDecoded {
                letter: "?".to_string(),
                correct: false,
            });
            self.current_sequence.clear();
            self.push_speed_effect(rhythm, &mut effects);
            return effects;
        }
        let correct = decoded == target;
        effects.push(Effect::LetterDecoded {
            letter: decoded.clone(),
            correct,
        });
        if correct {
            state.letter_colors[index] = "green".to_string();
            state.current_letter_index += 1;
            if state.current_letter_index >= state.current_word.len() {
                self.word_completed(state, words, scores, rhythm, now, &mut effects);
            }
        } else {
            let errors = self.letter_errors(state, index) + 1;
            self.set_letter_error(state, index, errors);
            state.add_error();
            state.letter_colors[index] = "red".to_string();
            state.error_time = now;
            rhythm.on_misread(
                now,
                &self.current_sequence,
                morse::encode_char(target.chars().next().unwrap()).unwrap_or(""),
            );
        }
        self.current_sequence.clear();
        self.push_speed_effect(rhythm, &mut effects);
        effects
    }

    pub fn clear_current_input(&mut self, state: &mut GameState) {
        if state.current_state != State::Playing {
            return;
        }
        self.current_sequence.clear();
        let index = state.current_letter_index;
        if index < state.letter_colors.len() && state.letter_colors[index] == "red" {
            state.letter_colors[index] = "white".to_string();
            state.letter_errors.retain(|(i, _)| *i != index);
        }
    }

    pub fn check_timeouts(
        &mut self,
        delta: f64,
        now: f64,
        state: &mut GameState,
        words: &mut WordGenerator,
        scores: &mut HighScores,
        rhythm: &mut Rhythm,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        if !matches!(
            state.current_state,
            State::Playing | State::Practice | State::Ready | State::MainMenu
        ) {
            effects.push(Effect::Needle(0.0));
        }
        if state.current_state == State::ShiftEnd {
            if now - state.shift_end_time >= config::SHIFT_END_SECONDS {
                self.show_qsl(state, rhythm, now, &mut effects);
            }
            return effects;
        }
        if state.current_state == State::Practice {
            effects.extend(self.check_practice_timeouts(state, rhythm, now));
            return effects;
        }
        if state.current_state != State::Playing {
            return effects;
        }
        if !self.current_sequence.is_empty()
            && self.last_element_time >= 0.0
            && now - self.last_element_time >= rhythm.letter_gap()
        {
            effects.extend(self.check_morse_input(state, words, scores, rhythm, now));
            if state.current_state != State::Playing {
                return effects;
            }
            self.last_element_time = now;
        }
        if state.is_word_time_expired(now) {
            self.word_time_expired(state, words, scores, rhythm, now, &mut effects);
        }
        if state.game_start_time >= 0.0 {
            state.time_remaining = (state.time_remaining - delta).max(0.0);
            if state.time_remaining <= 0.0 {
                self.end_game(state, scores, rhythm, now, &mut effects);
            }
        }
        effects
    }

    fn novice_word_done(
        &mut self,
        state: &mut GameState,
        words: &mut WordGenerator,
        sent: bool,
        errors: i64,
        now: f64,
    ) {
        if state.difficulty != "easy" || state.mode != "words" {
            return;
        }
        if sent && errors == 0 {
            self.novice_clean_run += 1;
            if self.novice_clean_run >= Self::NOVICE_UP_AFTER
                && words.novice_level < Self::NOVICE_MAX_LEVEL
            {
                words.novice_level += 1;
                self.novice_clean_run = 0;
                state.level_change_time = now;
                state.level_up = true;
            }
        } else {
            self.novice_clean_run = 0;
            if (!sent || errors >= Self::NOVICE_DOWN_ERRORS) && words.novice_level > 0 {
                words.novice_level -= 1;
                state.level_change_time = now;
                state.level_up = false;
            }
        }
    }

    fn word_completed(
        &mut self,
        state: &mut GameState,
        words: &mut WordGenerator,
        scores: &mut HighScores,
        _rhythm: &mut Rhythm,
        now: f64,
        effects: &mut Vec<Effect>,
    ) {
        let word_errors: i64 = state.letter_errors.iter().map(|(_, count)| *count).sum();
        self.novice_word_done(state, words, true, word_errors, now);
        let speed = Rhythm::wpm(
            &state.current_word,
            self.word_last_release - self.word_first_press,
        );
        if speed > 0.0 {
            state.add_speed_sample(speed);
        }
        state.words_completed += 1;
        state.increment_streak();
        let settings = state.settings();
        let bonus_amount = settings
            .streak_bonus_amount
            .min(settings.max_bonus_total - state.bonus_total);
        let mut bonus_given = 0;
        if bonus_amount > 0.0
            && state.streak_count > 0
            && state
                .streak_count
                .is_multiple_of(settings.streak_bonus_every_words)
        {
            state.bonus_total += bonus_amount;
            state.time_remaining += bonus_amount;
            state.bonus_time_received = now;
            state.bonus_amount = bonus_amount as i64;
            bonus_given = bonus_amount as i64;
        }
        state.log_word(true, bonus_given, speed, now);
        state.message_sent += 1;
        state.message_errors += word_errors;
        self.next_word_state(state, words, scores, now, effects);
    }

    fn word_time_expired(
        &mut self,
        state: &mut GameState,
        words: &mut WordGenerator,
        scores: &mut HighScores,
        rhythm: &mut Rhythm,
        now: f64,
        effects: &mut Vec<Effect>,
    ) {
        self.novice_word_done(state, words, false, 0, now);
        state.log_word(false, 0, 0.0, now);
        state.reset_streak();
        self.next_word_state(state, words, scores, now, effects);
        let _ = rhythm;
    }

    fn next_word(
        &mut self,
        state: &GameState,
        words: &mut WordGenerator,
        scores: &HighScores,
    ) -> String {
        if state.mode == "telegram" {
            words.next_telegram_word(scores, &state.nickname, &mut self.rng)
        } else {
            words.get_random_word(&mut self.rng)
        }
    }

    fn next_word_state(
        &mut self,
        state: &mut GameState,
        words: &mut WordGenerator,
        scores: &mut HighScores,
        now: f64,
        effects: &mut Vec<Effect>,
    ) {
        if state.mode == "telegram" && words.telegram_finished() {
            if let Some(telegram) = words.telegram.clone() {
                let whole = state.message_sent == words.telegram_words.len();
                let delivered = whole && state.message_errors <= Self::TELEGRAM_MAX_ERRORS;
                let new = delivered && scores.add_to_archive(&state.nickname, &telegram.id());
                state.telegrams.push(TelegramResult {
                    year: telegram.year.clone(),
                    source: telegram.source.clone(),
                    text: telegram.text.clone(),
                    sent: state.message_sent,
                    total: words.telegram_words.len(),
                    errors: state.message_errors,
                    delivered,
                    new,
                });
                if delivered {
                    effects.push(Effect::Bell);
                }
                state.telegram_banner_time = now;
                state.message_sent = 0;
                state.message_errors = 0;
            }
        }
        state.current_word = self.next_word(state, words, scores);
        state.letter_colors = vec!["white".to_string(); state.current_word.len()];
        state.current_letter_index = 0;
        state.letter_errors.clear();
        self.current_sequence.clear();
        self.word_first_press = -1.0;
        state.start_new_word();
        state.start_word_timer(now);
    }

    pub fn end_game(
        &mut self,
        state: &mut GameState,
        scores: &mut HighScores,
        rhythm: &mut Rhythm,
        now: f64,
        effects: &mut Vec<Effect>,
    ) {
        state.score = state.words_completed;
        let settings = state.settings();
        let time_taken = settings.game_duration - state.time_remaining;
        self.save_finished_score(state, scores, time_taken);
        self.current_sequence.clear();
        state.error_time = now;
        effects.push(Effect::TapeTear);
        effects.push(Effect::PlayCw {
            text: "QRT SK".to_string(),
            wpm: 22.0,
            delay: 0.0,
        });
        state.change_state(State::ShiftEnd, rhythm, now);
    }

    pub fn save_finished_score(&self, state: &GameState, scores: &mut HighScores, time_taken: f64) {
        if state.words_completed == 0 {
            return;
        }
        scores.add_score(ScoreEntry {
            nickname: state.nickname.clone(),
            score: state.score,
            words_completed: state.words_completed,
            time_taken,
            errors: state.total_errors,
            difficulty: state.difficulty.clone(),
            wpm: state.average_speed(),
            telegrams: state.telegrams_delivered(),
            ..Default::default()
        });
    }

    pub fn show_qsl(
        &mut self,
        state: &mut GameState,
        rhythm: &mut Rhythm,
        now: f64,
        effects: &mut Vec<Effect>,
    ) {
        if state.current_state == State::ShiftEnd {
            state.change_state(State::GameOver, rhythm, now);
            effects.push(Effect::QslOut);
        }
    }

    pub fn start_practice_mode(
        &mut self,
        state: &mut GameState,
        rhythm: &mut Rhythm,
        now: f64,
    ) -> Vec<Effect> {
        state.practice_completed = 0;
        state.practice_errors = 0;
        state.practice_level = Self::KOCH_START;
        state.practice_recent.clear();
        rhythm.reset(config::LETTER_GAP);
        state.practice_new_letter_time = -1.0;
        state.practice_queue.clear();
        self.current_sequence.clear();
        self.last_element_time = -1.0;
        let mut effects = self.ear_mute(state.practice_mode == "ear");
        effects.extend(self.generate_practice_letter(state, true));
        state.change_state(State::Practice, rhythm, now);
        effects.push(Effect::TapeIn);
        effects
    }

    pub fn replay_practice_sound(&self, state: &GameState, delay: f64, effects: &mut Vec<Effect>) {
        if state.practice_mode == "ear" && !state.practice_letter.is_empty() {
            effects.push(Effect::PlayCw {
                text: state.practice_letter.clone(),
                wpm: Self::PRACTICE_WPM,
                delay,
            });
        }
    }

    fn generate_practice_letter(&mut self, state: &mut GameState, after_tape: bool) -> Vec<Effect> {
        let mut effects = Vec::new();
        if state.practice_mode == "ear" {
            state.practice_letter = self.random_free_char(&state.practice_letter);
            state.practice_letter_color = "white".to_string();
            state.practice_revealed = false;
            state.practice_misses = 0;
            self.replay_practice_sound(state, if after_tape { 0.9 } else { 0.3 }, &mut effects);
            return effects;
        }
        if state.practice_mode == "free" {
            while state.practice_queue.len() < Self::FREE_QUEUE + 1 {
                let previous = state
                    .practice_queue
                    .last()
                    .map(String::as_str)
                    .unwrap_or(&state.practice_letter);
                let next = self.random_free_char(previous);
                state.practice_queue.push(next);
            }
            state.practice_letter = state.practice_queue.remove(0);
            let previous = state
                .practice_queue
                .last()
                .map(String::as_str)
                .unwrap_or(&state.practice_letter);
            let next = self.random_free_char(previous);
            state.practice_queue.push(next);
            state.practice_letter_color = "white".to_string();
            return effects;
        }
        let level = state.practice_level.min(Self::KOCH_ORDER.len());
        let learned = &Self::KOCH_ORDER[..level];
        let mut letter = state.practice_letter.clone();
        while letter == state.practice_letter {
            let chars: Vec<char> = learned.chars().collect();
            if chars.is_empty() {
                break;
            }
            letter = if self.rng.chance(0.5) {
                chars[chars.len() - 1].to_string()
            } else {
                chars[self.rng.index(chars.len())].to_string()
            };
            if chars.len() < 2 {
                break;
            }
        }
        state.practice_letter = letter.clone();
        state.practice_letter_color = "white".to_string();
        effects.push(Effect::PlayCw {
            text: letter,
            wpm: Self::PRACTICE_WPM,
            delay: if after_tape { 0.9 } else { 0.0 },
        });
        effects
    }

    /// The app owns the ether toggle (AS prosign); keep the pre-ear saved
    /// state in sync so leaving ear restores what the user actually had.
    pub fn sync_ether(&mut self, on: bool) {
        self.ether_before_ear = on;
    }

    fn ear_mute(&mut self, on: bool) -> Vec<Effect> {
        if on && !self.ear_muted {
            self.ear_muted = true;
            vec![Effect::SetEther(false)]
        } else if !on && self.ear_muted {
            self.ear_muted = false;
            vec![Effect::SetEther(self.ether_before_ear)]
        } else {
            Vec::new()
        }
    }

    pub fn leave_practice(&mut self) -> Vec<Effect> {
        self.ear_mute(false)
    }

    pub fn toggle_practice_mode(&mut self, state: &mut GameState) -> Vec<Effect> {
        let index = Self::PRACTICE_MODES
            .iter()
            .position(|mode| *mode == state.practice_mode)
            .unwrap_or(0);
        state.practice_mode =
            Self::PRACTICE_MODES[(index + 1) % Self::PRACTICE_MODES.len()].to_string();
        let mut effects = self.ear_mute(state.practice_mode == "ear");
        self.current_sequence.clear();
        state.practice_completed = 0;
        state.practice_errors = 0;
        state.practice_queue.clear();
        state.practice_next_letter_time = -1.0;
        state.practice_new_letter_time = -1.0;
        effects.extend(self.generate_practice_letter(state, false));
        effects
    }

    /// Port of the practice arm of Main._on_keyed_game_command: dispatch a
    /// decoded prosign command. None for anything else (the app owns ether
    /// and unknown commands).
    pub fn dispatch_practice_command(
        &mut self,
        state: &mut GameState,
        rhythm: &mut Rhythm,
        command: &str,
        now: f64,
    ) -> Option<Vec<Effect>> {
        if state.current_state != State::Practice {
            return None;
        }
        let mut effects = Vec::new();
        match command {
            "back" => {
                effects.extend(self.leave_practice());
                state.change_state(State::MainMenu, rhythm, now);
            }
            "clear" => self.clear_practice_input(state),
            "next" => effects.extend(self.toggle_practice_mode(state)),
            "replay" => self.replay_practice_sound(state, 0.0, &mut effects),
            _ => return None,
        }
        Some(effects)
    }

    fn random_free_char(&mut self, not_this: &str) -> String {
        let chars: Vec<char> = Self::FREE_CHARS.chars().collect();
        let mut ch = not_this.to_string();
        while ch == not_this {
            ch = chars[self.rng.index(chars.len())].to_string();
        }
        ch
    }

    fn practice_result(
        &mut self,
        state: &mut GameState,
        correct: bool,
        now: f64,
        effects: &mut Vec<Effect>,
    ) {
        if state.practice_mode == "ear" {
            if correct {
                state.practice_revealed = true;
            } else {
                state.practice_misses += 1;
                if state.practice_misses >= Self::EAR_MISSES_TO_SHOW {
                    state.practice_revealed = true;
                }
                self.replay_practice_sound(state, 0.5, effects);
            }
            return;
        }
        if state.practice_mode == "free" {
            return;
        }
        state.practice_recent.push(correct);
        if state.practice_recent.len() > Self::KOCH_WINDOW {
            state.practice_recent.remove(0);
        }
        let right = state.practice_recent.iter().filter(|value| **value).count();
        if state.practice_recent.len() >= Self::KOCH_WINDOW
            && right as f64 >= Self::KOCH_WINDOW as f64 * Self::KOCH_PASS
            && state.practice_level < Self::KOCH_ORDER.len()
        {
            state.practice_level += 1;
            state.practice_recent.clear();
            state.practice_new_letter_time = now;
        }
    }

    pub fn on_practice_key_press(
        &mut self,
        state: &mut GameState,
        rhythm: &mut Rhythm,
        now: f64,
    ) -> Vec<Effect> {
        if state.current_state != State::Practice {
            return Vec::new();
        }
        rhythm.on_press(now, !self.current_sequence.is_empty());
        self.last_element_time = -1.0;
        state.cursor_visible = true;
        state.cursor_timer = now;
        vec![Effect::Needle(config::NEEDLE_DEFLECTION)]
    }

    pub fn on_practice_key_release(
        &mut self,
        state: &mut GameState,
        rhythm: &mut Rhythm,
        duration: f64,
        now: f64,
    ) -> Vec<Effect> {
        let mut effects = vec![Effect::Needle(0.0)];
        if state.current_state != State::Practice || duration < config::DEBOUNCE_TIME {
            return effects;
        }
        let dot = rhythm.on_release(now, duration);
        if self.current_sequence.len() < 16 {
            self.current_sequence.push(if dot { '.' } else { '-' });
        }
        self.last_element_time = now;
        state.cursor_visible = true;
        state.cursor_timer = now;
        self.push_speed_effect(rhythm, &mut effects);
        effects
    }

    pub fn check_practice_morse_input(
        &mut self,
        state: &mut GameState,
        rhythm: &mut Rhythm,
        now: f64,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        if self.current_sequence.is_empty() || state.current_state != State::Practice {
            return effects;
        }
        if self.consume_key_command(state, true, &mut effects) {
            return effects;
        }
        let target_code =
            morse::encode_char(state.practice_letter.chars().next().unwrap_or(' ')).unwrap_or("");
        self.current_sequence = rhythm.settle(&self.current_sequence, target_code);
        let decoded = morse::decode(&self.current_sequence);
        if decoded.is_empty() {
            rhythm.on_misread(now, &self.current_sequence, target_code);
            effects.push(Effect::LetterDecoded {
                letter: "?".to_string(),
                correct: false,
            });
            self.current_sequence.clear();
            if state.practice_mode == "ear" {
                state.practice_errors += 1;
                self.practice_result(state, false, now, &mut effects);
            }
            self.push_speed_effect(rhythm, &mut effects);
            return effects;
        }
        let correct = decoded == state.practice_letter;
        effects.push(Effect::LetterDecoded {
            letter: decoded,
            correct,
        });
        if correct {
            state.practice_letter_color = "green".to_string();
            state.practice_completed += 1;
            state.practice_next_letter_time = now
                + match state.practice_mode.as_str() {
                    "free" => 0.3,
                    "ear" => 1.2,
                    _ => 0.75,
                };
            self.practice_result(state, true, now, &mut effects);
        } else {
            state.practice_letter_color = "red".to_string();
            state.practice_errors += 1;
            state.error_time = now;
            rhythm.on_misread(now, &self.current_sequence, target_code);
            self.practice_result(state, false, now, &mut effects);
        }
        self.current_sequence.clear();
        self.push_speed_effect(rhythm, &mut effects);
        effects
    }

    fn consume_key_command(
        &mut self,
        _state: &mut GameState,
        practice: bool,
        effects: &mut Vec<Effect>,
    ) -> bool {
        let command = match self.current_sequence.as_str() {
            morse::HH => "clear",
            morse::SK => "back",
            morse::AS => "ether",
            "-...-" if practice => "next",
            ".-.-." if practice => "replay",
            _ => "",
        };
        if command.is_empty() {
            return false;
        }
        self.current_sequence.clear();
        effects.push(Effect::KeyCommand(command.to_string()));
        true
    }

    pub fn clear_practice_input(&mut self, state: &mut GameState) {
        if state.current_state != State::Practice {
            return;
        }
        self.current_sequence.clear();
        if state.practice_letter_color == "red" {
            state.practice_letter_color = "white".to_string();
        }
    }

    pub fn check_practice_timeouts(
        &mut self,
        state: &mut GameState,
        rhythm: &mut Rhythm,
        now: f64,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        if state.current_state != State::Practice {
            return effects;
        }
        if !self.current_sequence.is_empty()
            && self.last_element_time >= 0.0
            && now - self.last_element_time >= rhythm.letter_gap()
        {
            effects.extend(self.check_practice_morse_input(state, rhythm, now));
            if state.current_state != State::Practice {
                return effects;
            }
            self.last_element_time = now;
        }
        if state.practice_next_letter_time >= 0.0 && now >= state.practice_next_letter_time {
            effects.extend(self.generate_practice_letter(state, false));
            state.practice_next_letter_time = -1.0;
        }
        effects
    }

    fn letter_errors(&self, state: &GameState, index: usize) -> i64 {
        state
            .letter_errors
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, count)| *count)
            .unwrap_or(0)
    }

    fn set_letter_error(&self, state: &mut GameState, index: usize, errors: i64) {
        if let Some((_, count)) = state.letter_errors.iter_mut().find(|(i, _)| *i == index) {
            *count = errors;
        } else {
            state.letter_errors.push((index, errors));
        }
    }

    fn push_speed_effect(&self, rhythm: &mut Rhythm, effects: &mut Vec<Effect>) {
        if let Some(faster) = rhythm.take_speed_changed() {
            effects.push(Effect::SpeedChanged { faster });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (GameState, WordGenerator, HighScores, Rhythm, GameController) {
        (
            GameState::new(),
            WordGenerator::new(),
            HighScores::in_memory(),
            Rhythm::new(),
            GameController::new(7),
        )
    }

    #[test]
    fn ready_check_accepts_dot_then_dash() {
        let (mut state, _words, _scores, mut rhythm, mut controller) = setup();
        controller.start_new_game(&mut state, &mut rhythm, 0.0);
        let effects = controller.on_ready_key_release(&mut state, &mut rhythm, 0.12);
        assert_eq!(state.connection_phase, 1);
        assert!(effects.contains(&Effect::LetterDecoded {
            letter: "DOT".to_string(),
            correct: true
        }));
        controller.on_ready_key_release(&mut state, &mut rhythm, 0.42);
        assert_eq!(state.connection_phase, 2);
        assert!(rhythm.calibrated);
    }

    #[test]
    fn completes_word_and_scores_it() {
        let (mut state, mut words, mut scores, mut rhythm, mut controller) = setup();
        state.nickname = "MOONUG".to_string();
        controller.start_new_game(&mut state, &mut rhythm, 0.0);
        controller.start_game_from_ready(&mut state, &mut words, &scores, &mut rhythm, 1.0);
        state.current_word = "E".to_string();
        state.letter_colors = vec!["white".to_string()];
        controller.on_key_press(&mut state, &mut rhythm, 2.0);
        controller.on_key_release(&mut state, &mut rhythm, 0.1, 2.1);
        let effects =
            controller.check_morse_input(&mut state, &mut words, &mut scores, &mut rhythm, 2.2);
        assert!(effects.contains(&Effect::LetterDecoded {
            letter: "E".to_string(),
            correct: true
        }));
        assert_eq!(state.words_completed, 1);
        assert_eq!(state.transmission_log.len(), 1);
        assert!(state.transmission_log[0].sent);
        assert_ne!(state.current_word, "E");
    }

    #[test]
    fn koch_promotes_after_clean_window() {
        let (mut state, _words, _scores, mut rhythm, mut controller) = setup();
        controller.start_practice_mode(&mut state, &mut rhythm, 0.0);
        for _ in 0..8 {
            controller.practice_result(&mut state, true, 1.0, &mut Vec::new());
        }
        assert_eq!(state.practice_level, 3);
        assert!(!state.practice_recent.is_empty() || state.practice_new_letter_time >= 0.0);
    }

    #[test]
    fn practice_command_back_leaves_to_menu() {
        let (mut state, _words, _scores, mut rhythm, mut controller) = setup();
        controller.start_practice_mode(&mut state, &mut rhythm, 0.0);
        assert_eq!(state.current_state, State::Practice);
        controller
            .dispatch_practice_command(&mut state, &mut rhythm, "back", 1.0)
            .expect("back dispatches in practice");
        assert_eq!(state.current_state, State::MainMenu);
    }

    #[test]
    fn practice_command_clear_clears_sequence() {
        let (mut state, _words, _scores, mut rhythm, mut controller) = setup();
        controller.start_practice_mode(&mut state, &mut rhythm, 0.0);
        controller.current_sequence = "-.-".to_string();
        state.practice_letter_color = "red".to_string();
        controller
            .dispatch_practice_command(&mut state, &mut rhythm, "clear", 1.0)
            .expect("clear dispatches in practice");
        assert!(controller.current_sequence.is_empty());
        assert_eq!(state.practice_letter_color, "white");
    }

    #[test]
    fn practice_command_next_cycles_modes() {
        let (mut state, _words, _scores, mut rhythm, mut controller) = setup();
        controller.start_practice_mode(&mut state, &mut rhythm, 0.0);
        assert_eq!(state.practice_mode, "koch");
        for expected in ["free", "ear", "koch"] {
            controller
                .dispatch_practice_command(&mut state, &mut rhythm, "next", 1.0)
                .expect("next dispatches in practice");
            assert_eq!(state.practice_mode, expected);
        }
    }

    #[test]
    fn practice_command_replay_sounds_ear_letter() {
        let (mut state, _words, _scores, mut rhythm, mut controller) = setup();
        controller.start_practice_mode(&mut state, &mut rhythm, 0.0);
        for _ in 0..2 {
            controller.dispatch_practice_command(&mut state, &mut rhythm, "next", 1.0);
        }
        assert_eq!(state.practice_mode, "ear");
        let letter = state.practice_letter.clone();
        assert!(!letter.is_empty());
        let effects = controller
            .dispatch_practice_command(&mut state, &mut rhythm, "replay", 2.0)
            .expect("replay dispatches in practice");
        assert!(effects.iter().any(|effect| matches!(
            effect,
            Effect::PlayCw { text, .. } if text == &letter
        )));
    }

    #[test]
    fn practice_command_ignores_ether_and_unknown() {
        let (mut state, _words, _scores, mut rhythm, mut controller) = setup();
        controller.start_practice_mode(&mut state, &mut rhythm, 0.0);
        for command in ["ether", "bogus"] {
            assert!(controller
                .dispatch_practice_command(&mut state, &mut rhythm, command, 1.0)
                .is_none());
        }
    }

    #[test]
    fn leaving_ear_restores_synced_ether_state() {
        let (mut state, _words, _scores, mut rhythm, mut controller) = setup();
        controller.start_practice_mode(&mut state, &mut rhythm, 0.0);
        controller.dispatch_practice_command(&mut state, &mut rhythm, "next", 1.0); // free
        controller.sync_ether(false); // user keyed AS off before ear
        let effects = controller
            .dispatch_practice_command(&mut state, &mut rhythm, "next", 1.0) // ear
            .expect("next dispatches");
        assert!(effects.contains(&Effect::SetEther(false))); // muted in ear
        let effects = controller
            .dispatch_practice_command(&mut state, &mut rhythm, "back", 2.0)
            .expect("back dispatches");
        // Restores the synced pre-ear state (off), not a hardcoded on.
        assert!(effects.contains(&Effect::SetEther(false)));
    }
}
