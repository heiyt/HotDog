//! The capture clock is the microphone (20 ms frames), not the UI polling rate.
//! End a clip early enough to overlap recognition with the user's pause.
//! The remaining silence is still required before handing text to chat.
use crate::audio::Frame;
use std::collections::VecDeque;

const PRE_ROLL: usize = 16;
const ONSET: usize = 3;
const TAIL: usize = 6;
pub(super) const MAX_SAMPLES: usize = 30 * 16_000;

#[derive(Default)]
pub(super) struct Segment {
    lead: VecDeque<Frame>,
    samples: Vec<i16>,
    hot: usize,
    quiet: usize,
    elapsed: usize,
}
pub(super) enum Change {
    Start,
    End { pcm: Vec<i16>, silence: usize },
    None,
}

impl Segment {
    pub fn speaking(&self) -> bool {
        !self.samples.is_empty()
    }
    pub fn candidate(&self) -> bool {
        self.hot > 0
    }
    pub fn update(&mut self, frame: &Frame, active: bool, pause: usize) -> Change {
        self.hot = if active { self.hot + 1 } else { 0 };
        if !self.speaking() {
            if self.lead.len() == PRE_ROLL {
                self.lead.pop_front();
            }
            self.lead.push_back(*frame);
            if self.hot < ONSET {
                return Change::None;
            }
            self.samples.reserve(PRE_ROLL * 320);
            for f in self.lead.drain(..) {
                self.samples.extend_from_slice(&f);
            }
            self.elapsed = ONSET;
            return Change::Start;
        }
        self.samples.extend_from_slice(frame);
        self.elapsed += 1;
        // A click (one or two positive frames) must not restart the pause.
        // If speech is just starting, wait for the third frame before cutting.
        self.quiet = if self.hot >= ONSET { 0 } else { self.quiet + 1 };
        let short = self.elapsed - self.quiet < 23;
        let cut = pause.min(if short { 21 } else { 30 });
        if self.samples.len() < MAX_SAMPLES && (self.quiet < cut || self.candidate()) {
            return Change::None;
        }
        let silence = self.quiet;
        let mut pcm = std::mem::take(&mut self.samples);
        if !self.candidate() {
            pcm.truncate(pcm.len().saturating_sub(silence.saturating_sub(TAIL) * 320));
        }
        self.hot = 0;
        self.quiet = 0;
        self.elapsed = 0;
        Change::End { pcm, silence }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_phrase_and_noise_tail() {
        let mut s = Segment::default();
        for _ in 0..1000 {
            assert!(matches!(s.update(&[1; 320], false, 25), Change::None))
        }
        for _ in 0..2 {
            s.update(&[20; 320], true, 25);
        }
        assert!(matches!(s.update(&[20; 320], true, 25), Change::Start));
        for i in 1..21 {
            assert!(matches!(
                s.update(&[4; 320], matches!(i % 8, 3 | 4), 25),
                Change::None
            ));
        }
        let Change::End { pcm, silence } = s.update(&[4; 320], false, 25) else {
            panic!()
        };
        assert_eq!(silence, 21);
        assert_eq!(pcm.len(), 22 * 320);
        assert!(!s.speaking())
    }
    #[test]
    fn onset_at_cutoff_is_not_split_and_continuous_speech_is_bounded() {
        let mut s = Segment::default();
        for _ in 0..50 {
            s.update(&[1; 320], true, 50);
        }
        for _ in 0..29 {
            s.update(&[0; 320], false, 50);
        }
        for _ in 79..1499 {
            assert!(matches!(s.update(&[1; 320], true, 50), Change::None));
        }
        let Change::End { pcm, silence } = s.update(&[1; 320], true, 50) else {
            panic!()
        };
        assert_eq!(pcm.len(), MAX_SAMPLES);
        assert_eq!(silence, 0);
        assert!(!s.speaking());
    }
}
