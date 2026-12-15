use super::{
    segment::{Change, Segment, MAX_SAMPLES},
    task::Task,
};
use crate::audio::{self, Frame};
use hotdog::{App, Result};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

struct Clip {
    pcm: Vec<i16>,
    silence: usize,
    ended: Instant,
}
impl Clip {
    fn start(self, app: &Arc<App>) -> Result<Task<String>> {
        let app = app.clone();
        let budget = app.asr_timeout(self.pcm.len()) + Duration::from_secs(2);
        Task::start("识别服务", budget, move || {
            let start = Instant::now();
            let text = app.transcribe(&audio::wav(&self.pcm));
            if std::env::var_os("HOTDOG_ASR_TIMING").is_some() {
                eprintln!(
                    "ASR audio_ms={} silence_ms={} queue_ms={} request_ms={} ok={}",
                    self.pcm.len() / 16,
                    self.silence * 20,
                    start.duration_since(self.ended).as_millis(),
                    start.elapsed().as_millis(),
                    text.is_ok()
                );
            }
            text
        })
    }
}

// One upload per clip. Keep only new audio while the previous upload is in
// flight. A transcript cannot be committed until all three conditions hold:
// the server has replied, no new speech is starting and the pause has elapsed.
#[derive(Default)]
pub(super) struct Recognition {
    segment: Segment,
    current: Option<Task<String>>,
    queued: Option<Clip>,
    text: String,
    remaining: usize,
}

impl Recognition {
    pub fn busy(&self) -> bool {
        self.segment.speaking()
            || self.current.is_some()
            || self.queued.is_some()
            || !self.text.is_empty()
    }
    pub fn capturing(&self) -> bool {
        self.segment.speaking()
    }

    // Returns true only at a confirmed onset (also used to interrupt playback).
    pub fn feed(&mut self, frame: &Frame, voiced: bool, pause: usize) -> Result<bool> {
        self.remaining = self.remaining.saturating_sub(1);
        match self.segment.update(frame, voiced, pause) {
            Change::Start => return Ok(true),
            Change::End { pcm, silence } => {
                self.remaining = pause.saturating_sub(silence);
                if let Some(queued) = &mut self.queued {
                    if queued.pcm.len() + pcm.len() > MAX_SAMPLES {
                        return Err("识别积压超过 30 秒，请稍后再说一次".into());
                    }
                    queued.pcm.extend(pcm);
                    queued.silence = silence;
                } else {
                    self.queued = Some(Clip {
                        pcm,
                        silence,
                        ended: Instant::now(),
                    });
                }
            }
            Change::None => {}
        }
        Ok(false)
    }

    // Forget the failed question, without discarding the start of a new
    // phrase that arrived while the failed request was in flight.
    pub fn discard_batch(&mut self) {
        self.text.clear();
        self.current = None;
        self.queued = None;
        self.remaining = 0;
    }

    pub fn poll(&mut self, app: &Arc<App>) -> Result<Option<String>> {
        if let Some(job) = &self.current {
            let Some(part) = job.poll()? else {
                return Ok(None);
            };
            self.current = None;
            self.received(&part)?;
        }
        if let Some(clip) = self.queued.take() {
            self.current = Some(clip.start(app)?);
        }
        Ok(self.take_ready())
    }

    fn received(&mut self, part: &str) -> Result<()> {
        if !part.is_empty() {
            if !self.text.is_empty() {
                self.text.push('，');
            }
            self.text.push_str(part);
            if self.text.chars().nth(3000).is_some() {
                return Err("消息不能超过 3000 字".into());
            }
        } else if self.text.is_empty() && self.queued.is_none() && !self.segment.speaking() {
            return Err("没有识别到语音，请再说一次".into());
        }
        Ok(())
    }

    fn take_ready(&mut self) -> Option<String> {
        if self.remaining != 0
            || self.text.is_empty()
            || self.current.is_some()
            || self.queued.is_some()
            || self.segment.speaking()
            || self.segment.candidate()
        {
            return None;
        }
        Some(std::mem::take(&mut self.text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upload_overlaps_pause_but_text_waits_for_all_configured_frames() {
        for (speech, pause, cut) in [
            (3, 25, 21),
            (12, 50, 21),
            (50, 50, 30),
            (50, 65, 30),
            (50, 25, 25),
            (60, 150, 30),
        ] {
            let mut r = Recognition::default();
            for _ in 0..speech {
                r.feed(&[100; 320], true, pause).unwrap();
            }
            for quiet in 1..=pause {
                r.feed(&[0; 320], false, pause).unwrap();
                assert_eq!(r.queued.is_some(), quiet == cut);
                if let Some(clip) = r.queued.take() {
                    assert_eq!(clip.silence, cut);
                    r.received("测试").unwrap();
                }
                assert_eq!(
                    r.take_ready().as_deref(),
                    (quiet == pause).then_some("测试")
                );
            }
            assert!(!r.busy());
            eprintln!(
                "speech_ms={} upload_ms={} commit_ms={}",
                speech * 20,
                cut * 20,
                pause * 20
            );
        }
    }

    #[test]
    fn early_result_does_not_split_a_new_onset_or_get_lost_to_a_silent_clip() {
        let mut r = Recognition {
            remaining: 1,
            text: "你好".into(),
            ..Recognition::default()
        };
        assert!(r.take_ready().is_none());
        for _ in 0..3 {
            r.feed(&[100; 320], true, 50).unwrap();
            assert!(r.take_ready().is_none());
        }
        for _ in 0..50 {
            r.feed(&[0; 320], false, 50).unwrap();
        }
        assert!(r.take_ready().is_none());
        assert!(r.queued.take().is_some());
        r.received("").unwrap();
        assert_eq!(r.take_ready().as_deref(), Some("你好"));
        assert!(r.take_ready().is_none());
        assert!(r.received("").is_err());
    }

    #[test]
    fn failed_batch_does_not_clear_next_active_recording() {
        let mut r = Recognition::default();
        r.received("旧内容").unwrap();
        for _ in 0..4 {
            r.feed(&[45; 320], true, 50).unwrap();
        }
        r.discard_batch();
        assert!(r.capturing());
        for _ in 0..50 {
            r.feed(&[0; 320], false, 50).unwrap();
        }
        let clip = r.queued.take().unwrap();
        assert!(clip.pcm.starts_with(&[45; 320 * 4]));
        r.received("新的问题").unwrap();
        assert_eq!(r.take_ready().as_deref(), Some("新的问题"));
    }
}
