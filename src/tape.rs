//! Port of PaperTape.gd: the receiver's paper-tape morse register state.
//!
//! The paper unwinds from the supply reel, runs past the stylus (which
//! inks a mark for as long as the key is down) and decoded letters print
//! under their marks. Only the state and its pure timing logic live here;
//! Renderer draws the rest picture statically and the marks/labels/lamp
//! dynamically over it.

use crate::config::Rgba;

pub const SPEED: f64 = 140.0; // px of paper per second
pub const PAPER_TOP: f32 = 12.0;
pub const PAPER_H: f32 = 30.0;
pub const MARK_H: f32 = 8.0;
pub const REEL_R: f32 = 28.0;
pub const HEAD_GAP: f32 = 46.0; // stylus distance from the supply reel's edge

/// Godot's GDScript hash(k) for the paper-fiber scatter, exported from the
/// reference engine (tools/capture_reference.gd --export-tape) because the
/// algorithm is engine-internal. Index wraps at 65536 entries (~3 h of
/// continuous tape feed) -- a documented shortcut.
pub fn speckle_hash(k: usize) -> u32 {
    const TABLE: &[u8] = include_bytes!("../assets/tape/speckles.bin");
    let i = (k % (TABLE.len() / 4)) * 4;
    u32::from_le_bytes([TABLE[i], TABLE[i + 1], TABLE[i + 2], TABLE[i + 3]])
}

pub const TAPE_FRAMES: usize = 48;

#[derive(Default)]
pub struct PaperTape {
    /// (t_down, t_up); t_up < 0 while the mark is still being inked.
    marks: Vec<(f64, f64)>,
    /// (t_center, text, color); t_center is the label's position on the tape.
    labels: Vec<(f64, String, Rgba)>,
    /// Index into marks of the current letter's first mark; -1 when the
    /// letter in progress was dropped (cancel_letter) or just printed.
    letter_start: isize,
}

impl PaperTape {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.marks.clear();
        self.labels.clear();
        self.letter_start = -1;
    }

    /// The key went down/up; `now` is the game clock (see main.rs).
    pub fn key(&mut self, down: bool, now: f64) {
        if down {
            if self.marks.last().is_some_and(|m| m.1 < 0.0) {
                return;
            }
            if self.letter_start < 0 {
                self.letter_start = self.marks.len() as isize;
            }
            if self.marks.len() < 4096 {
                self.marks.push((now, -1.0));
            }
        } else if self.marks.last().is_some_and(|m| m.1 < 0.0) {
            self.marks.last_mut().unwrap().1 = now;
        }
    }

    /// C (clear input) drops the letter in progress: its marks stay unlabeled.
    pub fn cancel_letter(&mut self) {
        self.letter_start = -1;
    }

    /// Prints `text` centered under the marks keyed since the last label.
    pub fn label(&mut self, text: &str, color: Rgba, now: f64) {
        if self.letter_start < 0 || self.letter_start as usize >= self.marks.len() {
            return;
        }
        let first = self.marks[self.letter_start as usize];
        let last = *self.marks.last().unwrap();
        let t_end = if last.1 >= 0.0 { last.1 } else { now };
        self.labels
            .push(((first.0 + t_end) / 2.0, text.to_string(), color));
        self.letter_start = -1;
    }

    pub fn marks(&self) -> &[(f64, f64)] {
        &self.marks
    }

    pub fn labels(&self) -> &[(f64, String, Rgba)] {
        &self.labels
    }

    /// True while the key is down (the last mark is still being inked).
    pub fn inking(&self) -> bool {
        self.marks.last().is_some_and(|m| m.1 < 0.0)
    }

    /// Drops marks and labels that have scrolled off the left edge.
    fn prune(&mut self, now: f64, width_px: f64) {
        let oldest = now - (width_px + 200.0) / SPEED;
        let mut drop = 0;
        while drop < self.marks.len() && self.marks[drop].1 >= 0.0 && self.marks[drop].1 < oldest {
            drop += 1;
        }
        if drop > 0 {
            self.marks.drain(..drop);
            self.letter_start = if self.letter_start >= drop as isize {
                self.letter_start - drop as isize
            } else {
                -1
            };
        }
        while self.labels.first().is_some_and(|l| l.0 < oldest) {
            self.labels.remove(0);
        }
    }

    /// Whether the tape's picture changes this frame. The reels, rollers
    /// and paper speckles turn with the feed like PaperTape.gd's
    /// queue_redraw, so any visible tape animates every frame; prunes as
    /// a side effect. Quantizing to whole-pixel scroll steps would not
    /// help: at 140 px/s the scroll advances >1 px on every 40 fps frame,
    /// marks and labels move with it — accepted cost, revisit only if
    /// the Pi frame budget needs it.
    pub fn needs_frame(&mut self, now: f64, width_px: f64) -> bool {
        self.prune(now, width_px);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f64 = 600.0;

    #[test]
    fn key_marks_held_then_released() {
        let mut tape = PaperTape::new();
        tape.key(true, 1.0);
        assert!(tape.inking());
        tape.key(false, 1.2);
        assert!(!tape.inking());
        assert_eq!(tape.marks(), &[(1.0, 1.2)]);
        // A stray second release or press-down repeat changes nothing.
        tape.key(false, 1.3);
        assert_eq!(tape.marks(), &[(1.0, 1.2)]);
        tape.key(true, 2.0);
        tape.key(true, 2.1);
        assert_eq!(tape.marks(), &[(1.0, 1.2), (2.0, -1.0)]);
    }

    #[test]
    fn label_centers_under_the_letters_marks() {
        let mut tape = PaperTape::new();
        // No marks yet: nothing to label.
        tape.label("E", [1, 2, 3, 4], 5.0);
        assert!(tape.labels().is_empty());
        tape.key(true, 1.0);
        tape.key(false, 1.2);
        tape.key(true, 2.0);
        tape.label("A", [1, 2, 3, 4], 3.0);
        // Centered between the first mark's down and the held mark's "now".
        assert_eq!(tape.labels()[0].0, (1.0 + 3.0) / 2.0);
        // cancel_letter after new marks: they stay unlabeled.
        tape.key(false, 3.2);
        tape.key(true, 4.0);
        tape.key(false, 4.1);
        tape.cancel_letter();
        tape.label("B", [1, 2, 3, 4], 5.0);
        assert_eq!(tape.labels().len(), 1);
    }

    #[test]
    fn prune_keeps_a_held_mark_and_drops_scrolled_off() {
        let mut tape = PaperTape::new();
        tape.key(true, 1.0);
        tape.key(false, 1.2);
        // Long past the (width + 200) / SPEED horizon: gone, labels too.
        let horizon = 1.2 + (W + 200.0) / SPEED + 1.0;
        tape.label("A", [1, 2, 3, 4], 2.0);
        // needs_frame is now unconditional (the reels turn with the feed
        // even at rest); prune state is what this test really guards.
        assert!(tape.needs_frame(horizon, W));
        assert!(tape.marks().is_empty());
        assert!(tape.labels().is_empty());
        // A held mark is never pruned.
        tape.key(true, horizon + 1.0);
        assert!(tape.needs_frame(horizon + 60.0, W));
        assert_eq!(tape.marks().len(), 1);
    }
}
