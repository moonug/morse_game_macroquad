use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use time::OffsetDateTime;

pub const TABLES: [&str; 3] = ["easy", "hard", "telegram"];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ScoreEntry {
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub score: i64,
    #[serde(default)]
    pub words_completed: i64,
    #[serde(default)]
    pub time_taken: f64,
    #[serde(default)]
    pub errors: i64,
    #[serde(default = "default_difficulty")]
    pub difficulty: String,
    #[serde(default)]
    pub wpm: f64,
    #[serde(default)]
    pub telegrams: i64,
    #[serde(default)]
    pub date: String,
}

fn default_difficulty() -> String {
    "easy".to_string()
}

pub struct HighScores {
    save_path: PathBuf,
    archive_path: PathBuf,
    pub scores: HashMap<String, Vec<ScoreEntry>>,
    pub archive: HashMap<String, Vec<String>>,
}

impl HighScores {
    pub fn new(save_path: impl Into<PathBuf>, archive_path: impl Into<PathBuf>) -> Self {
        let mut scores = Self {
            save_path: save_path.into(),
            archive_path: archive_path.into(),
            scores: HashMap::new(),
            archive: HashMap::new(),
        };
        scores.load_scores();
        scores.load_archive();
        scores
    }

    pub fn in_memory() -> Self {
        let mut scores = Self {
            save_path: PathBuf::new(),
            archive_path: PathBuf::new(),
            scores: HashMap::new(),
            archive: HashMap::new(),
        };
        scores.ensure_tables();
        scores
    }

    pub fn load_scores(&mut self) {
        self.scores.clear();
        if self.save_path.as_os_str().is_empty() || !self.save_path.exists() {
            self.ensure_tables();
            return;
        }
        if let Ok(text) = std::fs::read_to_string(&self.save_path) {
            if let Ok(parsed) = serde_json::from_str::<HashMap<String, Vec<ScoreEntry>>>(&text) {
                self.scores = parsed;
            }
        }
        self.ensure_tables();
        for table in TABLES {
            self.scores
                .entry(table.to_string())
                .or_default()
                .sort_by(better);
        }
    }

    fn load_archive(&mut self) {
        if self.archive_path.as_os_str().is_empty() || !self.archive_path.exists() {
            return;
        }
        if let Ok(text) = std::fs::read_to_string(&self.archive_path) {
            if let Ok(parsed) = serde_json::from_str::<HashMap<String, Vec<String>>>(&text) {
                self.archive = parsed;
            }
        }
    }

    fn ensure_tables(&mut self) {
        for table in TABLES {
            self.scores.entry(table.to_string()).or_default();
        }
    }

    pub fn save_scores(&self) -> std::io::Result<()> {
        if self.save_path.as_os_str().is_empty() {
            return Ok(());
        }
        let text = serde_json::to_string_pretty(&self.scores).map_err(std::io::Error::other)?;
        write_atomic(&self.save_path, text.as_bytes())
    }

    pub fn archive_of(&self, nickname: &str) -> Vec<String> {
        self.archive
            .get(&nickname.trim().to_lowercase())
            .cloned()
            .unwrap_or_default()
    }

    pub fn add_to_archive(&mut self, nickname: &str, telegram_id: &str) -> bool {
        let key = nickname.trim().to_lowercase();
        let list = self.archive.entry(key).or_default();
        if list.iter().any(|id| id == telegram_id) {
            return false;
        }
        list.push(telegram_id.to_string());
        if !self.archive_path.as_os_str().is_empty() {
            if let Ok(text) = serde_json::to_string_pretty(&self.archive) {
                let _ = write_atomic(&self.archive_path, text.as_bytes());
            }
        }
        true
    }

    pub fn add_score(&mut self, mut entry: ScoreEntry) {
        let table = if TABLES.contains(&entry.difficulty.as_str()) {
            entry.difficulty.clone()
        } else {
            "easy".to_string()
        };
        entry.difficulty = table.clone();
        entry.wpm = (entry.wpm * 10.0).round() / 10.0;
        if entry.date.is_empty() {
            entry.date = timestamp();
        }
        let list = self.scores.entry(table).or_default();
        list.push(entry);
        list.sort_by(better);
        let _ = self.save_scores();
    }

    pub fn best_for(&self, nickname: &str, difficulty: &str) -> Option<&ScoreEntry> {
        let key = nickname.trim().to_lowercase();
        self.scores
            .get(difficulty)?
            .iter()
            .find(|entry| counts(entry) && entry.nickname.trim().to_lowercase() == key)
    }

    pub fn best_per_operator(&self, difficulty: &str, limit: Option<usize>) -> Vec<&ScoreEntry> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for entry in self.scores.get(difficulty).into_iter().flatten() {
            let key = entry.nickname.trim().to_lowercase();
            if seen.contains(&key) || !counts(entry) || points(entry) <= 0 {
                continue;
            }
            seen.insert(key);
            out.push(entry);
            if limit.is_some_and(|limit| out.len() >= limit) {
                break;
            }
        }
        out
    }

    pub fn all_sessions(&self) -> Vec<&ScoreEntry> {
        let mut out: Vec<&ScoreEntry> = TABLES
            .iter()
            .flat_map(|table| self.scores.get(*table).into_iter().flatten())
            .filter(|entry| counts(entry))
            .collect();
        out.sort_by(|a, b| b.date.cmp(&a.date));
        out
    }

    pub fn previous_best(&self, nickname: &str, difficulty: &str) -> i64 {
        self.best_for(nickname, difficulty)
            .map(points)
            .unwrap_or(-1)
    }

    pub fn has_played(&self, nickname: &str) -> bool {
        TABLES
            .iter()
            .any(|table| self.best_for(nickname, table).is_some())
    }

    pub fn get_rank(&self, nickname: &str, session: &ScoreEntry, difficulty: &str) -> usize {
        let me = nickname.trim().to_lowercase();
        self.best_per_operator(difficulty, None)
            .iter()
            .filter(|entry| {
                entry.nickname.trim().to_lowercase() != me && better(entry, session).is_lt()
            })
            .count()
            + 1
    }

    pub fn operator_at(
        &self,
        nickname: &str,
        place: usize,
        difficulty: &str,
    ) -> Option<&ScoreEntry> {
        let me = nickname.trim().to_lowercase();
        self.best_per_operator(difficulty, None)
            .into_iter()
            .filter(|entry| entry.nickname.trim().to_lowercase() != me)
            .nth(place.checked_sub(1)?)
    }

    pub fn operator_count(&self, nickname: &str, difficulty: &str) -> usize {
        let me = nickname.trim().to_lowercase();
        let board = self.best_per_operator(difficulty, None);
        let listed = board
            .iter()
            .any(|entry| entry.nickname.trim().to_lowercase() == me);
        board.len() + usize::from(!listed)
    }
}

fn counts(entry: &ScoreEntry) -> bool {
    entry.words_completed > 0
}

pub fn points(entry: &ScoreEntry) -> i64 {
    if entry.difficulty == "telegram" {
        entry.telegrams
    } else {
        entry.words_completed
    }
}

pub fn better(a: &ScoreEntry, b: &ScoreEntry) -> std::cmp::Ordering {
    points(b)
        .cmp(&points(a))
        .then_with(|| b.words_completed.cmp(&a.words_completed))
        .then_with(|| a.errors.cmp(&b.errors))
        .then_with(|| a.time_taken.total_cmp(&b.time_taken))
}

/// Write to a sibling temp file, fsync, and rename into place so a power
/// cut on the Pi cannot leave a truncated or half-written JSON file.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut tmp_name = path
        .file_name()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing file name"))?
        .to_os_string();
    tmp_name.push(".tmp");
    let tmp = path.with_file_name(tmp_name);
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path)
}

fn timestamp() -> String {
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    let format = time::macros::format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]");
    now.format(format).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, words: i64, errors: i64, time: f64) -> ScoreEntry {
        ScoreEntry {
            nickname: name.to_string(),
            words_completed: words,
            errors,
            time_taken: time,
            difficulty: "easy".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn sorts_by_points_words_errors_time() {
        let mut list = [
            entry("slow", 3, 0, 90.0),
            entry("clean", 3, 0, 80.0),
            entry("errors", 3, 2, 70.0),
            entry("top", 4, 9, 99.0),
        ];
        list.sort_by(better);
        let names: Vec<_> = list.iter().map(|entry| entry.nickname.as_str()).collect();
        assert_eq!(names, ["top", "clean", "slow", "errors"]);
    }

    #[test]
    fn archive_adds_each_telegram_once() {
        let mut scores = HighScores::in_memory();
        assert!(scores.add_to_archive(" Moonug ", "1844 S. MORSE"));
        assert!(!scores.add_to_archive("moonug", "1844 S. MORSE"));
        assert_eq!(scores.archive_of("MOONUG"), vec!["1844 S. MORSE"]);
    }

    #[test]
    fn telegram_table_ranks_by_delivered_telegrams() {
        let mut a = entry("a", 10, 0, 1.0);
        a.difficulty = "telegram".to_string();
        a.telegrams = 1;
        let mut b = entry("b", 1, 9, 99.0);
        b.difficulty = "telegram".to_string();
        b.telegrams = 2;
        assert_eq!(better(&b, &a), std::cmp::Ordering::Less);
    }

    #[test]
    fn write_atomic_overwrites_without_leaving_temp_file() {
        let dir = std::env::temp_dir().join(format!("morse-atomic-{}", std::process::id()));
        let path = dir.join("scores.json");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        assert!(write_atomic(&path, b"first").is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first");
        assert!(write_atomic(&path, b"second").is_ok());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        assert!(!path.with_extension("json.tmp").exists());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
