use crate::morse::{decode_sequence, Element};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticeEvent {
    Letter(char),
    Completed,
    Retry,
}

pub struct Practice {
    target: &'static str,
    pending: String,
    decoded: String,
    feedback: String,
}

impl Practice {
    pub fn new(target: &'static str) -> Self {
        Self {
            target,
            pending: String::new(),
            decoded: String::new(),
            feedback: String::new(),
        }
    }

    pub fn push_element(&mut self, element: Element) {
        self.pending.push_str(element.as_str());
    }

    pub fn decode_pending(&mut self) -> Option<PracticeEvent> {
        if self.pending.is_empty() {
            return None;
        }
        let letter = decode_sequence(&self.pending).unwrap_or('?');
        self.pending.clear();
        self.decoded.push(letter);

        if self.decoded == self.target {
            self.feedback = "TARGET COMPLETE".to_string();
            Some(PracticeEvent::Completed)
        } else if self.decoded.len() >= self.target.len() {
            self.feedback = "TRY AGAIN".to_string();
            self.decoded.clear();
            Some(PracticeEvent::Retry)
        } else {
            Some(PracticeEvent::Letter(letter))
        }
    }

    pub fn reset(&mut self) {
        self.pending.clear();
        self.decoded.clear();
        self.feedback.clear();
    }

    pub fn pending(&self) -> &str {
        &self.pending
    }

    pub fn decoded(&self) -> &str {
        &self.decoded
    }

    pub fn feedback(&self) -> &str {
        &self.feedback
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_target() {
        let mut practice = Practice::new("SOS");
        let mut last = None;
        for sequence in ["...", "---", "..."] {
            for element in sequence.chars() {
                practice.push_element(match element {
                    '.' => Element::Dot,
                    '-' => Element::Dash,
                    _ => unreachable!(),
                });
            }
            last = practice.decode_pending();
        }
        assert_eq!(last, Some(PracticeEvent::Completed));
        assert_eq!(practice.decoded(), "SOS");
        assert_eq!(practice.feedback(), "TARGET COMPLETE");
        assert_eq!(practice.decode_pending(), None);
    }

    #[test]
    fn mismatch_retries_and_clears_decoded() {
        let mut practice = Practice::new("SOS");
        let mut last = None;
        for _ in 0..3 {
            practice.push_element(Element::Dot);
            last = practice.decode_pending();
        }
        assert_eq!(last, Some(PracticeEvent::Retry));
        assert_eq!(practice.decoded(), "");
        assert_eq!(practice.feedback(), "TRY AGAIN");
    }
}
