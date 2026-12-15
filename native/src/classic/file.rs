//! Ordinary OpenAI-compatible ASR uploads a single WAV per clip.
//! Only queue audio that was not already submitted.
use super::{segment::MAX_SAMPLES, task::Task};
use crate::audio;
use hotdog::{App, Result};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(super) struct Clip {
    pub pcm: Vec<i16>,
    pub silence: usize,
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

#[derive(Default)]
pub(super) struct Files {
    current: Option<Task<String>>,
    pub queued: Option<Clip>,
}
impl Files {
    pub fn enqueue(&mut self, pcm: Vec<i16>, silence: usize) -> Result<()> {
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
        Ok(())
    }
    pub fn busy(&self) -> bool {
        self.current.is_some() || self.queued.is_some()
    }
    pub fn poll(&mut self, app: &Arc<App>) -> Result<Option<String>> {
        let mut part = None;
        if let Some(job) = &self.current {
            let Some(text) = job.poll()? else {
                return Ok(None);
            };
            self.current = None;
            part = Some(text);
        }
        if let Some(clip) = self.queued.take() {
            self.current = Some(clip.start(app)?);
        }
        Ok(part)
    }
}
