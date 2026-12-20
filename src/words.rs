use crate::morse;
use crate::rng::Rng;
use crate::scores::HighScores;
use serde::Deserialize;
use std::collections::HashSet;

pub const EASY_WORDS: &[&str] = &[
    "WIFI", "LAN", "WAN", "VPN", "DNS", "FTP", "HTTP", "TCP", "UDP", "IP", "MAC", "PING", "PORT",
    "HOST", "NODE", "LINK", "DATA", "PACK", "BYTE", "BITS", "MODE", "SYNC", "AUTH", "KEY", "API",
    "WEB", "MAIL", "CHAT", "CALL", "SAFE", "LOCK", "PASS", "USER", "ROOT", "LOAD", "FAST", "SLOW",
    "HIGH", "LOW", "LOSS", "FAIL", "CACHE", "DISK", "SIZE", "FREE", "USED", "HELP", "INFO", "NOTE",
    "WARN", "OK", "YES", "NO", "NEW", "OLD", "HOT", "ON", "OFF", "HUB", "FIRE", "WALL", "GATE",
    "WIRE", "CHIP", "CARD", "SLOT", "RACK", "CASE", "FAN", "LED", "SSH", "TEL", "RDP", "VNC",
    "LIVE", "REAL", "TIME", "WORD", "SIGN", "OUT", "EXIT", "TEAM", "WORK", "AI", "ML", "AR", "VR",
    "UX", "UI", "QA", "CI", "CD", "DEV", "OPS", "IT", "HR", "CEO", "CTO", "CFO", "FAQ", "STOP",
    "RUN", "END", "QUIT",
];

pub const HARD_WORDS: &[&str] = &[
    "HTTPS",
    "SMTP",
    "POP3",
    "IMAP",
    "SOAP",
    "JSON",
    "CODE",
    "TEST",
    "DEMO",
    "SWITCH",
    "BRIDGE",
    "MODEM",
    "RADIO",
    "FIBER",
    "COPPER",
    "MOUSE",
    "SCREEN",
    "TOUCH",
    "DOCKER",
    "KUBE",
    "NODE",
    "POD",
    "SCALE",
    "BALANCE",
    "HEALTH",
    "CHECK",
    "MONITOR",
    "TRACE",
    "DEBUG",
    "BUILD",
    "DEPLOY",
    "PUSH",
    "PULL",
    "MERGE",
    "BRANCH",
    "TAG",
    "RELEASE",
    "PATCH",
    "UPDATE",
    "UPGRADE",
    "MIGRATE",
    "SPEED",
    "LATENCY",
    "DELAY",
    "JITTER",
    "RETRY",
    "BACKUP",
    "RESTORE",
    "MEMORY",
    "SPACE",
    "TOTAL",
    "SIGNAL",
    "WAVE",
    "SATELLITE",
    "TOKEN",
    "HASH",
    "CERT",
    "CLOUD",
    "EDGE",
    "CORE",
    "BACK",
    "FRONT",
    "ACCESS",
    "REMOVE",
    "CREATE",
    "DELETE",
    "MODIFY",
    "SERVER",
    "CLIENT",
    "SYSTEM",
    "NETWORK",
    "SCRIPT",
    "CONFIG",
    "STATUS",
    "ACTIVE",
    "PASSIVE",
    "STATIC",
    "DYNAMIC",
    "PUBLIC",
    "PRIVATE",
    "VIRTUAL",
    "DIGITAL",
    "ANALOG",
    "BINARY",
    "DECIMAL",
    "FORMAT",
    "ENCRYPT",
    "DECRYPT",
    "COMPRESS",
    "EXPAND",
    "IMPORT",
    "EXPORT",
    "STREAM",
    "DOWNLOAD",
    "UPLOAD",
    "ONLINE",
    "OFFLINE",
    "REMOTE",
    "LOCAL",
    "GLOBAL",
    "REGION",
    "ZONE",
    "CLUSTER",
    "WORKER",
    "MASTER",
    "SLAVE",
    "PRIMARY",
    "SECOND",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Telegram {
    pub year: String,
    pub source: String,
    pub text: String,
}

impl Telegram {
    pub fn id(&self) -> String {
        format!("{} {}", self.year, self.source)
    }
}

pub const HISTORIC_TRAFFIC: &[(&str, &str, &str)] = &[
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

pub const NEW_YEAR_EASY_WORDS: &[&str] = &[
    "SNOW", "GIFT", "STAR", "TREE", "BELL", "PINE", "COLD", "ICE", "NOEL", "WISH", "GLOW", "WARM",
    "JOY", "YULE", "HOHO", "2027",
];

pub const NEW_YEAR_HARD_WORDS: &[&str] = &[
    "FROST", "WINTER", "MERRY", "SLEIGH", "CANDLE", "HOLLY", "CHIME", "CHEER", "SPARK", "COCOA",
    "CAROL", "TINSEL",
];

pub const NEW_YEAR_TELEGRAMS: [(&str, &str, &str); 3] = [
    (
        "2027",
        "NORTH POLE RELAY",
        "CQ CQ HAPPY NEW YEAR 2027 DE NP0X",
    ),
    (
        "2027",
        "ARCTIC WEATHER STN",
        "HEAVY SNOW CLEAR SKIES 73 TO ALL",
    ),
    (
        "2027",
        "SANTA DISPATCH",
        "SLEIGH AIRBORNE ON COURSE. HO HO HO",
    ),
];

pub fn historic_telegrams() -> Vec<Telegram> {
    HISTORIC_TRAFFIC
        .iter()
        .map(|(year, source, text)| Telegram {
            year: (*year).to_string(),
            source: (*source).to_string(),
            text: (*text).to_string(),
        })
        .collect()
}

pub fn new_year_telegrams() -> Vec<Telegram> {
    NEW_YEAR_TELEGRAMS
        .iter()
        .map(|(year, source, text)| Telegram {
            year: (*year).to_string(),
            source: (*source).to_string(),
            text: (*text).to_string(),
        })
        .collect()
}

#[derive(Debug, Deserialize)]
struct CustomTelegram {
    id: Option<String>,
    text: Option<String>,
    #[serde(default)]
    featured: bool,
}

pub struct WordGenerator {
    pub easy_words: Vec<String>,
    pub hard_words: Vec<String>,
    pub used_words: Vec<String>,
    pub difficulty: String,
    pub novice_level: usize,
    novice_longer: [Vec<String>; 3],
    pub telegram: Option<Telegram>,
    pub telegram_words: Vec<String>,
    pub telegram_index: isize,
    custom_telegrams: Vec<Telegram>,
    featured_ids: HashSet<String>,
    telegrams_used: Vec<Telegram>,
    festive: bool,
}

impl WordGenerator {
    pub const LONGER_CHANCE: f64 = 0.5;
    pub const FEATURED_CHANCE: f64 = 1.0 / 3.0;
    pub const UNCOLLECTED_CHANCE: f64 = 0.75;
    pub const FESTIVE_WORD_CHANCE: f64 = 0.4;
    pub const FESTIVE_TELEGRAM_CHANCE: f64 = 0.65;

    pub fn new() -> Self {
        let all: Vec<String> = EASY_WORDS
            .iter()
            .chain(HARD_WORDS.iter())
            .map(|word| (*word).to_string())
            .collect();
        let novice_longer = [
            Vec::new(),
            all.iter().filter(|word| word.len() == 5).cloned().collect(),
            all.iter().filter(|word| word.len() == 6).cloned().collect(),
        ];
        Self {
            easy_words: EASY_WORDS
                .iter()
                .filter(|word| word.len() <= 4)
                .map(|word| (*word).to_string())
                .collect(),
            hard_words: HARD_WORDS
                .iter()
                .filter(|word| word.len() <= 6)
                .map(|word| (*word).to_string())
                .collect(),
            used_words: Vec::new(),
            difficulty: "easy".to_string(),
            novice_level: 0,
            novice_longer,
            telegram: None,
            telegram_words: Vec::new(),
            telegram_index: -1,
            custom_telegrams: Vec::new(),
            featured_ids: HashSet::new(),
            telegrams_used: Vec::new(),
            festive: false,
        }
    }

    pub fn set_festive(&mut self, on: bool) {
        if self.festive != on {
            self.festive = on;
            self.used_words.clear();
            self.telegrams_used.clear();
        }
    }

    pub fn is_festive(&self) -> bool {
        self.festive
    }

    pub fn set_difficulty(&mut self, difficulty: &str) {
        if matches!(difficulty, "easy" | "hard") {
            self.difficulty = difficulty.to_string();
            self.used_words.clear();
        }
    }

    pub fn reset(&mut self) {
        self.used_words.clear();
        self.novice_level = 0;
    }

    pub fn get_random_word(&mut self, rng: &mut Rng) -> String {
        let festive_pool: Option<Vec<String>> = if self.festive
            && rng.chance(Self::FESTIVE_WORD_CHANCE)
        {
            let slice = if self.difficulty == "easy" {
                NEW_YEAR_EASY_WORDS
            } else {
                NEW_YEAR_HARD_WORDS
            };
            Some(slice.iter().map(|w| (*w).to_string()).collect())
        } else {
            None
        };
        let list = if let Some(ref pool) = festive_pool {
            pool
        } else if self.difficulty == "easy"
            && self.novice_level > 0
            && rng.chance(Self::LONGER_CHANCE)
        {
            &self.novice_longer[self.novice_level.min(2)]
        } else if self.difficulty == "easy" {
            &self.easy_words
        } else {
            &self.hard_words
        };
        let mut available: Vec<String> = list
            .iter()
            .filter(|word| !self.used_words.contains(*word))
            .cloned()
            .collect();
        if available.is_empty() {
            self.used_words.clear();
            available = list.clone();
        }
        let word = available[rng.index(available.len())].clone();
        self.used_words.push(word.clone());
        if self.used_words.len() > 20 {
            self.used_words = self.used_words[self.used_words.len() - 10..].to_vec();
        }
        word
    }

    pub fn load_custom_telegrams(&mut self, path: &std::path::Path) -> Result<(), String> {
        // Parse into temporaries and swap only on success, so a failed
        // reload keeps any previously loaded valid set.
        let len = std::fs::metadata(path)
            .map(|meta| meta.len())
            .map_err(|error| format!("Cannot open {}: {error}.", path.display()))?;
        if len > 16 * 1024 * 1024 {
            return Err(format!("{}: file too large.", path.display()));
        }
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("Cannot open {}: {error}.", path.display()))?;
        let entries: Vec<CustomTelegram> =
            serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
        let mut seen = HashSet::new();
        let mut custom = Vec::new();
        let mut featured = HashSet::new();
        for entry in entries.into_iter().take(4096) {
            let Some(id) = entry.id else { continue };
            let Some(text) = entry.text else { continue };
            if id.len() != 2
                || !id.chars().all(|ch| ch.is_ascii_digit())
                || !seen.insert(id.clone())
            {
                continue;
            }
            if text.chars().count() > 2000 || !valid_telegram_text(&text) {
                continue;
            }
            let telegram = Telegram {
                year: "----".to_string(),
                source: format!("CUSTOM / {id}"),
                text,
            };
            if entry.featured {
                featured.insert(telegram.id());
            }
            custom.push(telegram);
        }
        if custom.is_empty() {
            return Err(format!("{}: no valid telegrams.", path.display()));
        }
        self.custom_telegrams = custom;
        self.featured_ids = featured;
        Ok(())
    }

    pub fn telegram_count(&self) -> usize {
        HISTORIC_TRAFFIC.len()
            + self.custom_telegrams.len()
            + if self.festive {
                NEW_YEAR_TELEGRAMS.len()
            } else {
                0
            }
    }

    pub fn collected_telegram_count(&self, scores: &HighScores, nickname: &str) -> usize {
        let have = scores.archive_of(nickname);
        self.all_telegrams()
            .iter()
            .filter(|telegram| have.contains(&telegram.id()))
            .count()
    }

    pub fn start_telegrams(&mut self, scores: &HighScores, nickname: &str, rng: &mut Rng) {
        self.telegrams_used.clear();
        self.pick_telegram(scores, nickname, rng);
    }

    fn all_telegrams(&self) -> Vec<Telegram> {
        let mut all = historic_telegrams();
        if self.festive {
            all.extend(new_year_telegrams());
        }
        all.extend(self.custom_telegrams.iter().cloned());
        all
    }

    fn pick_telegram(&mut self, scores: &HighScores, nickname: &str, rng: &mut Rng) {
        let all = self.all_telegrams();
        let mut pool: Vec<Telegram> = all
            .iter()
            .filter(|telegram| !self.telegrams_used.contains(telegram))
            .cloned()
            .collect();
        if pool.is_empty() {
            self.telegrams_used.clear();
            pool = all;
        }
        let festive_ids: HashSet<String> = if self.festive {
            new_year_telegrams().into_iter().map(|t| t.id()).collect()
        } else {
            HashSet::new()
        };
        let festive_pool: Vec<Telegram> = pool
            .iter()
            .filter(|telegram| festive_ids.contains(&telegram.id()))
            .cloned()
            .collect();
        let featured: Vec<Telegram> = pool
            .iter()
            .filter(|telegram| self.featured_ids.contains(&telegram.id()))
            .cloned()
            .collect();
        let telegram = if !festive_pool.is_empty() && rng.chance(Self::FESTIVE_TELEGRAM_CHANCE) {
            festive_pool[rng.index(festive_pool.len())].clone()
        } else if !featured.is_empty() && rng.chance(Self::FEATURED_CHANCE) {
            featured[rng.index(featured.len())].clone()
        } else {
            let have = scores.archive_of(nickname);
            let fresh: Vec<Telegram> = pool
                .iter()
                .filter(|telegram| !have.contains(&telegram.id()))
                .cloned()
                .collect();
            if !fresh.is_empty() && rng.chance(Self::UNCOLLECTED_CHANCE) {
                fresh[rng.index(fresh.len())].clone()
            } else {
                pool[rng.index(pool.len())].clone()
            }
        };
        self.telegram_words = telegram
            .text
            .split_whitespace()
            .map(str::to_string)
            .collect();
        self.telegram_index = -1;
        self.telegrams_used.push(telegram.clone());
        self.telegram = Some(telegram);
    }

    pub fn telegram_finished(&self) -> bool {
        self.telegram_index >= self.telegram_words.len() as isize - 1
    }

    pub fn next_telegram_word(
        &mut self,
        scores: &HighScores,
        nickname: &str,
        rng: &mut Rng,
    ) -> String {
        if self.telegram.is_none() || self.telegram_finished() {
            self.pick_telegram(scores, nickname, rng);
        }
        self.telegram_index += 1;
        self.telegram_words[self.telegram_index as usize].clone()
    }
}

impl Default for WordGenerator {
    fn default() -> Self {
        Self::new()
    }
}

pub fn valid_telegram_text(text: &str) -> bool {
    if text.is_empty() || text != text.to_uppercase() || text != text.trim() || text.contains("  ")
    {
        return false;
    }
    text.chars()
        .all(|ch| ch == ' ' || morse::encode_char(ch).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn historic_traffic_is_encodable() {
        for telegram in historic_telegrams() {
            assert!(valid_telegram_text(&telegram.text), "{}", telegram.text);
        }
    }

    #[test]
    fn custom_telegrams_validate_ids_text_and_featured() {
        let path = std::env::temp_dir().join(format!("morse-custom-{}.json", std::process::id()));
        fs::write(
            &path,
            r#"[
                {"id":"01","text":"CQ TEST","featured":true},
                {"id":"01","text":"DUPLICATE"},
                {"id":"2","text":"BAD ID"},
                {"id":"03","text":"lower"},
                {"id":"04","text":"GOOD  SPACE"}
            ]"#,
        )
        .unwrap();
        let mut words = WordGenerator::new();
        words.load_custom_telegrams(&path).unwrap();
        assert_eq!(words.telegram_count(), HISTORIC_TRAFFIC.len() + 1);
        assert!(words.featured_ids.contains("---- CUSTOM / 01"));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn used_words_avoid_recent_repeats() {
        let mut words = WordGenerator::new();
        let mut rng = Rng::new(1);
        let mut recent = Vec::new();
        for _ in 0..30 {
            let word = words.get_random_word(&mut rng);
            assert!(!recent.contains(&word));
            recent.push(word);
            if recent.len() > 10 {
                recent.remove(0);
            }
        }
    }

    #[test]
    fn new_year_content_is_encodable_and_gated() {
        for telegram in new_year_telegrams() {
            assert!(valid_telegram_text(&telegram.text), "{}", telegram.text);
        }
        for word in NEW_YEAR_EASY_WORDS {
            assert!(word.len() <= 4, "easy word too long: {word}");
            assert!(
                word.chars().all(|ch| morse::encode_char(ch).is_some()),
                "unencodable: {word}"
            );
        }
        for word in NEW_YEAR_HARD_WORDS {
            assert!(word.len() <= 6, "hard word too long: {word}");
            assert!(
                word.chars().all(|ch| morse::encode_char(ch).is_some()),
                "unencodable: {word}"
            );
        }
        let mut words = WordGenerator::new();
        assert_eq!(words.telegram_count(), HISTORIC_TRAFFIC.len());
        words.set_festive(true);
        assert_eq!(
            words.telegram_count(),
            HISTORIC_TRAFFIC.len() + NEW_YEAR_TELEGRAMS.len()
        );
        words.set_festive(false);
        assert_eq!(words.telegram_count(), HISTORIC_TRAFFIC.len());
    }
}
