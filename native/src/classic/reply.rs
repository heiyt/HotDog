//! One cancellable generation, including the first spoken sentence and its
//! remainder. Dropping this owner also disconnects both result channels.
use super::task::Task;
use crate::{audio, voice::Session};
use hotdog::{token, App, Result};
use serde_json::{json, Value};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

pub(super) struct Correction {
    text: String,
    id: String,
}
pub(super) struct Reply {
    app: Arc<App>,
    id: String,
    cancelled: Arc<AtomicBool>,
    chat: Option<Task<Value>>,
    audio: Option<Task<(Vec<i16>, u32)>>,
    question: Option<String>,
    next_preview: Instant,
    prefix: String,
    remainder: Option<Value>,
    speech_error: Option<String>,
    pub hangup: bool,
}

impl Reply {
    fn new(app: &Arc<App>) -> Self {
        Self {
            app: app.clone(),
            id: token(),
            cancelled: Arc::new(AtomicBool::new(false)),
            chat: None,
            audio: None,
            question: None,
            next_preview: Instant::now(),
            prefix: String::new(),
            remainder: None,
            speech_error: None,
            hangup: false,
        }
    }
    pub fn greet(s: &Session) -> Result<Self> {
        let mut turn = Self::new(s.app);
        turn.speak(s, json!({"text":"嗯，我在！","mood":"happy"}))?;
        Ok(turn)
    }

    pub fn ask(app: &Arc<App>, mut text: String, correction: Option<Correction>) -> Result<Self> {
        let mut turn = Self::new(app);
        let mut replace = String::new();
        if let Some(prior) = correction.filter(|_| !app.is_direct_farewell(&text)) {
            text = format!("{}，{text}", prior.text);
            replace = prior.id;
        }
        let payload = json!({"id":turn.id,"text":text,"voice":true,"stream":true,
            "speak":true,"replace":replace,"chatEpoch":app.chat_epoch()});
        turn.question = Some(text);
        let cancel = turn.cancelled.clone();
        let app = app.clone();
        // A provider rejecting streaming may require a non-streaming fallback.
        turn.chat = Some(Task::start(
            "对话模型",
            Duration::from_secs(105),
            move || app.voice_chat(&payload, &cancel),
        )?);
        Ok(turn)
    }

    pub fn interrupt(mut self) -> Option<Correction> {
        // Before any audio has played the user is still refining the question.
        self.question.take().map(|text| Correction {
            text,
            id: self.id.clone(),
        })
    }

    fn speak(&mut self, s: &Session, line: Value) -> Result<()> {
        let app = self.app.clone();
        let stop = self.cancelled.clone();
        *s.control.mood.lock().unwrap() = line["mood"].as_str().unwrap_or("neutral").into();
        self.audio = Some(Task::start(
            "语音合成",
            Duration::from_secs(52),
            move || {
                if stop.load(Ordering::Acquire) {
                    return Err("已停止朗读".into());
                }
                let (_, bytes) = app.dispatch("/api/tts", line.to_string().as_bytes())?;
                if stop.load(Ordering::Acquire) {
                    return Err("已停止朗读".into());
                }
                audio::decode(bytes)
            },
        )?);
        Ok(())
    }

    fn finish_chat(&mut self, s: &Session, state: Value) -> Result<()> {
        self.chat = None;
        s.control.dirty.store(true, Ordering::Release);
        self.hangup = state["hangup"] == true;
        if self.speech_error.is_some() {
            return Ok(());
        }
        let mut line = state["messages"]
            .as_array()
            .and_then(|m| m.last())
            .ok_or("没有回复")?
            .clone();
        let text = line["text"].as_str().unwrap_or("");
        let rest = text.strip_prefix(&self.prefix).unwrap_or(text).trim();
        if !rest.is_empty() {
            line["text"] = json!(rest);
            if self.audio.is_some() {
                self.remainder = Some(line);
            } else {
                self.speak(s, line)?;
            }
        }
        Ok(())
    }

    /// True when there are no more network results to wait for. The device
    /// may still have queued audio, so hangup is handled by the playback loop.
    pub fn poll(&mut self, s: &mut Session) -> Result<bool> {
        if let Some(chat) = &self.chat {
            if let Some(state) = chat.poll()? {
                self.finish_chat(s, state)?;
            } else if self.prefix.is_empty() && Instant::now() >= self.next_preview {
                self.next_preview = Instant::now() + Duration::from_millis(80);
                let v = self.app.api("/api/progress", &json!({"id":self.id}))?;
                if let Some(text) = v["preview"]["text"].as_str().filter(|v| !v.is_empty()) {
                    self.prefix = text.into();
                    if let Err(error) = self.speak(s, v["preview"].clone()) {
                        self.speech_error = Some(error);
                    }
                }
            }
        }
        // A TTS failure must not cancel a still-streaming text answer.
        if let Err(error) = self.poll_audio(s) {
            self.speech_error = Some(error);
            self.audio = None;
            self.remainder = None;
        }
        let done = self.chat.is_none() && self.audio.is_none();
        if done {
            if let Some(error) = self.speech_error.take() {
                return Err(format!("朗读失败 · {error}"));
            }
        }
        Ok(done)
    }

    fn poll_audio(&mut self, s: &mut Session) -> Result<()> {
        if let Some(audio) = &self.audio {
            if let Some((pcm, rate)) = audio.poll()? {
                self.audio = None;
                s.audio.enqueue(&pcm, rate)?;
                self.question = None;
                if let Some(line) = self.remainder.take() {
                    self.speak(s, line)?;
                }
            }
        }
        Ok(())
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        if self.chat.is_some() {
            let _ = self.app.cancel_pending(&json!({"id":self.id}));
        }
    }
}
