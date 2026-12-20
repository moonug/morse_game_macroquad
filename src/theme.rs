//! Holiday theme state, secret Morse trigger codes, and color palettes.
//!
//! `Theme::Classic` mirrors `config::colors::*` byte-for-byte so all existing
//! golden references stay pixel-identical. `Theme::NewYear` shifts the
//! terminal frame to a cozy winter BBS palette and enables the garland,
//! menu/QSL accents, festive traffic, and music-box chime.

use crate::config::{self, Rgba};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Classic,
    NewYear,
}

impl Theme {
    pub fn is_new_year(self) -> bool {
        self == Self::NewYear
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Classic => Self::NewYear,
            Self::NewYear => Self::Classic,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::NewYear => "newyear",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "classic" => Some(Self::Classic),
            "newyear" | "new_year" | "new-year" => Some(Self::NewYear),
            _ => None,
        }
    }
}

/// Secret Morse codes accepted on the main menu to toggle the New Year theme.
/// None of these contain S, R, L, or P (which immediately open other screens).
pub const NEW_YEAR_CODES: [&str; 3] = ["NY", "2027", "HOHO"];

/// Slow garland toggle interval (~1.5 Hz) to keep the Pi 1B incremental
/// composite quiet.
pub const GARLAND_PHASE_SECONDS: f64 = 0.65;

/// Alternating bulb colors for the top-border garland (red, gold, spruce, ice).
pub const GARLAND_BULBS: [Rgba; 4] = [
    [235, 68, 72, 255],
    [255, 212, 92, 255],
    [76, 218, 128, 255],
    [118, 212, 255, 255],
];

pub const GARLAND_WIRE: Rgba = [36, 92, 62, 255];
pub const PINE_DARK: Rgba = [28, 92, 54, 255];
pub const PINE_MID: Rgba = [42, 128, 72, 255];
pub const PINE_LIGHT: Rgba = [64, 158, 92, 255];
pub const TRUNK: Rgba = [110, 68, 38, 255];
pub const HAT_RED: Rgba = [196, 40, 46, 255];
pub const HAT_WHITE: Rgba = [242, 245, 248, 255];
pub const GOLD_STAR: Rgba = [255, 224, 96, 255];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    pub background: Rgba,
    pub text: Rgba,
    pub title: Rgba,
    pub menu_header: Rgba,
    pub morse: Rgba,
    pub decoded: Rgba,
    pub hint: Rgba,
    pub wrong: Rgba,
    pub correct: Rgba,
    pub border: Rgba,
    pub status_bg: Rgba,
    pub status_text: Rgba,
    pub accent: Rgba,
    pub amber: Rgba,
    pub highlight: Rgba,
    pub warning: Rgba,
    pub critical: Rgba,
}

pub const CLASSIC: Palette = Palette {
    background: config::colors::BACKGROUND,
    text: config::colors::TEXT,
    title: config::colors::TITLE,
    menu_header: config::colors::MENU_HEADER,
    morse: config::colors::MORSE,
    decoded: config::colors::DECODED,
    hint: config::colors::HINT,
    wrong: config::colors::WRONG,
    correct: config::colors::CORRECT,
    border: config::colors::BORDER,
    status_bg: config::colors::STATUS_BG,
    status_text: config::colors::STATUS_TEXT,
    accent: config::colors::ACCENT,
    amber: config::colors::AMBER,
    highlight: config::colors::HIGHLIGHT,
    warning: config::colors::WARNING,
    critical: config::colors::CRITICAL,
};

pub const NEW_YEAR: Palette = Palette {
    background: [8, 14, 28, 255],
    text: [255, 238, 195, 255],
    title: [235, 248, 255, 255],
    menu_header: [170, 220, 235, 255],
    morse: [255, 215, 105, 255],
    decoded: [135, 245, 165, 255],
    hint: [155, 190, 205, 255],
    wrong: [255, 105, 105, 255],
    correct: [105, 240, 140, 255],
    border: [95, 190, 215, 255],
    status_bg: [155, 32, 42, 220],
    status_text: [255, 232, 175, 255],
    accent: [110, 230, 150, 255],
    amber: [255, 205, 90, 255],
    highlight: [255, 248, 150, 255],
    warning: [255, 195, 100, 255],
    critical: [255, 70, 80, 255],
};

pub fn palette(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Classic => &CLASSIC,
        Theme::NewYear => &NEW_YEAR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::morse;

    #[test]
    fn classic_palette_matches_config_colors() {
        assert_eq!(CLASSIC.background, config::colors::BACKGROUND);
        assert_eq!(CLASSIC.text, config::colors::TEXT);
        assert_eq!(CLASSIC.title, config::colors::TITLE);
        assert_eq!(CLASSIC.menu_header, config::colors::MENU_HEADER);
        assert_eq!(CLASSIC.morse, config::colors::MORSE);
        assert_eq!(CLASSIC.decoded, config::colors::DECODED);
        assert_eq!(CLASSIC.hint, config::colors::HINT);
        assert_eq!(CLASSIC.wrong, config::colors::WRONG);
        assert_eq!(CLASSIC.correct, config::colors::CORRECT);
        assert_eq!(CLASSIC.border, config::colors::BORDER);
        assert_eq!(CLASSIC.status_bg, config::colors::STATUS_BG);
        assert_eq!(CLASSIC.status_text, config::colors::STATUS_TEXT);
        assert_eq!(CLASSIC.accent, config::colors::ACCENT);
        assert_eq!(CLASSIC.amber, config::colors::AMBER);
        assert_eq!(CLASSIC.highlight, config::colors::HIGHLIGHT);
        assert_eq!(CLASSIC.warning, config::colors::WARNING);
        assert_eq!(CLASSIC.critical, config::colors::CRITICAL);
    }

    #[test]
    fn trigger_codes_avoid_menu_shortcuts_and_are_encodable() {
        let shortcuts = ['S', 'R', 'L', 'P'];
        for code in NEW_YEAR_CODES {
            assert!(!code.is_empty());
            for ch in code.chars() {
                assert!(
                    !shortcuts.contains(&ch),
                    "trigger code {code} conflicts with menu shortcut {ch}"
                );
                assert!(
                    morse::encode_char(ch).is_some(),
                    "trigger code {code} has unencodable char {ch}"
                );
            }
        }
    }

    #[test]
    fn theme_toggle_and_parse_roundtrip() {
        assert_eq!(Theme::default(), Theme::Classic);
        assert_eq!(Theme::Classic.toggle(), Theme::NewYear);
        assert_eq!(Theme::NewYear.toggle(), Theme::Classic);
        assert_eq!(Theme::parse("classic"), Some(Theme::Classic));
        assert_eq!(Theme::parse("newyear"), Some(Theme::NewYear));
        assert_eq!(Theme::parse("new-year"), Some(Theme::NewYear));
        assert_eq!(Theme::parse("invalid"), None);
    }
}
