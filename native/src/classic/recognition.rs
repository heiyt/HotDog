//! Both transports share a single microphone clock. Do not hand text to
//! chat while more speech, a candidate onset, a pause or a result is pending.
use super::{
    file::Files,
    segment::{Change, Segment},
    stream::Streams,
};
use crate::audio::Frame;
use hotdog::{App, Result};
use serde_json::Value;
use std::sync::Arc;

enum Backend {
    File(Files),
    Doubao(Streams),
}
impl Backend {
    fn busy(&self) -> bool {
        match self {
            Self::File(files) => files.busy(),
            Self::Doubao(streams) => streams.busy(),
        }
    }
}

fn use_stream(cfg: &Value) -> Result<bool> {
    match cfg.get("asrProvider") {
        None => Ok(false),
        Some(v) if v == "file" => Ok(false),
        Some(v) if v == "doubao" => Ok(true),
        _ => Err("请选择有效的语音识别服务".into()),
    }
}

pub(crate) fn validate_asr(app: &App, state: &Value) -> Result<()> {
    if use_stream(&state["voice"])? {
        app.doubao_asr_key()?;
    } else if state["services"]["asr"]["url"]
        .as_str()
        .unwrap_or("")
        .is_empty()
    {
        return Err("请先设置语音识别接口".into());
    }
    Ok(())
}

pub(super) struct Recognition {
    segment: Segment,
    backend: Backend,
    text: String,
    remaining: usize,
}

impl Default for Recognition {
    fn default() -> Self {
        Self {
            segment: Segment::default(),
            backend: Backend::File(Files::default()),
            text: String::new(),
            remaining: 0,
        }
    }
}
impl Recognition {
    pub fn new(app: &App, cfg: &Value) -> Result<Self> {
        if use_stream(cfg)? {
            Ok(Self {
                segment: Segment::streaming(),
                backend: Backend::Doubao(Streams::new(app.doubao_asr_key()?)),
                ..Self::default()
            })
        } else {
            Ok(Self::default())
        }
    }

    pub fn busy(&self) -> bool {
        self.segment.speaking() || self.backend.busy() || !self.text.is_empty()
    }

    pub fn capturing(&self) -> bool {
        self.segment.speaking()
    }

    pub fn reset_turn(&mut self) {
        self.segment = match self.backend {
            Backend::File(_) => Segment::default(),
            Backend::Doubao(_) => Segment::streaming(),
        };
    }

    // Only a confirmed onset can interrupt playback. A cloud endpoint
    // never controls the local microphone or starts another chat request.
    pub fn feed(&mut self, frame: &Frame, voiced: bool, pause: usize) -> Result<bool> {
        self.remaining = self.remaining.saturating_sub(1);
        let change = self.segment.update(frame, voiced, pause);
        let started = matches!(change, Change::Start);
        if let Backend::Doubao(streams) = &mut self.backend {
            if started {
                streams.start()?;
            }
            if let Some(pcm) = self.segment.take_block() {
                streams.push(pcm, false)?;
            }
        }
        if let Change::End { pcm, silence } = change {
            self.remaining = pause.saturating_sub(silence);
            match &mut self.backend {
                Backend::File(files) => files.enqueue(pcm, silence)?,
                Backend::Doubao(streams) => streams.push(pcm, true)?,
            }
        }
        Ok(started)
    }

    pub fn discard_batch(&mut self) {
        self.text.clear();
        self.remaining = 0;
        match &mut self.backend {
            Backend::File(files) => *files = Files::default(),
            Backend::Doubao(streams) => streams.cancel(),
        }
    }

    pub fn poll(&mut self, app: &Arc<App>) -> Result<Option<String>> {
        let part = match &mut self.backend {
            Backend::File(files) => files.poll(app).inspect_err(|_| self.discard_batch())?,
            Backend::Doubao(streams) => streams.poll().inspect_err(|_| self.text.clear())?,
        };
        if let Some(text) = part {
            self.received(text.trim())
                .inspect_err(|_| self.discard_batch())?;
        }
        Ok(self.take_ready())
    }

    #[cfg(test)]
    fn files(&mut self) -> &mut Files {
        let Backend::File(files) = &mut self.backend else {
            panic!("expected file ASR")
        };
        files
    }

    #[cfg(test)]
    pub fn mock_server(&mut self, addr: std::net::SocketAddr) {
        let Backend::Doubao(streams) = &mut self.backend else {
            panic!("expected Doubao ASR")
        };
        streams.mock = Some(addr);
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
        } else if self.text.is_empty() && !self.backend.busy() && !self.segment.speaking() {
            return Err("没有识别到语音，请再说一次".into());
        }
        Ok(())
    }

    fn take_ready(&mut self) -> Option<String> {
        if self.remaining != 0
            || self.text.is_empty()
            || self.backend.busy()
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
                assert_eq!(r.files().queued.is_some(), quiet == cut);
                if let Some(clip) = r.files().queued.take() {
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
        assert!(r.files().queued.take().is_some());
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
        let clip = r.files().queued.take().unwrap();
        assert!(clip.pcm.starts_with(&[45; 320 * 4]));
        r.received("新的问题").unwrap();
        assert_eq!(r.take_ready().as_deref(), Some("新的问题"));
    }
}
