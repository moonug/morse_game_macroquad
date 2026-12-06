pub const HH: &str = "........";
pub const SK: &str = "...-.-";
pub const AS: &str = ".-...";

pub const CODE: &[(char, &str)] = &[
    ('A', ".-"),
    ('B', "-..."),
    ('C', "-.-."),
    ('D', "-.."),
    ('E', "."),
    ('F', "..-."),
    ('G', "--."),
    ('H', "...."),
    ('I', ".."),
    ('J', ".---"),
    ('K', "-.-"),
    ('L', ".-.."),
    ('M', "--"),
    ('N', "-."),
    ('O', "---"),
    ('P', ".--."),
    ('Q', "--.-"),
    ('R', ".-."),
    ('S', "..."),
    ('T', "-"),
    ('U', "..-"),
    ('V', "...-"),
    ('W', ".--"),
    ('X', "-..-"),
    ('Y', "-.--"),
    ('Z', "--.."),
    ('1', ".----"),
    ('2', "..---"),
    ('3', "...--"),
    ('4', "....-"),
    ('5', "....."),
    ('6', "-...."),
    ('7', "--..."),
    ('8', "---.."),
    ('9', "----."),
    ('0', "-----"),
    ('.', ".-.-.-"),
    ('?', "..--.."),
    ('/', "-..-."),
    ('-', "-....-"),
    ('(', "-.--."),
    (')', "-.--.-"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Element {
    Dot,
    Dash,
}

impl Element {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dot => ".",
            Self::Dash => "-",
        }
    }
}

pub fn classify_duration(seconds: f64) -> Element {
    if seconds < crate::config::DOT_DASH_THRESHOLD {
        Element::Dot
    } else {
        Element::Dash
    }
}

pub fn encode_char(c: char) -> Option<&'static str> {
    let upper = c.to_ascii_uppercase();
    CODE.iter()
        .find(|(ch, _)| *ch == upper)
        .map(|(_, code)| *code)
}

pub fn decode_char(sequence: &str) -> Option<char> {
    CODE.iter()
        .find(|(_, code)| *code == sequence)
        .map(|(ch, _)| *ch)
}

pub fn decode(sequence: &str) -> String {
    decode_char(sequence).map(String::from).unwrap_or_default()
}

pub fn decode_sequence(sequence: &str) -> Option<char> {
    decode_char(sequence)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_matches_godot_model() {
        assert_eq!(classify_duration(0.319), Element::Dot);
        assert_eq!(classify_duration(0.320), Element::Dash);
    }

    #[test]
    fn alphabet_round_trips() {
        for (ch, code) in CODE {
            assert_eq!(encode_char(*ch), Some(*code));
            assert_eq!(decode_char(code), Some(*ch));
        }
    }

    #[test]
    fn sos_decodes() {
        assert_eq!(decode("..."), "S");
        assert_eq!(decode("---"), "O");
        assert_eq!(decode("........"), "");
        assert_eq!(decode_char(HH), None);
    }
}
