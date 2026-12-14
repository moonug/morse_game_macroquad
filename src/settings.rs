//! Operator settings (the P screen): CRT tube, key sidetone, ether,
//! egg music and a master sound gate. Persisted as `settings.json` in
//! the data dir next to scores; a missing or corrupt file falls back
//! to all-on defaults (same policy as custom telegrams).

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const ROW_COUNT: usize = 5;
pub const ROW_LABELS: [&str; ROW_COUNT] = ["CRT TUBE", "KEY SOUND", "ETHER", "MUSIC", "SOUND"];
/// One-line explanations under each row label (the settings sheet).
pub const ROW_SUBTITLES: [&str; ROW_COUNT] = [
    "CURVED TUBE PICTURE",
    "SIDETONE WHILE YOU KEY",
    "BAND NOISE + STATIONS",
    "MUSIC OF THE 88 EASTER EGG",
    "MASTER SOUND SWITCH",
];

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default = "default_true")]
    pub crt: bool,
    #[serde(default = "default_true")]
    pub sidetone: bool,
    #[serde(default = "default_true")]
    pub ether: bool,
    #[serde(default = "default_true")]
    pub music: bool,
    #[serde(default = "default_true")]
    pub sound: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            crt: true,
            sidetone: true,
            ether: true,
            music: true,
            sound: true,
        }
    }
}

impl Settings {
    /// Row order matches `ROW_LABELS` (the settings screen + paddle nav).
    pub fn value(&self, row: usize) -> bool {
        match row {
            0 => self.crt,
            1 => self.sidetone,
            2 => self.ether,
            3 => self.music,
            _ => self.sound,
        }
    }

    pub fn set(&mut self, row: usize, on: bool) {
        match row {
            0 => self.crt = on,
            1 => self.sidetone = on,
            2 => self.ether = on,
            3 => self.music = on,
            _ => self.sound = on,
        }
    }

    pub fn toggle(&mut self, row: usize) -> bool {
        let on = !self.value(row);
        self.set(row, on);
        on
    }

    /// Missing file → defaults; corrupt file → defaults + eprintln
    /// (a bad settings file must never brick the kiosk boot).
    pub fn load(path: &Path) -> Self {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Self::default();
            }
            Err(error) => {
                eprintln!("settings {}: {error}; using defaults", path.display());
                return Self::default();
            }
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(settings) => settings,
            Err(error) => {
                eprintln!(
                    "settings {}: {error}; using defaults",
                    path.display()
                );
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::scores::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("morse-settings-{name}-{}", std::process::id()))
    }

    #[test]
    fn missing_file_loads_all_on_defaults() {
        let path = temp_path("missing.json");
        let _ = std::fs::remove_file(&path);
        assert_eq!(Settings::load(&path), Settings::default());
    }

    #[test]
    fn corrupt_file_loads_all_on_defaults() {
        let path = temp_path("corrupt.json");
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(Settings::load(&path), Settings::default());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn partial_file_fills_missing_rows_with_on() {
        let path = temp_path("partial.json");
        std::fs::write(&path, "{\"crt\":false}").unwrap();
        let loaded = Settings::load(&path);
        assert!(!loaded.crt);
        assert!(loaded.sidetone && loaded.ether && loaded.music && loaded.sound);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn save_load_roundtrip() {
        let path = temp_path("roundtrip.json");
        let mut settings = Settings::default();
        settings.crt = false;
        settings.music = false;
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn every_row_has_a_subtitle() {
        assert_eq!(ROW_SUBTITLES.len(), ROW_COUNT);
        assert!(ROW_SUBTITLES.iter().all(|s| !s.is_empty()));
    }

    #[test]
    fn toggle_flips_only_the_addressed_row() {
        let mut settings = Settings::default();
        assert!(!settings.toggle(1));
        assert!(!settings.sidetone);
        assert!(settings.crt && settings.ether && settings.music && settings.sound);
        assert!(settings.toggle(1));
        assert!(settings.sidetone);
    }
}
