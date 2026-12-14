use crate::config;
use crate::morse;

pub struct Rhythm {
    pub dot_avg: f64,
    pub dash_avg: f64,
    pub gap_avg: f64,
    recent_gaps: Vec<f64>,
    seq_gaps: Vec<f64>,
    seq_durations: Vec<f64>,
    pub calibrated: bool,
    announced_gap: f64,
    announce_time: f64,
    last_release: f64,
    speed_changed: Option<bool>,
}

impl Rhythm {
    pub const ALPHA: f64 = 0.25;
    pub const SEED_ALPHA: f64 = 0.85;
    pub const DASH_MIN_DOTS: f64 = 2.5;
    pub const THRESHOLD_RANGE: (f64, f64) = (0.10, 0.45);
    pub const LETTER_GAP_RANGE: (f64, f64) = (0.18, 1.2);
    pub const GAP_PER_LETTER: f64 = 2.2;
    pub const GAP_OVER_LONGEST: f64 = 1.6;
    pub const RECENT_GAPS: usize = 10;
    pub const BACKOFF: f64 = 1.3;
    pub const ANNOUNCE_STEP: f64 = 0.2;
    pub const ANNOUNCE_COOLDOWN: f64 = 6.0;
    pub const CONTRAST: f64 = 2.5;

    pub fn new() -> Self {
        let mut rhythm = Self {
            dot_avg: config::DOT_DURATION,
            dash_avg: config::DASH_DURATION,
            gap_avg: config::LETTER_GAP / Self::GAP_PER_LETTER,
            recent_gaps: Vec::new(),
            seq_gaps: Vec::new(),
            seq_durations: Vec::new(),
            calibrated: false,
            announced_gap: config::LETTER_GAP,
            announce_time: f64::NEG_INFINITY,
            last_release: -1.0,
            speed_changed: None,
        };
        rhythm.reset(config::LETTER_GAP);
        rhythm
    }

    pub fn reset(&mut self, initial_letter_gap: f64) {
        self.dot_avg = config::DOT_DURATION;
        self.dash_avg = config::DASH_DURATION;
        self.gap_avg = initial_letter_gap / Self::GAP_PER_LETTER;
        self.recent_gaps.clear();
        self.seq_gaps.clear();
        self.announced_gap = initial_letter_gap;
        self.announce_time = f64::NEG_INFINITY;
        self.last_release = -1.0;
        self.seq_durations.clear();
        self.calibrated = false;
        self.speed_changed = None;
    }

    pub fn threshold(&self) -> f64 {
        ((self.dot_avg + self.dash_avg) / 2.0)
            .min(Self::DASH_MIN_DOTS * self.dot_avg)
            .clamp(Self::THRESHOLD_RANGE.0, Self::THRESHOLD_RANGE.1)
    }

    pub fn letter_gap(&self) -> f64 {
        let mut gap = self.gap_avg * Self::GAP_PER_LETTER;
        if let Some(max_recent) = self.recent_gaps.iter().copied().reduce(f64::max) {
            gap = gap.max(Self::GAP_OVER_LONGEST * max_recent);
        }
        gap.clamp(Self::LETTER_GAP_RANGE.0, Self::LETTER_GAP_RANGE.1)
    }

    pub fn is_dot(&self, duration: f64) -> bool {
        duration < self.threshold()
    }

    pub fn on_press(&mut self, now: f64, in_letter: bool) {
        if !in_letter {
            self.seq_gaps.clear();
            self.seq_durations.clear();
        }
        if in_letter && self.last_release >= 0.0 {
            let gap = now - self.last_release;
            if self.seq_gaps.len() < 16 {
                self.seq_gaps.push(gap);
            }
            if gap < self.letter_gap() {
                self.gap_avg = (self.gap_avg + (gap - self.gap_avg) * Self::ALPHA).clamp(0.04, 0.4);
                self.recent_gaps.push(gap);
                if self.recent_gaps.len() > Self::RECENT_GAPS {
                    self.recent_gaps.remove(0);
                }
                self.announce(now);
            }
        }
    }

    pub fn seed(&mut self, duration: f64, dot: bool) {
        if dot {
            self.dot_avg =
                (self.dot_avg + (duration - self.dot_avg) * Self::SEED_ALPHA).clamp(0.03, 0.4);
        } else {
            self.dash_avg =
                (self.dash_avg + (duration - self.dash_avg) * Self::SEED_ALPHA).clamp(0.1, 1.2);
        }
        self.calibrated = true;
    }

    pub fn settle(&mut self, seq: &str, target: &str) -> String {
        if self.calibrated || self.seq_durations.len() != seq.len() {
            return seq.to_string();
        }
        let target_has_dot = target.contains('.');
        let target_has_dash = target.contains('-');
        if !target.is_empty()
            && seq != target
            && seq.len() == target.len()
            && !(target_has_dot && target_has_dash)
        {
            let threshold = self.threshold();
            let dashes = target.starts_with('-');
            for duration in &self.seq_durations {
                if (dashes && *duration < 0.6 * threshold)
                    || (!dashes && *duration > 1.2 * threshold)
                {
                    return seq.to_string();
                }
            }
            if dashes {
                self.dash_avg = (self.dash_avg
                    + (mean(&self.seq_durations) - self.dash_avg) * Self::SEED_ALPHA)
                    .clamp(0.1, 1.2);
            } else {
                self.dot_avg = (self.dot_avg
                    + (mean(&self.seq_durations) - self.dot_avg) * Self::SEED_ALPHA)
                    .clamp(0.03, 0.4);
            }
            return target.to_string();
        }
        if seq.len() < 2 || (seq.contains('.') && seq.contains('-')) {
            return seq.to_string();
        }
        let mut durations = self.seq_durations.clone();
        durations.sort_by(f64::total_cmp);
        let mut cut = None;
        let mut best = Self::CONTRAST;
        for i in 0..durations.len().saturating_sub(1) {
            let ratio = durations[i + 1] / durations[i].max(0.01);
            if ratio >= best {
                best = ratio;
                cut = Some(i);
            }
        }
        let Some(cut) = cut else {
            return seq.to_string();
        };
        let short = &durations[..=cut];
        let long = &durations[cut + 1..];
        if seq.starts_with('.') && long[0] < 0.6 * self.threshold() {
            return seq.to_string();
        }
        if seq.starts_with('-') && short[short.len() - 1] > 1.6 * self.threshold() {
            return seq.to_string();
        }
        let split = (short[short.len() - 1] * long[0]).sqrt();
        let out: String = self
            .seq_durations
            .iter()
            .map(|duration| if *duration < split { '.' } else { '-' })
            .collect();
        self.seed(mean(short), true);
        self.seed(mean(long), false);
        out
    }

    pub fn on_release(&mut self, now: f64, duration: f64) -> bool {
        self.last_release = now;
        if self.seq_durations.len() < 16 {
            self.seq_durations.push(duration);
        }
        let dot = self.is_dot(duration);
        if dot {
            self.dot_avg =
                (self.dot_avg + (duration - self.dot_avg) * Self::ALPHA).clamp(0.03, 0.4);
        } else {
            self.dash_avg =
                (self.dash_avg + (duration - self.dash_avg) * Self::ALPHA).clamp(0.1, 1.2);
        }
        dot
    }

    pub fn on_misread(&mut self, now: f64, keyed: &str, target_code: &str) {
        if keyed.is_empty() || target_code.is_empty() {
            return;
        }
        if keyed.len() < target_code.len() && target_code.starts_with(keyed) {
            self.scale_gaps(Self::BACKOFF, 0.02, now);
        } else if keyed.len() > target_code.len() && !self.split_gaps(now) {
            self.scale_gaps(1.0 / Self::BACKOFF, 0.0, now);
        }
    }

    fn split_gaps(&mut self, now: f64) -> bool {
        if self.seq_gaps.len() < 3 {
            return false;
        }
        let mut gaps = self.seq_gaps.clone();
        gaps.sort_by(f64::total_cmp);
        let mut best = None;
        let mut best_ratio = 1.6;
        for i in 0..gaps.len().saturating_sub(1) {
            let ratio = gaps[i + 1] / gaps[i].max(0.01);
            if ratio > best_ratio {
                best_ratio = ratio;
                best = Some(i);
            }
        }
        let Some(best) = best else { return false };
        let split = (gaps[best] + gaps[best + 1]) / 2.0;
        let short = &gaps[..=best];
        self.gap_avg = mean(short).clamp(0.02, 0.4);
        self.recent_gaps.retain(|gap| *gap < split);
        self.recent_gaps.extend(short.iter().copied());
        while self.recent_gaps.len() > Self::RECENT_GAPS {
            self.recent_gaps.remove(0);
        }
        self.announce(now);
        true
    }

    fn scale_gaps(&mut self, factor: f64, add: f64, now: f64) {
        self.gap_avg = (self.gap_avg * factor + add).clamp(0.04, 0.4);
        for gap in &mut self.recent_gaps {
            *gap = (*gap * factor + add).clamp(0.02, 0.6);
        }
        self.announce(now);
    }

    fn announce(&mut self, now: f64) {
        if now - self.announce_time < Self::ANNOUNCE_COOLDOWN {
            return;
        }
        let gap = self.letter_gap();
        if gap < self.announced_gap * (1.0 - Self::ANNOUNCE_STEP) {
            self.announce_time = now;
            self.announced_gap = gap;
            self.speed_changed = Some(true);
        } else if gap > self.announced_gap * (1.0 + Self::ANNOUNCE_STEP) {
            self.announce_time = now;
            self.announced_gap = gap;
            self.speed_changed = Some(false);
        }
    }

    pub fn take_speed_changed(&mut self) -> Option<bool> {
        self.speed_changed.take()
    }

    pub fn wpm(word: &str, seconds: f64) -> f64 {
        if seconds <= 0.2 {
            return 0.0;
        }
        let mut units = 0_u32;
        let chars: Vec<char> = word.chars().collect();
        for (index, ch) in chars.iter().enumerate() {
            let Some(code) = morse::encode_char(*ch) else {
                continue;
            };
            for element in code.chars() {
                units += if element == '.' { 1 } else { 3 };
            }
            units += code.len().saturating_sub(1) as u32;
            if index + 1 < chars.len() {
                units += 3;
            }
        }
        (units as f64 / 50.0) / (seconds / 60.0)
    }
}

impl Default for Rhythm {
    fn default() -> Self {
        Self::new()
    }
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len().max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_at_reference_threshold_and_gap() {
        let rhythm = Rhythm::new();
        assert_eq!(rhythm.threshold(), 0.32);
        assert!((rhythm.letter_gap() - 0.96).abs() < 1e-12);
    }

    #[test]
    fn key_check_seed_sets_calibration() {
        let mut rhythm = Rhythm::new();
        rhythm.seed(0.10, true);
        rhythm.seed(0.42, false);
        assert!(rhythm.calibrated);
        assert!(rhythm.threshold() > 0.2);
        assert!(rhythm.threshold() < 0.3);
    }

    #[test]
    fn settle_splits_fast_uncalibrated_letter() {
        let mut rhythm = Rhythm::new();
        rhythm.on_release(1.0, 0.10);
        rhythm.on_release(1.3, 0.11);
        rhythm.on_release(1.8, 0.42);
        rhythm.on_release(2.3, 0.44);
        assert_eq!(rhythm.settle("....", ""), "..--");
        assert!(rhythm.calibrated);
    }

    #[test]
    fn wpm_uses_paris_units() {
        assert_eq!(Rhythm::wpm("E", 1.2), 1.0);
        assert!(Rhythm::wpm("E", 0.2) == 0.0);
    }
}
